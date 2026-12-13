//! The values of one particle cloud at the places of another, to compare two simulations that do not share
//! their particles.
use glam::Vec3;

/// How the values of the other cloud are brought to a place.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Method {
    /// The value of the nearest particle.
    Nearest,
    /// A weighted average of the particles around, the nearer the heavier (Shepard's method).
    Average,
}

/// Particles sorted into cubes, so that the ones around a place are found without looking at all.
struct Grid {
    origin: Vec3,
    cell: f32,
    dims: [usize; 3],
    /// `starts[c]..starts[c + 1]` are the entries of cell `c` in `items`.
    starts: Vec<u32>,
    items: Vec<u32>,
}

impl Grid {
    /// About two particles to a cell, whatever the cloud looks like (a plane or a line gets cells of its own size).
    fn new(points: &[Vec3]) -> Option<Grid> {
        let finite = || points.iter().enumerate().filter(|(_, p)| p.is_finite());
        let (lo, hi) = finite().fold((Vec3::INFINITY, Vec3::NEG_INFINITY), |b, (_, p)| (b.0.min(*p), b.1.max(*p)));
        let count = finite().count();
        if count == 0 || count > u32::MAX as usize {
            return None;
        }
        let size = hi - lo;
        let longest = size.max_element().max(f32::MIN_POSITIVE);
        // The sides that have any extent decide how big the cells are.
        let thick: Vec<f32> = size.to_array().into_iter().filter(|s| *s > longest * 1e-4).collect();
        let volume: f64 = thick.iter().map(|s| *s as f64).product();
        let mut cell = (volume * 2.0 / count as f64).powf(1.0 / thick.len().max(1) as f64) as f32;
        // Not so small that there are more cells than a few for each particle.
        let cap = |c: f32| {
            let n: f64 = size.to_array().iter().map(|s| (*s / c).floor() as f64 + 1.0).product();
            n <= 4.0 * count as f64 + 64.0
        };
        if !cell.is_finite() || cell <= 0.0 {
            cell = longest;
        }
        while !cap(cell) {
            cell *= 1.5;
        }
        let dims: [usize; 3] = std::array::from_fn(|a| (size[a] / cell).floor() as usize + 1);
        let n = dims[0] * dims[1] * dims[2];
        let mut grid = Grid { origin: lo, cell, dims, starts: vec![0; n + 1], items: vec![0; count] };
        for (_, p) in finite() {
            let c = grid.index(grid.cell_of(*p));
            grid.starts[c + 1] += 1;
        }
        for c in 0..n {
            grid.starts[c + 1] += grid.starts[c];
        }
        let mut next = grid.starts.clone();
        for (i, p) in finite() {
            let c = grid.index(grid.cell_of(*p));
            grid.items[next[c] as usize] = i as u32;
            next[c] += 1;
        }
        Some(grid)
    }

    fn cell_of(&self, p: Vec3) -> [usize; 3] {
        std::array::from_fn(|a| (((p[a] - self.origin[a]) / self.cell).floor().max(0.0) as usize).min(self.dims[a] - 1))
    }

    fn index(&self, c: [usize; 3]) -> usize {
        c[0] + self.dims[0] * (c[1] + self.dims[1] * c[2])
    }

    /// Call `f` with the index of every particle that may lie within `radius` of `p`.
    fn around(&self, p: Vec3, radius: f32, mut f: impl FnMut(u32)) {
        let mut cells = [(0usize, 0usize); 3];
        for (a, range) in cells.iter_mut().enumerate() {
            let lo = ((p[a] - radius - self.origin[a]) / self.cell).floor();
            let hi = ((p[a] + radius - self.origin[a]) / self.cell).floor();
            let last = (self.dims[a] - 1) as f32;
            if hi < 0.0 || lo > last {
                return;
            }
            *range = (lo.max(0.0) as usize, hi.min(last) as usize);
        }
        for z in cells[2].0..=cells[2].1 {
            for y in cells[1].0..=cells[1].1 {
                for x in cells[0].0..=cells[0].1 {
                    let c = self.index([x, y, z]);
                    for &i in &self.items[self.starts[c] as usize..self.starts[c + 1] as usize] {
                        f(i);
                    }
                }
            }
        }
    }
}

/// How far a particle typically is from the next one: the middle of the distances to the nearest neighbor of up to
/// a few thousand particles, spread through the cloud. `None` if there are fewer than two particles.
pub fn spacing(points: &[Vec3]) -> Option<f32> {
    Grid::new(points)?.spacing(points)
}

impl Grid {
    /// See [`spacing`].
    fn spacing(&self, points: &[Vec3]) -> Option<f32> {
        let grid = self;
        let step = (points.len() / 2048).max(1);
        let mut found: Vec<f32> = vec![];
        for (i, p) in points.iter().enumerate().step_by(step).filter(|(_, p)| p.is_finite()) {
            // Widen the search until something is found.
            let mut radius = grid.cell;
            for _ in 0..24 {
                let mut best = f32::INFINITY;
                grid.around(*p, radius, |j| {
                    if j as usize != i {
                        best = best.min(points[j as usize].distance_squared(*p));
                    }
                });
                if best <= radius * radius {
                    found.push(best.sqrt());
                    break;
                }
                radius *= 2.0;
            }
        }
        found.sort_by(f32::total_cmp);
        found.get(found.len() / 2).copied().filter(|s| *s > 0.0)
    }
}

/// Weight of a particle at `d2` (squared distance) when the average reaches `h2` (squared) far: smooth, and zero
/// at the edge.
fn weight(d2: f32, h2: f32) -> f32 {
    let t = 1.0 - d2 / h2;
    if t > 0.0 { t * t } else { 0.0 }
}

/// The values of `values` (one per particle of `source`) at each of `targets`, for the particles within `reach` times
/// the [`spacing`] of the source. NaN where there is none to go by, and for a target that is not a number. Particles
/// whose value is not a number are left out.
pub fn sample(source: &[Vec3], values: &[f32], targets: &[Vec3], method: Method, reach: f32) -> Vec<f32> {
    let out = vec![f32::NAN; targets.len()];
    if source.len() != values.len() || !(reach.is_finite() && reach > 0.0) {
        return out;
    }
    let Some(grid) = Grid::new(source) else { return out };
    let Some(spacing) = grid.spacing(source) else { return out };
    let radius = reach * spacing;
    let h2 = radius * radius;
    let one = |p: Vec3| -> f32 {
        if !p.is_finite() {
            return f32::NAN;
        }
        match method {
            Method::Nearest => {
                let (mut best, mut at) = (h2, None);
                grid.around(p, radius, |i| {
                    let d2 = source[i as usize].distance_squared(p);
                    // (The lower index wins a tie, so that the result does not depend on how the grid is laid out.)
                    if d2 < best || (d2 == best && at.is_some_and(|a| i < a)) {
                        (best, at) = (d2, Some(i));
                    }
                });
                at.map_or(f32::NAN, |i| values[i as usize])
            }
            Method::Average => {
                let (mut sum, mut total) = (0.0f64, 0.0f64);
                grid.around(p, radius, |i| {
                    let v = values[i as usize];
                    if v.is_finite() {
                        let w = weight(source[i as usize].distance_squared(p), h2) as f64;
                        sum += w * v as f64;
                        total += w;
                    }
                });
                // Nobody within reach (or all of them on the edge): there is nothing to divide by.
                if total > 1e-30 { (sum / total) as f32 } else { f32::NAN }
            }
        }
    };
    run(targets, one)
}

/// `one` for each of `targets`, on as many threads as there are cores.
fn run(targets: &[Vec3], one: impl Fn(Vec3) -> f32 + Sync) -> Vec<f32> {
    let mut out = vec![f32::NAN; targets.len()];
    let threads = std::thread::available_parallelism().map_or(1, |n| n.get()).clamp(1, 64);
    let per = targets.len().div_ceil(threads).max(1024);
    std::thread::scope(|scope| {
        for (chunk, out) in targets.chunks(per).zip(out.chunks_mut(per)) {
            let one = &one;
            scope.spawn(move || {
                for (p, o) in chunk.iter().zip(out) {
                    *o = one(*p);
                }
            });
        }
    });
    out
}

/// Triangles sorted into cubes: each is in every cube its bounding box touches.
struct TriGrid {
    origin: Vec3,
    cell: f32,
    dims: [usize; 3],
    starts: Vec<u32>,
    items: Vec<u32>,
}

impl TriGrid {
    fn new(positions: &[Vec3], tris: &[[u32; 3]], cell: f32) -> Option<TriGrid> {
        let (lo, hi) =
            tris.iter().flatten().fold((Vec3::INFINITY, Vec3::NEG_INFINITY), |b, &i| (b.0.min(positions[i as usize]), b.1.max(positions[i as usize])));
        if !(lo.is_finite() && hi.is_finite()) {
            return None;
        }
        let size = hi - lo;
        let mut cell = cell.max(size.max_element() * 1e-4).max(f32::MIN_POSITIVE);
        // Not more cells than a few for each triangle.
        while size.to_array().iter().map(|s| (*s / cell).floor() as f64 + 1.0).product::<f64>() > 4.0 * tris.len() as f64 + 64.0 {
            cell *= 1.5;
        }
        let dims: [usize; 3] = std::array::from_fn(|a| (size[a] / cell).floor() as usize + 1);
        let n = dims[0] * dims[1] * dims[2];
        let mut grid = TriGrid { origin: lo, cell, dims, starts: vec![0; n + 1], items: vec![] };
        let range = |grid: &TriGrid, t: &[u32; 3]| -> [(usize, usize); 3] {
            let (a, b, c) = (positions[t[0] as usize], positions[t[1] as usize], positions[t[2] as usize]);
            let (l, h) = (a.min(b).min(c), a.max(b).max(c));
            std::array::from_fn(|k| {
                let f = |v: f32| (((v - grid.origin[k]) / grid.cell).floor().max(0.0) as usize).min(grid.dims[k] - 1);
                (f(l[k]), f(h[k]))
            })
        };
        let each = |grid: &TriGrid, t: &[u32; 3], f: &mut dyn FnMut(usize)| {
            let r = range(grid, t);
            for z in r[2].0..=r[2].1 {
                for y in r[1].0..=r[1].1 {
                    for x in r[0].0..=r[0].1 {
                        f(x + grid.dims[0] * (y + grid.dims[1] * z));
                    }
                }
            }
        };
        let mut placed = vec![];
        for (i, t) in tris.iter().enumerate() {
            each(&grid, t, &mut |c| placed.push((c, i as u32)));
        }
        for (c, _) in &placed {
            grid.starts[c + 1] += 1;
        }
        for c in 0..n {
            grid.starts[c + 1] += grid.starts[c];
        }
        grid.items = vec![0; grid.starts[n] as usize];
        let mut next = grid.starts.clone();
        for (c, i) in placed {
            grid.items[next[c] as usize] = i;
            next[c] += 1;
        }
        Some(grid)
    }

    /// Call `f` with every triangle that may come within `radius` of `p` (some more than once).
    fn around(&self, p: Vec3, radius: f32, mut f: impl FnMut(u32)) {
        let mut cells = [(0usize, 0usize); 3];
        for (a, range) in cells.iter_mut().enumerate() {
            let lo = ((p[a] - radius - self.origin[a]) / self.cell).floor();
            let hi = ((p[a] + radius - self.origin[a]) / self.cell).floor();
            let last = (self.dims[a] - 1) as f32;
            if hi < 0.0 || lo > last {
                return;
            }
            *range = (lo.max(0.0) as usize, hi.min(last) as usize);
        }
        for z in cells[2].0..=cells[2].1 {
            for y in cells[1].0..=cells[1].1 {
                for x in cells[0].0..=cells[0].1 {
                    let c = x + self.dims[0] * (y + self.dims[1] * z);
                    for &i in &self.items[self.starts[c] as usize..self.starts[c + 1] as usize] {
                        f(i);
                    }
                }
            }
        }
    }
}

/// The barycentric coordinates of the point of triangle `abc` that is nearest to `p`.
fn closest_on_triangle(p: Vec3, a: Vec3, b: Vec3, c: Vec3) -> [f32; 3] {
    let (ab, ac, ap) = (b - a, c - a, p - a);
    let (d1, d2) = (ab.dot(ap), ac.dot(ap));
    if d1 <= 0.0 && d2 <= 0.0 {
        return [1.0, 0.0, 0.0];
    }
    let bp = p - b;
    let (d3, d4) = (ab.dot(bp), ac.dot(bp));
    if d3 >= 0.0 && d4 <= d3 {
        return [0.0, 1.0, 0.0];
    }
    let vc = d1 * d4 - d3 * d2;
    if vc <= 0.0 && d1 >= 0.0 && d3 <= 0.0 {
        let v = d1 / (d1 - d3);
        return [1.0 - v, v, 0.0];
    }
    let cp = p - c;
    let (d5, d6) = (ab.dot(cp), ac.dot(cp));
    if d6 >= 0.0 && d5 <= d6 {
        return [0.0, 0.0, 1.0];
    }
    let vb = d5 * d2 - d1 * d6;
    if vb <= 0.0 && d2 >= 0.0 && d6 <= 0.0 {
        let w = d2 / (d2 - d6);
        return [1.0 - w, 0.0, w];
    }
    let va = d3 * d6 - d5 * d4;
    if va <= 0.0 && d4 - d3 >= 0.0 && d5 - d6 >= 0.0 {
        let w = (d4 - d3) / ((d4 - d3) + (d5 - d6));
        return [0.0, 1.0 - w, w];
    }
    let inv = 1.0 / (va + vb + vc);
    let (v, w) = (vb * inv, vc * inv);
    [1.0 - v - w, v, w]
}

/// How long the edges of a surface are, typically: the middle of the lengths of the edges of up to a few thousand
/// triangles, spread through the surface.
fn edge_length(positions: &[Vec3], tris: &[[u32; 3]]) -> Option<f32> {
    let step = (tris.len() / 2048).max(1);
    let mut lengths: Vec<f32> = tris
        .iter()
        .step_by(step)
        .flat_map(|t| (0..3).map(move |k| positions[t[k] as usize].distance(positions[t[(k + 1) % 3] as usize])))
        .filter(|l| l.is_finite() && *l > 0.0)
        .collect();
    lengths.sort_by_key(|l| l.to_bits());
    lengths.get(lengths.len() / 2).copied()
}

/// The values of `values` (one per vertex of the surface) at each of `targets`, for the surface within `reach` times
/// its typical edge length. `Average` is the value on the triangle nearest to the target, between the values of its
/// corners; `Nearest` the value of the corner nearest to that place. NaN where the surface is not within reach, and for
/// a target that is not a number. A corner whose value is not a number is left out of an average.
pub fn sample_surface(positions: &[Vec3], indices: &[u32], values: &[f32], targets: &[Vec3], method: Method, reach: f32) -> Vec<f32> {
    let nothing = || vec![f32::NAN; targets.len()];
    if positions.len() != values.len()
        || !indices.len().is_multiple_of(3)
        || indices.iter().any(|i| *i as usize >= positions.len())
        || !(reach.is_finite() && reach > 0.0)
    {
        return nothing();
    }
    // (Triangles that have no area, or are not there, cannot be measured against.)
    let tris: Vec<[u32; 3]> = indices
        .as_chunks::<3>()
        .0
        .iter()
        .copied()
        .filter(|t| {
            let [a, b, c] = t.map(|i| positions[i as usize]);
            a.is_finite() && b.is_finite() && c.is_finite() && (b - a).cross(c - a).length_squared() > 1e-30
        })
        .collect();
    let Some(h) = edge_length(positions, &tris) else { return nothing() };
    let Some(grid) = TriGrid::new(positions, &tris, h) else { return nothing() };
    let radius = reach * h;
    run(targets, |p| {
        if !p.is_finite() {
            return f32::NAN;
        }
        let (mut best, mut at) = (radius * radius, None);
        grid.around(p, radius, |t| {
            let tri = tris[t as usize];
            let [a, b, c] = tri.map(|i| positions[i as usize]);
            let w = closest_on_triangle(p, a, b, c);
            let d2 = (a * w[0] + b * w[1] + c * w[2]).distance_squared(p);
            // (The lower triangle wins a tie, so that the result does not depend on how the grid is laid out.)
            if d2 < best || (d2 == best && at.is_some_and(|(o, _, _)| t < o)) {
                (best, at) = (d2, Some((t, tri, w)));
            }
        });
        let Some((_, tri, w)) = at else { return f32::NAN };
        match method {
            Method::Nearest => {
                let k = (0..3).max_by(|&i, &j| w[i].total_cmp(&w[j]).then(j.cmp(&i))).unwrap_or(0);
                values[tri[k] as usize]
            }
            Method::Average => {
                let (mut sum, mut total) = (0.0f64, 0.0f64);
                for k in 0..3 {
                    let v = values[tri[k] as usize];
                    if v.is_finite() {
                        sum += w[k] as f64 * v as f64;
                        total += w[k] as f64;
                    }
                }
                if total > 1e-6 { (sum / total) as f32 } else { f32::NAN }
            }
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Points on a lattice of spacing `s`, `n` along each side, `shift` away from the origin.
    fn lattice(n: usize, s: f32, shift: Vec3) -> Vec<Vec3> {
        (0..n * n * n).map(|i| Vec3::new((i % n) as f32, (i / n % n) as f32, (i / (n * n)) as f32) * s + shift).collect()
    }

    #[test]
    fn spacing_is_the_distance_to_the_next_particle() {
        assert!((spacing(&lattice(10, 0.5, Vec3::ZERO)).unwrap() - 0.5).abs() < 1e-5);
        // A flat sheet and a line are no different.
        let sheet: Vec<Vec3> = (0..400).map(|i| Vec3::new((i % 20) as f32, (i / 20) as f32, 0.0) * 0.1).collect();
        assert!((spacing(&sheet).unwrap() - 0.1).abs() < 1e-5);
        let line: Vec<Vec3> = (0..50).map(|i| Vec3::new(i as f32 * 3.0, 1.0, 1.0)).collect();
        assert!((spacing(&line).unwrap() - 3.0).abs() < 1e-5);
        assert_eq!(spacing(&[Vec3::ONE]), None);
        assert_eq!(spacing(&[]), None);
    }

    #[test]
    fn nearest_takes_the_value_of_the_closest_particle_within_reach() {
        let source = [Vec3::ZERO, Vec3::new(10.0, 0.0, 0.0)];
        let at = [Vec3::new(1.0, 0.0, 0.0), Vec3::new(9.0, 0.0, 0.0), Vec3::new(5.0, 0.0, 0.0), Vec3::new(f32::NAN, 0.0, 0.0)];
        let v = sample(&source, &[1.0, 2.0], &at, Method::Nearest, 0.2);
        assert_eq!(v[..2], [1.0, 2.0]);
        assert!(v[2].is_nan() && v[3].is_nan(), "out of reach, and not a place");
    }

    #[test]
    fn the_average_follows_a_linear_field_between_particles_and_leaves_gaps_empty() {
        // A field that grows with x, known on a lattice, asked for on one that sits between its points.
        let source = lattice(12, 1.0, Vec3::ZERO);
        let values: Vec<f32> = source.iter().map(|p| 3.0 * p.x + 1.0).collect();
        let targets = lattice(6, 1.0, Vec3::splat(3.5));
        let got = sample(&source, &values, &targets, Method::Average, 2.5);
        for (p, v) in targets.iter().zip(&got) {
            assert!((v - (3.0 * p.x + 1.0)).abs() < 1e-3, "{p}: {v}");
        }
        // Nothing within reach: no value, and no division by zero.
        let far = sample(&source, &values, &[Vec3::new(100.0, 0.0, 0.0), Vec3::new(5.5, 5.5, 20.0)], Method::Average, 2.5);
        assert!(far.iter().all(|v| v.is_nan()));
        assert!(sample(&[], &[], &[Vec3::ZERO], Method::Average, 1.0)[0].is_nan());
        // A particle exactly at the edge weighs nothing.
        assert!(sample(&[Vec3::new(1.0, 0.0, 0.0), Vec3::new(1.0, 0.0, 4.0)], &[5.0, 5.0], &[Vec3::ZERO], Method::Average, 0.25)[0].is_nan());
    }

    #[test]
    fn values_that_are_no_numbers_are_left_out_and_bad_input_gives_nothing() {
        let source = [Vec3::ZERO, Vec3::new(0.5, 0.0, 0.0), Vec3::new(f32::NAN, 0.0, 0.0)];
        let got = sample(&source, &[f32::NAN, 4.0, 9.0], &[Vec3::new(0.2, 0.0, 0.0)], Method::Average, 4.0);
        assert_eq!(got, [4.0]);
        // Values that do not match the particles, or no reach.
        assert!(sample(&source, &[1.0], &[Vec3::ZERO], Method::Average, 2.0)[0].is_nan());
        assert!(sample(&source, &[1.0, 2.0, 3.0], &[Vec3::ZERO], Method::Nearest, 0.0)[0].is_nan());
    }

    #[test]
    fn a_large_cloud_gives_the_same_as_looking_at_every_particle() {
        let source: Vec<Vec3> = (0..3000u32)
            .map(|i| Vec3::new((i.wrapping_mul(2_654_435_761) % 1000) as f32, (i.wrapping_mul(40_503) % 777) as f32, (i % 53) as f32) * 0.01)
            .collect();
        let values: Vec<f32> = (0..3000).map(|i| (i % 17) as f32).collect();
        let targets: Vec<Vec3> = (0..200u32).map(|i| Vec3::new((i * 7 % 10) as f32, (i * 3 % 8) as f32, (i % 5) as f32) * 1.01).collect();
        let reach = 1.2 / spacing(&source).unwrap();
        let radius = reach * spacing(&source).unwrap();
        let h2 = radius * radius;
        let got = sample(&source, &values, &targets, Method::Average, reach);
        for (p, g) in targets.iter().zip(&got) {
            let (mut sum, mut total) = (0.0f64, 0.0f64);
            for (q, v) in source.iter().zip(&values) {
                let w = weight(q.distance_squared(*p), h2) as f64;
                sum += w * *v as f64;
                total += w;
            }
            if total > 1e-30 {
                assert!((g - (sum / total) as f32).abs() < 1e-3, "{g} {}", sum / total);
            } else {
                assert!(g.is_nan());
            }
        }
    }

    /// A sheet in the z = 0 plane from 0 to 1 with `n` x `n` quads, and a linear field on it.
    fn sheet(n: usize) -> (Vec<Vec3>, Vec<u32>, Vec<f32>) {
        let mut p = vec![];
        for j in 0..=n {
            for i in 0..=n {
                p.push(Vec3::new(i as f32 / n as f32, j as f32 / n as f32, 0.0));
            }
        }
        let mut idx = vec![];
        for j in 0..n {
            for i in 0..n {
                let v = |a: usize, b: usize| ((j + b) * (n + 1) + i + a) as u32;
                idx.extend([v(0, 0), v(1, 0), v(1, 1), v(0, 0), v(1, 1), v(0, 1)]);
            }
        }
        let values = p.iter().map(|p| 3.0 * p.x + 2.0 * p.y).collect();
        (p, idx, values)
    }

    #[test]
    fn a_surface_gives_its_field_between_its_vertices_and_nothing_beyond_reach() {
        let (p, idx, v) = sheet(4);
        let targets = [Vec3::new(0.3, 0.41, 0.0), Vec3::new(0.7, 0.2, 0.05), Vec3::new(0.5, 0.5, 5.0), Vec3::new(3.0, 0.5, 0.0), Vec3::new(1.1, 1.0, 0.0)];
        let out = sample_surface(&p, &idx, &v, &targets, Method::Average, 1.0);
        assert!((out[0] - (0.9 + 0.82)).abs() < 1e-4, "{out:?}");
        assert!((out[1] - (2.1 + 0.4)).abs() < 1e-4, "above the sheet it is the value below: {out:?}");
        assert!(out[2].is_nan() && out[3].is_nan(), "{out:?}");
        // Just past the edge (0.1, with the edges 0.25 long) is within reach, and takes the value at the edge.
        assert!((out[4] - 5.0).abs() < 1e-4, "{out:?}");
        let near = sample_surface(&p, &idx, &v, &targets[..1], Method::Nearest, 1.0);
        assert!((near[0] - (0.75 + 1.0)).abs() < 1e-4, "the corner nearest to the place: {near:?}");
    }

    #[test]
    fn a_surface_of_other_resolution_and_bad_input() {
        let (p, idx, v) = sheet(3);
        let (q, _, w) = sheet(10);
        // Every vertex of a finer sheet is on the coarser one: the linear field is the same there.
        let out = sample_surface(&p, &idx, &v, &q, Method::Average, 1.0);
        assert!(out.iter().zip(&w).all(|(a, b)| (a - b).abs() < 1e-4));
        let mut v = v;
        v[5] = f32::NAN;
        let out = sample_surface(&p, &idx, &v, &q, Method::Average, 1.0);
        assert!(out.iter().all(|x| x.is_finite()), "a corner without value is left out of the average, and a flat sheet has no other way");
        assert!(sample_surface(&p, &idx[..5], &v, &q, Method::Average, 1.0).iter().all(|x| x.is_nan()));
        assert!(sample_surface(&p, &[0, 1, 99], &v, &q, Method::Average, 1.0).iter().all(|x| x.is_nan()));
        assert!(sample_surface(&p, &idx, &v, &q, Method::Average, 0.0).iter().all(|x| x.is_nan()));
    }
}
