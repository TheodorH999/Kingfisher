//! The cells inside a volume mesh, kept next to its outer surface so that a clip plane can show
//! the cross-section (the "cap") instead of an empty shell.
use crate::{Attribute, Edge, TriMesh, add_vector_magnitudes, build_edges};
use glam::Vec3;
use rustc_hash::{FxHashMap, FxHashSet};
use std::sync::Arc;

/// Cell types of the volume cells (the VTK numbers).
pub const TET: u8 = 10;
pub const VOXEL: u8 = 11;
pub const HEX: u8 = 12;
pub const WEDGE: u8 = 13;
pub const PYRAMID: u8 = 14;

/// Number of points of a volume cell type.
pub fn nodes_of(ty: u8) -> Option<usize> {
    Some(match ty {
        TET => 4,
        VOXEL | HEX => 8,
        WEDGE => 6,
        PYRAMID => 5,
        _ => return None,
    })
}

/// The faces of each cell type as local node indices.
pub fn faces_of(ty: u8) -> &'static [&'static [usize]] {
    match ty {
        TET => &[&[0, 1, 3], &[1, 2, 3], &[2, 0, 3], &[0, 2, 1]],
        HEX | VOXEL => &[&[0, 4, 7, 3], &[1, 2, 6, 5], &[0, 1, 5, 4], &[3, 7, 6, 2], &[0, 3, 2, 1], &[4, 5, 6, 7]],
        WEDGE => &[&[0, 2, 1], &[3, 4, 5], &[0, 1, 4, 3], &[1, 2, 5, 4], &[2, 0, 3, 5]],
        PYRAMID => &[&[0, 3, 2, 1], &[0, 1, 4], &[1, 2, 4], &[2, 3, 4], &[3, 0, 4]],
        _ => &[],
    }
}

/// Tetrahedra (local node indices) that fill a cell of each type.
pub fn tets_of(ty: u8) -> &'static [[usize; 4]] {
    match ty {
        TET => &[[0, 1, 2, 3]],
        HEX => &[[0, 1, 2, 6], [0, 2, 3, 6], [0, 3, 7, 6], [0, 7, 4, 6], [0, 4, 5, 6], [0, 5, 1, 6]],
        WEDGE => &[[0, 1, 2, 3], [1, 2, 3, 4], [2, 3, 4, 5]],
        PYRAMID => &[[0, 1, 2, 4], [0, 2, 3, 4]],
        _ => &[],
    }
}

/// Volume cells with their data. Voxels are stored as hexahedra.
#[derive(Default, Clone)]
pub struct Volume {
    /// (The mesh, that is the points and the cells, is shared by the frames of a sequence whose mesh stays as it is;
    /// to change one of them, use `Arc::make_mut`.)
    pub positions: Arc<Vec<Vec3>>,
    /// Type of each cell (`TET`, `HEX`, `WEDGE` or `PYRAMID`).
    pub types: Arc<Vec<u8>>,
    /// The points of all cells one after the other (`nodes_of(type)` each). Empty for a grid (see `grid`).
    pub conn: Arc<Vec<u32>>,
    /// Set for a structured grid: the number of points along each axis (the points are `i + nx * (j + ny * k)`, the
    /// first axis running fastest). Its cells are all hexahedra and follow from this, so `conn` stays empty: a grid of
    /// ten million cells would otherwise hold 320 MB of numbers that say what the dimensions already do.
    pub grid: Option<[u32; 3]>,
    /// Data at the points.
    pub point_attrs: Vec<Attribute>,
    /// Data on the cells (one value per entry of `types`).
    pub cell_attrs: Vec<Attribute>,
}

/// The cross-section of a volume: triangles with a normal and attribute values per vertex.
#[derive(Default)]
pub struct Section {
    pub positions: Vec<Vec3>,
    pub normals: Vec<Vec3>,
    pub indices: Vec<u32>,
    pub attrs: Vec<Attribute>,
    /// The lines in which the cut face crosses the faces of the cells: the outline of each cut cell, without
    /// the lines inside it that come from cutting it up.
    pub edges: Vec<Edge>,
    /// The vertices where the plane crosses an edge of a cell (or meets a point of one). The others come from
    /// cutting the cells up into tetrahedra and lie within their faces or inside them.
    pub on_cell_edges: Vec<u32>,
}

/// The edges of a mesh whose faces are polygons split into triangles: those of the triangles without the
/// diagonals of the split. Vertex `v` is a copy of the point `point_of[v]` (copies count as one, so that the
/// faces on both sides of an edge know of each other); `diagonals` are pairs of points, the smaller first.
pub fn polygon_edges(indices: &[u32], point_of: &[u32], diagonals: &FxHashSet<(u32, u32)>) -> Vec<Edge> {
    let by_point: Vec<u32> = indices.iter().map(|&v| point_of[v as usize]).collect();
    let mut edges = build_edges(&by_point);
    edges.retain(|e| !diagonals.contains(&(e[0], e[1])));
    // Back from points to vertices: those the edge's first triangle uses.
    for e in &mut edges {
        let t = 3 * e[2] as usize;
        for end in e.iter_mut().take(2) {
            if let Some(k) = (t..t + 3).find(|&k| by_point[k] == *end) {
                *end = indices[k];
            }
        }
    }
    edges
}

/// A corner of a cut face: where it is, as weights of the four points of its tetrahedron.
type Corner = [f32; 4];

/// The points of one cell: borrowed from `conn`, or worked out for a grid.
pub enum Nodes<'a> {
    Listed(&'a [u32]),
    Grid([u32; 8]),
}

impl std::ops::Deref for Nodes<'_> {
    type Target = [u32];
    fn deref(&self) -> &[u32] {
        match self {
            Nodes::Listed(s) => s,
            Nodes::Grid(a) => a,
        }
    }
}

impl<'a> IntoIterator for &'a Nodes<'_> {
    type Item = &'a u32;
    type IntoIter = std::slice::Iter<'a, u32>;
    fn into_iter(self) -> Self::IntoIter {
        (**self).iter()
    }
}

/// The eight points of cell `c` of a grid with `dims` points, in the order of a hexahedron.
pub fn grid_cell(dims: [u32; 3], c: usize) -> [u32; 8] {
    let (nx, ny) = (dims[0] as usize, dims[1] as usize);
    let (cx, cy) = ((nx - 1).max(1), (ny - 1).max(1));
    let (i, j, k) = (c % cx, (c / cx) % cy, c / (cx * cy));
    let at = |i: usize, j: usize, k: usize| (i + nx * (j + ny * k)) as u32;
    [at(i, j, k), at(i + 1, j, k), at(i + 1, j + 1, k), at(i, j + 1, k), at(i, j, k + 1), at(i + 1, j, k + 1), at(i + 1, j + 1, k + 1), at(i, j + 1, k + 1)]
}

/// For each face of a hexahedron (in the order of [`faces_of`]): the axis it is across and whether it is on the high side.
pub(crate) fn grid_faces() -> Vec<(usize, bool)> {
    // A corner's bits: x is 1 for corners 1, 2, 5, 6; y for 2, 3, 6, 7; z for 4 to 7.
    let bit = |corner: usize, axis: usize| match axis {
        0 => matches!(corner, 1 | 2 | 5 | 6),
        1 => matches!(corner, 2 | 3 | 6 | 7),
        _ => corner >= 4,
    };
    faces_of(HEX)
        .iter()
        .map(|f| {
            let axis = (0..3).find(|&a| f.iter().all(|&c| bit(c, a) == bit(f[0], a))).expect("a face of a hexahedron is flat on an axis");
            (axis, bit(f[0], axis))
        })
        .collect()
}

/// The cell of a grid with `dims` points that shares a face (as `grid_faces` tells it) with cell `c`, if there is one.
pub(crate) fn grid_across(dims: [u32; 3], c: usize, (axis, up): (usize, bool)) -> Option<usize> {
    let counts = dims.map(|d| (d as usize - 1).max(1));
    let stride = [1, counts[0], counts[0] * counts[1]][axis];
    let at = [c % counts[0], (c / counts[0]) % counts[1], c / (counts[0] * counts[1])][axis];
    if up { (at + 1 < counts[axis]).then(|| c + stride) } else { (at > 0).then(|| c - stride) }
}

impl Volume {
    /// The `n` points that start at `at` in the list of all cells' points (what `conn[at..at + n]` is for a mesh of
    /// listed cells; for a grid, `at` is 8 times the cell). `None` if there are not that many.
    pub fn nodes(&self, at: usize, n: usize) -> Option<Nodes<'_>> {
        match self.grid {
            None => self.conn.get(at..at.checked_add(n)?).map(Nodes::Listed),
            Some(d) => (n == 8 && at.is_multiple_of(8) && at / 8 < self.types.len()).then(|| Nodes::Grid(grid_cell(d, at / 8))),
        }
    }

    /// Like [`Volume::nodes`], for cells known to be there.
    pub fn nodes_at(&self, at: usize, n: usize) -> Nodes<'_> {
        self.nodes(at, n).expect("the cell is in the volume")
    }

    /// How many numbers the points of all cells make.
    pub fn conn_len(&self) -> usize {
        if self.grid.is_some() { self.types.len() * 8 } else { self.conn.len() }
    }

    /// About how much memory the cells and their data take.
    pub fn byte_size(&self) -> usize {
        self.positions.len() * std::mem::size_of::<Vec3>() + self.types.len() + self.conn.len() * 4 + self.attrs_byte_size()
    }

    /// The part of [`Volume::byte_size`] that frames of one mesh do not share: the data.
    pub fn attrs_byte_size(&self) -> usize {
        self.point_attrs.iter().chain(&self.cell_attrs).map(|a| a.values.len() * 4).sum::<usize>()
    }

    pub fn cell_count(&self) -> usize {
        self.types.len()
    }

    /// The type and the points of cell `i`.
    pub fn cell(&self, i: usize) -> Option<(u8, Nodes<'_>)> {
        let ty = *self.types.get(i)?;
        let at: usize = if self.grid.is_some() { i * 8 } else { self.types[..i].iter().map(|&t| nodes_of(t).unwrap_or(0)).sum() };
        Some((ty, self.nodes(at, nodes_of(ty)?)?))
    }

    /// Whether every cell is a tetrahedron.
    pub fn is_tetrahedral(&self) -> bool {
        self.types.iter().all(|&t| t == TET)
    }

    /// Which cells have a value of the attribute `name` inside `lo..=hi`: for data on the cells, the
    /// cell's value, for data at the points, the values at all of its points. With `invert`, the other cells (so a
    /// cell with only some of its points inside is kept). `None` if there is no such attribute.
    pub fn cell_mask(&self, name: &str, lo: f32, hi: f32, invert: bool) -> Option<Vec<bool>> {
        let inside = |v: f32| v >= lo && v <= hi;
        if let Some(a) = self.cell_attrs.iter().find(|a| a.name == name) {
            return Some(a.values.iter().map(|&v| inside(v) != invert).collect());
        }
        let a = self.point_attrs.iter().find(|a| a.name == name)?;
        let mut at = 0;
        Some(
            self.types
                .iter()
                .map(|&ty| {
                    let n = nodes_of(ty).unwrap_or(0);
                    let ok = self.nodes_at(at, n).iter().all(|&p| inside(a.values[p as usize])) != invert;
                    at += n;
                    ok
                })
                .collect(),
        )
    }

    /// The cells a crinkle clip keeps: those with a point on the kept side of every plane, whole.
    pub fn crinkle_mask(&self, planes: &[[f32; 4]]) -> Vec<bool> {
        let mut keep = vec![true; self.cell_count()];
        for pl in planes {
            let n = Vec3::new(pl[0], pl[1], pl[2]);
            let inside: Vec<bool> = self.positions.iter().map(|&p| n.dot(p) + pl[3] >= 0.0).collect();
            let mut at = 0;
            for (c, &ty) in self.types.iter().enumerate() {
                let count = nodes_of(ty).unwrap_or(0);
                if !self.nodes_at(at, count).iter().any(|&p| inside[p as usize]) {
                    keep[c] = false;
                }
                at += count;
            }
        }
        keep
    }

    /// The faces of the kept cells of a grid that have no kept cell on the other side, as (cell, face).
    fn grid_outer(&self, dims: [u32; 3], keep: Option<&[bool]>) -> Vec<(u32, u8)> {
        let faces = grid_faces();
        let kept = |c: usize| keep.is_none_or(|k| k[c]);
        crate::par::ranges(self.types.len(), |r| {
            let mut out = vec![];
            for c in r.filter(|&c| kept(c)) {
                for (slot, &face) in faces.iter().enumerate() {
                    if grid_across(dims, c, face).is_none_or(|n| !kept(n)) {
                        out.push((c as u32, slot as u8));
                    }
                }
            }
            out
        })
    }

    /// The faces of the kept cells that only one of them has, as (cell, face), found by matching the faces.
    fn listed_outer(&self, keep: Option<&[bool]>) -> Vec<(u32, u8)> {
        let starts = self.cell_starts();
        // Each thread matches the faces of one part of the hash values: the threads that make the faces put each in the
        // list of its part, and a part's thread then goes over those lists.
        let threads = if self.types.len() < 20_000 { 1 } else { std::thread::available_parallelism().map_or(1, |t| t.get()).clamp(1, 16) };
        let part =
            |key: &[u32; 4]| (key.iter().fold(0u64, |h, &v| (h.rotate_left(5) ^ u64::from(v)).wrapping_mul(0x9E37_79B9_7F4A_7C15)) >> 40) as usize % threads;
        type Face = ([u32; 4], u32, u8);
        let made: Vec<Vec<Vec<Face>>> = crate::par::ranges(self.types.len(), |r| {
            let mut lists: Vec<Vec<Face>> = vec![vec![]; threads];
            for c in r {
                let ty = self.types[c];
                let n = nodes_of(ty).unwrap_or(0);
                if keep.is_some_and(|k| !k[c]) {
                    continue;
                }
                let cell = self.nodes_at(starts[c], n);
                for (slot, f) in faces_of(ty).iter().enumerate() {
                    let mut key = [u32::MAX; 4];
                    for (k, &i) in f.iter().enumerate() {
                        key[k] = cell[i];
                    }
                    key[..f.len()].sort_unstable();
                    lists[part(&key)].push((key, c as u32, slot as u8));
                }
            }
            vec![lists]
        });
        let find = |t: usize| -> Vec<(u32, u8)> {
            let mut open: FxHashMap<[u32; 4], (u32, u8)> = FxHashMap::default();
            for lists in &made {
                for (key, c, slot) in &lists[t] {
                    if open.remove(key).is_none() {
                        open.insert(*key, (*c, *slot));
                    }
                }
            }
            open.into_values().collect()
        };
        if threads == 1 {
            return find(0);
        }
        let find = &find;
        std::thread::scope(|scope| {
            let parts: Vec<_> = (0..threads).map(|t| scope.spawn(move || find(t))).collect();
            parts.into_iter().flat_map(|p| p.join().expect("a worker thread")).collect()
        })
    }

    /// The outer surface of the (kept) cells: the faces that only one of them has. Points are shared
    /// between faces whose cells have the same cell data, so that colouring by cell data keeps its edges.
    pub fn surface(&self, keep: Option<&[bool]>) -> TriMesh {
        self.surface_of(&self.outer_faces(keep))
    }

    /// The faces of the (kept) cells that only one of them has, as (cell, face of the cell), in order. They depend on the
    /// points' numbers and the cells, not on the data, so they can be kept for a frame that has the same cells and keeps
    /// the same of them (see [`Volume::surface_of`]).
    pub fn outer_faces(&self, keep: Option<&[bool]>) -> Vec<(u32, u8)> {
        let mut outer = match self.grid {
            Some(dims) => self.grid_outer(dims, keep),
            None => self.listed_outer(keep),
        };
        outer.sort_unstable();
        outer
    }

    /// The surface made of these outer faces (from [`Volume::outer_faces`], of a mesh with the same cells).
    pub fn surface_of(&self, outer: &[(u32, u8)]) -> TriMesh {
        let class: Vec<u64> = crate::par::ranges(self.cell_count(), |r| {
            r.map(|c| self.cell_attrs.iter().fold(0u64, |h, a| (h.rotate_left(7) ^ a.values[c].to_bits() as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15))).collect()
        });
        let starts = if self.grid.is_some() { vec![] } else { self.cell_starts() };
        let start = |c: usize| if self.grid.is_some() { c * 8 } else { starts[c] };
        let mut remap: FxHashMap<(u32, u64), u32> = FxHashMap::default();
        let mut origin: Vec<(u32, u32)> = vec![];
        let mut indices = vec![];
        let mut diagonals = FxHashSet::default();
        for &(c, slot) in outer {
            let c = c as usize;
            let ty = self.types[c];
            let cell = self.nodes_at(start(c), nodes_of(ty).unwrap_or(0));
            let mut f: Vec<u32> = faces_of(ty)[slot as usize].iter().map(|&i| cell[i]).collect();
            // Make the face point out of its cell.
            let at = |k: &[u32]| k.iter().map(|&p| self.positions[p as usize]).sum::<Vec3>() / k.len() as f32;
            let (p0, p1, p2) = (self.positions[f[0] as usize], self.positions[f[1] as usize], self.positions[f[2] as usize]);
            if (p1 - p0).cross(p2 - p0).dot(at(&f) - at(&cell)) < 0.0 {
                f.reverse();
            }
            for i in 2..f.len() - 1 {
                diagonals.insert((f[0].min(f[i]), f[0].max(f[i])));
            }
            for i in 1..f.len() - 1 {
                for k in [f[0], f[i], f[i + 1]] {
                    indices.push(*remap.entry((k, class[c])).or_insert_with(|| {
                        origin.push((k, c as u32));
                        origin.len() as u32 - 1
                    }));
                }
            }
        }
        let mut attrs: Vec<Attribute> =
            self.point_attrs.iter().map(|a| Attribute::new(a.name.clone(), origin.iter().map(|&(p, _)| a.values[p as usize]).collect())).collect();
        attrs.extend(self.cell_attrs.iter().map(|a| Attribute::new(a.name.clone(), origin.iter().map(|&(_, c)| a.values[c as usize]).collect())));
        add_vector_magnitudes(&mut attrs);
        let point_of: Vec<u32> = origin.iter().map(|&(p, _)| p).collect();
        let edges = polygon_edges(&indices, &point_of, &diagonals);
        let mut mesh = TriMesh { positions: origin.iter().map(|&(p, _)| self.positions[p as usize]).collect(), indices, attrs, edges, ..Default::default() };
        mesh.compute_normals();
        mesh
    }

    /// Where each plane (`[a, b, c, d]`, keeping `a*x + b*y + c*z + d >= 0`) cuts the volume, limited
    /// to the part that every other plane keeps. Values are interpolated linearly inside a cell.
    pub fn section(&self, planes: &[[f32; 4]], keep: Option<&[bool]>) -> Section {
        self.cut(planes, &[], true, keep)
    }

    /// Where the `cuts` planes cut the volume, limited to what every plane in `limits` keeps; the cut
    /// planes do not limit each other (a slice, not a clip).
    pub fn slice(&self, cuts: &[[f32; 4]], limits: &[[f32; 4]], keep: Option<&[bool]>) -> Section {
        self.cut(cuts, limits, false, keep)
    }

    /// Where the points of each cell start in `conn`, and (as the last) where they end. A cell of a type that is not known has none.
    pub(crate) fn cell_starts(&self) -> Vec<usize> {
        let mut starts = Vec::with_capacity(self.types.len() + 1);
        let mut at = 0;
        for &t in self.types.iter() {
            starts.push(at);
            at += nodes_of(t).unwrap_or(0);
        }
        starts.push(at);
        starts
    }

    fn cut(&self, planes: &[[f32; 4]], limits: &[[f32; 4]], mutual: bool, keep: Option<&[bool]>) -> Section {
        let na = self.point_attrs.len();
        let mut cols: Vec<Vec<f32>> = vec![vec![]; na + self.cell_attrs.len()];
        let mut out = Section::default();
        // A plane that runs exactly through grid points would cut nothing (every cell touches it from
        // one side). Moving it a hair into the kept side cuts the cells there, once.
        let (lo, hi) = self.positions.iter().fold((Vec3::splat(f32::MAX), Vec3::splat(f32::MIN)), |(l, h), p| (l.min(*p), h.max(*p)));
        let eps = if lo.x <= hi.x { (hi - lo).length() * 1e-5 } else { 0.0 };
        for (pi, plane) in planes.iter().enumerate() {
            let n = Vec3::new(plane[0], plane[1], plane[2]);
            let dist = |p: Vec3| n.dot(p) + plane[3];
            let others: Vec<[f32; 4]> = planes.iter().enumerate().filter(|(i, _)| mutual && *i != pi).map(|(_, p)| *p).chain(limits.iter().copied()).collect();
            let s: Vec<f32> = crate::par::ranges(self.positions.len(), |r| self.positions[r].iter().map(|&p| dist(p) - eps).collect());
            // The cells the plane goes through, found on all threads; the cutting itself is in order, on this one.
            let crossing: Vec<u32> = crate::par::ranges(self.types.len(), |r| {
                let mut found = vec![];
                let mut at = if self.grid.is_some() { r.start * 8 } else { self.types[..r.start].iter().map(|&t| nodes_of(t).unwrap_or(0)).sum() };
                for ci in r {
                    let Some(count) = nodes_of(self.types[ci]) else { continue };
                    let cell = self.nodes_at(at, count);
                    at += count;
                    if keep.is_some_and(|k| !k[ci]) {
                        continue;
                    }
                    let (mut lo, mut hi) = (f32::INFINITY, f32::NEG_INFINITY);
                    for &p in cell.iter() {
                        lo = lo.min(s[p as usize]);
                        hi = hi.max(s[p as usize]);
                    }
                    if lo < 0.0 && hi > 0.0 {
                        found.push(ci as u32);
                    }
                }
                found
            });
            let starts = (!crossing.is_empty()).then(|| self.cell_starts());
            for ci in crossing.into_iter().map(|c| c as usize) {
                let ty = self.types[ci];
                let count = nodes_of(ty).unwrap_or(0);
                let cell = self.nodes_at(starts.as_ref().map_or(0, |st| st[ci]), count);
                for tet in tets_of(ty) {
                    let nodes = tet.map(|i| cell[i] as usize);
                    let Some(mut poly) = cut_tet(nodes.map(|p| s[p])) else { continue };
                    let pos = |w: &Corner| (0..4).fold(Vec3::ZERO, |a, k| a + self.positions[nodes[k]] * w[k]);
                    for o in &others {
                        let on = Vec3::new(o[0], o[1], o[2]);
                        poly = clip_polygon(&poly, &|w| on.dot(pos(w)) + o[3]);
                        if poly.len() < 3 {
                            break;
                        }
                    }
                    if poly.len() < 3 {
                        continue;
                    }
                    // Triangles of the polygon, facing away from the side that is kept.
                    let base = out.positions.len() as u32;
                    for w in &poly {
                        let used: Vec<usize> = (0..4).filter(|&k| w[k] > 0.0).map(|k| tet[k]).collect();
                        let on_edge = match used[..] {
                            [_] => true,
                            [a, b] => faces_of(ty)
                                .iter()
                                .any(|f| (0..f.len()).any(|i| [f[i], f[(i + 1) % f.len()]] == [a, b] || [f[i], f[(i + 1) % f.len()]] == [b, a])),
                            _ => false,
                        };
                        if on_edge {
                            out.on_cell_edges.push(out.positions.len() as u32);
                        }
                        out.positions.push(pos(w));
                        out.normals.push(-n.normalize_or_zero());
                        for (k, a) in self.point_attrs.iter().enumerate() {
                            cols[k].push((0..4).map(|j| a.values[nodes[j]] * w[j]).sum());
                        }
                        for (k, a) in self.cell_attrs.iter().enumerate() {
                            cols[na + k].push(a.values[ci]);
                        }
                    }
                    // Its edges on the faces of the cell: those whose ends lie between corners of one face.
                    let (first, n_corners) = ((out.indices.len() / 3) as u32, poly.len() as u32);
                    for i in 0..n_corners {
                        let next = (i + 1) % n_corners;
                        let (a, b) = (&poly[i as usize], &poly[next as usize]);
                        let used = |k: &usize| a[*k] > 0.0 || b[*k] > 0.0;
                        if faces_of(ty).iter().any(|f| (0..4).filter(used).all(|k| f.contains(&tet[k]))) {
                            // (Both triangles of the record are the one it borders: never a crease.)
                            let t = first + i.saturating_sub(1).min(n_corners - 3);
                            out.edges.push([base + i, base + next, t, t]);
                        }
                    }
                    for i in 1..poly.len() as u32 - 1 {
                        let t = [base, base + i, base + i + 1];
                        let p = |k: u32| out.positions[k as usize];
                        let facing = (p(t[1]) - p(t[0])).cross(p(t[2]) - p(t[0])).dot(n);
                        out.indices.extend(if facing > 0.0 { [t[0], t[2], t[1]] } else { t });
                    }
                }
            }
        }
        out.attrs = self.point_attrs.iter().chain(&self.cell_attrs).zip(cols).map(|(a, v)| Attribute::new(a.name.clone(), v)).collect();
        add_vector_magnitudes(&mut out.attrs);
        out
    }
}

/// The face where the plane through `s = 0` cuts a tetrahedron whose points have signed distances
/// `s` (positive: kept): three or four corners in order, or `None` if it does not reach inside.
fn cut_tet(s: [f32; 4]) -> Option<Vec<Corner>> {
    let (pos, neg): (Vec<usize>, Vec<usize>) = (0..4).partition(|&i| s[i] > 0.0);
    let corner = |a: usize, b: usize| -> Corner {
        // From the kept point `a` toward the other point `b`, where the distance is zero.
        let t = s[a] / (s[a] - s[b]);
        let mut w = [0.0; 4];
        w[a] = 1.0 - t;
        w[b] = t;
        w
    };
    Some(match (pos.len(), neg.len()) {
        (1, 3) => neg.iter().map(|&b| corner(pos[0], b)).collect(),
        (3, 1) => pos.iter().map(|&a| corner(a, neg[0])).collect(),
        (2, 2) => vec![corner(pos[0], neg[0]), corner(pos[0], neg[1]), corner(pos[1], neg[1]), corner(pos[1], neg[0])],
        _ => return None,
    })
}

/// Keep the part of a convex polygon where `dist >= 0`.
fn clip_polygon(poly: &[Corner], dist: &dyn Fn(&Corner) -> f32) -> Vec<Corner> {
    let mut out = vec![];
    for i in 0..poly.len() {
        let (a, b) = (&poly[i], &poly[(i + 1) % poly.len()]);
        let (da, db) = (dist(a), dist(b));
        if da >= 0.0 {
            out.push(*a);
        }
        if (da >= 0.0) != (db >= 0.0) {
            let t = da / (da - db);
            out.push(std::array::from_fn(|k| a[k] + (b[k] - a[k]) * t));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A unit cube as one hexahedron, with `x` at the points and the cell number as cell data.
    fn cube() -> Volume {
        let positions: Vec<Vec3> = [[0, 0, 0], [1, 0, 0], [1, 1, 0], [0, 1, 0], [0, 0, 1], [1, 0, 1], [1, 1, 1], [0, 1, 1]]
            .iter()
            .map(|p| Vec3::new(p[0] as f32, p[1] as f32, p[2] as f32))
            .collect();
        Volume {
            grid: None,
            point_attrs: vec![Attribute::new("x", positions.iter().map(|p| p.x).collect())],
            cell_attrs: vec![Attribute::new("id", vec![5.0])],
            positions: positions.into(),
            types: vec![HEX].into(),
            conn: (0..8).collect::<Vec<u32>>().into(),
        }
    }

    fn area(s: &Section) -> f32 {
        s.indices
            .as_chunks::<3>()
            .0
            .iter()
            .map(|t| {
                let p = |i: u32| s.positions[i as usize];
                (p(t[1]) - p(t[0])).cross(p(t[2]) - p(t[0])).length() * 0.5
            })
            .sum()
    }

    #[test]
    fn a_plane_through_a_cube_cuts_a_square_with_interpolated_values() {
        // Keep z >= 0.5: the cut is the unit square at z = 0.5.
        let s = cube().section(&[[0.0, 0.0, 1.0, -0.5]], None);
        assert!((area(&s) - 1.0).abs() < 1e-3, "area {}", area(&s));
        assert!(s.positions.iter().all(|p| (p.z - 0.5).abs() < 1e-4));
        let x = s.attrs.iter().find(|a| a.name == "x").unwrap();
        for (p, v) in s.positions.iter().zip(&x.values) {
            assert!((p.x - v).abs() < 1e-4, "x is interpolated");
        }
        assert!(s.attrs.iter().find(|a| a.name == "id").unwrap().values.iter().all(|&v| v == 5.0));
        // The cap faces the removed side: down, away from the kept z >= 0.5.
        assert!(s.normals.iter().all(|n| n.z < -0.99));
        for t in s.indices.as_chunks::<3>().0 {
            let p = |i: u32| s.positions[i as usize];
            assert!((p(t[1]) - p(t[0])).cross(p(t[2]) - p(t[0])).z < 0.0, "winding agrees with the normal");
        }
    }

    #[test]
    fn the_edges_of_surface_and_cut_face_outline_the_cells_not_their_triangles() {
        let cube = cube();
        let surface = cube.surface(None);
        assert_eq!(surface.edges.len(), 12, "the edges of the cube, no diagonals of its faces");
        assert!(surface.edges.iter().all(|e| e[3] != crate::EDGE_BOUNDARY), "each knows both faces");
        let along_one_axis = |a: Vec3, b: Vec3| (b - a).abs().to_array().iter().filter(|d| **d > 1e-4).count() == 1;
        assert!(surface.edges.iter().all(|e| along_one_axis(surface.positions[e[0] as usize], surface.positions[e[1] as usize])));
        // Copies of a point (cells with different data) are one point to the edges.
        let positions: Vec<Vec3> = (0..3).flat_map(|x| [[0, 0], [1, 0], [1, 1], [0, 1]].map(|p| Vec3::new(x as f32, p[0] as f32, p[1] as f32))).collect();
        let two = Volume {
            grid: None,
            cell_attrs: vec![Attribute::new("id", vec![0.0, 1.0])],
            positions: positions.into(),
            types: vec![HEX; 2].into(),
            conn: vec![0, 1, 2, 3, 4, 5, 6, 7, 4, 5, 6, 7, 8, 9, 10, 11].into(),
            point_attrs: vec![],
        };
        let surface = two.surface(None);
        assert_eq!(surface.edges.len(), 20);
        assert!(surface.edges.iter().all(|e| e[3] != crate::EDGE_BOUNDARY));
        // The cut face at z = 0.5 is the square where the plane crosses the four side faces: all its lines lie
        // on the rim of that square, none runs across it, and together they go once round.
        let s = cube.section(&[[0.0, 0.0, 1.0, -0.5]], None);
        let rim = |p: Vec3, q: Vec3| [(p.x, q.x), (p.y, q.y)].iter().any(|(a, b)| (a - b).abs() < 1e-3 && (a.abs() < 1e-3 || (a - 1.0).abs() < 1e-3));
        let ends: Vec<(Vec3, Vec3)> = s.edges.iter().map(|e| (s.positions[e[0] as usize], s.positions[e[1] as usize])).collect();
        assert!(ends.iter().all(|(p, q)| rim(*p, *q)), "{ends:?}");
        let length: f32 = ends.iter().map(|(p, q)| p.distance(*q)).sum();
        assert!((length - 4.0).abs() < 1e-2, "{length}");
        assert!(s.edges.iter().all(|e| (e[2] as usize) < s.indices.len() / 3));
        // Of the places in the face, those on edges of the cube are its four corners (not where the plane
        // crosses the diagonals the cube is cut up along).
        let mut places: Vec<[i32; 2]> = s.on_cell_edges.iter().map(|&i| s.positions[i as usize]).map(|p| [p.x.round() as i32, p.y.round() as i32]).collect();
        assert!(s.on_cell_edges.iter().map(|&i| s.positions[i as usize]).all(|p| (p.x - p.x.round()).abs() < 1e-3 && (p.y - p.y.round()).abs() < 1e-3));
        places.sort_unstable();
        places.dedup();
        assert_eq!(places, [[0, 0], [0, 1], [1, 0], [1, 1]]);
    }

    #[test]
    fn a_slanted_plane_and_a_second_plane_that_trims_it() {
        let diag = 1.0 / 2f32.sqrt();
        // x + z >= 1 cuts a square of area sqrt(2); also keeping x <= 0.5 leaves half of it.
        let one = cube().section(&[[diag, 0.0, diag, -diag]], None);
        assert!((area(&one) - 2f32.sqrt()).abs() < 1e-4, "area {}", area(&one));
        let two = cube().section(&[[diag, 0.0, diag, -diag], [-1.0, 0.0, 0.0, 0.5]], None);
        // The first plane's cap is trimmed to half (sqrt(2) / 2); the second plane's own cap, the
        // square x = 0.5, is trimmed by the first plane to its upper half (0.5).
        let total = area(&two);
        assert!((total - (2f32.sqrt() / 2.0 + 0.5)).abs() < 1e-4, "total area {total}");
    }

    #[test]
    fn nothing_is_cut_when_the_plane_misses_and_a_plane_on_a_face_gives_that_face() {
        assert!(cube().section(&[[0.0, 0.0, 1.0, 1.0]], None).indices.is_empty(), "plane below the cube");
        // A plane lying on the cube's lower face keeps the whole cube, and the face is its cap; one on the upper face keeps nothing.
        assert!((area(&cube().section(&[[0.0, 0.0, 1.0, 0.0]], None)) - 1.0).abs() < 1e-3, "plane on the lower face");
        assert!(cube().section(&[[0.0, 0.0, -1.0, 1.0]], None).indices.is_empty() || area(&cube().section(&[[0.0, 0.0, -1.0, 1.0]], None)) < 1.0 + 1e-3);
        assert!(cube().section(&[], None).indices.is_empty());
    }

    #[test]
    fn the_surface_of_kept_cells_and_the_mask_that_picks_them() {
        // Two tetrahedra sharing the face 1-2-3.
        let positions = vec![Vec3::ZERO, Vec3::X, Vec3::Y, Vec3::Z, Vec3::ONE];
        let v = Volume {
            grid: None,
            point_attrs: vec![Attribute::new("t", vec![0.0, 0.0, 0.0, 0.0, 9.0])],
            cell_attrs: vec![Attribute::new("id", vec![1.0, 2.0])],
            positions: positions.into(),
            types: vec![TET, TET].into(),
            conn: vec![0, 1, 2, 3, 1, 2, 3, 4].into(),
        };
        assert_eq!(v.surface(None).indices.len() / 3, 6, "the shared face is inside");
        let first = v.surface(Some(&[true, false]));
        assert_eq!(first.indices.len() / 3, 4);
        assert_eq!(first.attrs.iter().find(|a| a.name == "id").unwrap().values, vec![1.0; 4]);
        assert_eq!(v.cell_mask("id", 2.0, 3.0, false), Some(vec![false, true]));
        assert_eq!(v.cell_mask("t", 0.0, 1.0, false), Some(vec![true, false]), "all points of the cell must be inside");
        assert_eq!(v.cell_mask("nope", 0.0, 1.0, false), None);
        // Inverted, the others: the cells with a value outside, and those with only some of their points inside.
        assert_eq!(v.cell_mask("id", 2.0, 3.0, true), Some(vec![true, false]));
        assert_eq!(v.cell_mask("t", 0.0, 1.0, true), Some(vec![false, true]));
        // Both reach z = 1.
        assert_eq!(v.crinkle_mask(&[[0.0, 0.0, 1.0, -0.9]]), vec![true, true]);
        assert_eq!(v.crinkle_mask(&[[1.0, 1.0, 1.0, -2.5]]), vec![false, true], "only the second has a point past x+y+z = 2.5");
        // A cut through only the kept cells.
        let cut = v.section(&[[0.0, 0.0, 1.0, -0.25]], Some(&[true, false]));
        assert!(area(&cut) > 0.0);
        assert!(v.section(&[[0.0, 0.0, 1.0, -0.25]], Some(&[false, false])).indices.is_empty());
    }

    #[test]
    fn every_cell_type_fills_its_volume() {
        // The cut through the middle of a tetrahedron, wedge and pyramid has the expected area.
        let tet = Volume {
            positions: vec![Vec3::ZERO, Vec3::X, Vec3::Y, Vec3::Z].into(),
            types: vec![TET].into(),
            conn: vec![0, 1, 2, 3].into(),
            ..Default::default()
        };
        // The plane z = 0.5 cuts a triangle with legs of 0.5.
        assert!((area(&tet.section(&[[0.0, 0.0, 1.0, -0.5]], None)) - 0.125).abs() < 1e-3);
        let wedge = Volume {
            positions: vec![Vec3::ZERO, Vec3::X, Vec3::Y, Vec3::Z, Vec3::new(1.0, 0.0, 1.0), Vec3::new(0.0, 1.0, 1.0)].into(),
            types: vec![WEDGE].into(),
            conn: (0..6).collect::<Vec<u32>>().into(),
            ..Default::default()
        };
        assert!((area(&wedge.section(&[[0.0, 0.0, 1.0, -0.5]], None)) - 0.5).abs() < 1e-3, "a triangle prism cut across is its base");
        let pyramid = Volume {
            positions: vec![Vec3::ZERO, Vec3::X, Vec3::new(1.0, 1.0, 0.0), Vec3::Y, Vec3::new(0.5, 0.5, 1.0)].into(),
            types: vec![PYRAMID].into(),
            conn: (0..5).collect::<Vec<u32>>().into(),
            ..Default::default()
        };
        assert!((area(&pyramid.section(&[[0.0, 0.0, 1.0, -0.5]], None)) - 0.25).abs() < 1e-3, "half way up a pyramid the square is half as wide");
    }
}
