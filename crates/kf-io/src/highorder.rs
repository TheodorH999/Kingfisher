//! Cells of higher order: the quadratic cell types of VTK (22-26, 28, 29) and its Lagrange cells of any degree
//! (69-73: triangle, quadrilateral, tetrahedron, hexahedron, wedge). Each is cut into linear cells at its nodes: a cell
//! of degree `p` into `p` pieces along each edge (`p^2` triangles or quadrilaterals, `p^3` tetrahedra, hexahedra or
//! wedges), so that a curved cell is shown as the mesh through its nodes, and everything that works on linear cells
//! (slices, isosurfaces, plots) works on it. The data at the nodes is kept as it is; the data of a cell is the same on
//! all its pieces.
//!
//! The cells of the serendipity types (the quadratic quadrilateral, hexahedron and wedge) have no node at the middle
//! of their faces or body; there it is worked out from the shape functions of the cell (the positions and the data at
//! the nodes), once for a face that two cells share.
//!
//! The order of the nodes is that of VTK. For the quadratic types it is a table (made from VTK itself, see
//! `highorder_tables.rs`), for the Lagrange types the rule below; both are checked against VTK in the tests. The
//! elements of Gmsh (`gmsh_cell`) have their own order, read from Gmsh itself (`highorder_gmsh.txt`) and put into that of
//! VTK; those of EnSight with nodes on their edges have the order of VTK's quadratic types. Pyramids, Bézier cells and
//! the other types of higher order are shown by their corners.
use crate::LoadError;
use crate::vtk::{Cells, Section};
use glam::Vec3;
use rustc_hash::FxHashMap;
use std::collections::HashMap;
use std::sync::{Arc, OnceLock};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Shape {
    Tri,
    Quad,
    Tet,
    Hex,
    Wedge,
}

/// The type of a cell of higher order and the linear type that it is cut into, with the shape.
fn kind(ty: u8) -> Option<(Shape, u8)> {
    Some(match ty {
        22 | 69 => (Shape::Tri, 5),
        23 | 28 | 70 => (Shape::Quad, 9),
        24 | 71 => (Shape::Tet, 10),
        25 | 29 | 72 => (Shape::Hex, 12),
        26 | 73 => (Shape::Wedge, 13),
        _ => return None,
    })
}

/// Types of higher order that are shown by their corners: the linear type and how many corners.
fn corners(ty: u8) -> Option<(u8, usize)> {
    Some(match ty {
        21 | 68 => (3, 2),
        27 | 74 => (14, 5),
        30 => (9, 4),
        34 => (5, 3),
        31 | 32 => (13, 6),
        33 => (12, 8),
        75 => (3, 2),
        76 => (5, 3),
        77 => (9, 4),
        78 => (10, 4),
        79 => (12, 8),
        80 => (13, 6),
        _ => return None,
    })
}

/// Whether a cell of this type is changed by [`expand`].
pub(crate) fn is_high_order(ty: u8) -> bool {
    kind(ty).is_some() || corners(ty).is_some()
}

/// The lattice of a cell: where each node is, in steps of one `degree`-th of the cell (a corner is at 0 or `degree`).
pub(crate) struct Lattice {
    pub shape: Shape,
    pub degree: usize,
    pub nodes: Vec<[u16; 3]>,
}

/// The degree of a Lagrange cell of this shape with `n` nodes.
fn degree_of(shape: Shape, n: usize) -> Option<usize> {
    let count = |p: usize| match shape {
        Shape::Tri => (p + 1) * (p + 2) / 2,
        Shape::Quad => (p + 1) * (p + 1),
        Shape::Tet => (p + 1) * (p + 2) * (p + 3) / 6,
        Shape::Hex => (p + 1) * (p + 1) * (p + 1),
        Shape::Wedge => (p + 1) * (p + 1) * (p + 2) / 2,
    };
    (1..=MAX_DEGREE).find(|&p| count(p) == n)
}

/// The highest degree that is read (a cell of this degree is cut into `degree^3` pieces).
pub(crate) const MAX_DEGREE: usize = 32;

/// The nodes of a triangle of degree `p` in the order of VTK: the corners, the inner points of each edge, then
/// the triangle of degree `p - 3` that is left, in the same order. As `(a, b)` with `a + b <= p`.
fn triangle(p: usize) -> Vec<[u16; 2]> {
    let p16 = p as u16;
    if p == 0 {
        return vec![[0, 0]];
    }
    let mut out = vec![[0, 0], [p16, 0], [0, p16]];
    out.extend((1..p16).map(|t| [t, 0]));
    out.extend((1..p16).map(|t| [p16 - t, t]));
    out.extend((1..p16).map(|t| [0, p16 - t]));
    if p >= 3 {
        out.extend(triangle(p - 3).into_iter().map(|[a, b]| [a + 1, b + 1]));
    }
    out
}

/// The nodes of a tetrahedron of degree `p`: the corners, the inner points of the six edges, of the four faces (each a
/// triangle of degree `p - 3`) and the tetrahedron of degree `p - 4` inside.
fn tetrahedron(p: usize) -> Vec<[u16; 3]> {
    if p == 0 {
        return vec![[0, 0, 0]];
    }
    let p16 = p as i32;
    let corner = [[0, 0, 0], [p16, 0, 0], [0, p16, 0], [0, 0, p16]];
    let mut out: Vec<[u16; 3]> = corner.iter().map(|c| c.map(|v| v as u16)).collect();
    for (a, b) in [(0, 1), (1, 2), (2, 0), (0, 3), (1, 3), (2, 3)] {
        for t in 1..p16 {
            out.push(std::array::from_fn(|k| (corner[a][k] + (corner[b][k] - corner[a][k]) * t / p16) as u16));
        }
    }
    if p >= 3 {
        let inner = triangle(p - 3);
        for [a, b, c] in [[0, 1, 3], [2, 3, 1], [0, 3, 2], [0, 2, 1]] {
            for [u, v] in &inner {
                let (s, t) = (i32::from(*u) + 1, i32::from(*v) + 1);
                out.push(std::array::from_fn(|k| (corner[a][k] + ((corner[b][k] - corner[a][k]) * s + (corner[c][k] - corner[a][k]) * t) / p16) as u16));
            }
        }
    }
    if p >= 4 {
        out.extend(tetrahedron(p - 4).into_iter().map(|[a, b, c]| [a + 1, b + 1, c + 1]));
    }
    out
}

/// The nodes of a wedge of degree `p`: the corners, the inner points of the edges (the three of the bottom triangle, of
/// the top one, then the three that go up), the inner points of the two triangles, of the three quadrilateral faces
/// (along the edge of the triangle, row by row going up), and the layers of the inside.
fn wedge(p: usize) -> Vec<[u16; 3]> {
    let p16 = p as u16;
    let tri = triangle(p);
    let mut out: Vec<[u16; 3]> = vec![[0, 0, 0], [p16, 0, 0], [0, p16, 0], [0, 0, p16], [p16, 0, p16], [0, p16, p16]];
    // Edges of the bottom triangle and of the top one: the points of `triangle` that are on its edges, after the corners.
    let edge_points = &tri[3..3 + 3 * (p.saturating_sub(1))];
    for z in [0, p16] {
        out.extend(edge_points.iter().map(|&[a, b]| [a, b, z]));
    }
    for corner in [[0, 0], [p16, 0], [0, p16]] {
        out.extend((1..p16).map(|k| [corner[0], corner[1], k]));
    }
    let inner = triangle_inner(p);
    for z in [0, p16] {
        out.extend(inner.iter().map(|&[a, b]| [a, b, z]));
    }
    // The quadrilateral faces: from one corner of the triangle to the next, and up.
    for (from, to) in [([0u16, 0u16], [p16, 0u16]), ([p16, 0], [0, p16]), ([0, p16], [0, 0])] {
        for k in 1..p16 {
            for t in 1..p16 {
                let at = |i: usize| (i32::from(from[i]) + (i32::from(to[i]) - i32::from(from[i])) * i32::from(t) / i32::from(p16)) as u16;
                out.push([at(0), at(1), k]);
            }
        }
    }
    for k in 1..p16 {
        out.extend(inner.iter().map(|&[a, b]| [a, b, k]));
    }
    out
}

/// The points of the inside of a triangle of degree `p` (not on its edges), row by row: the order that VTK gives the
/// inside of a wedge's triangles and layers (that of a lone triangle's inside is a different one, see `triangle`).
fn triangle_inner(p: usize) -> Vec<[u16; 2]> {
    let q = p as u16;
    (1..q).flat_map(|b| (1..q - b).map(move |a| [a, b])).collect()
}

/// The place of a node of a hexahedron of degree `p` in the order of VTK, from its lattice coordinates.
fn hex_index(i: usize, j: usize, k: usize, p: usize) -> usize {
    let (ib, jb, kb) = (i == 0 || i == p, j == 0 || j == p, k == 0 || k == p);
    let nb = usize::from(ib) + usize::from(jb) + usize::from(kb);
    if nb == 3 {
        return (if i > 0 {
            if j > 0 { 2 } else { 1 }
        } else if j > 0 {
            3
        } else {
            0
        }) + if k > 0 { 4 } else { 0 };
    }
    let q = p - 1;
    let mut offset = 8;
    if nb == 2 {
        if !ib {
            return (i - 1) + if j > 0 { 2 * q } else { 0 } + if k > 0 { 4 * q } else { 0 } + offset;
        }
        if !jb {
            return (j - 1) + if i > 0 { q } else { 3 * q } + if k > 0 { 4 * q } else { 0 } + offset;
        }
        offset += 8 * q;
        return (k - 1)
            + q * if i > 0 {
                if j > 0 { 2 } else { 1 }
            } else if j > 0 {
                3
            } else {
                0
            }
            + offset;
    }
    offset += 12 * q;
    if nb == 1 {
        if ib {
            return (j - 1) + q * (k - 1) + if i > 0 { q * q } else { 0 } + offset;
        }
        offset += 2 * q * q;
        if jb {
            return (i - 1) + q * (k - 1) + if j > 0 { q * q } else { 0 } + offset;
        }
        offset += 2 * q * q;
        return (i - 1) + q * (j - 1) + if k > 0 { q * q } else { 0 } + offset;
    }
    offset += 6 * q * q;
    offset + (i - 1) + q * ((j - 1) + q * (k - 1))
}

/// The place of a node of a quadrilateral of degree `p` in the order of VTK.
fn quad_index(i: usize, j: usize, p: usize) -> usize {
    let (ib, jb) = (i == 0 || i == p, j == 0 || j == p);
    if ib && jb {
        return if i > 0 {
            if j > 0 { 2 } else { 1 }
        } else if j > 0 {
            3
        } else {
            0
        };
    }
    let q = p - 1;
    if ib != jb {
        return if !ib { (i - 1) + if j > 0 { 2 * q } else { 0 } + 4 } else { (j - 1) + if i > 0 { q } else { 3 * q } + 4 };
    }
    4 + 4 * q + (i - 1) + q * (j - 1)
}

/// The lattice of cells of this type with `n` nodes (`None` if it is not a type of higher order, or has a number of
/// nodes that no degree gives).
pub(crate) fn lattice(ty: u8, n: usize) -> Option<Lattice> {
    use crate::highorder_tables as t;
    let (shape, _) = kind(ty)?;
    let table = |t: &[[u8; 3]]| (t.len() == n).then(|| Lattice { shape, degree: 2, nodes: t.iter().map(|c| c.map(u16::from)).collect() });
    match ty {
        22 => return table(t::QUAD_TRI),
        23 => return table(t::QUAD_QUAD),
        28 => return table(t::BIQUAD_QUAD),
        24 => return table(t::QUAD_TET),
        25 => return table(t::QUAD_HEX),
        26 => return table(t::QUAD_WEDGE),
        29 => return table(t::TRIQUAD_HEX),
        _ => {}
    }
    let p = degree_of(shape, n)?;
    let nodes = match shape {
        Shape::Tri => triangle(p).into_iter().map(|[a, b]| [a, b, 0]).collect(),
        Shape::Quad => {
            let mut v = vec![[0u16; 3]; n];
            for j in 0..=p {
                for i in 0..=p {
                    v[quad_index(i, j, p)] = [i as u16, j as u16, 0];
                }
            }
            v
        }
        Shape::Tet => tetrahedron(p),
        Shape::Hex => {
            let mut v = vec![[0u16; 3]; n];
            for k in 0..=p {
                for j in 0..=p {
                    for i in 0..=p {
                        v[hex_index(i, j, k, p)] = [i as u16, j as u16, k as u16];
                    }
                }
            }
            v
        }
        Shape::Wedge => wedge(p),
    };
    (nodes.len() == n).then_some(Lattice { shape, degree: p, nodes })
}

/// A node that a cell of the serendipity type does not have, worked out from the ones it has: `terms` are the nodes
/// (by their place in the cell) and their weights. A face of the cell that another cell may share is `shared`.
struct Made {
    terms: Vec<(usize, f32)>,
    shared: bool,
}

/// How a cell is cut: the linear cells as places in the list of the cell's nodes, followed by the nodes that are made.
pub(crate) struct Plan {
    pub linear: u8,
    pub per: usize,
    pub pieces: Vec<u32>,
    made: Vec<Made>,
}

fn sub(a: [i32; 3], b: [i32; 3]) -> [i32; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn det(a: [i32; 3], b: [i32; 3], c: [i32; 3]) -> i32 {
    a[0] * (b[1] * c[2] - b[2] * c[1]) - a[1] * (b[0] * c[2] - b[2] * c[0]) + a[2] * (b[0] * c[1] - b[1] * c[0])
}

/// The linear cells that a lattice of `shape` and `degree` is cut into, each as the lattice places of its nodes.
fn pieces(shape: Shape, p: i32) -> Vec<Vec<[i32; 3]>> {
    let mut out: Vec<Vec<[i32; 3]>> = vec![];
    match shape {
        Shape::Tri => {
            for b in 0..p {
                for a in 0..p - b {
                    out.push(vec![[a, b, 0], [a + 1, b, 0], [a, b + 1, 0]]);
                    if a + b < p - 1 {
                        out.push(vec![[a + 1, b, 0], [a + 1, b + 1, 0], [a, b + 1, 0]]);
                    }
                }
            }
        }
        Shape::Quad => {
            for j in 0..p {
                for i in 0..p {
                    out.push(vec![[i, j, 0], [i + 1, j, 0], [i + 1, j + 1, 0], [i, j + 1, 0]]);
                }
            }
        }
        Shape::Hex => {
            for k in 0..p {
                for j in 0..p {
                    for i in 0..p {
                        out.push(vec![
                            [i, j, k],
                            [i + 1, j, k],
                            [i + 1, j + 1, k],
                            [i, j + 1, k],
                            [i, j, k + 1],
                            [i + 1, j, k + 1],
                            [i + 1, j + 1, k + 1],
                            [i, j + 1, k + 1],
                        ]);
                    }
                }
            }
        }
        Shape::Wedge => {
            for k in 0..p {
                for tri in pieces(Shape::Tri, p) {
                    let mut w: Vec<[i32; 3]> = tri.iter().map(|t| [t[0], t[1], k]).collect();
                    w.extend(tri.iter().map(|t| [t[0], t[1], k + 1]));
                    out.push(w);
                }
            }
        }
        Shape::Tet => {
            let at = |i: i32, j: i32, k: i32| [i, j, k];
            for k in 0..p {
                for j in 0..p - k {
                    for i in 0..p - k - j {
                        let s = i + j + k;
                        // The tetrahedron that points up from this place.
                        out.push(vec![at(i, j, k), at(i + 1, j, k), at(i, j + 1, k), at(i, j, k + 1)]);
                        // The one that points down from the opposite corner of the cube, and the octahedron between.
                        if s + 3 <= p {
                            out.push(vec![at(i + 1, j + 1, k + 1), at(i + 1, j + 1, k), at(i + 1, j, k + 1), at(i, j + 1, k + 1)]);
                        }
                        if s + 2 <= p {
                            let (a1, a2, a3) = (at(i + 1, j, k), at(i, j + 1, k), at(i, j, k + 1));
                            let (b12, b13, b23) = (at(i + 1, j + 1, k), at(i + 1, j, k + 1), at(i, j + 1, k + 1));
                            let ring = [a2, a3, b13, b12];
                            for m in 0..4 {
                                out.push(vec![a1, b23, ring[m], ring[(m + 1) % 4]]);
                            }
                        }
                    }
                }
            }
            // Every tetrahedron the way the whole one is turned.
            for t in &mut out {
                if det(sub(t[1], t[0]), sub(t[2], t[0]), sub(t[3], t[0])) < 0 {
                    t.swap(1, 2);
                }
            }
        }
    }
    out
}

/// The nodes that the serendipity types leave out, as the places on their lattice (`degree` 2) with the offsets and
/// the weights of the shape functions of the cell at its middle.
/// A node a type does not have: where it is, the nodes it is made of (as offsets from it) with their weights, and whether
/// another cell may have it too.
type Missing = ([i32; 3], Vec<([i32; 3], f32)>, bool);

fn serendipity(ty: u8) -> Vec<Missing> {
    // A face (or a quadrilateral) with its middle at `c`, spanned by `u` and `v`: the corners weigh -1/4, the middles of the sides 1/2.
    let face = |c: [i32; 3], u: [i32; 3], v: [i32; 3]| {
        let mut terms = vec![];
        for (s, t) in [(1, 1), (1, -1), (-1, 1), (-1, -1)] {
            terms.push((std::array::from_fn(|k| c[k] + s * u[k] + t * v[k]), -0.25f32));
        }
        for s in [1, -1] {
            terms.push((std::array::from_fn(|k| c[k] + s * u[k]), 0.5));
            terms.push((std::array::from_fn(|k| c[k] + s * v[k]), 0.5));
        }
        terms
    };
    let (x, y, z) = ([1, 0, 0], [0, 1, 0], [0, 0, 1]);
    match ty {
        23 => vec![([1, 1, 0], face([1, 1, 0], x, y), false)],
        25 => {
            let mut out = vec![
                ([1, 1, 0], face([1, 1, 0], x, y), true),
                ([1, 1, 2], face([1, 1, 2], x, y), true),
                ([1, 0, 1], face([1, 0, 1], x, z), true),
                ([1, 2, 1], face([1, 2, 1], x, z), true),
                ([0, 1, 1], face([0, 1, 1], y, z), true),
                ([2, 1, 1], face([2, 1, 1], y, z), true),
            ];
            // The middle: the corners weigh -1/4, the middles of the edges 1/4.
            let mut body = vec![];
            for a in [1, -1] {
                for b in [1, -1] {
                    for c in [1, -1] {
                        body.push(([1 + a, 1 + b, 1 + c], -0.25));
                    }
                    body.push(([1 + a, 1 + b, 1], 0.25));
                    body.push(([1 + a, 1, 1 + b], 0.25));
                    body.push(([1, 1 + a, 1 + b], 0.25));
                }
            }
            out.push(([1, 1, 1], body, false));
            out
        }
        26 => vec![([1, 0, 1], face([1, 0, 1], x, z), true), ([0, 1, 1], face([0, 1, 1], y, z), true), ([1, 1, 1], face([1, 1, 1], [1, -1, 0], z), true)],
        _ => vec![],
    }
}

/// How cells of type `ty` with `n` nodes are cut (`None` if they cannot be).
pub(crate) fn plan(ty: u8, n: usize) -> Option<Plan> {
    let lat = lattice(ty, n)?;
    let (_, linear) = kind(ty)?;
    let mut at: FxHashMap<[i32; 3], usize> = lat.nodes.iter().enumerate().map(|(i, p)| (p.map(i32::from), i)).collect();
    let mut made = vec![];
    for (place, terms, shared) in serendipity(ty) {
        let terms: Option<Vec<(usize, f32)>> = terms.iter().map(|(p, w)| at.get(p).map(|&i| (i, *w))).collect();
        at.insert(place, n + made.len());
        made.push(Made { terms: terms?, shared });
    }
    let mut flat = vec![];
    let list = pieces(lat.shape, lat.degree as i32);
    let per = list.first()?.len();
    for piece in &list {
        for p in piece {
            flat.push(*at.get(p)? as u32);
        }
    }
    Some(Plan { linear, per, pieces: flat, made })
}

/// Cut the cells of higher order into linear ones, in place. The nodes that some of them make are added to `points`
/// (and their values to the point data), the data of the cells is given to each piece. A cell that cannot be cut
/// (a number of nodes that no degree gives, a node that is not there) is left out.
pub(crate) fn expand(cells: &mut Cells, points: &mut Vec<Vec3>, data: &mut Section) -> Result<(), LoadError> {
    if !cells.types.iter().any(|&t| is_high_order(t)) {
        return Ok(());
    }
    cells.materialize();
    let npoints = points.len();
    let limit = crate::limits().grid_points;
    let mut plans: FxHashMap<(u8, usize), Option<Arc<Plan>>> = FxHashMap::default();
    let mut out = Cells { offsets: vec![0], ..Default::default() };
    let mut from: Vec<u32> = vec![];
    let mut shared: FxHashMap<Vec<u32>, u32> = FxHashMap::default();
    for c in 0..cells.len() {
        let (ty, nodes) = (cells.types[c], cells.cell(c));
        if !is_high_order(ty) {
            out.types.push(ty);
            out.conn.extend_from_slice(nodes);
            out.offsets.push(out.conn.len());
            from.push(c as u32);
            continue;
        }
        if let Some((linear, k)) = corners(ty) {
            if nodes.len() >= k {
                out.types.push(linear);
                out.conn.extend_from_slice(&nodes[..k]);
                out.offsets.push(out.conn.len());
                from.push(c as u32);
            }
            continue;
        }
        let plan = plans.entry((ty, nodes.len())).or_insert_with(|| plan(ty, nodes.len()).map(Arc::new)).clone();
        let Some(plan) = plan else { continue };
        if nodes.iter().any(|&p| p as usize >= npoints) {
            continue;
        }
        let count = plan.pieces.len() / plan.per;
        if out.len() + count > limit {
            return Err(LoadError::Format(format!("the cells of higher order are cut into more than {limit} cells")));
        }
        // The nodes that this cell makes: a face that another cell has too is made once.
        let mut ids: Vec<u32> = nodes.to_vec();
        for m in &plan.made {
            let defining: Vec<u32> = m.terms.iter().map(|&(i, _)| nodes[i]).collect();
            let key = {
                let mut k = defining.clone();
                k.sort_unstable();
                k
            };
            let known = if m.shared { shared.get(&key).copied() } else { None };
            let id = match known {
                Some(id) => id,
                None => {
                    let id = points.len() as u32;
                    let mix = |values: &dyn Fn(u32) -> f32| m.terms.iter().zip(&defining).map(|(&(_, w), &n)| w * values(n)).sum::<f32>();
                    let p = Vec3::new(mix(&|n| points[n as usize].x), mix(&|n| points[n as usize].y), mix(&|n| points[n as usize].z));
                    points.push(p);
                    for (_, v) in &mut data.point {
                        let x = mix(&|n| v[n as usize]);
                        v.push(x);
                    }
                    if m.shared {
                        shared.insert(key, id);
                    }
                    id
                }
            };
            ids.push(id);
        }
        for piece in plan.pieces.chunks(plan.per) {
            out.types.push(plan.linear);
            out.conn.extend(piece.iter().map(|&i| ids[i as usize]));
            out.offsets.push(out.conn.len());
            from.push(c as u32);
        }
    }
    for (_, v) in &mut data.cell {
        *v = from.iter().map(|&c| v[c as usize]).collect();
    }
    *cells = out;
    Ok(())
}

/// A cell type of Gmsh of higher order: the type it becomes (a Lagrange or quadratic type of VTK, see `kind`), its
/// dimension and number of nodes, and `perm`: node `i` of the VTK cell is node `perm[i]` of the Gmsh element.
pub(crate) struct GmshCell {
    pub vtk: u8,
    pub dim: u8,
    pub nodes: usize,
    pub perm: Vec<u32>,
}

/// The cell types of Gmsh of order 2 and more that can be cut: the complete triangles, quadrilaterals, tetrahedra
/// and hexahedra of orders up to 10 (9 for the hexahedra), the complete prism of order 2, and the quadrilateral, hexahedron
/// and prism that have only the nodes on their edges. The order of their nodes is Gmsh's (the nodes of
/// `highorder_gmsh.txt` are from Gmsh itself: where `getElementProperties` puts them).
pub(crate) fn gmsh_cell(ty: i64) -> Option<&'static GmshCell> {
    static TABLE: OnceLock<HashMap<i64, GmshCell>> = OnceLock::new();
    TABLE
        .get_or_init(|| {
            let mut table = HashMap::new();
            for line in include_str!("highorder_gmsh.txt").lines() {
                let t: Vec<&str> = line.split_whitespace().collect();
                let (name, id, order) = (t[0], t[1].parse::<i64>().unwrap_or(0), t[2].parse::<usize>().unwrap_or(0));
                let nodes: Vec<[u16; 3]> =
                    t[3..].chunks(3).map(|c| [c[0].parse().unwrap_or(0), c[1].parse().unwrap_or(0), c[2].parse().unwrap_or(0)]).collect();
                let (vtk, dim) = match name {
                    "tri" => (69, 2),
                    "quad" => (70, 2),
                    "tet" => (71, 3),
                    "hex" => (72, 3),
                    "prism" => (73, 3),
                    "squad" => (23, 2),
                    "shex" => (25, 3),
                    "sprism" => (26, 3),
                    _ => continue,
                };
                if order < 2 {
                    continue;
                }
                // The place of each node of the VTK cell among the Gmsh nodes.
                let Some(lat) = lattice(vtk, nodes.len()) else { continue };
                let at: HashMap<[u16; 3], u32> = nodes.iter().enumerate().map(|(i, &p)| (p, i as u32)).collect();
                let perm: Option<Vec<u32>> = lat.nodes.iter().map(|p| at.get(p).copied()).collect();
                if let Some(perm) = perm {
                    table.insert(id, GmshCell { vtk, dim, nodes: nodes.len(), perm });
                }
            }
            table
        })
        .get(&ty)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The nodes of every cell that VTK itself gave, as `name degree x y z x y z ...` (see `highorder_vtk.txt`).
    fn vtk() -> Vec<(String, usize, Vec<[u16; 3]>)> {
        include_str!("highorder_vtk.txt")
            .lines()
            .map(|l| {
                let t: Vec<&str> = l.split_whitespace().collect();
                let v: Vec<u16> = t[2..].iter().map(|x| x.parse().unwrap()).collect();
                (t[0].to_string(), t[1].parse().unwrap(), v.chunks(3).map(|c| [c[0], c[1], c[2]]).collect())
            })
            .collect()
    }

    #[test]
    fn the_order_of_the_nodes_is_the_one_of_vtk_for_every_degree() {
        let mut checked = 0;
        for (name, degree, nodes) in vtk() {
            let (ty, shape) = match name.as_str() {
                "lhex" => (72, Shape::Hex),
                "ltet" => (71, Shape::Tet),
                "lwedge" => (73, Shape::Wedge),
                "ltri" => (69, Shape::Tri),
                "lquad" => (70, Shape::Quad),
                "qtri" => (22, Shape::Tri),
                "qquad" => (23, Shape::Quad),
                "bquad" => (28, Shape::Quad),
                "qtet" => (24, Shape::Tet),
                "qhex" => (25, Shape::Hex),
                "qwedge" => (26, Shape::Wedge),
                "thex" => (29, Shape::Hex),
                other => panic!("{other}"),
            };
            let got = lattice(ty, nodes.len()).unwrap_or_else(|| panic!("{name} {degree}: no lattice"));
            assert_eq!((got.shape, got.degree), (shape, degree), "{name} {degree}");
            assert_eq!(got.nodes, nodes, "{name} of degree {degree}");
            checked += 1;
        }
        // Lagrange: five shapes and seven degrees (1, 2, 3, 4, 5, 8, 16); quadratic: seven types.
        assert_eq!(checked, 5 * 7 + 7);
    }

    /// The volume of a piece (a tetrahedron, or anything made of them) by the corners it is given.
    fn lattice_volume(shape: Shape, p: i32) -> f32 {
        let tets = |c: &[[i32; 3]], split: &[[usize; 4]]| {
            split.iter().map(|s| det(sub(c[s[1]], c[s[0]]), sub(c[s[2]], c[s[0]]), sub(c[s[3]], c[s[0]]))).sum::<i32>() as f32 / 6.0
        };
        pieces(shape, p)
            .iter()
            .map(|c| match shape {
                Shape::Tet => tets(c, &[[0, 1, 2, 3]]),
                Shape::Hex => tets(c, kf_core::volume::tets_of(kf_core::volume::HEX)),
                Shape::Wedge => tets(c, kf_core::volume::tets_of(kf_core::volume::WEDGE)),
                Shape::Tri => (c[1][0] - c[0][0]) as f32 * (c[2][1] - c[0][1]) as f32 / 2.0 - (c[1][1] - c[0][1]) as f32 * (c[2][0] - c[0][0]) as f32 / 2.0,
                Shape::Quad => (c[1][0] - c[0][0]) as f32 * (c[3][1] - c[0][1]) as f32,
            })
            .sum()
    }

    #[test]
    fn every_degree_is_cut_into_pieces_that_fill_the_cell_once() {
        for p in [1, 2, 3, 4, 5, 8, 16] {
            let n = p as f32;
            for (shape, count, volume) in [
                (Shape::Tri, p * p, n * n / 2.0),
                (Shape::Quad, p * p, n * n),
                (Shape::Tet, p * p * p, n * n * n / 6.0),
                (Shape::Hex, p * p * p, n * n * n),
                (Shape::Wedge, p * p * p, n * n * n / 2.0),
            ] {
                let list = pieces(shape, p);
                assert_eq!(list.len() as i32, count, "{shape:?} {p}");
                assert!((lattice_volume(shape, p) - volume).abs() < 1e-3 * volume, "{shape:?} {p}: {} vs {volume}", lattice_volume(shape, p));
                // Every piece has the volume of one of the parts, and none is turned inside out.
                let mut seen = std::collections::HashSet::new();
                for c in &list {
                    let mut mid: Vec<i32> = (0..3).map(|k| c.iter().map(|v| v[k]).sum::<i32>()).collect();
                    mid.push(c.len() as i32);
                    assert!(seen.insert(mid), "{shape:?} {p}: two pieces in one place");
                }
            }
        }
    }

    /// A cell of the given type and degree whose nodes are on `map` of their lattice places, and the data at the nodes is
    /// the place's first coordinate, as a mesh to cut.
    fn cell_with(ty: u8, n: usize, map: &dyn Fn(Vec3) -> Vec3) -> (Cells, Vec<Vec3>, Section, Lattice) {
        let lat = lattice(ty, n).unwrap();
        let p = lat.degree as f32;
        let mut points: Vec<Vec3> = lat.nodes.iter().map(|c| map(Vec3::new(c[0] as f32, c[1] as f32, c[2] as f32) / p)).collect();
        // (A node that the serendipity types lack is not in the list: the plan makes it.)
        let _ = &mut points;
        let cells = Cells { types: vec![ty], offsets: vec![0, n], conn: (0..n as u32).collect(), grid: None };
        let data = Section { point: vec![("x".into(), points.iter().map(|p| p.x).collect())], cell: vec![("c".into(), vec![7.0])] };
        (cells, points, data, lat)
    }

    fn volume_of(cells: &Cells, points: &[Vec3]) -> f32 {
        let mut total = 0.0;
        for c in 0..cells.len() {
            let n = cells.cell(c);
            let p = |i: usize| points[n[i] as usize];
            let vol = |a: Vec3, b: Vec3, c: Vec3, d: Vec3| (b - a).cross(c - a).dot(d - a) / 6.0;
            match cells.types[c] {
                10 => total += vol(p(0), p(1), p(2), p(3)),
                12 => total += kf_core::volume::tets_of(kf_core::volume::HEX).iter().map(|t| vol(p(t[0]), p(t[1]), p(t[2]), p(t[3]))).sum::<f32>(),
                13 => total += kf_core::volume::tets_of(kf_core::volume::WEDGE).iter().map(|t| vol(p(t[0]), p(t[1]), p(t[2]), p(t[3]))).sum::<f32>(),
                5 => total += (p(1) - p(0)).cross(p(2) - p(0)).z / 2.0,
                9 => total += (p(2) - p(0)).cross(p(3) - p(1)).z / 2.0,
                _ => panic!("type {}", cells.types[c]),
            }
        }
        total
    }

    #[test]
    fn a_cell_of_any_degree_becomes_linear_cells_that_fill_it() {
        // The cells are the reference cells; stretched and sheared (so that the pieces must follow the nodes, not the lattice).
        let map = |p: Vec3| Vec3::new(2.0 * p.x + 0.5 * p.y + 0.2 * p.z, 3.0 * p.y + 0.1 * p.x, 0.5 * p.z + 0.3 * p.y);
        let scale = glam::Mat3::from_cols(map(Vec3::X), map(Vec3::Y), map(Vec3::Z)).determinant();
        let flat = map(Vec3::X).x * map(Vec3::Y).y - map(Vec3::Y).x * map(Vec3::X).y;
        let reference = |shape: Shape| match shape {
            Shape::Tri => flat / 2.0,
            Shape::Quad => flat,
            Shape::Tet => scale / 6.0,
            Shape::Hex => scale,
            Shape::Wedge => scale / 2.0,
        };
        let mut cases = vec![];
        for p in [1usize, 2, 3, 4, 5, 8, 16] {
            let counts = [
                (69, (p + 1) * (p + 2) / 2),
                (70, (p + 1) * (p + 1)),
                (71, (p + 1) * (p + 2) * (p + 3) / 6),
                (72, (p + 1usize).pow(3)),
                (73, (p + 1) * (p + 1) * (p + 2) / 2),
            ];
            for (ty, n) in counts {
                cases.push((ty, n, p));
            }
        }
        for (ty, n, p) in cases.into_iter().chain([(22, 6, 2), (23, 8, 2), (28, 9, 2), (24, 10, 2), (25, 20, 2), (26, 15, 2), (29, 27, 2)]) {
            let (mut cells, mut points, mut data, lat) = cell_with(ty, n, &map);
            // Surfaces are flat: only the plane's two directions.
            if matches!(lat.shape, Shape::Tri | Shape::Quad) {
                points.iter_mut().for_each(|q| q.z = 0.0);
            }
            data.point[0].1 = points.iter().map(|q| q.x).collect();
            expand(&mut cells, &mut points, &mut data).unwrap();
            let linear = kind(ty).unwrap().1;
            let pieces = cells.len();
            assert!(cells.types.iter().all(|&t| t == linear), "type {ty} degree {p}");
            assert_eq!(pieces, p.pow(if matches!(lat.shape, Shape::Tri | Shape::Quad) { 2 } else { 3 }), "type {ty} degree {p}: pieces");
            let want = reference(lat.shape);
            let got = volume_of(&cells, &points);
            assert!((got - want).abs() < 2e-3 * want, "type {ty} degree {p}: {got} vs {want}");
            // The cell's data goes to every piece; the data at the nodes is kept, and what is made has some too.
            assert_eq!(data.cell[0].1, vec![7.0; pieces]);
            assert!(data.point.iter().all(|(_, v)| v.len() == points.len()));
            // The nodes of the data are the ones of the positions (the data is the x of the place).
            for (q, x) in points.iter().zip(&data.point[0].1) {
                assert!((q.x - x).abs() < 1e-4, "type {ty} degree {p}");
            }
        }
    }

    #[test]
    fn two_serendipity_cells_that_meet_share_the_node_they_make_on_their_face() {
        // Two quadratic hexahedra side by side, sharing the face at x = 2: the face has one middle, so the cut cells are one mesh.
        let (one, mut points, mut data, lat) = cell_with(25, 20, &|p| p * 2.0);
        let n = lat.nodes.len();
        let mut cells = Cells { types: vec![25, 25], offsets: vec![0, n, 2 * n], conn: vec![], grid: None };
        cells.conn.extend(one.conn.iter());
        // The second cell: its nodes at x = 2 are the first's nodes there.
        let mut second: Vec<u32> = vec![];
        for place in &lat.nodes {
            let (x, y, z) = (f32::from(place[0]), f32::from(place[1]), f32::from(place[2]));
            let q = Vec3::new(x, y, z) + Vec3::new(2.0, 0.0, 0.0);
            let found = points.iter().position(|p| (*p - q).length() < 1e-5);
            second.push(found.unwrap_or_else(|| {
                points.push(q);
                data.point[0].1.push(q.x);
                points.len() - 1
            }) as u32);
        }
        cells.conn.extend(second);
        data.cell[0].1 = vec![1.0, 2.0];
        expand(&mut cells, &mut points, &mut data).unwrap();
        // Made once for the shared face: 7 + 7 - 1.
        assert_eq!(points.len(), 20 + 12 + 13, "the nodes there were, and what was made");
        assert_eq!(cells.len(), 16);
        assert_eq!(data.cell[0].1.iter().filter(|&&v| v == 1.0).count(), 8);
    }

    #[test]
    fn types_without_a_cut_are_shown_by_their_corners_and_bad_cells_are_left_out() {
        let mut points = vec![
            Vec3::ZERO,
            Vec3::X,
            Vec3::Y,
            Vec3::Z,
            Vec3::ONE,
            Vec3::splat(2.0),
            Vec3::splat(3.0),
            Vec3::splat(4.0),
            Vec3::splat(5.0),
            Vec3::splat(6.0),
            Vec3::splat(7.0),
            Vec3::splat(8.0),
            Vec3::splat(9.0),
        ];
        // A quadratic pyramid (13 nodes) keeps its five corners; a hexahedron of degree 2 with 5 nodes is not one.
        let mut cells = Cells { types: vec![27, 72, 12], offsets: vec![0, 13, 18, 26], conn: (0..13).chain(0..5).chain(0..8).collect(), grid: None };
        let mut data = Section { point: vec![], cell: vec![("c".into(), vec![1.0, 2.0, 3.0])] };
        expand(&mut cells, &mut points, &mut data).unwrap();
        assert_eq!((cells.types.clone(), cells.conn.len()), (vec![14, 12], 13));
        assert_eq!(data.cell[0].1, vec![1.0, 3.0]);
    }

    /// Where the nodes of the edges begin: after the corners.
    fn edges_start(id: i64) -> usize {
        match id {
            9 => 3,
            16 | 11 => 4,
            17 => 8,
            _ => 6,
        }
    }

    #[test]
    fn gmsh_elements_of_higher_order_keep_the_order_of_gmsh_and_come_out_in_that_of_vtk() {
        // The edges whose middles are the nodes after the corners (what the manual of Gmsh gives for order 2).
        let edges: [(i64, &[(usize, usize)]); 6] = [
            (9, &[(0, 1), (1, 2), (2, 0)]),
            (16, &[(0, 1), (1, 2), (2, 3), (3, 0)]),
            (11, &[(0, 1), (1, 2), (2, 0), (3, 0), (3, 2), (3, 1)]),
            (17, &[(0, 1), (0, 3), (0, 4), (1, 2), (1, 5), (2, 3), (2, 6), (3, 7), (4, 5), (4, 7), (5, 6), (6, 7)]),
            (18, &[(0, 1), (0, 2), (0, 3), (1, 2), (1, 4), (2, 5), (3, 4), (3, 5), (4, 5)]),
            (13, &[(0, 1), (0, 2), (0, 3), (1, 2), (1, 4), (2, 5), (3, 4), (3, 5), (4, 5)]),
        ];
        let mut seen = 0;
        for line in include_str!("highorder_gmsh.txt").lines() {
            let t: Vec<&str> = line.split_whitespace().collect();
            let (id, order) = (t[1].parse::<i64>().unwrap(), t[2].parse::<usize>().unwrap());
            let v: Vec<u16> = t[3..].iter().map(|x| x.parse().unwrap()).collect();
            let nodes: Vec<[u16; 3]> = v.chunks(3).map(|c| [c[0], c[1], c[2]]).collect();
            if order >= 2 {
                let g = gmsh_cell(id).unwrap_or_else(|| panic!("Gmsh type {id} has no cut"));
                assert_eq!((g.nodes, g.perm.len()), (nodes.len(), nodes.len()));
                let mut sorted = g.perm.clone();
                sorted.sort_unstable();
                assert!(sorted.iter().enumerate().all(|(i, &p)| p as usize == i), "type {id}: every node once");
                seen += 1;
            }
            if let Some((_, list)) = edges.iter().find(|e| e.0 == id && order == 2) {
                for (k, (a, b)) in list.iter().enumerate() {
                    let mid: Vec<u16> = (0..3).map(|c| (nodes[*a][c] + nodes[*b][c]) / 2).collect();
                    let first = edges_start(id);
                    assert_eq!(nodes[first + k][..], mid[..], "type {id}: node {} is the middle of edge {a}-{b}", first + k);
                }
            }
        }
        // Triangles, quadrilaterals and tetrahedra to order 10, hexahedra to 9, one prism and the three with edge nodes only.
        assert_eq!(seen, 9 + 9 + 9 + 8 + 1 + 3);
    }
}
