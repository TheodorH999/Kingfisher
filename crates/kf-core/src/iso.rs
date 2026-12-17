//! The surface where a value, given at the points of a volume mesh, has one level (marching tetrahedra: the cells are cut
//! into tetrahedra, and the value varies linearly inside each).
use crate::volume::{Section, nodes_of, tets_of};
use crate::{Attribute, Volume};
use glam::Vec3;
use rustc_hash::FxHashMap;

/// The lowest and the highest value at the points of each cell (no number is left out; `[inf, -inf]` for a cell without a value).
/// Worked out on several threads: it is a pass over the whole mesh.
fn cell_ranges(vol: &Volume, values: &[f32]) -> Vec<[f32; 2]> {
    let n = vol.types.len();
    let starts = vol.cell_starts();
    let mut out = vec![[f32::INFINITY, f32::NEG_INFINITY]; n];
    let threads = std::thread::available_parallelism().map_or(1, |t| t.get()).clamp(1, 32);
    let per = n.div_ceil(threads).max(1);
    std::thread::scope(|scope| {
        for (chunk, first) in out.chunks_mut(per).zip((0..).step_by(per)) {
            let starts = &starts;
            scope.spawn(move || {
                for (k, slot) in chunk.iter_mut().enumerate() {
                    let c = first + k;
                    for &p in vol.nodes(starts[c], starts[c + 1] - starts[c]).as_deref().unwrap_or(&[]) {
                        let v = values.get(p as usize).copied().unwrap_or(f32::NAN);
                        if v.is_finite() {
                            *slot = [slot[0].min(v), slot[1].max(v)];
                        }
                    }
                }
            });
        }
    });
    out
}

impl Volume {
    /// The triangles where `values` (one per point) pass `level`, in the cells `keep` marks (all, if `None`). The data
    /// at the points is carried onto them, and the normals point towards higher values. Tetrahedra with a point
    /// whose value is no number are left out. Empty if the values do not fit the mesh.
    pub fn iso_surface(&self, values: &[f32], level: f32, keep: Option<&[bool]>) -> Section {
        self.iso_surface_with(values, level, keep, &[])
    }

    /// Like [`Volume::iso_surface`], and `extra` (more data at the points, such as cell data averaged to them) is carried
    /// onto the triangles too, after the mesh's own.
    pub fn iso_surface_with(&self, values: &[f32], level: f32, keep: Option<&[bool]>, extra: &[Attribute]) -> Section {
        if values.len() != self.positions.len() || !level.is_finite() {
            return Section::default();
        }
        self.iso_in(values, &cell_ranges(self, values), level, keep, extra)
    }

    /// The surfaces for several levels of the same values, one for each, in the order of `levels`. The work that does not
    /// depend on the level is done once, and the levels are worked out side by side.
    pub fn iso_surfaces(&self, values: &[f32], levels: &[f32], keep: Option<&[bool]>, extra: &[Attribute]) -> Vec<Section> {
        if values.len() != self.positions.len() {
            return levels.iter().map(|_| Section::default()).collect();
        }
        let ranges = cell_ranges(self, values);
        std::thread::scope(|scope| {
            let ranges = &ranges;
            let jobs: Vec<_> = levels.iter().map(|&level| scope.spawn(move || self.iso_in(values, ranges, level, keep, extra))).collect();
            jobs.into_iter().map(|j| j.join().unwrap_or_default()).collect()
        })
    }

    /// One level, given the range of values of every cell (a cell whose range does not reach the level has no surface in it).
    fn iso_in(&self, values: &[f32], ranges: &[[f32; 2]], level: f32, keep: Option<&[bool]>, extra: &[Attribute]) -> Section {
        let mut out = Section::default();
        if !level.is_finite() {
            return out;
        }
        // The vertex on the edge between two points, made once however many tetrahedra share the edge.
        // (About a vertex and two triangles for each cell the surface passes through.)
        let crossing = ranges.iter().filter(|r| r[1] > level && r[0] <= level).count();
        let mut on_edge: FxHashMap<(u32, u32), u32> = FxHashMap::with_capacity_and_hasher(crossing * 2, Default::default());
        let mut carried: Vec<Vec<f32>> = (0..self.point_attrs.len() + extra.len()).map(|_| Vec::with_capacity(crossing * 2)).collect();
        let mut normals: Vec<Vec3> = Vec::with_capacity(crossing * 2);
        out.positions.reserve(crossing * 2);
        out.indices.reserve(crossing * 6);
        let mut at = 0;
        for (cell, &ty) in self.types.iter().enumerate() {
            let n = nodes_of(ty).unwrap_or(0);
            let points = self.nodes(at, n);
            at += n;
            let Some(points) = points else { break };
            // (A tetrahedron has a surface in it if some value is above the level and some is not.)
            if ranges.get(cell).is_none_or(|r| !(r[1] > level && r[0] <= level)) || keep.is_some_and(|k| !k.get(cell).copied().unwrap_or(true)) {
                continue;
            }
            for local in tets_of(ty) {
                let corner = local.map(|l| points[l]);
                let value = corner.map(|p| values[p as usize]);
                if value.iter().any(|v| !v.is_finite()) {
                    continue;
                }
                let above = value.map(|v| v > level);
                let count = above.iter().filter(|a| **a).count();
                if count == 0 || count == 4 {
                    continue;
                }
                let place = corner.map(|p| self.positions[p as usize]);
                // The edges a surface crosses, as triangles: one point against three, or two against two.
                let mut vertex = |a: usize, b: usize| -> u32 {
                    // (A point that has the level itself is the vertex of all the edges that meet there.)
                    let (lo, hi) = (corner[a].min(corner[b]), corner[a].max(corner[b]));
                    let key = if values[lo as usize] == level {
                        (lo, lo)
                    } else if values[hi as usize] == level {
                        (hi, hi)
                    } else {
                        (lo, hi)
                    };
                    *on_edge.entry(key).or_insert_with(|| {
                        let (p, q) = (key.0 as usize, key.1 as usize);
                        let t = if p == q { 0.0 } else { (level - values[p]) / (values[q] - values[p]) };
                        let t = if t.is_finite() { t.clamp(0.0, 1.0) } else { 0.5 };
                        out.positions.push(self.positions[p].lerp(self.positions[q], t));
                        normals.push(Vec3::ZERO);
                        for (c, a) in carried.iter_mut().zip(self.point_attrs.iter().chain(extra)) {
                            c.push(a.values[p] + (a.values[q] - a.values[p]) * t);
                        }
                        out.positions.len() as u32 - 1
                    })
                };
                let lone = (0..4).find(|&i| above.iter().filter(|a| **a == above[i]).count() == 1);
                let mut tris = [[0u32; 3]; 2];
                let triangles = match (count, lone) {
                    (1 | 3, Some(a)) => {
                        let mut o = [0usize; 3];
                        for (slot, i) in o.iter_mut().zip((0..4).filter(|&i| i != a)) {
                            *slot = i;
                        }
                        tris[0] = [vertex(a, o[0]), vertex(a, o[1]), vertex(a, o[2])];
                        1
                    }
                    _ => {
                        let (mut up, mut down) = ([0usize; 2], [0usize; 2]);
                        for (slot, i) in up.iter_mut().zip((0..4).filter(|&i| above[i])) {
                            *slot = i;
                        }
                        for (slot, i) in down.iter_mut().zip((0..4).filter(|&i| !above[i])) {
                            *slot = i;
                        }
                        let (ac, ad, bd, bc) = (vertex(up[0], down[0]), vertex(up[0], down[1]), vertex(up[1], down[1]), vertex(up[1], down[0]));
                        tris = [[ac, ad, bd], [ac, bd, bc]];
                        2
                    }
                };
                // Which way the value grows in this tetrahedron.
                let (e1, e2, e3) = (place[1] - place[0], place[2] - place[0], place[3] - place[0]);
                let det = e1.dot(e2.cross(e3));
                if det.abs() < 1e-30 {
                    continue;
                }
                let gradient = (e2.cross(e3) * (value[1] - value[0]) + e3.cross(e1) * (value[2] - value[0]) + e1.cross(e2) * (value[3] - value[0])) / det;
                for [a, b, c] in tris.into_iter().take(triangles) {
                    let (pa, pb, pc) = (out.positions[a as usize], out.positions[b as usize], out.positions[c as usize]);
                    let normal = (pb - pa).cross(pc - pa);
                    if normal.length_squared() == 0.0 {
                        continue;
                    }
                    let tri = if normal.dot(gradient) >= 0.0 { [a, b, c] } else { [a, c, b] };
                    // (Larger triangles count for more where they meet.)
                    let weighted = if normal.dot(gradient) >= 0.0 { normal } else { -normal };
                    for v in tri {
                        normals[v as usize] += weighted;
                    }
                    out.indices.extend(tri);
                }
            }
        }
        // Vertices that no triangle came to use (it had no area) go.
        let mut used = vec![false; out.positions.len()];
        for &i in &out.indices {
            used[i as usize] = true;
        }
        let mut renumbered = vec![0u32; used.len()];
        let mut next = 0;
        for (r, u) in renumbered.iter_mut().zip(&used) {
            *r = next;
            next += *u as u32;
        }
        let keep_used = |v: Vec<f32>| -> Vec<f32> { v.into_iter().zip(&used).filter(|(_, u)| **u).map(|(x, _)| x).collect() };
        out.positions = std::mem::take(&mut out.positions).into_iter().zip(&used).filter(|(_, u)| **u).map(|(p, _)| p).collect();
        out.normals = normals.into_iter().zip(&used).filter(|(_, u)| **u).map(|(n, _)| n.try_normalize().unwrap_or(Vec3::Z)).collect();
        for i in &mut out.indices {
            *i = renumbered[*i as usize];
        }
        out.attrs = self.point_attrs.iter().chain(extra).zip(carried).map(|(a, v)| Attribute::new(a.name.clone(), keep_used(v))).collect();
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::volume::{HEX, TET};

    fn area(s: &Section) -> f32 {
        s.indices
            .as_chunks::<3>()
            .0
            .iter()
            .map(|t| (s.positions[t[1] as usize] - s.positions[t[0] as usize]).cross(s.positions[t[2] as usize] - s.positions[t[0] as usize]).length() * 0.5)
            .sum()
    }

    /// `n` x `n` x `n` cubes of side `h` around the origin.
    fn cubes(n: usize, h: f32) -> Volume {
        let p = n + 1;
        let at = |i: usize, j: usize, k: usize| (i + p * (j + p * k)) as u32;
        let positions = (0..p * p * p)
            .map(|q| (Vec3::new((q % p) as f32, (q / p % p) as f32, (q / (p * p)) as f32) - Vec3::splat(n as f32 / 2.0)) * h)
            .collect::<Vec<_>>()
            .into();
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
        Volume { positions, types: types.into(), conn: conn.into(), ..Default::default() }
    }

    #[test]
    fn a_level_in_a_linear_field_is_a_plane_facing_the_higher_values() {
        let mut v = cubes(3, 1.0);
        let x: Vec<f32> = v.positions.iter().map(|p| p.x).collect();
        v.point_attrs.push(Attribute::new("x", x.clone()));
        v.point_attrs.push(Attribute::new("y", v.positions.iter().map(|p| p.y).collect()));
        let s = v.iso_surface(&x, 0.25, None);
        assert!(!s.indices.is_empty());
        assert!(s.positions.iter().all(|p| (p.x - 0.25).abs() < 1e-5), "a plane");
        assert!((area(&s) - 9.0).abs() < 1e-3, "{}", area(&s));
        assert!(s.normals.iter().all(|n| (*n - Vec3::X).length() < 1e-4), "towards the higher values");
        // What the points carry goes along, in step with the vertices.
        assert_eq!(s.attrs[0].values.len(), s.positions.len());
        assert!(s.attrs[0].values.iter().all(|x| (x - 0.25).abs() < 1e-5));
        assert!(s.attrs[1].values.iter().zip(&s.positions).all(|(y, p)| (y - p.y).abs() < 1e-5));
        // Outside the range of the values, nothing; with cells left out, only theirs.
        assert!(v.iso_surface(&x, 5.0, None).indices.is_empty());
        let mut keep = vec![false; v.cell_count()];
        keep[0] = true;
        assert!(v.iso_surface(&x, -2.0, Some(&keep)).indices.is_empty(), "below all of it");
        assert!((area(&v.iso_surface(&x, -1.0, Some(&keep))) - 1.0).abs() < 1e-3, "and in the middle of it the face is one by one");
    }

    #[test]
    fn a_sphere_is_a_surface_of_the_right_size_and_tight() {
        let v = cubes(24, 0.1);
        let r: Vec<f32> = v.positions.iter().map(|p| p.length()).collect();
        let s = v.iso_surface(&r, 1.0, None);
        assert!(s.positions.iter().all(|p| (p.length() - 1.0).abs() < 0.02));
        let expected = 4.0 * std::f32::consts::PI;
        assert!((area(&s) - expected).abs() / expected < 0.03, "{} against {expected}", area(&s));
        // A closed surface has about half as many vertices as triangles: they are shared along the edges.
        let triangles = s.indices.len() / 3;
        assert!((s.positions.len() * 2).abs_diff(triangles) * 50 < triangles, "{} vertices, {triangles} triangles", s.positions.len());
        // The normals point out, where the radius grows.
        assert!(s.normals.iter().zip(&s.positions).all(|(n, p)| n.dot(p.normalize()) > 0.9));
    }

    #[test]
    fn several_levels_at_once_are_the_same_surfaces_as_one_at_a_time() {
        let v = cubes(10, 0.1);
        let mut r: Vec<f32> = v.positions.iter().map(|p| p.length()).collect();
        r[7] = f32::NAN;
        let extra = [Attribute::new("x", v.positions.iter().map(|p| p.x).collect())];
        let levels = [0.4, 0.8, 1.0, 5.0];
        let keep: Vec<bool> = (0..v.types.len()).map(|c| c % 3 != 0).collect();
        for keep in [None, Some(&keep[..])] {
            let together = v.iso_surfaces(&r, &levels, keep, &extra);
            assert_eq!(together.len(), levels.len());
            for (s, l) in together.iter().zip(levels) {
                let alone = v.iso_surface_with(&r, l, keep, &extra);
                assert_eq!((&s.positions, &s.indices, &s.normals), (&alone.positions, &alone.indices, &alone.normals), "level {l}");
                assert_eq!(s.attrs.iter().map(|a| &a.values).collect::<Vec<_>>(), alone.attrs.iter().map(|a| &a.values).collect::<Vec<_>>());
            }
            assert!(together[3].indices.is_empty(), "a level above everything");
            assert!(!together[0].indices.is_empty());
        }
    }

    #[test]
    fn a_tetrahedron_gives_a_triangle_or_a_quad_and_bad_values_nothing() {
        let v = Volume {
            positions: vec![Vec3::ZERO, Vec3::X, Vec3::Y, Vec3::Z].into(),
            types: vec![TET].into(),
            conn: vec![0, 1, 2, 3].into(),
            ..Default::default()
        };
        assert_eq!(v.iso_surface(&[0.0, 1.0, 1.0, 1.0], 0.5, None).indices.len(), 3, "one point against three");
        assert_eq!(v.iso_surface(&[0.0, 0.0, 1.0, 1.0], 0.5, None).indices.len(), 6, "two against two");
        assert!(v.iso_surface(&[0.0, f32::NAN, 1.0, 1.0], 0.5, None).indices.is_empty());
        assert!(v.iso_surface(&[0.0, 1.0], 0.5, None).indices.is_empty(), "values that do not fit");
        assert!(v.iso_surface(&[0.0; 4], 0.5, None).indices.is_empty());
    }
}
