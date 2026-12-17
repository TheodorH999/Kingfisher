//! Structured grids (image data, rectilinear and structured grids of VTK) as the cells they are made of: hexahedra
//! for a grid of points in three directions, quadrilaterals for a flat one. A line or a single point has no cells to
//! show, and is a point cloud.
use crate::vtk::Cells;
use glam::Vec3;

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

    #[test]
    fn regular_points_may_be_turned_by_a_direction_matrix() {
        let p = regular_points([2, 2, 1], [1, 0, 0], [10.0, 0.0, 0.0], [2.0, 3.0, 1.0], None);
        assert_eq!(p, vec![Vec3::new(12.0, 0.0, 0.0), Vec3::new(14.0, 0.0, 0.0), Vec3::new(12.0, 3.0, 0.0), Vec3::new(14.0, 3.0, 0.0)]);
        // A quarter turn about z: x goes to y.
        let q = regular_points([2, 1, 1], [0, 0, 0], [0.0; 3], [1.0; 3], Some([0.0, -1.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0]));
        assert!((q[1] - Vec3::Y).length() < 1e-6, "{:?}", q[1]);
    }
}
