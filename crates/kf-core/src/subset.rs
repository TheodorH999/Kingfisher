//! Taking part of a mesh or a cloud: every Nth item, or items that are random but evenly spread, and the mesh
//! or cloud made of just those.
use crate::volume::nodes_of;
use crate::{Attribute, Bounds, PointCloud, TriMesh, Volume};
use glam::Vec3;
use std::sync::Arc;

/// Every `n`th of `count` items, starting with the first.
pub fn every_nth(count: usize, n: u32) -> Vec<u32> {
    (0..count).step_by(n.max(1) as usize).map(|i| i as u32).collect()
}

/// About one in `one_in` of the points, chosen at random but not too close to each other: no two are nearer than a
/// distance that fits the number to keep (a Poisson disc sample, which looks even instead of clumped like a plain random
/// pick). The result is the indices in ascending order and is always the same for the same points.
pub fn spaced_sample(points: &[Vec3], one_in: u32) -> Vec<u32> {
    let n = points.len();
    let target = n.div_ceil(one_in.max(1) as usize);
    if one_in <= 1 || target >= n {
        return (0..n as u32).collect();
    }
    let bounds = Bounds::from_points(&points.iter().copied().filter(|p| p.is_finite()).collect::<Vec<_>>());
    if bounds.is_empty() {
        return every_nth(n, one_in);
    }
    let order = Order::new(n);
    let (dims, volume) = occupied_volume(points, &bounds, target);
    // The distance at which a random sequential fill of the occupied space saturates at about `target` points
    // (the packing density of such a fill: 0.75 per length, 0.70 per area, 0.73 per volume, in units of the distance).
    let saturates = [0.0, 0.7476, 0.696, 0.733][dims];
    let mut radius = (saturates * volume / target as f64).powf(1.0 / dims as f64) as f32 * 0.97;
    let mut best: Vec<u32> = vec![];
    for _ in 0..6 {
        let got = dart_throwing(points, &bounds, radius, target, &order);
        if got.len() >= target * 97 / 100 {
            best = got;
            break;
        }
        if got.len() > best.len() {
            best = got;
        }
        radius *= 0.9;
    }
    // (Points are discrete, so a fill can stop short; the rest are taken at random.)
    if best.len() < target {
        let mut taken = vec![false; n];
        best.iter().for_each(|&i| taken[i as usize] = true);
        for k in 0..n {
            if best.len() >= target {
                break;
            }
            let i = order.at(k);
            if !taken[i] {
                taken[i] = true;
                best.push(i as u32);
            }
        }
    }
    best.sort_unstable();
    best
}

/// The items in an order that looks random, always the same: `i -> (a i + b) mod n` for an `a` that is coprime to `n`.
struct Order {
    n: usize,
    a: usize,
    b: usize,
}

impl Order {
    fn new(n: usize) -> Order {
        let gcd = |mut a: usize, mut b: usize| {
            while b != 0 {
                (a, b) = (b, a % b);
            }
            a
        };
        let mut a = ((n as f64 * 0.618_033_988_749_895) as usize).max(1);
        while gcd(a, n) != 1 {
            a += 1;
        }
        Order { n, a, b: n / 7 }
    }

    fn at(&self, k: usize) -> usize {
        ((k as u128 * self.a as u128 + self.b as u128) % self.n as u128) as usize
    }
}

/// How many of the three directions the points spread over, and the volume (length, area) they take up, as an
/// estimate from how many of the boxes of a grid hold a point.
fn occupied_volume(points: &[Vec3], b: &Bounds, target: usize) -> (usize, f64) {
    let size = (b.max - b.min).to_array().map(|e| e as f64);
    let widest = size.iter().cloned().fold(0.0, f64::max);
    let active: Vec<usize> = (0..3).filter(|&a| size[a] > widest * 1e-4).collect();
    if active.is_empty() {
        return (1, 1.0);
    }
    let dims = active.len();
    let extent: f64 = active.iter().map(|&a| size[a]).product();
    // A grid of a few boxes for each point to keep, on a sample of the points.
    let sample = points.len().min(1 << 20);
    let step = points.len() / sample;
    let boxes = (target.min(sample) as f64 * 4.0).max(8.0);
    let h = (extent / boxes).powf(1.0 / dims as f64);
    let mut seen = rustc_hash::FxHashSet::default();
    for p in points.iter().step_by(step.max(1)).filter(|p| p.is_finite()) {
        let key = active.iter().fold(0u64, |k, &a| k.wrapping_mul(0x1_0000_0001).wrapping_add(((p[a] - b.min[a]) as f64 / h) as u64));
        seen.insert(key);
    }
    (dims, (seen.len() as f64 * h.powi(dims as i32)).clamp(extent * 1e-9, extent))
}

/// The points that are taken, in the order they are tried, when none may be nearer than `radius` to one already
/// taken; stops at `target`.
fn dart_throwing(points: &[Vec3], b: &Bounds, radius: f32, target: usize, order: &Order) -> Vec<u32> {
    let reach = 2i64;
    // Boxes so small that two points of one box are always nearer than `radius`: a box holds at most one taken point.
    let side = (radius / 3f32.sqrt()).max(f32::MIN_POSITIVE);
    let size = b.max - b.min;
    let count = |a: usize| if size[a] > 0.0 { ((size[a] / side) as i64).min(i64::MAX / 4) + 1 } else { 1 };
    let (nx, ny, nz) = (count(0), count(1), count(2));
    let boxes = nx.saturating_mul(ny).saturating_mul(nz);
    let at = |p: Vec3| {
        let cell = |a: usize, n: i64| (((p[a] - b.min[a]) / side) as i64).clamp(0, n - 1);
        (cell(0, nx), cell(1, ny), cell(2, nz))
    };
    // Dense where the boxes are not too many, else only the boxes that hold a point.
    let mut dense: Vec<u32> = if boxes <= 1 << 26 { vec![u32::MAX; boxes as usize] } else { vec![] };
    let mut sparse: rustc_hash::FxHashMap<i64, u32> = rustc_hash::FxHashMap::default();
    // (Where the boxes are too many to count, a clash of two boxes only rejects a point that could have been taken.)
    let key = |(x, y, z): (i64, i64, i64)| x.wrapping_add(nx.wrapping_mul(y.wrapping_add(ny.wrapping_mul(z))));
    let get = |dense: &Vec<u32>, sparse: &rustc_hash::FxHashMap<i64, u32>, k: i64| {
        if dense.is_empty() { sparse.get(&k).copied().unwrap_or(u32::MAX) } else { dense[k as usize] }
    };
    let r2 = radius * radius;
    let mut taken: Vec<u32> = vec![];
    for k in 0..points.len() {
        if taken.len() >= target {
            break;
        }
        let i = order.at(k);
        let p = points[i];
        if !p.is_finite() {
            continue;
        }
        let (cx, cy, cz) = at(p);
        let mut free = true;
        'look: for z in (cz - reach).max(0)..=(cz + reach).min(nz - 1) {
            for y in (cy - reach).max(0)..=(cy + reach).min(ny - 1) {
                for x in (cx - reach).max(0)..=(cx + reach).min(nx - 1) {
                    let other = get(&dense, &sparse, key((x, y, z)));
                    if other != u32::MAX && points[other as usize].distance_squared(p) < r2 {
                        free = false;
                        break 'look;
                    }
                }
            }
        }
        if free {
            if dense.is_empty() {
                sparse.insert(key((cx, cy, cz)), i as u32);
            } else {
                dense[key((cx, cy, cz)) as usize] = i as u32;
            }
            taken.push(i as u32);
        }
    }
    taken
}

/// The values of `a` at `keep`.
fn pick(a: &Attribute, keep: &[u32]) -> Attribute {
    Attribute::new(a.name.clone(), keep.iter().map(|&i| a.values[i as usize]).collect())
}

/// New numbers for the points that are used, in their order: `new[old]`, or `u32::MAX` for the others, and the old
/// numbers of those that are.
fn compact(used: &[bool]) -> (Vec<u32>, Vec<u32>) {
    let mut new = vec![u32::MAX; used.len()];
    let mut old = vec![];
    for (i, &u) in used.iter().enumerate() {
        if u {
            new[i] = old.len() as u32;
            old.push(i as u32);
        }
    }
    (new, old)
}

impl PointCloud {
    /// The cloud of these points (ascending numbers).
    pub fn subset(&self, keep: &[u32]) -> PointCloud {
        PointCloud {
            positions: keep.iter().map(|&i| self.positions[i as usize]).collect(),
            colors: self.colors.as_ref().map(|c| keep.iter().map(|&i| c[i as usize]).collect()),
            attrs: self.attrs.iter().map(|a| pick(a, keep)).collect(),
        }
    }
}

impl TriMesh {
    /// Where each triangle is (the middle of its corners).
    pub fn triangle_centers(&self) -> Vec<Vec3> {
        self.indices
            .as_chunks::<3>()
            .0
            .iter()
            .map(|t| (self.positions[t[0] as usize] + self.positions[t[1] as usize] + self.positions[t[2] as usize]) / 3.0)
            .collect()
    }

    /// The mesh of these triangles (ascending numbers) and the points they use. (Without edges, and not the outside of a
    /// volume.)
    pub fn subset(&self, triangles: &[u32]) -> TriMesh {
        let tri = self.indices.as_chunks::<3>().0;
        let mut used = vec![false; self.positions.len()];
        for &t in triangles {
            tri[t as usize].iter().for_each(|&p| used[p as usize] = true);
        }
        let (new, old) = compact(&used);
        let mut mesh = TriMesh {
            positions: old.iter().map(|&p| self.positions[p as usize]).collect(),
            indices: triangles.iter().flat_map(|&t| tri[t as usize].map(|p| new[p as usize])).collect(),
            attrs: self.attrs.iter().map(|a| pick(a, &old)).collect(),
            ..Default::default()
        };
        mesh.compute_normals();
        mesh
    }
}

impl Volume {
    /// Where each cell is (the middle of its points).
    pub fn centroids(&self) -> Vec<Vec3> {
        crate::par::ranges(self.types.len(), |r| {
            let mut at = if self.grid.is_some() { r.start * 8 } else { self.types[..r.start].iter().map(|&t| nodes_of(t).unwrap_or(0)).sum() };
            r.map(|c| {
                let n = nodes_of(self.types[c]).unwrap_or(0);
                let sum = self.nodes(at, n).map_or(Vec3::ZERO, |nodes| nodes.iter().map(|&p| self.positions[p as usize]).sum());
                at += n;
                sum / n.max(1) as f32
            })
            .collect()
        })
    }

    /// The volume of these cells (ascending numbers) and the points they use, with their data. (A grid becomes a
    /// listed mesh: the cells left do not make a grid.)
    pub fn subset(&self, cells: &[u32]) -> Volume {
        let starts = if self.grid.is_some() { vec![] } else { self.cell_starts() };
        let start = |c: usize| if self.grid.is_some() { c * 8 } else { starts[c] };
        let nodes = |c: u32| {
            let c = c as usize;
            self.nodes(start(c), nodes_of(self.types[c]).unwrap_or(0)).into_iter().flat_map(|n| n.to_vec())
        };
        let mut used = vec![false; self.positions.len()];
        for &c in cells {
            nodes(c).for_each(|p| used[p as usize] = true);
        }
        let (new, old) = compact(&used);
        Volume {
            positions: Arc::new(old.iter().map(|&p| self.positions[p as usize]).collect()),
            types: Arc::new(cells.iter().map(|&c| self.types[c as usize]).collect()),
            conn: Arc::new(cells.iter().flat_map(|&c| nodes(c).map(|p| new[p as usize])).collect()),
            grid: None,
            point_attrs: self.point_attrs.iter().map(|a| pick(a, &old)).collect(),
            cell_attrs: self.cell_attrs.iter().map(|a| pick(a, cells)).collect(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lattice(n: usize) -> Vec<Vec3> {
        (0..n * n * n).map(|i| Vec3::new((i % n) as f32, ((i / n) % n) as f32, (i / (n * n)) as f32)).collect()
    }

    #[test]
    fn every_nth_starts_with_the_first() {
        assert_eq!(every_nth(10, 3), [0, 3, 6, 9]);
        assert_eq!(every_nth(10, 1), (0..10).collect::<Vec<_>>());
        assert_eq!(every_nth(0, 4), Vec::<u32>::new());
    }

    #[test]
    fn a_spaced_sample_has_about_the_number_asked_for_and_keeps_its_distance() {
        let pts = lattice(30);
        for one_in in [2, 5, 20] {
            let got = spaced_sample(&pts, one_in);
            let want = pts.len().div_ceil(one_in as usize);
            assert_eq!(got.len(), want, "1 in {one_in}");
            assert!(got.windows(2).all(|w| w[0] < w[1]));
            assert_eq!(got, spaced_sample(&pts, one_in), "always the same");
        }
        // Evenly spread: the nearest neighbour of every point is not much nearer than the typical spacing, which a plain random pick is.
        let got = spaced_sample(&pts, 20);
        let kept: Vec<Vec3> = got.iter().map(|&i| pts[i as usize]).collect();
        let nearest = |i: usize| (0..kept.len()).filter(|&j| j != i).map(|j| kept[i].distance(kept[j])).fold(f32::MAX, f32::min);
        let mean = (0..kept.len()).map(nearest).sum::<f32>() / kept.len() as f32;
        let worst = (0..kept.len()).map(nearest).fold(f32::MAX, f32::min);
        assert!(worst >= 0.5 * mean, "closest pair {worst}, typical {mean}");
        // A plain random pick of as many leaves pairs next to each other.
        let order = Order::new(pts.len());
        let plain: Vec<Vec3> = (0..got.len()).map(|k| pts[order.at(k)]).collect();
        let plain_worst = (0..plain.len())
            .map(|i| (0..plain.len()).filter(|&j| j != i).map(|j| plain[i].distance(plain[j])).fold(f32::MAX, f32::min))
            .fold(f32::MAX, f32::min);
        assert!(worst > plain_worst, "{worst} vs {plain_worst}");
    }

    #[test]
    fn a_spaced_sample_of_clustered_or_flat_data_still_has_its_number() {
        // Two dense blobs far apart, and a flat sheet.
        let mut pts: Vec<Vec3> = (0..20_000).map(|i| Vec3::new((i % 40) as f32 * 0.01, ((i / 40) % 40) as f32 * 0.01, (i / 1600) as f32 * 0.01)).collect();
        pts.extend(pts.clone().iter().map(|p| *p + Vec3::splat(100.0)));
        assert_eq!(spaced_sample(&pts, 10).len(), pts.len().div_ceil(10));
        let sheet: Vec<Vec3> = (0..10_000).map(|i| Vec3::new((i % 100) as f32, (i / 100) as f32, 0.0)).collect();
        assert_eq!(spaced_sample(&sheet, 4).len(), 2_500);
        // Few points, and ones that are the same.
        assert_eq!(spaced_sample(&[Vec3::ZERO; 50], 5).len(), 10);
        assert_eq!(spaced_sample(&[], 5).len(), 0);
        assert_eq!(spaced_sample(&sheet[..3], 5), [0]);
        // Places so far apart that the numbers of boxes are beyond counting, and ones that are no numbers.
        let far = [Vec3::splat(-3e38), Vec3::splat(3e38), Vec3::new(f32::NAN, 0.0, 0.0), Vec3::ZERO, Vec3::new(1e-30, 0.0, 0.0), Vec3::INFINITY];
        assert_eq!(spaced_sample(&far, 2).len(), 3);
    }

    #[test]
    fn a_cloud_a_mesh_and_a_volume_keep_the_data_of_what_is_left() {
        let cloud = PointCloud {
            positions: (0..6).map(|i| Vec3::splat(i as f32)).collect(),
            colors: Some((0..6).map(|i| [i as u8; 4]).collect()),
            attrs: vec![Attribute::new("a", (0..6).map(|i| i as f32 * 10.0).collect())],
        };
        let part = cloud.subset(&[1, 4]);
        assert_eq!((part.positions[1], part.colors.unwrap()[1], part.attrs[0].values.clone()), (Vec3::splat(4.0), [4; 4], vec![10.0, 40.0]));

        // Two triangles that share no point and a loose point.
        let mesh = TriMesh {
            positions: (0..7).map(|i| Vec3::new(i as f32, 0.0, (i * i) as f32)).collect(),
            indices: vec![0, 1, 2, 3, 4, 5],
            attrs: vec![Attribute::new("p", (0..7).map(|i| i as f32).collect())],
            ..Default::default()
        };
        let second = mesh.subset(&[1]);
        assert_eq!((second.positions.len(), second.indices.clone(), second.attrs[0].values.clone()), (3, vec![0, 1, 2], vec![3.0, 4.0, 5.0]));
        assert_eq!(second.normals.len(), 3);
        assert_eq!(mesh.triangle_centers()[1], (mesh.positions[3] + mesh.positions[4] + mesh.positions[5]) / 3.0);

        // A grid of 2 x 2 x 1 cells: the cells on the diagonal.
        let grid = Volume {
            positions: Arc::new((0..18).map(|i| Vec3::new((i % 3) as f32, ((i / 3) % 3) as f32, (i / 9) as f32)).collect()),
            types: Arc::new(vec![crate::volume::HEX; 4]),
            grid: Some([3, 3, 2]),
            point_attrs: vec![Attribute::new("t", (0..18).map(|i| i as f32).collect())],
            cell_attrs: vec![Attribute::new("c", vec![0.0, 1.0, 2.0, 3.0])],
            ..Default::default()
        };
        let centres = grid.centroids();
        assert_eq!(centres[0], Vec3::new(0.5, 0.5, 0.5));
        assert_eq!(centres[3], Vec3::new(1.5, 1.5, 0.5));
        let part = grid.subset(&[0, 3]);
        assert_eq!((part.cell_count(), part.positions.len(), part.grid), (2, 14, None));
        assert_eq!(part.cell_attrs[0].values, [0.0, 3.0]);
        // The first cell's first point is the first point; the data of every point went along.
        assert_eq!((part.conn[0], part.point_attrs[0].values[0], part.point_attrs[0].values.len()), (0, 0.0, 14));
        assert_eq!(part.centroids(), vec![Vec3::new(0.5, 0.5, 0.5), Vec3::new(1.5, 1.5, 0.5)]);
    }
}
