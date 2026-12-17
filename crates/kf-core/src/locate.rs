//! Finding the cell of a volume mesh that holds a place, and where in it the place is: to read the fields of the mesh
//! at any place, along a line for instance.
//!
//! A cell is cut into tetrahedra (a hexahedron into six), and the place is looked for among the tetrahedra of the cells
//! whose boxes hold it. The values at the points are interpolated linearly in the tetrahedron, so they are exact for a
//! tetrahedral mesh and piecewise linear for the others; values on the cells are the cell's own.
use crate::volume::{Volume, nodes_of, tets_of};
use glam::{DVec3, Vec3};
use std::sync::Arc;

/// Where a place is in a mesh.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hit {
    /// The cell that holds it.
    pub cell: u32,
    /// The points of the tetrahedron of that cell the place is in, and its weights in each of them (they add up to 1).
    pub nodes: [u32; 4],
    pub weights: [f32; 4],
}

impl Hit {
    /// The value of a field given at the points.
    pub fn at_points(&self, values: &[f32]) -> f32 {
        (0..4).map(|k| values.get(self.nodes[k] as usize).map_or(f32::NAN, |v| v * self.weights[k])).sum()
    }

    /// The value of a field given on the cells.
    pub fn on_cells(&self, values: &[f32]) -> f32 {
        values.get(self.cell as usize).copied().unwrap_or(f32::NAN)
    }
}

/// The cells of a mesh sorted into boxes, to find the one that holds a place without looking at all of them.
pub struct Locator {
    volume: Arc<Volume>,
    /// Where each cell starts in `volume.conn`.
    starts: Vec<usize>,
    lo: Vec3,
    /// The size of a box of the grid, and how many there are along each axis.
    size: Vec3,
    dims: [usize; 3],
    /// The cells of box `b` are `items[offsets[b]..offsets[b + 1]]`.
    offsets: Vec<u32>,
    items: Vec<u32>,
}

/// How far outside a tetrahedron a place may lie and still be in it (in barycentric weight): the rounding of the
/// coordinates must not leave gaps between cells.
const SLACK: f64 = 1e-6;

impl Locator {
    pub fn new(volume: Arc<Volume>) -> Option<Locator> {
        let n = volume.cell_count();
        if n == 0 || n > u32::MAX as usize {
            return None;
        }
        let mut starts = Vec::with_capacity(n);
        let mut at = 0usize;
        let mut boxes: Vec<(Vec3, Vec3)> = Vec::with_capacity(n);
        let (mut lo, mut hi) = (Vec3::INFINITY, Vec3::NEG_INFINITY);
        for &ty in volume.types.iter() {
            starts.push(at);
            let k = nodes_of(ty)?;
            let (mut a, mut b) = (Vec3::INFINITY, Vec3::NEG_INFINITY);
            for &i in volume.nodes(at, k)?.iter() {
                let p = *volume.positions.get(i as usize)?;
                (a, b) = (a.min(p), b.max(p));
            }
            (lo, hi) = (lo.min(a), hi.max(b));
            boxes.push((a, b));
            at += k;
        }
        if !lo.is_finite() || !hi.is_finite() {
            return None;
        }
        // About a cell to a box; a mesh that is flat along an axis has one box along it.
        let extent = (hi - lo).max(Vec3::splat(f32::MIN_POSITIVE));
        let longest = extent.max_element();
        let thick: Vec<f32> = extent.to_array().into_iter().filter(|e| *e > longest * 1e-4).collect();
        let bulk: f64 = thick.iter().map(|e| f64::from(*e)).product();
        let step = (bulk / n as f64).powf(1.0 / thick.len().max(1) as f64) as f32;
        let dims: [usize; 3] =
            std::array::from_fn(|a| if extent[a] > longest * 1e-4 && step > 0.0 { ((extent[a] / step).ceil() as usize).clamp(1, 256) } else { 1 });
        let size = Vec3::new(extent.x / dims[0] as f32, extent.y / dims[1] as f32, extent.z / dims[2] as f32);
        let mut locator = Locator { volume, starts, lo, size, dims, offsets: vec![], items: vec![] };
        let total = dims[0] * dims[1] * dims[2];
        let mut counts = vec![0u32; total + 1];
        let span = |l: &Locator, b: &(Vec3, Vec3)| -> ([usize; 3], [usize; 3]) { (l.box_of(b.0), l.box_of(b.1)) };
        for b in &boxes {
            let (a, z) = span(&locator, b);
            for k in a[2]..=z[2] {
                for j in a[1]..=z[1] {
                    for i in a[0]..=z[0] {
                        counts[locator.index([i, j, k]) + 1] += 1;
                    }
                }
            }
        }
        for b in 0..total {
            counts[b + 1] += counts[b];
        }
        let mut next = counts.clone();
        let mut items = vec![0u32; counts[total] as usize];
        for (c, b) in boxes.iter().enumerate() {
            let (a, z) = span(&locator, b);
            for k in a[2]..=z[2] {
                for j in a[1]..=z[1] {
                    for i in a[0]..=z[0] {
                        let at = locator.index([i, j, k]);
                        items[next[at] as usize] = c as u32;
                        next[at] += 1;
                    }
                }
            }
        }
        locator.offsets = counts;
        locator.items = items;
        Some(locator)
    }

    fn box_of(&self, p: Vec3) -> [usize; 3] {
        std::array::from_fn(|a| (((p[a] - self.lo[a]) / self.size[a]).floor().max(0.0) as usize).min(self.dims[a] - 1))
    }

    fn index(&self, b: [usize; 3]) -> usize {
        b[0] + self.dims[0] * (b[1] + self.dims[1] * b[2])
    }

    /// The mesh this finds places in.
    pub fn volume(&self) -> &Arc<Volume> {
        &self.volume
    }

    /// The cell that holds `p`, if there is one.
    pub fn find(&self, p: Vec3) -> Option<Hit> {
        if !p.is_finite() {
            return None;
        }
        let b = self.box_of(p);
        let at = self.index(b);
        let v = &self.volume;
        let q = p.as_dvec3();
        // (A place outside the grid is in no cell; the clamped box would only say so slowly.)
        let slack = self.size.max_element() as f64 * 1e-6;
        for a in 0..3 {
            let (lo, hi) = (self.lo[a] as f64 - slack, self.lo[a] as f64 + (self.size[a] * self.dims[a] as f32) as f64 + slack);
            if q[a] < lo || q[a] > hi {
                return None;
            }
        }
        for &c in &self.items[self.offsets[at] as usize..self.offsets[at + 1] as usize] {
            let ty = v.types[c as usize];
            let conn = v.nodes_at(self.starts[c as usize], nodes_of(ty).unwrap_or(0));
            for tet in tets_of(ty) {
                let nodes = tet.map(|k| conn[k]);
                if let Some(weights) = barycentric(nodes.map(|i| v.positions[i as usize].as_dvec3()), q) {
                    return Some(Hit { cell: c, nodes, weights });
                }
            }
        }
        None
    }
}

/// The weights of `p` in the tetrahedron `t`, if it lies in it.
fn barycentric(t: [DVec3; 4], p: DVec3) -> Option<[f32; 4]> {
    let (e1, e2, e3, d) = (t[1] - t[0], t[2] - t[0], t[3] - t[0], p - t[0]);
    let det = e1.dot(e2.cross(e3));
    if det.abs() < 1e-300 {
        return None;
    }
    let w1 = d.dot(e2.cross(e3)) / det;
    let w2 = e1.dot(d.cross(e3)) / det;
    let w3 = e1.dot(e2.cross(d)) / det;
    let w0 = 1.0 - w1 - w2 - w3;
    let w = [w0, w1, w2, w3];
    if w.iter().any(|&x| x < -SLACK) {
        return None;
    }
    // (Just outside by rounding: clamped, and the weights made to add up to 1 again.)
    let clamped = w.map(|x| x.max(0.0));
    let sum: f64 = clamped.iter().sum();
    Some(clamped.map(|x| (x / sum) as f32))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::volume::{HEX, TET};

    fn tets() -> Arc<Volume> {
        // Two tetrahedra that share the face 1 2 3.
        Arc::new(Volume {
            positions: Arc::new(vec![Vec3::ZERO, Vec3::X, Vec3::Y, Vec3::Z, Vec3::ONE]),
            types: Arc::new(vec![TET, TET]),
            conn: Arc::new(vec![0, 1, 2, 3, 1, 2, 3, 4]),
            ..Default::default()
        })
    }

    #[test]
    fn a_place_is_found_in_its_tetrahedron_with_weights_that_rebuild_it() {
        let v = tets();
        let loc = Locator::new(v.clone()).unwrap();
        let p = Vec3::new(0.1, 0.2, 0.3);
        let hit = loc.find(p).expect("inside the first");
        assert_eq!(hit.cell, 0);
        let back: Vec3 = (0..4).map(|k| v.positions[hit.nodes[k] as usize] * hit.weights[k]).sum();
        assert!((back - p).length() < 1e-6 && (hit.weights.iter().sum::<f32>() - 1.0).abs() < 1e-6);
        assert_eq!(loc.find(Vec3::new(0.9, 0.8, 0.7)).unwrap().cell, 1);
        // A linear field is read back exactly from its values at the points; a field on the cells is the cell's own.
        let field = |q: Vec3| 2.0 + q.x - 3.0 * q.y + 0.5 * q.z;
        let values: Vec<f32> = v.positions.iter().map(|q| field(*q)).collect();
        assert!((hit.at_points(&values) - field(p)).abs() < 1e-5);
        assert_eq!(hit.on_cells(&[7.0, 8.0]), 7.0);
        // Outside the mesh there is nothing.
        assert!(loc.find(Vec3::new(-0.1, 0.1, 0.1)).is_none() && loc.find(Vec3::splat(2.0)).is_none() && loc.find(Vec3::NAN).is_none());
        // On a corner and on the shared face, rounding must not lose it.
        assert!(loc.find(Vec3::ZERO).is_some() && loc.find(Vec3::new(1.0 / 3.0, 1.0 / 3.0, 1.0 / 3.0)).is_some());
    }

    #[test]
    fn every_place_along_a_line_through_a_block_of_hexahedra_is_found() {
        let n = 6usize;
        let p = n + 1;
        let at = |i: usize, j: usize, k: usize| (i + p * (j + p * k)) as u32;
        let positions: Vec<Vec3> = (0..p * p * p).map(|q| Vec3::new((q % p) as f32, (q / p % p) as f32, (q / (p * p)) as f32)).collect();
        let (mut types, mut conn) = (vec![], vec![]);
        for k in 0..n {
            for j in 0..n {
                for i in 0..n {
                    types.push(HEX);
                    conn.extend([
                        at(i, j, k),
                        at(i + 1, j, k),
                        at(i + 1, j + 1, k),
                        at(i, j + 1, k),
                        at(i, j, k + 1),
                        at(i + 1, j, k + 1),
                        at(i + 1, j + 1, k + 1),
                        at(i, j + 1, k + 1),
                    ]);
                }
            }
        }
        let v = Arc::new(Volume { positions: Arc::new(positions), types: Arc::new(types), conn: Arc::new(conn), ..Default::default() });
        let loc = Locator::new(v.clone()).unwrap();
        let field = |q: Vec3| 1.0 + 2.0 * q.x + 3.0 * q.y - q.z;
        let values: Vec<f32> = v.positions.iter().map(|q| field(*q)).collect();
        // A slanted line, the whole way through the block and a little beyond.
        let mut inside = 0;
        for s in 0..=120 {
            let q = Vec3::new(-0.5, 0.2, 0.7) + Vec3::new(7.0, 5.4, 4.6) * (s as f32 / 120.0);
            let in_block = q.min_element() >= 0.0 && q.max_element() <= n as f32;
            match loc.find(q) {
                Some(hit) => {
                    assert!(in_block, "{q}");
                    assert!((hit.at_points(&values) - field(q)).abs() < 1e-4, "{q}");
                    inside += 1;
                }
                None => assert!(!in_block, "lost {q}"),
            }
        }
        assert!(inside > 60);
    }
}
