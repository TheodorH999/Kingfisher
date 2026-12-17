//! Streamlines: the paths a massless particle takes through the vector field of a volume mesh (the velocity of a flow)
//! at one moment. A path is followed in steps of a fixed length along the direction of the field (Runge-Kutta of
//! the fourth order), from a seed, forward and backward, until it leaves the mesh, the flow stops or it is long enough.
//!
//! The field varies linearly inside the tetrahedra the cells are cut into; where a point is found by a grid of the
//! cells' boxes.
use crate::volume::{Volume, nodes_of, tets_of};
use glam::{Mat3, Vec3};
use std::sync::Arc;

/// Where a point lies in a volume mesh: a cell, and the four points of one of its tetrahedra with the weights that
/// make the point from them.
#[derive(Clone, Copy, Debug)]
pub struct Hit {
    pub cell: u32,
    pub corners: [u32; 4],
    pub weights: [f32; 4],
}

impl Hit {
    /// A value that is known at the points, at the place the hit is.
    pub fn at(&self, values: &[f32]) -> f32 {
        (0..4).map(|k| values.get(self.corners[k] as usize).copied().unwrap_or(f32::NAN) * self.weights[k]).sum()
    }

    pub fn vector_at(&self, field: &[Vec3]) -> Vec3 {
        (0..4).map(|k| field.get(self.corners[k] as usize).copied().unwrap_or(Vec3::ZERO) * self.weights[k]).sum()
    }
}

/// Finds the cell a point is in: the boxes of the cells are sorted into a grid of cubes.
pub struct Locator {
    vol: Arc<Volume>,
    /// The cells it was made for, if not all of them.
    kept: Option<Vec<bool>>,
    /// Where the points of each cell start in `vol.conn`.
    offsets: Vec<u32>,
    min: Vec3,
    inv: Vec3,
    dims: [usize; 3],
    starts: Vec<u32>,
    items: Vec<u32>,
}

/// How far outside a tetrahedron (in its own weights) a point may be and still be in it, so that none slips between two.
const SLACK: f32 = 1e-4;

fn weights(a: Vec3, b: Vec3, c: Vec3, d: Vec3, p: Vec3) -> Option<[f32; 4]> {
    let (e1, e2, e3) = (b - a, c - a, d - a);
    let m = Mat3::from_cols(e1, e2, e3);
    let det = m.determinant();
    if det.abs() <= 1e-12 * e1.length() * e2.length() * e3.length() || !det.is_finite() {
        return None;
    }
    let w = m.inverse() * (p - a);
    let w0 = 1.0 - w.x - w.y - w.z;
    (w0 >= -SLACK && w.x >= -SLACK && w.y >= -SLACK && w.z >= -SLACK).then_some([w0, w.x, w.y, w.z])
}

impl Locator {
    /// A locator for the cells of `vol` (those `keep` marks, if given); `None` if there is nothing to find.
    pub fn new(vol: &Arc<Volume>, keep: Option<&[bool]>) -> Option<Self> {
        let mut offsets = Vec::with_capacity(vol.types.len() + 1);
        let mut at = 0u32;
        for &t in vol.types.iter() {
            offsets.push(at);
            at += nodes_of(t)? as u32;
        }
        offsets.push(at);
        if at as usize > vol.conn_len() {
            return None;
        }
        let kept = |c: usize| keep.is_none_or(|k| k.get(c).copied().unwrap_or(true));
        // The box around the cells, and about as many cubes as there are cells.
        let (mut lo, mut hi) = (Vec3::splat(f32::INFINITY), Vec3::splat(f32::NEG_INFINITY));
        let mut cells = 0usize;
        let bbox = |c: usize| {
            let nodes = vol.nodes_at(offsets[c] as usize, (offsets[c + 1] - offsets[c]) as usize);
            nodes.iter().fold((Vec3::splat(f32::INFINITY), Vec3::splat(f32::NEG_INFINITY)), |(l, h), &n| {
                let p = vol.positions.get(n as usize).copied().unwrap_or(Vec3::NAN);
                (l.min(p), h.max(p))
            })
        };
        for c in (0..vol.types.len()).filter(|&c| kept(c)) {
            let (l, h) = bbox(c);
            if l.is_finite() && h.is_finite() {
                (lo, hi) = (lo.min(l), hi.max(h));
                cells += 1;
            }
        }
        if cells == 0 {
            return None;
        }
        let size = (hi - lo).max(Vec3::splat((hi - lo).max_element().max(1e-12) * 1e-6));
        let side = (size.x * size.y * size.z / cells as f32).cbrt().max(size.max_element() / 512.0);
        let dims = [0, 1, 2].map(|k| ((size[k] / side).ceil() as usize).clamp(1, 512));
        let inv = Vec3::new(dims[0] as f32, dims[1] as f32, dims[2] as f32) / size;
        let bin = |p: Vec3, k: usize| (((p[k] - lo[k]) * inv[k]).floor().max(0.0) as usize).min(dims[k] - 1);
        let mut counts = vec![0u32; dims[0] * dims[1] * dims[2] + 1];
        let covered = |c: usize| {
            let (l, h) = bbox(c);
            (bin(l, 0)..=bin(h, 0), bin(l, 1)..=bin(h, 1), bin(l, 2)..=bin(h, 2))
        };
        let live: Vec<usize> = (0..vol.types.len()).filter(|&c| kept(c) && bbox(c).0.is_finite()).collect();
        for &c in &live {
            let (xs, ys, zs) = covered(c);
            for z in zs {
                for y in ys.clone() {
                    for x in xs.clone() {
                        counts[(z * dims[1] + y) * dims[0] + x + 1] += 1;
                    }
                }
            }
        }
        for i in 0..counts.len() - 1 {
            counts[i + 1] += counts[i];
        }
        let mut fill = counts.clone();
        let mut items = vec![0u32; *counts.last().unwrap_or(&0) as usize];
        for &c in &live {
            let (xs, ys, zs) = covered(c);
            for z in zs {
                for y in ys.clone() {
                    for x in xs.clone() {
                        let slot = &mut fill[(z * dims[1] + y) * dims[0] + x];
                        items[*slot as usize] = c as u32;
                        *slot += 1;
                    }
                }
            }
        }
        Some(Self { vol: vol.clone(), kept: keep.map(<[bool]>::to_vec), offsets, min: lo, inv, dims, starts: counts, items })
    }

    /// Whether this locator would be the same one for `vol` with `keep`: its points and cells are those it was made for.
    /// A sequence whose mesh stays put gives every frame a volume of its own, and this tells that the grid built for
    /// the first one will do for the next.
    pub fn fits(&self, vol: &Arc<Volume>, keep: Option<&[bool]>) -> bool {
        if self.kept.as_deref() != keep {
            return false;
        }
        Arc::ptr_eq(&self.vol, vol)
            || (self.vol.types == vol.types && self.vol.grid == vol.grid && self.vol.conn == vol.conn && self.vol.positions == vol.positions)
    }

    fn in_cell(&self, c: u32, p: Vec3) -> Option<Hit> {
        let c = c as usize;
        let (ty, at) = (*self.vol.types.get(c)?, self.offsets[c] as usize);
        let cell = self.vol.nodes_at(at, nodes_of(ty).unwrap_or(0));
        let node = |i: usize| cell[i];
        let pos = |i: usize| self.vol.positions[node(i) as usize];
        tets_of(ty).iter().find_map(|t| {
            weights(pos(t[0]), pos(t[1]), pos(t[2]), pos(t[3]), p).map(|w| Hit {
                cell: c as u32,
                corners: [node(t[0]), node(t[1]), node(t[2]), node(t[3])],
                weights: w,
            })
        })
    }

    /// The cell `p` is in, if any; `hint` is a cell to try first (the one the last point was in).
    pub fn find(&self, p: Vec3, hint: Option<u32>) -> Option<Hit> {
        if !p.is_finite() {
            return None;
        }
        if let Some(h) = hint.and_then(|c| self.in_cell(c, p)) {
            return Some(h);
        }
        let b = |k: usize| ((p[k] - self.min[k]) * self.inv[k]).floor();
        let (x, y, z) = (b(0), b(1), b(2));
        // (A point a little outside the box may still be on the border of a cell.)
        let inside = |v: f32, k: usize| v >= -1.0 && v <= self.dims[k] as f32;
        if !(inside(x, 0) && inside(y, 1) && inside(z, 2)) {
            return None;
        }
        let at = |v: f32, k: usize| (v.max(0.0) as usize).min(self.dims[k] - 1);
        let i = (at(z, 2) * self.dims[1] + at(y, 1)) * self.dims[0] + at(x, 0);
        self.items[self.starts[i] as usize..self.starts[i + 1] as usize].iter().find_map(|&c| self.in_cell(c, p))
    }
}

/// How the lines are followed.
#[derive(Clone, Copy, Debug)]
pub struct StreamOptions {
    /// The length of a step.
    pub step: f32,
    /// At most this many steps in each direction.
    pub max_steps: usize,
    pub forward: bool,
    pub backward: bool,
}

/// One line: its points and where each lies in the mesh (to read values there).
pub struct Line {
    pub positions: Vec<Vec3>,
    pub hits: Vec<Hit>,
}

/// The direction of the field at `p`, or `None` if it is outside the mesh or the field has died down.
fn direction(loc: &Locator, field: &[Vec3], p: Vec3, hint: Option<u32>, min_speed: f32) -> Option<(Vec3, Hit)> {
    let hit = loc.find(p, hint)?;
    let v = hit.vector_at(field);
    let speed = v.length();
    (speed > min_speed && speed.is_finite()).then(|| (v / speed, hit))
}

/// The points after `start`, following the field (backward if `sign` is -1).
fn follow(loc: &Locator, field: &[Vec3], start: (Vec3, Hit), sign: f32, opts: &StreamOptions, min_speed: f32) -> Vec<(Vec3, Hit)> {
    let h = opts.step;
    let (mut p, mut hit) = start;
    let mut out = vec![];
    for _ in 0..opts.max_steps {
        let Some((k1, here)) = direction(loc, field, p, Some(hit.cell), min_speed) else { break };
        hit = here;
        let k1 = k1 * sign;
        let sample = |q: Vec3| direction(loc, field, q, Some(hit.cell), min_speed).map(|d| d.0 * sign);
        let next = (|| {
            let k2 = sample(p + k1 * (h * 0.5))?;
            let k3 = sample(p + k2 * (h * 0.5))?;
            let k4 = sample(p + k3 * h)?;
            let q = p + (k1 + k2 * 2.0 + k3 * 2.0 + k4) * (h / 6.0);
            loc.find(q, Some(hit.cell)).map(|f| (q, f))
        })();
        match next {
            Some((q, f)) => {
                out.push((q, f));
                (p, hit) = (q, f);
            }
            None => {
                // The step leaves the mesh (or the field ends): go as far along the field as the mesh reaches.
                let (mut lo, mut hi) = (0.0f32, h);
                let mut reached = None;
                for _ in 0..14 {
                    let mid = (lo + hi) * 0.5;
                    match direction(loc, field, p + k1 * mid, Some(hit.cell), min_speed) {
                        Some((_, f)) => {
                            (lo, reached) = (mid, Some((p + k1 * mid, f)));
                        }
                        None => hi = mid,
                    }
                }
                out.extend(reached.filter(|_| lo > h * 1e-3));
                break;
            }
        }
    }
    out
}

/// The streamlines through `seeds` (those that are in the mesh). `field` is the vector at every point of the mesh.
pub fn streamlines(loc: &Locator, field: &[Vec3], seeds: &[Vec3], opts: StreamOptions) -> Vec<Line> {
    if field.len() != loc.vol.positions.len() || opts.step <= 0.0 || opts.step.is_nan() || !opts.step.is_finite() {
        return vec![];
    }
    let fastest = field.iter().map(|v| v.length()).filter(|s| s.is_finite()).fold(0.0f32, f32::max);
    let min_speed = fastest * 1e-5;
    let one = |seed: Vec3| -> Option<Line> {
        let hit = loc.find(seed, None)?;
        let start = (seed, hit);
        let forward = if opts.forward { follow(loc, field, start, 1.0, &opts, min_speed) } else { vec![] };
        let backward = if opts.backward { follow(loc, field, start, -1.0, &opts, min_speed) } else { vec![] };
        let (mut positions, mut hits) = (vec![], vec![]);
        for (p, h) in backward.into_iter().rev().chain(std::iter::once(start)).chain(forward) {
            positions.push(p);
            hits.push(h);
        }
        (positions.len() >= 2).then_some(Line { positions, hits })
    };
    let mut out: Vec<Option<Line>> = (0..seeds.len()).map(|_| None).collect();
    let threads = std::thread::available_parallelism().map_or(1, |n| n.get()).clamp(1, 32);
    let per = seeds.len().div_ceil(threads).max(1);
    std::thread::scope(|scope| {
        for (chunk, slots) in seeds.chunks(per).zip(out.chunks_mut(per)) {
            let one = &one;
            scope.spawn(move || {
                for (s, slot) in chunk.iter().zip(slots) {
                    *slot = one(*s);
                }
            });
        }
    });
    out.into_iter().flatten().collect()
}

/// How many seeds go along each side for about `count` on a regular lattice in a box: more along its long sides, one
/// across a side that is flat (so a flat box is a plane of seeds, a thin one a line).
fn lattice_dims(size: Vec3, count: usize) -> [usize; 3] {
    let size = size.abs();
    let longest = size.max_element();
    if longest <= 0.0 || longest.is_nan() || !longest.is_finite() || count == 0 {
        return [1; 3];
    }
    let flat = |k: usize| size[k] < longest * 1e-3;
    // The density that gives about `count` points: how many along a side is its length times it.
    let per = |density: f32, k: usize| if flat(k) { 1 } else { ((size[k] * density).round() as usize).max(1) };
    let total = |density: f32| per(density, 0) * per(density, 1) * per(density, 2);
    let (mut lo, mut hi) = (0.0f32, count as f32 / size.min_element().max(longest * 1e-3) + 1.0);
    for _ in 0..60 {
        let mid = (lo + hi) * 0.5;
        if total(mid) > count {
            hi = mid;
        } else {
            lo = mid;
        }
    }
    [per(lo, 0), per(lo, 1), per(lo, 2)]
}

/// About `count` seeds on a regular lattice in a box (see `lattice_dims`), the sides included.
pub fn lattice(center: Vec3, size: Vec3, count: usize) -> Vec<Vec3> {
    let size = size.abs();
    let n = lattice_dims(size, count);
    if n == [1; 3] && !(size.max_element() > 0.0 && size.max_element().is_finite()) {
        return vec![center];
    }
    let at = |i: usize, k: usize| if n[k] == 1 { 0.0 } else { (i as f32 / (n[k] - 1) as f32 - 0.5) * size[k] };
    let mut out = Vec::with_capacity(n[0] * n[1] * n[2]);
    for z in 0..n[2] {
        for y in 0..n[1] {
            for x in 0..n[0] {
                out.push(center + Vec3::new(at(x, 0), at(y, 1), at(z, 2)));
            }
        }
    }
    out
}

/// A box cut into `n` cells along each axis, with a seed in the middle of every cell.
pub fn box_grid(center: Vec3, size: Vec3, n: [usize; 3]) -> Vec<Vec3> {
    let (size, n) = (size.abs(), n.map(|v| v.max(1)));
    let at = |i: usize, k: usize| ((i as f32 + 0.5) / n[k] as f32 - 0.5) * size[k];
    let mut out = Vec::with_capacity(n[0] * n[1] * n[2]);
    for z in 0..n[2] {
        for y in 0..n[1] {
            for x in 0..n[0] {
                out.push(center + Vec3::new(at(x, 0), at(y, 1), at(z, 2)));
            }
        }
    }
    out
}

/// A number from `seed` and `n` that looks random (splitmix64), in [0, 1).
fn unit(seed: u32, n: u64) -> f32 {
    let mut z = (seed as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15).wrapping_add(n.wrapping_mul(0xbf58_476d_1ce4_e5b9)).wrapping_add(0x94d0_49bb_1331_11eb);
    z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    z ^= z >> 31;
    (z >> 40) as f32 / (1u64 << 24) as f32
}

/// `count` seeds spread through a box: it is cut into about as many cells, and each seed lies at a random place in its cell, so
/// they are even but not regular. The places come from `seed` alone (not from any data or frame), so the same seed gives the
/// same seeds every time; another seed gives others.
pub fn jittered(center: Vec3, size: Vec3, count: usize, seed: u32) -> Vec<Vec3> {
    let size = size.abs();
    if count == 0 {
        return vec![];
    }
    // Cells at least as many as seeds.
    let mut ask = count;
    let mut n = lattice_dims(size, ask);
    while n[0] * n[1] * n[2] < count && ask < count * 8 {
        ask += count / 2 + 1;
        n = lattice_dims(size, ask);
    }
    let cells = n[0] * n[1] * n[2];
    let mut all: Vec<(f32, Vec3)> = Vec::with_capacity(cells);
    for c in 0..cells {
        let (x, y, z) = (c % n[0], c / n[0] % n[1], c / (n[0] * n[1]));
        let at = |i: usize, k: usize| {
            // A side that is flat has nothing to spread over.
            let span = if n[k] == 1 && size[k] < size.max_element() * 1e-3 { 0.0 } else { size[k] };
            ((i as f32 + unit(seed, c as u64 * 4 + k as u64)) / n[k] as f32 - 0.5) * span
        };
        // Which cells are kept when there are more than seeds: those with the smallest keys, which is the same few every time.
        all.push((unit(seed, c as u64 * 4 + 3), center + Vec3::new(at(x, 0), at(y, 1), at(z, 2))));
    }
    all.sort_by(|a, b| a.0.total_cmp(&b.0));
    all.into_iter().take(count).map(|p| p.1).collect()
}

/// A value on the cells as a value at the points: the mean over the cells a point belongs to.
pub fn cells_to_points(vol: &Volume, values: &[f32]) -> Vec<f32> {
    let (mut sum, mut count) = (vec![0.0f64; vol.positions.len()], vec![0u32; vol.positions.len()]);
    let mut at = 0;
    for (c, &ty) in vol.types.iter().enumerate() {
        let n = nodes_of(ty).unwrap_or(0);
        let v = values.get(c).copied().unwrap_or(f32::NAN);
        for &p in vol.nodes(at, n).as_deref().unwrap_or(&[]) {
            if let (Some(s), Some(k)) = (sum.get_mut(p as usize), count.get_mut(p as usize))
                && v.is_finite()
            {
                *s += v as f64;
                *k += 1;
            }
        }
        at += n;
    }
    sum.iter().zip(&count).map(|(&s, &k)| if k == 0 { f32::NAN } else { (s / k as f64) as f32 }).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Attribute;
    use crate::volume::HEX;

    /// n x n x n hexahedra filling the box from `lo` to `hi`.
    fn grid(n: usize, lo: Vec3, hi: Vec3) -> Arc<Volume> {
        let p = n + 1;
        let mut v = Volume::default();
        for k in 0..p {
            for j in 0..p {
                for i in 0..p {
                    Arc::make_mut(&mut v.positions).push(lo + (hi - lo) * Vec3::new(i as f32, j as f32, k as f32) / n as f32);
                }
            }
        }
        let at = |i: usize, j: usize, k: usize| (i + p * (j + p * k)) as u32;
        for k in 0..n {
            for j in 0..n {
                for i in 0..n {
                    Arc::make_mut(&mut v.types).push(HEX);
                    Arc::make_mut(&mut v.conn).extend([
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
        Arc::new(v)
    }

    fn options(step: f32) -> StreamOptions {
        StreamOptions { step, max_steps: 5000, forward: true, backward: true }
    }

    #[test]
    fn a_locator_fits_a_volume_with_the_same_points_and_cells_and_no_other() {
        let v = grid(3, Vec3::ZERO, Vec3::ONE);
        let loc = Locator::new(&v, None).unwrap();
        // Another copy of the same mesh (the next frame of a sequence whose mesh stays put), with other data.
        let mut copy = (*v).clone();
        copy.point_attrs.push(Attribute::new("x".to_string(), vec![0.0; copy.positions.len()]));
        assert!(loc.fits(&v, None) && loc.fits(&Arc::new(copy.clone()), None));
        // Moved points, other cells, or other cells kept: not the same.
        Arc::make_mut(&mut copy.positions)[5] += Vec3::splat(0.01);
        assert!(!loc.fits(&Arc::new(copy), None));
        let bigger = grid(4, Vec3::ZERO, Vec3::ONE);
        assert!(!loc.fits(&bigger, None));
        let mut keep = vec![true; v.types.len()];
        keep[0] = false;
        assert!(!loc.fits(&v, Some(&keep)));
        assert!(Locator::new(&v, Some(&keep)).unwrap().fits(&v, Some(&keep)));
    }

    #[test]
    fn points_are_found_with_weights_that_make_them() {
        let v = grid(4, Vec3::ZERO, Vec3::ONE);
        let loc = Locator::new(&v, None).unwrap();
        let p = Vec3::new(0.3, 0.61, 0.9);
        let h = loc.find(p, None).expect("inside");
        let back: Vec3 = (0..4).map(|k| v.positions[h.corners[k] as usize] * h.weights[k]).sum();
        assert!((back - p).length() < 1e-5 && (h.weights.iter().sum::<f32>() - 1.0).abs() < 1e-5);
        assert!(loc.find(Vec3::new(1.2, 0.5, 0.5), None).is_none() && loc.find(Vec3::new(0.5, -0.1, 0.5), None).is_none());
        // A point on the border is in.
        assert!(loc.find(Vec3::new(1.0, 0.5, 0.5), None).is_some() && loc.find(Vec3::ZERO, None).is_some());
    }

    #[test]
    fn a_uniform_flow_gives_straight_lines_that_end_at_the_walls() {
        let v = grid(6, Vec3::ZERO, Vec3::ONE);
        let field = vec![Vec3::new(2.0, 0.0, 0.0); v.positions.len()];
        let lines = streamlines(&Locator::new(&v, None).unwrap(), &field, &[Vec3::new(0.4, 0.3, 0.7), Vec3::new(5.0, 5.0, 5.0)], options(0.05));
        // The seed outside has no line.
        assert_eq!(lines.len(), 1);
        let l = &lines[0];
        assert!(l.positions.iter().all(|p| (p.y - 0.3).abs() < 1e-4 && (p.z - 0.7).abs() < 1e-4));
        // Backward to the wall at x = 0, forward to the wall at x = 1; in order.
        assert!(l.positions[0].x < 0.01 && l.positions.last().unwrap().x > 0.99, "{} {}", l.positions[0].x, l.positions.last().unwrap().x);
        assert!(l.positions.windows(2).all(|w| w[1].x > w[0].x));
        assert_eq!(l.positions.len(), l.hits.len());
    }

    #[test]
    fn a_rotating_flow_gives_circles() {
        let v = grid(24, Vec3::new(-1.0, -1.0, -0.2), Vec3::new(1.0, 1.0, 0.2));
        let field: Vec<Vec3> = v.positions.iter().map(|p| Vec3::new(-p.y, p.x, 0.0)).collect();
        let opts = StreamOptions { step: 0.02, max_steps: 800, forward: true, backward: false };
        let lines = streamlines(&Locator::new(&v, None).unwrap(), &field, &[Vec3::new(0.5, 0.0, 0.0)], opts);
        let l = &lines[0];
        // 800 steps of 0.02 is 16 long, five times round a circle of 0.5 (3.14 round): it stays on its circle.
        assert_eq!(l.positions.len(), 801);
        assert!(
            l.positions.iter().all(|p| (p.truncate().length() - 0.5).abs() < 0.01),
            "{:?}",
            l.positions.iter().map(|p| p.truncate().length()).fold(0.0f32, f32::max)
        );
        // Not stopped early, and turning the right way (counter-clockwise).
        assert!(l.positions[10].y > 0.0);
    }

    #[test]
    fn a_flow_that_stops_ends_the_line_and_seeds_fill_a_box() {
        let v = grid(4, Vec3::ZERO, Vec3::ONE);
        let field: Vec<Vec3> = v.positions.iter().map(|p| if p.x > 0.5 { Vec3::ZERO } else { Vec3::X }).collect();
        // (The field is interpolated, so it dies down towards the middle.)
        let lines = streamlines(
            &Locator::new(&v, None).unwrap(),
            &field,
            &[Vec3::new(0.1, 0.5, 0.5)],
            StreamOptions { step: 0.02, max_steps: 5000, forward: true, backward: false },
        );
        assert!(lines.is_empty() || lines[0].positions.last().unwrap().x < 0.75);
        let seeds = lattice(Vec3::ONE, Vec3::new(2.0, 2.0, 0.0), 25);
        assert_eq!(seeds.len(), 25);
        assert!(seeds.iter().all(|s| (s.z - 1.0).abs() < 1e-6));
        let line = lattice(Vec3::ZERO, Vec3::new(4.0, 0.0, 0.0), 9);
        assert_eq!((line.len(), line[0].x, line[8].x), (9, -2.0, 2.0));
        assert_eq!(lattice(Vec3::ZERO, Vec3::ZERO, 10), vec![Vec3::ZERO]);
    }

    #[test]
    fn a_grid_has_a_seed_in_the_middle_of_every_cell() {
        let g = box_grid(Vec3::new(1.0, 0.0, 0.0), Vec3::new(2.0, 2.0, 2.0), [2, 1, 1]);
        assert_eq!(g, vec![Vec3::new(0.5, 0.0, 0.0), Vec3::new(1.5, 0.0, 0.0)]);
        assert_eq!(box_grid(Vec3::ZERO, Vec3::ONE, [3, 4, 5]).len(), 60);
        assert_eq!(box_grid(Vec3::ZERO, Vec3::ONE, [0, 0, 0]).len(), 1);
    }

    #[test]
    fn jittered_seeds_are_even_in_the_box_and_come_from_the_seed_alone() {
        let (c, s) = (Vec3::new(1.0, 2.0, 3.0), Vec3::new(4.0, 2.0, 1.0));
        let a = jittered(c, s, 100, 7);
        assert_eq!(a.len(), 100);
        assert!(a.iter().all(|p| (*p - c).abs().cmple(s * 0.5 + Vec3::splat(1e-5)).all()));
        assert_eq!(a, jittered(c, s, 100, 7), "the same seed, the same places");
        assert_ne!(a, jittered(c, s, 100, 8), "another seed, others");
        // Not regular: hardly any coordinate repeats along an axis.
        let mut xs: Vec<f32> = a.iter().map(|p| p.x).collect();
        xs.sort_by(f32::total_cmp);
        xs.dedup();
        assert!(xs.len() > 90);
        // A flat box gives a plane.
        let flat = jittered(Vec3::ZERO, Vec3::new(2.0, 2.0, 0.0), 30, 1);
        assert!(flat.len() == 30 && flat.iter().all(|p| p.z == 0.0));
        assert!(jittered(Vec3::ZERO, Vec3::ONE, 0, 1).is_empty());
    }

    #[test]
    fn cell_values_become_point_values_by_their_mean() {
        let v = grid(2, Vec3::ZERO, Vec3::ONE);
        let values: Vec<f32> = (0..8).map(|c| c as f32).collect();
        let p = cells_to_points(&v, &values);
        // The corner of the box belongs to one cell, the middle point to all.
        assert_eq!(p[0], 0.0);
        assert!((p[13] - 3.5).abs() < 1e-6);
    }
}
