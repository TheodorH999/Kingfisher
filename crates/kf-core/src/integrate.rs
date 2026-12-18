//! Integrals of a field over a surface or through a volume: the area or volume, the integral of each component, the mean
//! it makes (weighted by area or volume), and for a vector the flux through the surface.
//!
//! Over a volume a field at the points is integrated exactly where it is linear in the tetrahedra the cells are cut into
//! (the cells of the mesh are, as everywhere in the program); a field on the cells is taken as constant in each. Over a
//! surface the value on a triangle is the mean of its three corners'.
use crate::gradient::Field;
use crate::volume::{Volume, nodes_of, tets_of};
use glam::{DVec3, Vec3};

/// The integral of a field over a surface or a volume.
#[derive(Clone, Debug, PartialEq)]
pub struct Integral {
    /// The area (of a surface) or the volume (of a mesh) the integral is over.
    pub measure: f64,
    /// How many triangles or cells were integrated over.
    pub count: usize,
    /// For each component of the field, its integral.
    pub totals: Vec<f64>,
    /// For a vector (three components): the integral of its length.
    pub magnitude: Option<f64>,
    /// For a vector over a surface that has a direction: what flows through it, the integral of `u · n dA`.
    pub flux: Option<f64>,
}

impl Integral {
    /// The mean of each component over the surface or the volume.
    pub fn means(&self) -> Vec<f64> {
        self.totals.iter().map(|t| if self.measure > 0.0 { t / self.measure } else { f64::NAN }).collect()
    }

    pub fn mean_magnitude(&self) -> Option<f64> {
        self.magnitude.map(|m| if self.measure > 0.0 { m / self.measure } else { f64::NAN })
    }
}

/// Which way the normal of a surface points, for the flux.
#[derive(Clone, Copy, Debug)]
pub enum Direction<'a> {
    /// Only the area and the integral: no flux.
    None,
    /// The way the triangles are wound (counter-clockwise seen from the front, as everywhere in the program).
    Winding,
    /// Every triangle's normal on the side this vector points to.
    Along(Vec3),
    /// Every triangle's normal on the side of the mean of the normals at its corners.
    Normals(&'a [Vec3]),
}

/// Adds up what a thread found.
#[derive(Default)]
struct Sum {
    measure: f64,
    count: usize,
    totals: [f64; 3],
    magnitude: f64,
    flux: f64,
}

impl Sum {
    fn add(&mut self, other: Sum) {
        self.measure += other.measure;
        self.count += other.count;
        for k in 0..3 {
            self.totals[k] += other.totals[k];
        }
        self.magnitude += other.magnitude;
        self.flux += other.flux;
    }
}

fn finish(sum: Sum, columns: usize, flux: bool) -> Integral {
    Integral {
        measure: sum.measure,
        count: sum.count,
        totals: sum.totals[..columns].to_vec(),
        magnitude: (columns == 3).then_some(sum.magnitude),
        flux: (columns == 3 && flux).then_some(sum.flux),
    }
}

/// The parts of `0..n` for the threads to work on, their sums put together.
fn sum_over(n: usize, work: impl Fn(std::ops::Range<usize>) -> Sum + Sync) -> Sum {
    let parts = crate::par::ranges(n, |r| vec![work(r)]);
    let mut total = Sum::default();
    for part in parts {
        total.add(part);
    }
    total
}

/// The integral of `columns` (one list of values per vertex for each component: one for a scalar, three for a vector)
/// over the triangles. Triangles that point to a vertex that is not there are skipped, as are those with a value that is
/// no number (neither their area nor their value counts).
pub fn integrate_surface(positions: &[Vec3], indices: &[u32], columns: &[&[f32]], direction: Direction) -> Integral {
    let columns: Vec<&[f32]> = columns.iter().copied().take(3).collect();
    let k = columns.len();
    let triangles = indices.as_chunks::<3>().0;
    let sum = sum_over(triangles.len(), |r| {
        let mut sum = Sum::default();
        for t in &triangles[r] {
            let [a, b, c] = t.map(|i| i as usize);
            let (Some(&pa), Some(&pb), Some(&pc)) = (positions.get(a), positions.get(b), positions.get(c)) else { continue };
            let mut mean = [0.0f64; 3];
            let mut finite = true;
            for (m, values) in mean.iter_mut().zip(&columns) {
                let Some(v) = [a, b, c].map(|i| values.get(i).copied()).into_iter().sum_checked() else {
                    finite = false;
                    break;
                };
                *m = v / 3.0;
            }
            if !finite {
                continue;
            }
            let area_vector = (pb.as_dvec3() - pa.as_dvec3()).cross(pc.as_dvec3() - pa.as_dvec3()) * 0.5;
            let area = area_vector.length();
            sum.measure += area;
            sum.count += 1;
            for (total, m) in sum.totals.iter_mut().zip(mean).take(k) {
                *total += m * area;
            }
            if k == 3 {
                let u = DVec3::from(mean);
                sum.magnitude += u.length() * area;
                let sign = match direction {
                    Direction::None => 0.0,
                    Direction::Winding => 1.0,
                    Direction::Along(d) => area_vector.dot(d.as_dvec3()).signum(),
                    Direction::Normals(n) => match (n.get(a), n.get(b), n.get(c)) {
                        (Some(&na), Some(&nb), Some(&nc)) => area_vector.dot((na + nb + nc).as_dvec3()).signum(),
                        _ => 0.0,
                    },
                };
                if sign.is_finite() {
                    sum.flux += sign * u.dot(area_vector);
                }
            }
        }
        sum
    });
    finish(sum, k, !matches!(direction, Direction::None))
}

/// A sum of `Option<f32>`s that is `None` if one of them is missing or is no number.
trait SumChecked {
    fn sum_checked(self) -> Option<f64>;
}

impl<I: Iterator<Item = Option<f32>>> SumChecked for I {
    fn sum_checked(self) -> Option<f64> {
        let mut total = 0.0f64;
        for v in self {
            let v = v?;
            if !v.is_finite() {
                return None;
            }
            total += f64::from(v);
        }
        Some(total)
    }
}

impl Volume {
    /// The integral of the field over the cells `keep` marks (all, if `None`): the volume, and the integral of each
    /// component. Cells with a value that is no number, or that have points that are not there, are left out.
    pub fn integrate(&self, field: &Field, keep: Option<&[bool]>) -> Integral {
        let columns: Vec<&[f32]> = field.columns.iter().copied().take(3).collect();
        let k = columns.len();
        let starts = self.cell_starts();
        let sum = sum_over(self.types.len(), |r| {
            let mut sum = Sum::default();
            for c in r {
                if keep.is_some_and(|keep| !keep[c]) {
                    continue;
                }
                let ty = self.types[c];
                let Some(count) = nodes_of(ty) else { continue };
                let Some(cell) = self.nodes(starts[c], count) else { continue };
                if cell.iter().any(|&p| p as usize >= self.positions.len()) {
                    continue;
                }
                let p = |i: usize| self.positions[cell[i] as usize].as_dvec3();
                // The cell's pieces, each with its volume and the mean of the field over its corners.
                let mut volume = 0.0;
                let mut weighted = [0.0f64; 3];
                let mut finite = true;
                for t in tets_of(ty) {
                    let v = ((p(t[1]) - p(t[0])).cross(p(t[2]) - p(t[0])).dot(p(t[3]) - p(t[0])) / 6.0).abs();
                    volume += v;
                    for (w, values) in weighted.iter_mut().zip(&columns) {
                        let value = if field.at_points {
                            t.iter().map(|&i| values.get(cell[i] as usize).copied()).sum_checked().map(|s| s / 4.0)
                        } else {
                            values.get(c).copied().filter(|v| v.is_finite()).map(f64::from)
                        };
                        match value {
                            Some(value) => *w += value * v,
                            None => finite = false,
                        }
                    }
                }
                if !finite || volume.is_nan() {
                    continue;
                }
                sum.measure += volume;
                sum.count += 1;
                for (total, w) in sum.totals.iter_mut().zip(weighted).take(k) {
                    *total += w;
                }
                if k == 3 && volume > 0.0 {
                    sum.magnitude += DVec3::from(weighted).length();
                }
            }
            sum
        });
        finish(sum, k, false)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::volume::{HEX, TET};
    use std::sync::Arc;

    /// The triangles of a closed box `[0,a] x [0,b] x [0,c]`, wound outwards.
    fn cuboid(a: f32, b: f32, c: f32) -> (Vec<Vec3>, Vec<u32>) {
        let p = [(0.0, 0.0, 0.0), (a, 0.0, 0.0), (a, b, 0.0), (0.0, b, 0.0), (0.0, 0.0, c), (a, 0.0, c), (a, b, c), (0.0, b, c)]
            .map(|(x, y, z)| Vec3::new(x, y, z));
        let quads = [[0, 3, 2, 1], [4, 5, 6, 7], [0, 1, 5, 4], [1, 2, 6, 5], [2, 3, 7, 6], [3, 0, 4, 7]];
        (p.to_vec(), quads.iter().flat_map(|q| [q[0], q[1], q[2], q[0], q[2], q[3]]).collect())
    }

    #[test]
    fn a_constant_over_a_surface_integrates_to_its_area_and_a_vector_has_no_net_flux_through_a_closed_one() {
        let (p, i) = cuboid(2.0, 3.0, 4.0);
        let ones = vec![5.0; 8];
        let r = integrate_surface(&p, &i, &[&ones], Direction::None);
        assert!((r.measure - 2.0 * (6.0 + 8.0 + 12.0)).abs() < 1e-9, "{}", r.measure);
        assert!((r.totals[0] - 5.0 * r.measure).abs() < 1e-9);
        assert!((r.means()[0] - 5.0).abs() < 1e-12);
        assert_eq!(r.flux, None);
        // A constant vector goes in as much as it comes out.
        let (x, y, z) = (vec![1.0; 8], vec![2.0; 8], vec![-3.0; 8]);
        let r = integrate_surface(&p, &i, &[&x, &y, &z], Direction::Winding);
        assert!(r.flux.unwrap().abs() < 1e-9);
        // The position as a vector: its flux out of a closed surface is 3 times the volume (the divergence theorem).
        let (px, py, pz): (Vec<f32>, Vec<f32>, Vec<f32>) = (p.iter().map(|p| p.x).collect(), p.iter().map(|p| p.y).collect(), p.iter().map(|p| p.z).collect());
        let r = integrate_surface(&p, &i, &[&px, &py, &pz], Direction::Winding);
        assert!((r.flux.unwrap() - 3.0 * 24.0).abs() < 1e-6, "{:?}", r.flux);
    }

    #[test]
    fn the_flux_goes_by_the_direction_given_not_the_winding() {
        // A unit square in the plane z = 0, wound upwards, with a vector (0, 0, 2) through it.
        let p = vec![Vec3::ZERO, Vec3::X, Vec3::new(1.0, 1.0, 0.0), Vec3::Y];
        let i = vec![0, 1, 2, 0, 2, 3];
        let (x, y, z) = (vec![0.0; 4], vec![0.0; 4], vec![2.0; 4]);
        let flux = |d| integrate_surface(&p, &i, &[&x, &y, &z], d).flux.unwrap();
        assert!((flux(Direction::Winding) - 2.0).abs() < 1e-9);
        assert!((flux(Direction::Along(Vec3::NEG_Z)) + 2.0).abs() < 1e-9);
        let down = vec![Vec3::NEG_Z; 4];
        assert!((flux(Direction::Normals(&down)) + 2.0).abs() < 1e-9);
        // Reversed triangles, the direction still decides.
        let reversed = vec![0, 2, 1, 0, 3, 2];
        let r = integrate_surface(&p, &reversed, &[&x, &y, &z], Direction::Along(Vec3::Z));
        assert!((r.flux.unwrap() - 2.0).abs() < 1e-9);
    }

    /// A box of n x n x n unit hexahedra (a listed one, or kept as a grid).
    fn block(n: usize, as_grid: bool) -> Volume {
        let q = n + 1;
        let positions: Vec<Vec3> = (0..q * q * q).map(|i| Vec3::new((i % q) as f32, (i / q % q) as f32, (i / (q * q)) as f32)).collect();
        let cells = n * n * n;
        let dims = [q as u32; 3];
        let conn = if as_grid { vec![] } else { (0..cells).flat_map(|c| crate::volume::grid_cell(dims, c)).collect() };
        Volume { positions: Arc::new(positions), types: Arc::new(vec![HEX; cells]), conn: Arc::new(conn), grid: as_grid.then_some(dims), ..Default::default() }
    }

    #[test]
    fn a_linear_field_at_the_points_integrates_exactly_over_a_volume_and_one_at_the_cells_by_its_cell_values() {
        for as_grid in [false, true] {
            let v = block(3, as_grid);
            // f = 2x + y over [0,3]^3: the mean is 2 * 1.5 + 1.5 = 4.5 and the volume 27.
            let f: Vec<f32> = v.positions.iter().map(|p| 2.0 * p.x + p.y).collect();
            let r = v.integrate(&Field { columns: vec![&f], at_points: true }, None);
            assert!((r.measure - 27.0).abs() < 1e-9 && r.count == 27);
            assert!((r.means()[0] - 4.5).abs() < 1e-6, "{:?}", r.means());
            // A value per cell: the cell's index.
            let g: Vec<f32> = (0..27).map(|c| c as f32).collect();
            let r = v.integrate(&Field { columns: vec![&g], at_points: false }, None);
            assert!((r.totals[0] - (0..27).sum::<i32>() as f64).abs() < 1e-9);
            // Only the cells that are kept.
            let keep: Vec<bool> = (0..27).map(|c| c < 9).collect();
            let r = v.integrate(&Field { columns: vec![&g], at_points: false }, Some(&keep));
            assert!(r.count == 9 && (r.measure - 9.0).abs() < 1e-9);
            assert!((r.totals[0] - 36.0).abs() < 1e-9);
        }
    }

    #[test]
    fn a_vector_over_a_volume_has_a_magnitude_and_a_cell_with_a_missing_value_is_left_out() {
        let v = block(2, false);
        let (x, y, z) = (vec![3.0f32; 27], vec![4.0f32; 27], vec![0.0f32; 27]);
        let r = v.integrate(&Field { columns: vec![&x, &y, &z], at_points: true }, None);
        assert!((r.magnitude.unwrap() - 5.0 * 8.0).abs() < 1e-6);
        assert!((r.mean_magnitude().unwrap() - 5.0).abs() < 1e-6);
        assert_eq!(r.flux, None);
        let mut bad = x.clone();
        bad[0] = f32::NAN;
        let r = v.integrate(&Field { columns: vec![&bad, &y, &z], at_points: true }, None);
        assert_eq!(r.count, 7);
    }

    #[test]
    fn a_tetrahedron_is_integrated_exactly() {
        let p = vec![Vec3::ZERO, Vec3::X, Vec3::Y, Vec3::Z];
        let v = Volume { positions: Arc::new(p), types: Arc::new(vec![TET]), conn: Arc::new(vec![0, 1, 2, 3]), ..Default::default() };
        let f = vec![0.0, 4.0, 8.0, 12.0];
        let r = v.integrate(&Field { columns: vec![&f], at_points: true }, None);
        // Volume 1/6, the mean of the corners 6.
        assert!((r.measure - 1.0 / 6.0).abs() < 1e-9);
        assert!((r.totals[0] - 1.0).abs() < 1e-9);
    }
}
