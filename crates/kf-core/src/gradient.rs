//! Gradients of fields on the cells of a volume mesh, and what is made of them: the vorticity, the Q-criterion and
//! λ₂ of a velocity, its divergence.
//!
//! The gradient of a field is worked out in every cell, from the data at the cells or at the points:
//!
//! - **Green–Gauss**: the field's value on each face (from the two cells that share it, weighted by their distances to
//!   it; from the points of the face for data at the points) times the area vector of the face, summed over the faces
//!   and divided by the volume. On the outer faces the value of the cell itself is used (zero gradient there).
//! - **Least squares**: the gradient that best fits the differences to the neighbours (to the points of the cell for
//!   data at the points). Cells whose neighbours do not span the space fall back to Green–Gauss.
//!
//! Both are exact for a field that is linear, in the cells that are not on the boundary (for data at the cells).
use crate::Attribute;
use crate::volume::{Volume, faces_of, nodes_of};
use glam::DVec3;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Method {
    #[default]
    GreenGauss,
    LeastSquares,
}

/// A field to differentiate: one column (a scalar) or three (a vector), with one value for each cell or point.
pub struct Field<'a> {
    pub columns: Vec<&'a [f32]>,
    pub at_points: bool,
}

/// The gradient of a field in a cell: three numbers (the derivatives along x, y and z) for each column. For a vector `u`
/// that is the tensor row by row, `[∂u/∂x, ∂u/∂y, ∂u/∂z, ∂v/∂x, ...]`; a scalar fills the first three.
pub type Gradient = [f32; 9];

const NONE: u32 = u32::MAX;

/// The cell on the other side of each face of each cell (`NONE` on the outside), numbered cell by cell, face by face.
fn neighbours(v: &Volume, first_face: &[usize]) -> Vec<u32> {
    if let Some(dims) = v.grid {
        return grid_neighbours(dims, v.types.len());
    }
    let total = *first_face.last().unwrap_or(&0);
    let mut faces: Vec<([u32; 4], u32)> = Vec::with_capacity(total);
    let mut at = 0usize;
    for (c, &ty) in v.types.iter().enumerate() {
        let n = nodes_of(ty).unwrap_or(0);
        let conn = v.nodes_at(at, n);
        for (k, f) in faces_of(ty).iter().enumerate() {
            let mut key = [u32::MAX; 4];
            for (slot, &i) in f.iter().enumerate() {
                key[slot] = conn[i];
            }
            key[..f.len()].sort_unstable();
            faces.push((key, (first_face[c] + k) as u32));
        }
        at += n;
    }
    faces.sort_unstable();
    let mut across = vec![NONE; total];
    let cell_of = |slot: u32| first_face.partition_point(|&s| s <= slot as usize) - 1;
    for pair in faces.windows(2) {
        // (A face of more than two cells is not a face of a mesh; the first two take it.)
        if pair[0].0 == pair[1].0 && across[pair[0].1 as usize] == NONE && across[pair[1].1 as usize] == NONE {
            across[pair[0].1 as usize] = cell_of(pair[1].1) as u32;
            across[pair[1].1 as usize] = cell_of(pair[0].1) as u32;
        }
    }
    across
}

/// `neighbours` for the cells of a structured grid: the next cell along an axis, with no search for shared faces.
fn grid_neighbours(dims: [u32; 3], cells: usize) -> Vec<u32> {
    let faces = crate::volume::grid_faces();
    crate::par::ranges(cells, |r| {
        let mut out = Vec::with_capacity(r.len() * faces.len());
        for c in r {
            out.extend(faces.iter().map(|&face| crate::volume::grid_across(dims, c, face).map_or(NONE, |n| n as u32)));
        }
        out
    })
}

/// The 3 × 3 system `a x = b` by Cramer's rule, or `None` if it is (nearly) singular.
fn solve(a: [[f64; 3]; 3], b: DVec3) -> Option<DVec3> {
    let det = a[0][0] * (a[1][1] * a[2][2] - a[1][2] * a[2][1]) - a[0][1] * (a[1][0] * a[2][2] - a[1][2] * a[2][0])
        + a[0][2] * (a[1][0] * a[2][1] - a[1][1] * a[2][0]);
    let scale = a[0][0] + a[1][1] + a[2][2];
    if !det.is_finite() || det.abs() <= 1e-9 * scale * scale * scale {
        return None;
    }
    let col = |k: usize| {
        let mut m = a;
        for r in 0..3 {
            m[r][k] = [b.x, b.y, b.z][r];
        }
        m[0][0] * (m[1][1] * m[2][2] - m[1][2] * m[2][1]) - m[0][1] * (m[1][0] * m[2][2] - m[1][2] * m[2][0])
            + m[0][2] * (m[1][0] * m[2][1] - m[1][1] * m[2][0])
    };
    Some(DVec3::new(col(0), col(1), col(2)) / det)
}

/// What the gradient of one cell is worked out from.
struct Cell {
    center: DVec3,
    volume: f64,
    /// Per face: the middle, the area vector (pointing out) and the points (as indices of the cell's own).
    faces: Vec<(DVec3, DVec3, &'static [usize])>,
}

fn cell_of(v: &Volume, start: usize, ty: u8) -> Option<(Cell, Vec<DVec3>)> {
    let n = nodes_of(ty)?;
    let p: Vec<DVec3> = v.nodes_at(start, n).iter().map(|&i| v.positions[i as usize].as_dvec3()).collect();
    let center = p.iter().sum::<DVec3>() / n as f64;
    let mut volume = 0.0;
    let faces = faces_of(ty)
        .iter()
        .map(|&f| {
            let middle = f.iter().map(|&i| p[i]).sum::<DVec3>() / f.len() as f64;
            let mut area = DVec3::ZERO;
            for k in 0..f.len() {
                area += 0.5 * (p[f[k]] - middle).cross(p[f[(k + 1) % f.len()]] - middle);
            }
            if area.dot(middle - center) < 0.0 {
                area = -area;
            }
            volume += (middle - center).dot(area) / 3.0;
            (middle, area, f)
        })
        .collect();
    Some((Cell { center, volume, faces }, p))
}

/// The gradient in every cell of the field (`NaN` where a cell has no volume).
pub fn gradients(v: &Volume, field: &Field, method: Method) -> Vec<Gradient> {
    let n = v.cell_count();
    let columns = field.columns.len().min(3);
    let mut starts = Vec::with_capacity(n + 1);
    let mut first_face = Vec::with_capacity(n + 1);
    let (mut at, mut faces) = (0usize, 0usize);
    for &ty in v.types.iter() {
        starts.push(at);
        first_face.push(faces);
        at += nodes_of(ty).unwrap_or(0);
        faces += faces_of(ty).len();
    }
    first_face.push(faces);
    let across = if field.at_points { vec![] } else { neighbours(v, &first_face) };
    let centre = |c: usize| -> DVec3 {
        let k = nodes_of(v.types[c]).unwrap_or(1);
        v.nodes_at(starts[c], k).iter().map(|&i| v.positions[i as usize].as_dvec3()).sum::<DVec3>() / k as f64
    };

    let one = |c: usize| -> Gradient {
        let mut out = [f32::NAN; 9];
        let Some((cell, points)) = cell_of(v, starts[c], v.types[c]) else { return out };
        if cell.volume.is_nan() || cell.volume <= 0.0 {
            return out;
        }
        let nodes = v.nodes_at(starts[c], nodes_of(v.types[c]).unwrap_or(0));
        // The value of a column on the face `f` of this cell.
        let on_face = |col: usize, f: usize, middle: DVec3, area: DVec3, slots: &[usize]| -> f64 {
            let values = field.columns[col];
            if field.at_points {
                return slots.iter().map(|&i| f64::from(values[nodes[i] as usize])).sum::<f64>() / slots.len() as f64;
            }
            let own = f64::from(values[c]);
            let other = across[first_face[c] + f];
            if other == NONE {
                return own;
            }
            let other = other as usize;
            let normal = area.normalize_or_zero();
            let (to_face, from_face) = ((middle - cell.center).dot(normal).abs(), (centre(other) - middle).dot(normal).abs());
            let weight = if to_face + from_face > 0.0 { from_face / (to_face + from_face) } else { 0.5 };
            weight * own + (1.0 - weight) * f64::from(values[other])
        };
        let green_gauss = |col: usize| -> DVec3 {
            let mut sum = DVec3::ZERO;
            for (f, &(middle, area, slots)) in cell.faces.iter().enumerate() {
                sum += on_face(col, f, middle, area, slots) * area;
            }
            sum / cell.volume
        };
        let least_squares = |col: usize| -> Option<DVec3> {
            let values = field.columns[col];
            let (mut a, mut b) = ([[0.0f64; 3]; 3], DVec3::ZERO);
            let mut add = |d: DVec3, dphi: f64| {
                let w = 1.0 / d.length_squared().max(1e-300);
                let dv = [d.x, d.y, d.z];
                for r in 0..3 {
                    for s in 0..3 {
                        a[r][s] += w * dv[r] * dv[s];
                    }
                }
                b += w * dphi * d;
            };
            if field.at_points {
                let mean = (0..points.len()).map(|k| f64::from(values[nodes[k] as usize])).sum::<f64>() / points.len() as f64;
                for (k, p) in points.iter().enumerate() {
                    add(*p - cell.center, f64::from(values[nodes[k] as usize]) - mean);
                }
            } else {
                let own = f64::from(values[c]);
                for (f, &(middle, _, _)) in cell.faces.iter().enumerate() {
                    match across[first_face[c] + f] {
                        // (The outside has the cell's own value: no change there.)
                        NONE => add(middle - cell.center, 0.0),
                        other => add(centre(other as usize) - cell.center, f64::from(values[other as usize]) - own),
                    }
                }
            }
            solve(a, b)
        };
        for col in 0..columns {
            let g = match method {
                Method::GreenGauss => green_gauss(col),
                Method::LeastSquares => least_squares(col).unwrap_or_else(|| green_gauss(col)),
            };
            out[3 * col..3 * col + 3].copy_from_slice(&[g.x as f32, g.y as f32, g.z as f32]);
        }
        for slot in out.iter_mut().skip(3 * columns) {
            *slot = 0.0;
        }
        out
    };

    let threads = std::thread::available_parallelism().map_or(1, |t| t.get()).clamp(1, 64);
    if n < 4096 || threads == 1 {
        return (0..n).map(one).collect();
    }
    let chunk = n.div_ceil(threads);
    let mut out = Vec::with_capacity(n);
    std::thread::scope(|scope| {
        let parts: Vec<_> = (0..n).step_by(chunk).map(|from| scope.spawn(move || (from..(from + chunk).min(n)).map(one).collect::<Vec<_>>())).collect();
        for part in parts {
            out.extend(part.join().expect("a gradient thread"));
        }
    });
    out
}

/// What to make of the gradient of a vector, each as data on the cells.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Outputs {
    /// The nine derivatives: `grad_<name>_xx`, `grad_<name>_xy`, ... (the calculator's tensor functions read them).
    pub tensor: bool,
    /// `vorticity_x`, `vorticity_y`, `vorticity_z` and `vorticity magnitude`.
    pub vorticity: bool,
    pub q: bool,
    pub lambda2: bool,
    pub divergence: bool,
}

impl Default for Outputs {
    fn default() -> Self {
        Self { tensor: false, vorticity: true, q: true, lambda2: true, divergence: false }
    }
}

pub const Q_CRITERION: &str = "Q criterion";
pub const LAMBDA2: &str = "lambda2";
pub const DIVERGENCE: &str = "divergence";

/// The data a vector's gradients make: the ones `outputs` asks for.
pub fn vector_attributes(name: &str, g: &[Gradient], outputs: &Outputs) -> Vec<Attribute> {
    let mut out = vec![];
    if outputs.q {
        out.push(Attribute::new(Q_CRITERION, g.iter().map(|g| crate::tensor::q_criterion(*g)).collect()));
    }
    if outputs.vorticity {
        let w: Vec<[f32; 3]> = g.iter().map(vorticity).collect();
        for (k, axis) in ["x", "y", "z"].iter().enumerate() {
            out.push(Attribute::new(format!("vorticity_{axis}"), w.iter().map(|w| w[k]).collect()));
        }
        out.push(Attribute::new(crate::magnitude_name("vorticity"), w.iter().map(|w| (w[0] * w[0] + w[1] * w[1] + w[2] * w[2]).sqrt()).collect()));
    }
    if outputs.lambda2 {
        out.push(Attribute::new(LAMBDA2, g.iter().map(lambda2).collect()));
    }
    if outputs.divergence {
        out.push(Attribute::new(DIVERGENCE, g.iter().map(divergence).collect()));
    }
    if outputs.tensor {
        for (k, part) in ["xx", "xy", "xz", "yx", "yy", "yz", "zx", "zy", "zz"].iter().enumerate() {
            out.push(Attribute::new(format!("grad_{name}_{part}"), g.iter().map(|g| g[k]).collect()));
        }
    }
    out
}

/// The gradient of a scalar as a vector: `grad_<name>_x`, `_y`, `_z` and the length.
pub fn scalar_attributes(name: &str, g: &[Gradient]) -> Vec<Attribute> {
    let mut out: Vec<Attribute> =
        ["x", "y", "z"].iter().enumerate().map(|(k, axis)| Attribute::new(format!("grad_{name}_{axis}"), g.iter().map(|g| g[k]).collect())).collect();
    out.push(Attribute::new(crate::magnitude_name(&format!("grad_{name}")), g.iter().map(|g| (g[0] * g[0] + g[1] * g[1] + g[2] * g[2]).sqrt()).collect()));
    out
}

/// The curl of a vector whose gradient is `g` (row by row): `∂w/∂y − ∂v/∂z, ∂u/∂z − ∂w/∂x, ∂v/∂x − ∂u/∂y`.
pub fn vorticity(g: &Gradient) -> [f32; 3] {
    [g[7] - g[5], g[2] - g[6], g[3] - g[1]]
}

/// The divergence: the trace of the gradient.
pub fn divergence(g: &Gradient) -> f32 {
    g[0] + g[4] + g[8]
}

/// λ₂, the middle eigenvalue of S² + Ω² (S and Ω the symmetric and the antisymmetric part of the gradient): where it is
/// negative the flow turns around a core, which is how vortices are found.
pub fn lambda2(g: &Gradient) -> f32 {
    let g = g.map(f64::from);
    let at = |r: usize, c: usize| g[3 * r + c];
    let s = |r: usize, c: usize| 0.5 * (at(r, c) + at(c, r));
    let o = |r: usize, c: usize| 0.5 * (at(r, c) - at(c, r));
    let m = |r: usize, c: usize| (0..3).map(|k| s(r, k) * s(k, c) + o(r, k) * o(k, c)).sum::<f64>();
    let (a, b, c, d, e, f) = (m(0, 0), m(1, 1), m(2, 2), m(0, 1), m(0, 2), m(1, 2));
    let off = d * d + e * e + f * f;
    let q = (a + b + c) / 3.0;
    if off == 0.0 {
        let mut v = [a, b, c];
        v.sort_by(f64::total_cmp);
        return v[1] as f32;
    }
    let p = (((a - q).powi(2) + (b - q).powi(2) + (c - q).powi(2) + 2.0 * off) / 6.0).sqrt();
    let (ba, bb, bc) = ((a - q) / p, (b - q) / p, (c - q) / p);
    let (bd, be, bf) = (d / p, e / p, f / p);
    let det = ba * (bb * bc - bf * bf) - bd * (bd * bc - bf * be) + be * (bd * bf - bb * be);
    let phi = (det / 2.0).clamp(-1.0, 1.0).acos() / 3.0;
    let high = q + 2.0 * p * phi.cos();
    let low = q + 2.0 * p * (phi + 2.0 * std::f64::consts::FRAC_PI_3).cos();
    (3.0 * q - high - low) as f32
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::volume::{HEX, TET};
    use glam::Vec3;
    use std::sync::Arc;

    /// A block of `n`³ unit cubes.
    fn grid(n: usize) -> Volume {
        let p = n + 1;
        let at = |i: usize, j: usize, k: usize| (i + p * (j + p * k)) as u32;
        let positions = (0..p * p * p).map(|q| Vec3::new((q % p) as f32, (q / p % p) as f32, (q / (p * p)) as f32)).collect();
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
        Volume { positions: Arc::new(positions), types: Arc::new(types), conn: Arc::new(conn), ..Default::default() }
    }

    #[test]
    fn the_neighbours_of_a_grid_kept_as_dimensions_are_those_found_by_matching_faces() {
        let dims = [5u32, 4, 3];
        let cells = 4 * 3 * 2;
        let positions: Vec<Vec3> = (0..60).map(|q| Vec3::new((q % 5) as f32, (q / 5 % 4) as f32, (q / 20) as f32)).collect();
        let conn: Vec<u32> = (0..cells).flat_map(|c| crate::volume::grid_cell(dims, c)).collect();
        let listed = Volume { positions: Arc::new(positions.clone()), types: Arc::new(vec![HEX; cells]), conn: Arc::new(conn), ..Default::default() };
        let kept = Volume { positions: Arc::new(positions), types: Arc::new(vec![HEX; cells]), grid: Some(dims), ..Default::default() };
        let first_face: Vec<usize> = (0..=cells).map(|c| c * 6).collect();
        let by_search = {
            // (The search, whatever the volume says: the listed one has no grid.)
            neighbours(&listed, &first_face)
        };
        assert_eq!(neighbours(&kept, &first_face), by_search);
        assert!(by_search.contains(&NONE));
    }

    #[test]
    fn the_surface_of_a_grid_kept_as_dimensions_is_that_of_the_listed_cells_with_or_without_a_mask() {
        let dims = [5u32, 4, 3];
        let cells = 4 * 3 * 2;
        let positions: Vec<Vec3> = (0..60).map(|q| Vec3::new((q % 5) as f32, (q / 5 % 4) as f32, (q / 20) as f32)).collect();
        let conn: Vec<u32> = (0..cells).flat_map(|c| crate::volume::grid_cell(dims, c)).collect();
        let values: Vec<f32> = (0..cells).map(|c| (c % 5) as f32).collect();
        let attr = vec![crate::Attribute::new("a", values)];
        let listed = Volume {
            positions: Arc::new(positions.clone()),
            types: Arc::new(vec![HEX; cells]),
            conn: Arc::new(conn),
            cell_attrs: attr.clone(),
            ..Default::default()
        };
        let kept = Volume { positions: Arc::new(positions), types: Arc::new(vec![HEX; cells]), grid: Some(dims), cell_attrs: attr, ..Default::default() };
        let mask: Vec<bool> = (0..cells).map(|c| c % 7 != 3).collect();
        for keep in [None, Some(&mask[..])] {
            let (a, b) = (listed.surface(keep), kept.surface(keep));
            assert_eq!((a.positions, a.indices), (b.positions, b.indices));
            assert_eq!(
                a.attrs.iter().map(|x| (x.name.clone(), x.values.clone())).collect::<Vec<_>>(),
                b.attrs.iter().map(|x| (x.name.clone(), x.values.clone())).collect::<Vec<_>>()
            );
        }
    }

    #[test]
    fn a_big_listed_mesh_has_the_surface_of_the_same_cells_kept_as_a_grid() {
        // 30³ cells: enough for the faces to be matched on several threads.
        let n = 30usize;
        let dims = [31u32; 3];
        let cells = n * n * n;
        let positions: Vec<Vec3> = (0..31 * 31 * 31).map(|q| Vec3::new((q % 31) as f32, (q / 31 % 31) as f32, (q / 961) as f32)).collect();
        let conn: Vec<u32> = (0..cells).flat_map(|c| crate::volume::grid_cell(dims, c)).collect();
        let listed = Volume { positions: Arc::new(positions.clone()), types: Arc::new(vec![HEX; cells]), conn: Arc::new(conn), ..Default::default() };
        let kept = Volume { positions: Arc::new(positions), types: Arc::new(vec![HEX; cells]), grid: Some(dims), ..Default::default() };
        let mask: Vec<bool> = (0..cells).map(|c| c % 11 != 3).collect();
        for keep in [None, Some(&mask[..])] {
            assert_eq!(listed.outer_faces(keep), kept.outer_faces(keep));
            let (a, b) = (listed.surface(keep), kept.surface(keep));
            assert_eq!((a.positions, a.indices), (b.positions, b.indices));
        }
        assert_eq!(listed.outer_faces(None).len(), 6 * n * n);
    }

    /// A linear vector field: `u = (2x + y, −x + 3y + z, 0.5z − y)`, with the gradient written out.
    const LINEAR: [f32; 9] = [2.0, 1.0, 0.0, -1.0, 3.0, 1.0, 0.0, -1.0, 0.5];
    fn linear(p: Vec3) -> [f32; 3] {
        std::array::from_fn(|r| LINEAR[3 * r] * p.x + LINEAR[3 * r + 1] * p.y + LINEAR[3 * r + 2] * p.z)
    }

    fn close(g: &Gradient, want: &[f32; 9]) -> bool {
        g.iter().zip(want).all(|(a, b)| (a - b).abs() < 1e-4)
    }

    #[test]
    fn data_at_the_points_gives_the_exact_gradient_of_a_linear_field_by_both_methods() {
        let v = grid(3);
        let cols: Vec<Vec<f32>> = (0..3).map(|r| v.positions.iter().map(|p| linear(*p)[r]).collect()).collect();
        let field = Field { columns: cols.iter().map(|c| &c[..]).collect(), at_points: true };
        for method in [Method::GreenGauss, Method::LeastSquares] {
            let g = gradients(&v, &field, method);
            assert_eq!(g.len(), 27);
            assert!(g.iter().all(|g| close(g, &LINEAR)), "{method:?}: {:?}", g[0]);
        }
        // One tetrahedron.
        let tet = Volume {
            positions: Arc::new(vec![Vec3::ZERO, Vec3::X, Vec3::Y, Vec3::Z]),
            types: Arc::new(vec![TET]),
            conn: Arc::new(vec![0, 1, 2, 3]),
            ..Default::default()
        };
        let cols: Vec<Vec<f32>> = (0..3).map(|r| tet.positions.iter().map(|p| linear(*p)[r]).collect()).collect();
        let field = Field { columns: cols.iter().map(|c| &c[..]).collect(), at_points: true };
        assert!(close(&gradients(&tet, &field, Method::GreenGauss)[0], &LINEAR));
        assert!(close(&gradients(&tet, &field, Method::LeastSquares)[0], &LINEAR));
    }

    #[test]
    fn data_at_the_cells_is_exact_in_the_cells_that_have_neighbours_all_round() {
        let v = grid(4);
        // The middle of each cube.
        let middle: Vec<Vec3> = (0..64).map(|c| Vec3::new((c % 4) as f32 + 0.5, (c / 4 % 4) as f32 + 0.5, (c / 16) as f32 + 0.5)).collect();
        let cols: Vec<Vec<f32>> = (0..3).map(|r| middle.iter().map(|p| linear(*p)[r]).collect()).collect();
        let field = Field { columns: cols.iter().map(|c| &c[..]).collect(), at_points: false };
        for method in [Method::GreenGauss, Method::LeastSquares] {
            let g = gradients(&v, &field, method);
            let inside = |c: usize| matches!(c % 4, 1 | 2) && matches!(c / 4 % 4, 1 | 2) && matches!(c / 16, 1 | 2);
            let checked: Vec<usize> = (0..64).filter(|&c| inside(c)).collect();
            assert_eq!(checked.len(), 8);
            assert!(checked.iter().all(|&c| close(&g[c], &LINEAR)), "{method:?}: {:?}", g[21]);
        }
        // A scalar: x + 2y − z.
        let scalar: Vec<f32> = middle.iter().map(|p| p.x + 2.0 * p.y - p.z).collect();
        let g = gradients(&v, &Field { columns: vec![&scalar], at_points: false }, Method::GreenGauss);
        assert!(g[21][..3].iter().zip([1.0, 2.0, -1.0]).all(|(a, b)| (a - b).abs() < 1e-4) && g[21][3..].iter().all(|x| *x == 0.0));
    }

    #[test]
    fn a_turning_flow_has_vorticity_a_positive_q_and_a_negative_lambda2() {
        // u = (−y, x, 0): a solid rotation about z.
        let g: Gradient = [0.0, -1.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0];
        assert_eq!(vorticity(&g), [0.0, 0.0, 2.0]);
        assert_eq!(crate::tensor::q_criterion(g), 1.0);
        assert!((lambda2(&g) + 1.0).abs() < 1e-6);
        assert_eq!(divergence(&g), 0.0);
        // A pure stretch u = (x, −y/2, −z/2) has no vorticity, a negative Q, a positive λ₂ and no divergence.
        let s: Gradient = [1.0, 0.0, 0.0, 0.0, -0.5, 0.0, 0.0, 0.0, -0.5];
        assert_eq!(vorticity(&s), [0.0; 3]);
        assert!(crate::tensor::q_criterion(s) < 0.0 && lambda2(&s) > 0.0);
        assert_eq!(divergence(&s), 0.0);
        // The middle eigenvalue is found whatever the order: a shear u = (y, 0, 0).
        let shear: Gradient = [0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0];
        assert!(lambda2(&shear).abs() < 1e-6);
    }

    #[test]
    fn many_cells_are_worked_on_by_several_threads_with_the_same_result() {
        let v = grid(17);
        assert!(v.cell_count() > 4096);
        let cols: Vec<Vec<f32>> = (0..3).map(|r| v.positions.iter().map(|p| linear(*p)[r]).collect()).collect();
        let field = Field { columns: cols.iter().map(|c| &c[..]).collect(), at_points: true };
        let g = gradients(&v, &field, Method::GreenGauss);
        assert_eq!(g.len(), v.cell_count());
        assert!(g.iter().all(|g| close(g, &LINEAR)));
        let names: Vec<String> =
            vector_attributes("U", &g, &Outputs { tensor: true, divergence: true, ..Outputs::default() }).into_iter().map(|a| a.name).collect();
        assert_eq!(names.len(), 1 + 4 + 1 + 1 + 9);
        assert!(names.contains(&"grad_U_zy".to_string()) && names.contains(&"vorticity magnitude".to_string()));
    }

    #[test]
    fn a_cell_without_volume_has_no_gradient() {
        let flat = Volume {
            positions: Arc::new(vec![Vec3::ZERO, Vec3::X, Vec3::Y, Vec3::new(1.0, 1.0, 0.0)]),
            types: Arc::new(vec![TET]),
            conn: Arc::new(vec![0, 1, 2, 3]),
            ..Default::default()
        };
        let u = [0.0f32, 1.0, 2.0, 3.0];
        let g = gradients(&flat, &Field { columns: vec![&u], at_points: true }, Method::GreenGauss);
        assert!(g[0].iter().all(|x| x.is_nan()));
    }
}
