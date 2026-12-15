//! The values of a volume mesh on a regular grid, for volume rendering.
use crate::volume::{Volume, nodes_of, tets_of};
use glam::{DMat3, DVec3, Vec3};

/// A regular grid of samples over a box. Sample (i, j, k) sits in the middle of its voxel and is stored at
/// `i + dims[0] * (j + dims[1] * k)`.
pub struct VolumeGrid {
    pub dims: [usize; 3],
    pub min: Vec3,
    pub max: Vec3,
    /// NaN where there is no cell (or no value).
    pub values: Vec<f32>,
    /// Lowest and highest value of the samples, `None` if no sample has one.
    pub range: Option<(f32, f32)>,
}

/// The values to sample: one per point of the mesh, or one per cell.
#[derive(Clone, Copy)]
pub enum CellValues<'a> {
    Points(&'a [f32]),
    Cells(&'a [f32]),
}

/// How far outside a face a sample may be and still count, so that none slips between two cells.
const SLACK: f64 = 1e-6;

/// A tetrahedron to fill, in grid coordinates (sample (i, j, k) is at (i, j, k)).
struct Tet {
    origin: DVec3,
    /// Takes a place relative to `origin` to the weights of the other three corners.
    inverse: DMat3,
    values: [f64; 4],
    lo: DVec3,
    hi: DVec3,
}

/// Sample the cells (those `keep` marks, if given) on a grid with `longest` samples along the longest side of
/// the box around the mesh and about cubic voxels. Values vary linearly inside the tetrahedra the cells are
/// split into. `None` if there is nothing to span a box with, or the values do not fit the mesh.
pub fn resample(volume: &Volume, values: CellValues, keep: Option<&[bool]>, longest: usize) -> Option<VolumeGrid> {
    let fits = match values {
        CellValues::Points(v) => v.len() == volume.positions.len(),
        CellValues::Cells(v) => v.len() == volume.cell_count(),
    };
    if !fits || longest < 2 {
        return None;
    }
    let (mut min, mut max) = (Vec3::INFINITY, Vec3::NEG_INFINITY);
    for p in volume.positions.iter().filter(|p| p.is_finite()) {
        min = min.min(*p);
        max = max.max(*p);
    }
    let size = max - min;
    let extent = size.max_element();
    if !extent.is_finite() || extent <= 0.0 {
        return None;
    }
    let dims: [usize; 3] = std::array::from_fn(|a| ((size[a] / extent * longest as f32).round() as usize).clamp(2, longest));
    let step = DVec3::from_array(std::array::from_fn(|a| (size[a] as f64 / dims[a] as f64).max(extent as f64 * 1e-6)));
    let to_grid = |p: Vec3| (p.as_dvec3() - min.as_dvec3()) / step - DVec3::splat(0.5);

    let mut out = vec![f32::NAN; dims[0] * dims[1] * dims[2]];
    // Slabs along z, each filled by a thread of its own, which goes through all the cells.
    let threads = std::thread::available_parallelism().map_or(1, |n| n.get()).min(dims[2]);
    let per_slab = dims[2].div_ceil(threads);
    std::thread::scope(|scope| {
        for (n, slab) in out.chunks_mut(dims[0] * dims[1] * per_slab).enumerate() {
            scope.spawn(move || {
                let first = n * per_slab;
                let layers = [first as f64, (first + slab.len() / (dims[0] * dims[1])) as f64 - 1.0];
                let mut at = 0;
                let mut corners = [DVec3::ZERO; 8];
                for (c, &ty) in volume.types.iter().enumerate() {
                    let count = nodes_of(ty).unwrap_or(0);
                    let Some(cell) = volume.conn.get(at..at + count) else { break };
                    at += count;
                    if keep.is_some_and(|k| !k.get(c).copied().unwrap_or(false)) || count > corners.len() {
                        continue;
                    }
                    if cell.iter().any(|&p| p as usize >= volume.positions.len()) {
                        continue;
                    }
                    let (mut lo, mut hi) = (DVec3::INFINITY, DVec3::NEG_INFINITY);
                    for (corner, &p) in corners.iter_mut().zip(cell) {
                        *corner = to_grid(volume.positions[p as usize]);
                        lo = lo.min(*corner);
                        hi = hi.max(*corner);
                    }
                    if hi.z + SLACK < layers[0] || lo.z - SLACK > layers[1] || holds_no_sample(lo, hi) {
                        continue;
                    }
                    for t in tets_of(ty) {
                        let p: [DVec3; 4] = std::array::from_fn(|i| corners[t[i]]);
                        let lo = p[0].min(p[1]).min(p[2]).min(p[3]);
                        let hi = p[0].max(p[1]).max(p[2]).max(p[3]);
                        if holds_no_sample(lo, hi) {
                            continue;
                        }
                        let m = DMat3::from_cols(p[1] - p[0], p[2] - p[0], p[3] - p[0]);
                        let det = m.determinant();
                        if !det.is_finite() || det.abs() < 1e-12 {
                            continue;
                        }
                        let values = match values {
                            CellValues::Points(v) => std::array::from_fn(|i| v[cell[t[i]] as usize] as f64),
                            CellValues::Cells(v) => [v[c] as f64; 4],
                        };
                        fill(slab, first, dims, &Tet { origin: p[0], inverse: m.inverse(), values, lo, hi });
                    }
                }
            });
        }
    });
    let (mut lo, mut hi) = (f32::INFINITY, f32::NEG_INFINITY);
    for &v in out.iter().filter(|v| v.is_finite()) {
        lo = lo.min(v);
        hi = hi.max(v);
    }
    let max = min + (step * DVec3::new(dims[0] as f64, dims[1] as f64, dims[2] as f64)).as_vec3();
    Some(VolumeGrid { dims, min, max, values: out, range: (lo <= hi).then_some((lo, hi)) })
}

/// Whether a box in grid coordinates lies between the samples.
fn holds_no_sample(lo: DVec3, hi: DVec3) -> bool {
    (0..3).any(|a| (hi[a] + SLACK).floor() < (lo[a] - SLACK).ceil())
}

/// Fill the samples of `t` in the layers starting at `first` that `slab` holds.
fn fill(slab: &mut [f32], first: usize, dims: [usize; 3], t: &Tet) {
    let layer = dims[0] * dims[1];
    let last = first + slab.len() / layer; // one past
    let span =
        |lo: f64, hi: f64, from: usize, to: usize| ((lo - SLACK).ceil().max(from as f64) as usize)..((hi + SLACK).floor() + 1.0).clamp(0.0, to as f64) as usize;
    for k in span(t.lo.z, t.hi.z, first, last) {
        for j in span(t.lo.y, t.hi.y, 0, dims[1]) {
            // The weights run linearly along the row: find the stretch where all four are not negative.
            let base = t.inverse * (DVec3::new(0.0, j as f64, k as f64) - t.origin);
            let slope = t.inverse.x_axis;
            let weights = [(1.0 - base.x - base.y - base.z, -slope.x - slope.y - slope.z), (base.x, slope.x), (base.y, slope.y), (base.z, slope.z)];
            let (mut from, mut to) = (t.lo.x, t.hi.x);
            for (a, b) in weights {
                if b.abs() < 1e-12 {
                    if a < -SLACK {
                        to = f64::NEG_INFINITY;
                    }
                } else if b > 0.0 {
                    from = from.max((-SLACK - a) / b);
                } else {
                    to = to.min((-SLACK - a) / b);
                }
            }
            if to < from {
                continue;
            }
            for i in span(from, to, 0, dims[0]) {
                let x = i as f64;
                let v: f64 = weights.iter().zip(t.values).map(|((a, b), v)| (a + b * x) * v).sum();
                slab[(k - first) * layer + j * dims[0] + i] = v as f32;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::volume::{HEX, TET};

    fn cube() -> Volume {
        let p = |x: f32, y: f32, z: f32| Vec3::new(x, y, z);
        Volume {
            positions: vec![p(0., 0., 0.), p(1., 0., 0.), p(1., 1., 0.), p(0., 1., 0.), p(0., 0., 1.), p(1., 0., 1.), p(1., 1., 1.), p(0., 1., 1.)].into(),
            types: vec![HEX].into(),
            conn: (0..8).collect::<Vec<u32>>().into(),
            ..Default::default()
        }
    }

    #[test]
    fn point_values_are_interpolated_and_cover_the_whole_cell() {
        let v = cube();
        let values: Vec<f32> = v.positions.iter().map(|p| 2.0 * p.x + 4.0 * p.y + 8.0 * p.z).collect();
        let g = resample(&v, CellValues::Points(&values), None, 8).unwrap();
        assert_eq!(g.dims, [8, 8, 8]);
        assert_eq!((g.min, g.max), (Vec3::ZERO, Vec3::ONE));
        for k in 0..8 {
            for j in 0..8 {
                for i in 0..8 {
                    let at = |n: usize| (n as f32 + 0.5) / 8.0;
                    let want = 2.0 * at(i) + 4.0 * at(j) + 8.0 * at(k);
                    let got = g.values[i + 8 * (j + 8 * k)];
                    assert!((got - want).abs() < 1e-4, "{i} {j} {k}: {got} {want}");
                }
            }
        }
        let (lo, hi) = g.range.unwrap();
        assert!((lo - 0.875).abs() < 1e-4 && (hi - 13.125).abs() < 1e-4);
    }

    #[test]
    fn what_lies_outside_the_cells_is_empty_and_cells_can_be_left_out() {
        // A corner tetrahedron, and a second one that only makes the box twice as long.
        let p = |x: f32, y: f32, z: f32| Vec3::new(x, y, z);
        let v = Volume {
            positions: vec![p(0., 0., 0.), p(1., 0., 0.), p(0., 1., 0.), p(0., 0., 1.), p(2., 0., 0.), p(2., 1., 0.), p(2., 0., 1.)].into(),
            types: vec![TET, TET].into(),
            conn: vec![0, 1, 2, 3, 1, 4, 5, 6].into(),
            ..Default::default()
        };
        let g = resample(&v, CellValues::Cells(&[3.0, 7.0]), None, 16).unwrap();
        assert_eq!(g.dims, [16, 8, 8]);
        let at = |i: usize, j: usize, k: usize| g.values[i + 16 * (j + 8 * k)];
        assert_eq!(at(0, 0, 0), 3.0);
        assert!(at(7, 7, 7).is_nan(), "past the slanted face");
        assert_eq!(g.range, Some((3.0, 7.0)));
        let one = resample(&v, CellValues::Cells(&[3.0, 7.0]), Some(&[true, false]), 16).unwrap();
        assert_eq!(one.range, Some((3.0, 3.0)));
        // Values that do not fit the mesh are refused.
        assert!(resample(&v, CellValues::Points(&[1.0]), None, 16).is_none());
    }
}
