//! Structured grids (image data, rectilinear and structured grids of VTK) as the cells they are made of: hexahedra
//! for a grid of points in three directions, quadrilaterals for a flat one. A line or a single point has no cells to
//! show, and is a point cloud.
use crate::vtk::{Cells, Section, VolumeParts, assemble};
use glam::Vec3;
use kf_core::Geometry;
use kf_core::volume::{HEX, faces_of, grid_cell};
use rustc_hash::{FxHashMap, FxHashSet};

/// The number of points along each axis of a block with the extent `[x0, x1, y0, y1, z0, z1]`.
pub(crate) fn dims_of(extent: [i64; 6]) -> Option<[usize; 3]> {
    let d = |a: i64, b: i64| (b >= a).then(|| (b - a + 1) as usize);
    Some([d(extent[0], extent[1])?, d(extent[2], extent[3])?, d(extent[4], extent[5])?])
}

/// How many cells a block of points has, the way VTK counts them: a cell between each two neighbouring points of
/// the directions that have more than one, and a block with a single point has one (a vertex).
pub(crate) fn cell_count(dims: [usize; 3]) -> usize {
    dims.iter().map(|&n| n.saturating_sub(1).max(usize::from(n == 1))).product::<usize>().max(usize::from(dims.iter().all(|&n| n == 1)))
}

/// How many points a block of `dims` has, if that is a number a file can be believed to mean (see
/// [`crate::limits().grid_points`]): the sizes of a grid are numbers in a header, and their product can be anything.
pub(crate) fn points_in(dims: [usize; 3]) -> Result<usize, crate::LoadError> {
    dims[0]
        .checked_mul(dims[1])
        .and_then(|n| n.checked_mul(dims[2]))
        .filter(|&n| n <= crate::limits().grid_points)
        .ok_or_else(|| crate::LoadError::Format(format!("a grid of {} x {} x {} points is too large", dims[0], dims[1], dims[2])))
}

/// The cells of the block: hexahedra, or quadrilaterals if one direction has a single layer of points. In the order
/// of the cells' data (the first direction runs fastest). Empty for a line or a point.
/// The cells of a block as `Cells` that only say how many there are, if they are hexahedra (see [`Cells::grid`]);
/// quadrilaterals, which are surface, are listed.
pub(crate) fn block_grid(dims: [usize; 3]) -> Cells {
    if dims.iter().all(|&n| n > 1) { Cells { grid: Some(dims), ..Default::default() } } else { block_cells(dims) }
}

pub(crate) fn block_cells(dims: [usize; 3]) -> Cells {
    let at = |i: usize, j: usize, k: usize| (i + dims[0] * (j + dims[1] * k)) as u32;
    let mut cells = Cells { offsets: vec![0], ..Default::default() };
    let flat = dims.iter().filter(|&&n| n > 1).count();
    if flat == 3 {
        for k in 0..dims[2] - 1 {
            for j in 0..dims[1] - 1 {
                for i in 0..dims[0] - 1 {
                    cells.types.push(12);
                    cells.conn.extend([at(i, j, k), at(i + 1, j, k), at(i + 1, j + 1, k), at(i, j + 1, k)]);
                    cells.conn.extend([at(i, j, k + 1), at(i + 1, j, k + 1), at(i + 1, j + 1, k + 1), at(i, j + 1, k + 1)]);
                    cells.offsets.push(cells.conn.len());
                }
            }
        }
    } else if flat == 2 {
        // The two directions that have points, as (axis, count).
        let [a, b]: [usize; 2] = (0..3).filter(|&x| dims[x] > 1).collect::<Vec<_>>().try_into().expect("two");
        let place = |u: usize, v: usize| {
            let mut ijk = [0; 3];
            (ijk[a], ijk[b]) = (u, v);
            at(ijk[0], ijk[1], ijk[2])
        };
        for v in 0..dims[b] - 1 {
            for u in 0..dims[a] - 1 {
                cells.types.push(9);
                cells.conn.extend([place(u, v), place(u + 1, v), place(u + 1, v + 1), place(u, v + 1)]);
                cells.offsets.push(cells.conn.len());
            }
        }
    }
    cells
}

/// The points where the lines of the three axes cross: `xs`, `ys` and `zs` are the coordinates along each.
pub(crate) fn axes_points(xs: &[f32], ys: &[f32], zs: &[f32]) -> Vec<Vec3> {
    let mut out = Vec::with_capacity(xs.len() * ys.len() * zs.len());
    for &z in zs {
        for &y in ys {
            for &x in xs {
                out.push(Vec3::new(x, y, z));
            }
        }
    }
    out
}

/// The points of a regular grid: `origin + direction * (spacing * (first + index))`, where `direction` is a
/// matrix (nine numbers, by rows) or the identity.
pub(crate) fn regular_points(dims: [usize; 3], first: [i64; 3], origin: [f64; 3], spacing: [f64; 3], direction: Option<[f64; 9]>) -> Vec<Vec3> {
    let d = direction.unwrap_or([1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0]);
    let mut out = Vec::with_capacity(dims[0] * dims[1] * dims[2]);
    for k in 0..dims[2] {
        for j in 0..dims[1] {
            for i in 0..dims[0] {
                let s = [spacing[0] * (first[0] + i as i64) as f64, spacing[1] * (first[1] + j as i64) as f64, spacing[2] * (first[2] + k as i64) as f64];
                let p = |r: usize| origin[r] + d[r * 3] * s[0] + d[r * 3 + 1] * s[1] + d[r * 3 + 2] * s[2];
                out.push(Vec3::new(p(0) as f32, p(1) as f32, p(2) as f32));
            }
        }
    }
    out
}

/// The mesh of a grid of hexahedra: its outer faces as the surface, and the volume as the dimensions (no list of
/// cells), which is all that a grid of millions of cells needs. The same as `build` would make of the listed cells.
pub(crate) fn structured(points: Vec<Vec3>, dims: [usize; 3], data: Section) -> Geometry {
    let cells = [dims[0] - 1, dims[1] - 1, dims[2] - 1];
    let ncells = cells[0] * cells[1] * cells[2];
    let d32 = dims.map(|n| n as u32);
    // Cells with the same cell data may share the points of their faces; others get their own copy.
    let class = |c: usize| data.cell.iter().fold(0u64, |h, (_, v)| (h.rotate_left(7) ^ v[c].to_bits() as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15));
    let mut remap: FxHashMap<(u32, u64), u32> = FxHashMap::default();
    let mut origin: Vec<(u32, u32)> = vec![];
    let mut indices: Vec<u32> = vec![];
    let mut diagonals = FxHashSet::default();
    let at = |i: usize, j: usize, k: usize| i + cells[0] * (j + cells[1] * k);
    // Which cells lie on each side, with the face of the hexahedron that is on it.
    let mut outer: Vec<(usize, usize)> = vec![];
    for slot in 0..6 {
        let (a, b) = match slot {
            0 | 1 => (cells[1], cells[2]),
            2 | 3 => (cells[0], cells[2]),
            _ => (cells[0], cells[1]),
        };
        for v in 0..b {
            for u in 0..a {
                let c = match slot {
                    0 => at(0, u, v),
                    1 => at(cells[0] - 1, u, v),
                    2 => at(u, 0, v),
                    3 => at(u, cells[1] - 1, v),
                    4 => at(u, v, 0),
                    _ => at(u, v, cells[2] - 1),
                };
                outer.push((c, slot));
            }
        }
    }
    // In the order of the cells, as for listed ones; a cell on an edge of the grid has two faces out.
    outer.sort_unstable();
    for (c, slot) in outer {
        let cell = grid_cell(d32, c);
        let mut f: Vec<u32> = faces_of(HEX)[slot].iter().map(|&i| cell[i]).collect();
        // Make the face point out of its cell.
        let mid = |k: &[u32]| k.iter().map(|&p| points[p as usize]).sum::<Vec3>() / k.len() as f32;
        let normal = (points[f[1] as usize] - points[f[0] as usize]).cross(points[f[2] as usize] - points[f[0] as usize]);
        if normal.dot(mid(&f) - mid(&cell)) < 0.0 {
            f.reverse();
        }
        for i in 2..f.len() - 1 {
            diagonals.insert((f[0].min(f[i]), f[0].max(f[i])));
        }
        let class = class(c);
        for i in 1..f.len() - 1 {
            for k in [f[0], f[i], f[i + 1]] {
                indices.push(*remap.entry((k, class)).or_insert_with(|| {
                    origin.push((k, c as u32));
                    origin.len() as u32 - 1
                }));
            }
        }
    }
    assemble(points, data, origin, indices, diagonals, VolumeParts { types: vec![HEX; ncells], conn: vec![], cells: None, grid: Some(d32) })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blocks_have_hexahedra_quadrilaterals_or_nothing() {
        let c = block_cells([3, 2, 2]);
        assert_eq!((c.types.len(), cell_count([3, 2, 2])), (2, 2));
        // The first cell goes round its bottom face, then its top.
        assert_eq!(c.cell(0), &[0, 1, 4, 3, 6, 7, 10, 9]);
        let q = block_cells([3, 1, 2]);
        assert_eq!((q.types.clone(), q.len(), cell_count([3, 1, 2])), (vec![9, 9], 2, 2));
        // (The flat block lies in x and z: its quad goes (0,0) (1,0) (1,1) (0,1) in those.)
        assert_eq!(q.cell(0), &[0, 1, 4, 3]);
        assert_eq!((block_cells([4, 1, 1]).len(), cell_count([4, 1, 1])), (0, 3));
        assert_eq!(cell_count([1, 1, 1]), 1);
        assert_eq!(dims_of([2, 4, 0, 0, -1, 1]), Some([3, 1, 3]));
        assert_eq!(dims_of([2, 1, 0, 0, 0, 0]), None);
    }

    fn data(dims: [usize; 3]) -> Section {
        let n = dims[0] * dims[1] * dims[2];
        let c = cell_count(dims);
        Section {
            point: vec![("p".into(), (0..n).map(|i| (i as f32 * 0.37).sin()).collect())],
            cell: vec![("id".into(), (0..c).map(|i| (i % 3) as f32).collect())],
        }
    }

    #[test]
    fn a_grid_kept_as_dimensions_is_the_mesh_of_the_listed_cells() {
        for dims in [[4, 3, 3], [2, 2, 2], [5, 2, 3]] {
            let points = regular_points(dims, [0; 3], [0.0; 3], [1.0, 0.5, 2.0], None)
                .into_iter()
                .map(|p| p + Vec3::new(0.1 * p.y * p.z, 0.0, 0.05 * p.x * p.x))
                .collect::<Vec<_>>();
            let (Geometry::Mesh(a), Geometry::Mesh(b)) =
                (crate::vtk::build(points.clone(), &block_grid(dims), data(dims)), crate::vtk::build(points, &block_cells(dims), data(dims)))
            else {
                panic!("meshes")
            };
            assert_eq!((&a.positions, &a.indices), (&b.positions, &b.indices), "{dims:?}: the same surface");
            assert_eq!(a.attrs.iter().map(|x| (&x.name, &x.values)).collect::<Vec<_>>(), b.attrs.iter().map(|x| (&x.name, &x.values)).collect::<Vec<_>>());
            assert_eq!(a.edges.len(), b.edges.len());
            let (va, vb) = (a.volume.unwrap(), b.volume.unwrap());
            assert!(va.conn.is_empty() && va.grid.is_some() && vb.grid.is_none());
            assert_eq!((va.cell_count(), &va.types), (vb.cell_count(), &vb.types));
            for c in 0..vb.cell_count() {
                assert_eq!(&*va.cell(c).unwrap().1, &*vb.cell(c).unwrap().1, "cell {c} of {dims:?}");
            }
            assert_eq!(va.cell_attrs.iter().map(|x| &x.values).collect::<Vec<_>>(), vb.cell_attrs.iter().map(|x| &x.values).collect::<Vec<_>>());
            // What is made of the volume is the same too.
            let plane = [[0.6f32, 0.5, 0.2, -1.1]];
            let (sa, sb) = (va.slice(&plane, &[], None), vb.slice(&plane, &[], None));
            assert_eq!((&sa.positions, &sa.indices), (&sb.positions, &sb.indices));
            let (ma, mb) = (va.surface(None), vb.surface(None));
            assert_eq!((ma.positions, ma.indices), (mb.positions, mb.indices));
            assert_eq!(va.cell_mask("p", -0.5, 0.5, false), vb.cell_mask("p", -0.5, 0.5, false));
            assert!(va.byte_size() < vb.byte_size() || dims == [2, 2, 2]);
        }
    }

    #[test]
    fn regular_points_may_be_turned_by_a_direction_matrix() {
        let p = regular_points([2, 2, 1], [1, 0, 0], [10.0, 0.0, 0.0], [2.0, 3.0, 1.0], None);
        assert_eq!(p, vec![Vec3::new(12.0, 0.0, 0.0), Vec3::new(14.0, 0.0, 0.0), Vec3::new(12.0, 3.0, 0.0), Vec3::new(14.0, 3.0, 0.0)]);
        // A quarter turn about z: x goes to y.
        let q = regular_points([2, 1, 1], [0, 0, 0], [0.0; 3], [1.0; 3], Some([0.0, -1.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0]));
        assert!((q[1] - Vec3::Y).length() < 1e-6, "{:?}", q[1]);
    }
}
