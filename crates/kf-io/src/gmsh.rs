//! Gmsh meshes (`.msh`, versions 2.2 and 4.1, text or binary): nodes, elements (points, lines, triangles,
//! quadrilaterals, tetrahedra, hexahedra, prisms and pyramids; of higher order the corner nodes are used) and the
//! post-processing data of `$NodeData` and `$ElementData`.
//!
//! Only the elements of the highest dimension are shown: the triangles that mark the boundary of a tetrahedral mesh
//! would lie on the surface of the cells. Their tags become the cell data `physical` (version 2.2) and `entity`.
use crate::LoadError;
use crate::vtk::{Cells, Section, build, push_components};
use glam::Vec3;
use kf_core::Geometry;
use rustc_hash::FxHashMap;
use std::path::Path;

fn err<T>(s: impl Into<String>) -> Result<T, LoadError> {
    Err(LoadError::Format(format!("Gmsh: {}", s.into())))
}

/// For each Gmsh element type: its number of nodes, how many of them are corners, the VTK type and the dimension.
fn element(ty: i64) -> Option<(usize, usize, u8, u8)> {
    Some(match ty {
        1 => (2, 2, 3, 1),
        2 => (3, 3, 5, 2),
        3 => (4, 4, 9, 2),
        4 => (4, 4, 10, 3),
        5 => (8, 8, 12, 3),
        6 => (6, 6, 13, 3),
        7 => (5, 5, 14, 3),
        8 => (3, 2, 3, 1),
        9 => (6, 3, 5, 2),
        10 => (9, 4, 9, 2),
        11 => (10, 4, 10, 3),
        12 => (27, 8, 12, 3),
        13 => (18, 6, 13, 3),
        14 => (14, 5, 14, 3),
        15 => (1, 1, 1, 0),
        16 => (8, 4, 9, 2),
        17 => (20, 8, 12, 3),
        18 => (15, 6, 13, 3),
        19 => (13, 5, 14, 3),
        _ => return None,
    })
}

struct Cur<'a> {
    b: &'a [u8],
    pos: usize,
    binary: bool,
    big: bool,
    /// Bytes of a `size_t` in a binary file.
    size_t: usize,
}

impl<'a> Cur<'a> {
    fn line(&mut self) -> Option<&'a str> {
        // (Skips blank lines.)
        loop {
            if self.pos >= self.b.len() {
                return None;
            }
            let rest = &self.b[self.pos..];
            let n = rest.iter().position(|&c| c == b'\n').unwrap_or(rest.len());
            self.pos += (n + 1).min(rest.len());
            let s = std::str::from_utf8(&rest[..n]).unwrap_or("").trim();
            if !s.is_empty() {
                return Some(s);
            }
        }
    }

    fn word(&mut self) -> Result<&'a str, LoadError> {
        while self.b.get(self.pos).is_some_and(u8::is_ascii_whitespace) {
            self.pos += 1;
        }
        let start = self.pos;
        while self.b.get(self.pos).is_some_and(|c| !c.is_ascii_whitespace()) {
            self.pos += 1;
        }
        if start == self.pos { err("the file ends too soon") } else { Ok(std::str::from_utf8(&self.b[start..self.pos]).unwrap_or("")) }
    }

    fn bytes<const N: usize>(&mut self) -> Result<[u8; N], LoadError> {
        let Some(s) = self.b.get(self.pos..self.pos + N) else { return err("binary data ends too soon") };
        self.pos += N;
        let mut a: [u8; N] = s.try_into().expect("N bytes");
        if self.big {
            a.reverse();
        }
        Ok(a)
    }

    /// An integer of the kind a file of the other kind (text) writes as a number.
    fn int(&mut self) -> Result<i64, LoadError> {
        if self.binary {
            Ok(i32::from_le_bytes(self.bytes()?) as i64)
        } else {
            let w = self.word()?;
            w.parse().or_else(|_| err(format!("a number was expected, found '{w}'")))
        }
    }

    /// A `size_t`: a number in text; 8 bytes (or the size the file says) in binary.
    fn size(&mut self) -> Result<u64, LoadError> {
        if !self.binary {
            return Ok(self.int()? as u64);
        }
        Ok(if self.size_t == 4 { u32::from_le_bytes(self.bytes()?) as u64 } else { u64::from_le_bytes(self.bytes()?) })
    }

    fn real(&mut self) -> Result<f64, LoadError> {
        if self.binary {
            Ok(f64::from_le_bytes(self.bytes()?))
        } else {
            let w = self.word()?;
            w.parse().or_else(|_| err(format!("a number was expected, found '{w}'")))
        }
    }

    /// Past the text of a section, to what follows its `$End` line.
    fn skip_section(&mut self, name: &str) {
        let end = format!("$End{name}");
        match self.b.get(self.pos..).unwrap_or_default().windows(end.len()).position(|w| w == end.as_bytes()) {
            Some(p) => {
                self.pos += p + end.len();
                // (The rest of the `$End` line, and not the line after it.)
                while self.b.get(self.pos).is_some_and(|&c| c != b'\n') {
                    self.pos += 1;
                }
            }
            None => self.pos = self.b.len(),
        }
    }

    /// The `$End` line after a section's data.
    fn end_line(&mut self) {
        self.line();
    }
}

struct Mesh {
    positions: Vec<Vec3>,
    /// The tag of each node, to find them again.
    tags: Vec<u64>,
    /// Per element: Gmsh type, corner nodes (as indices of `positions`), element tag, physical tag and entity tag.
    types: Vec<u8>,
    conn: Vec<u32>,
    element_tags: Vec<u64>,
    physical: Vec<i64>,
    entity: Vec<i64>,
    version: f64,
}

fn read_nodes(c: &mut Cur, mesh: &mut Mesh) -> Result<(), LoadError> {
    if mesh.version >= 4.0 {
        let (blocks, total) = (c.size()?, c.size()?);
        c.size()?;
        c.size()?;
        mesh.positions.reserve(crate::reserve(total as usize, c.b.len().saturating_sub(c.pos)));
        for _ in 0..blocks {
            let (dim, _tag, parametric, n) = (c.int()?, c.int()?, c.int()?, c.size()? as usize);
            let tags: Vec<u64> = (0..n).map(|_| c.size()).collect::<Result<_, _>>()?;
            for tag in tags {
                let p = Vec3::new(c.real()? as f32, c.real()? as f32, c.real()? as f32);
                // (A node on a curve or surface may also have its place in the parametrisation.)
                for _ in 0..if parametric != 0 { dim } else { 0 } {
                    c.real()?;
                }
                mesh.positions.push(p);
                mesh.tags.push(tag);
            }
        }
    } else {
        let n = c.word()?.parse::<usize>().or_else(|_| err("the number of nodes is no number"))?;
        if c.binary {
            c.pos = (c.pos + 1).min(c.b.len());
        }
        for _ in 0..n {
            let tag = c.int()?;
            mesh.positions.push(Vec3::new(c.real()? as f32, c.real()? as f32, c.real()? as f32));
            mesh.tags.push(tag as u64);
        }
    }
    c.end_line();
    Ok(())
}

/// Where each node tag's node is, whatever the tags are.
fn node_index(tags: &[u64]) -> impl Fn(u64) -> Option<u32> + use<> {
    let max = tags.iter().copied().max().unwrap_or(0) as usize;
    let dense: Option<Vec<u32>> = (max <= tags.len() * 8 + 16).then(|| {
        let mut v = vec![u32::MAX; max + 1];
        tags.iter().enumerate().for_each(|(i, &t)| v[t as usize] = i as u32);
        v
    });
    let sparse: FxHashMap<u64, u32> = if dense.is_none() { tags.iter().enumerate().map(|(i, &t)| (t, i as u32)).collect() } else { FxHashMap::default() };
    move |t| match &dense {
        Some(v) => v.get(t as usize).copied().filter(|&i| i != u32::MAX),
        None => sparse.get(&t).copied(),
    }
}

fn read_elements(c: &mut Cur, mesh: &mut Mesh) -> Result<(), LoadError> {
    let find = node_index(&mesh.tags);
    let add = |mesh: &mut Mesh, ty: i64, tag: u64, phys: i64, entity: i64, nodes: &[u64]| -> Result<(), LoadError> {
        let Some((_, corners, vtk, _)) = element(ty) else { return err(format!("element type {ty} is not supported")) };
        for &t in &nodes[..corners] {
            let Some(i) = find(t) else { return err(format!("an element names node {t}, which is not there")) };
            mesh.conn.push(i);
        }
        mesh.types.push(vtk);
        mesh.element_tags.push(tag);
        mesh.physical.push(phys);
        mesh.entity.push(entity);
        Ok(())
    };
    // The dimension each VTK type belongs to is looked up again later; here the Gmsh type is kept as its VTK type.
    let mut nodes: Vec<u64> = vec![];
    if mesh.version >= 4.0 {
        let (blocks, _, _, _) = (c.size()?, c.size()?, c.size()?, c.size()?);
        for _ in 0..blocks {
            let (_dim, entity, ty, n) = (c.int()?, c.int()?, c.int()?, c.size()? as usize);
            let Some((npe, ..)) = element(ty) else { return err(format!("element type {ty} is not supported")) };
            for _ in 0..n {
                let tag = c.size()?;
                nodes.clear();
                for _ in 0..npe {
                    nodes.push(c.size()?);
                }
                add(mesh, ty, tag, 0, entity, &nodes)?;
            }
        }
    } else {
        let n = c.word()?.parse::<usize>().or_else(|_| err("the number of elements is no number"))?;
        if c.binary {
            c.pos = (c.pos + 1).min(c.b.len());
            let mut left = n;
            while left > 0 {
                let (ty, count, ntags) = (c.int()?, c.int()? as usize, c.int()? as usize);
                let Some((npe, ..)) = element(ty) else { return err(format!("element type {ty} is not supported")) };
                for _ in 0..count.min(left) {
                    let tag = c.int()?;
                    let tags: Vec<i64> = (0..ntags).map(|_| c.int()).collect::<Result<_, _>>()?;
                    nodes.clear();
                    for _ in 0..npe {
                        nodes.push(c.int()? as u64);
                    }
                    add(mesh, ty, tag as u64, tags.first().copied().unwrap_or(0), tags.get(1).copied().unwrap_or(0), &nodes)?;
                }
                left = left.saturating_sub(count);
            }
        } else {
            for _ in 0..n {
                let (tag, ty, ntags) = (c.int()?, c.int()?, c.int()? as usize);
                let Some((npe, ..)) = element(ty) else { return err(format!("element type {ty} is not supported")) };
                let tags: Vec<i64> = (0..ntags).map(|_| c.int()).collect::<Result<_, _>>()?;
                nodes.clear();
                for _ in 0..npe {
                    nodes.push(c.int()? as u64);
                }
                add(mesh, ty, tag as u64, tags.first().copied().unwrap_or(0), tags.get(1).copied().unwrap_or(0), &nodes)?;
            }
        }
    }
    c.end_line();
    Ok(())
}

/// The dimension of the cells with a VTK type.
fn dimension(vtk: u8) -> u8 {
    match vtk {
        1 => 0,
        3 => 1,
        5 | 9 => 2,
        _ => 3,
    }
}

/// One `$NodeData` or `$ElementData` view: its name, time, the number of values per entry and the entries.
struct View {
    name: String,
    time: f64,
    ncomp: usize,
    entries: Vec<(u64, Vec<f32>)>,
}

fn read_view(c: &mut Cur) -> Result<View, LoadError> {
    let (mut name, mut time) = (String::new(), 0.0);
    let strings = c.word()?.parse::<usize>().unwrap_or(0);
    for i in 0..strings {
        let l = c.line().unwrap_or("");
        if i == 0 {
            name = l.trim_matches('"').to_string();
        }
    }
    let reals = c.word()?.parse::<usize>().unwrap_or(0);
    for i in 0..reals {
        let l = c.line().unwrap_or("");
        if i == 0 {
            time = l.parse().unwrap_or(0.0);
        }
    }
    let ints = c.word()?.parse::<usize>().unwrap_or(0);
    let mut head = vec![];
    for _ in 0..ints {
        head.push(c.word()?.parse::<i64>().unwrap_or(0));
    }
    let (ncomp, n) = (head.get(1).copied().unwrap_or(1).max(1) as usize, head.get(2).copied().unwrap_or(0).max(0) as usize);
    if c.binary {
        c.pos = (c.pos + 1).min(c.b.len());
    }
    let mut entries = Vec::with_capacity(crate::reserve(n, c.b.len().saturating_sub(c.pos)));
    for _ in 0..n {
        let tag = c.int()? as u64;
        let v: Vec<f32> = (0..ncomp).map(|_| c.real().map(|x| x as f32)).collect::<Result<_, _>>()?;
        entries.push((tag, v));
    }
    c.end_line();
    Ok(View { name, time, ncomp, entries })
}

pub fn load(path: &Path) -> Result<Geometry, LoadError> {
    let bytes = std::fs::read(path)?;
    let mut c = Cur { b: &bytes, pos: 0, binary: false, big: false, size_t: 8 };
    if c.line() != Some("$MeshFormat") {
        return err("not a Gmsh mesh (no $MeshFormat)");
    }
    let (version, file_type, data_size) = {
        let l = c.line().unwrap_or("");
        let mut w = l.split_whitespace();
        (w.next().and_then(|v| v.parse::<f64>().ok()), w.next().and_then(|v| v.parse::<u8>().ok()), w.next().and_then(|v| v.parse::<usize>().ok()))
    };
    let Some(version) = version else { return err("the version is missing") };
    if !(2.0..5.0).contains(&version) || (4.0..4.1).contains(&version) {
        return err(format!("version {version} is not supported (2.2 and 4.1 are)"));
    }
    c.binary = file_type == Some(1);
    c.size_t = data_size.unwrap_or(8);
    if c.binary {
        // A one, to tell which way round the numbers are written.
        c.big = bytes.get(c.pos..c.pos + 4).is_some_and(|b| b == [0, 0, 0, 1]);
        c.pos += 4;
    }
    c.skip_section("MeshFormat");
    let mut mesh = Mesh { positions: vec![], tags: vec![], types: vec![], conn: vec![], element_tags: vec![], physical: vec![], entity: vec![], version };
    let (mut node_views, mut element_views) = (vec![], vec![]);
    while let Some(l) = c.line() {
        match l {
            "$Nodes" => read_nodes(&mut c, &mut mesh)?,
            "$Elements" => read_elements(&mut c, &mut mesh)?,
            "$NodeData" => node_views.push(read_view(&mut c)?),
            "$ElementData" => element_views.push(read_view(&mut c)?),
            other => {
                let name = other.trim_start_matches('$').to_string();
                c.skip_section(&name);
            }
        }
    }
    if mesh.positions.is_empty() {
        return err("the file has no nodes");
    }
    // Only what has the highest dimension is shown.
    let top = mesh.types.iter().map(|&t| dimension(t)).max();
    let Some(top) = top else {
        let attrs = view_attrs(&node_views, &mesh.tags, mesh.positions.len());
        return Ok(Geometry::Points(kf_core::PointCloud { positions: mesh.positions, colors: None, attrs }));
    };
    let mut cells = Cells { offsets: vec![0], ..Default::default() };
    let (mut kept, mut at) = (vec![], 0);
    for (e, &t) in mesh.types.iter().enumerate() {
        let n = match t {
            1 => 1,
            3 => 2,
            5 => 3,
            9 | 10 => 4,
            other => kf_core::volume::nodes_of(other).unwrap_or(4),
        };
        if dimension(t) == top {
            cells.types.push(t);
            cells.conn.extend_from_slice(&mesh.conn[at..at + n]);
            cells.offsets.push(cells.conn.len());
            kept.push(e);
        }
        at += n;
    }
    let mut data = Section::default();
    let pick = |v: &[i64]| kept.iter().map(|&e| v[e] as f32).collect::<Vec<f32>>();
    if mesh.physical.iter().any(|&p| p != 0) {
        data.cell.push(("physical".into(), pick(&mesh.physical)));
    }
    if mesh.entity.iter().any(|&p| p != 0) {
        data.cell.push(("entity".into(), pick(&mesh.entity)));
    }
    // Node data by the node's place, element data by the element's place among those that are shown.
    for (name, v) in view_columns(&node_views, |tag| node_slot(&mesh.tags, tag), mesh.positions.len()) {
        data.point.push((name, v));
    }
    let element_slot: FxHashMap<u64, usize> = kept.iter().enumerate().map(|(i, &e)| (mesh.element_tags[e], i)).collect();
    for (name, v) in view_columns(&element_views, |tag| element_slot.get(&tag).copied(), kept.len()) {
        data.cell.push((name, v));
    }
    Ok(build(mesh.positions, &cells, data))
}

/// The place of a node tag, found by a table made once.
fn node_slot(tags: &[u64], tag: u64) -> Option<usize> {
    // (Only used for a view whose entries are not in the order of the nodes.)
    tags.binary_search(&tag).ok().or_else(|| tags.iter().position(|&t| t == tag))
}

/// The attributes of views: one per component, named by the view (and its time if the name was taken).
fn view_columns(views: &[View], slot: impl Fn(u64) -> Option<usize>, len: usize) -> Vec<(String, Vec<f32>)> {
    let mut out: Vec<(String, Vec<f32>)> = vec![];
    for v in views {
        let mut name = v.name.clone();
        if out.iter().any(|(n, _)| n == &name || n.starts_with(&format!("{name}_"))) {
            name = format!("{} (t={})", v.name, v.time);
        }
        let mut cols = vec![vec![f32::NAN; len]; v.ncomp];
        for (tag, values) in &v.entries {
            if let Some(i) = slot(*tag) {
                for (k, x) in values.iter().enumerate() {
                    cols[k][i] = *x;
                }
            }
        }
        // (Interleaved, as the components of an attribute are given to `push_components`.)
        let flat: Vec<f32> = (0..len).flat_map(|i| cols.iter().map(move |c| c[i])).collect();
        push_components(&mut out, &name, v.ncomp, flat);
    }
    out
}

fn view_attrs(views: &[View], tags: &[u64], len: usize) -> Vec<kf_core::Attribute> {
    let index = node_index(tags);
    view_columns(views, |t| index(t).map(|i| i as usize), len).into_iter().map(|(n, v)| kf_core::Attribute::new(n, v)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use kf_core::volume::{HEX, TET};

    fn write(name: &str, bytes: &[u8]) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("kf_msh_{}_{name}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join(name);
        std::fs::write(&p, bytes).unwrap();
        p
    }

    fn volume(g: &Geometry) -> std::sync::Arc<kf_core::Volume> {
        match g {
            Geometry::Mesh(m) => m.volume.clone().expect("cells"),
            _ => panic!("a mesh"),
        }
    }

    /// Two tetrahedra that share a face, and the triangle of a boundary that is tagged, in version 2.2.
    const V2: &str = "$MeshFormat\n2.2 0 8\n$EndMeshFormat\n$Nodes\n5\n1 0 0 0\n2 1 0 0\n3 0 1 0\n4 0 0 1\n10 1 1 1\n$EndNodes\n\
        $Elements\n3\n1 2 2 7 7 1 2 3\n2 4 2 5 1 1 2 3 4\n3 4 2 6 1 2 3 4 10\n$EndElements\n\
        $NodeData\n1\n\"temperature\"\n1\n0.5\n3\n0\n1\n5\n1 1\n2 2\n3 3\n4 4\n10 10\n$EndNodeData\n\
        $ElementData\n1\n\"stress\"\n1\n0\n3\n0\n3\n2\n2 1 0 0\n3 0 2 0\n$EndElementData\n";

    #[test]
    fn a_version_2_mesh_shows_its_cells_with_their_tags_and_data() {
        let g = crate::load(&write("a.msh", V2.as_bytes())).unwrap();
        let v = volume(&g);
        assert_eq!(*v.types, vec![TET, TET]);
        // The tagged triangle is not shown (it would lie on the surface of the cells).
        let Geometry::Mesh(m) = &g else { panic!() };
        assert_eq!(m.indices.len() / 3, 6);
        let cell = |n: &str| v.cell_attrs.iter().find(|a| a.name == n).map(|a| a.values.clone());
        assert_eq!(cell("physical"), Some(vec![5.0, 6.0]));
        assert_eq!(cell("entity"), Some(vec![1.0, 1.0]));
        assert_eq!(cell("stress_x"), Some(vec![1.0, 0.0]));
        assert_eq!(cell("stress_y"), Some(vec![0.0, 2.0]));
        // Node values: by the tag of the node, the last node has the tag 10.
        assert_eq!(v.point_attrs.iter().find(|a| a.name == "temperature").unwrap().values, vec![1.0, 2.0, 3.0, 4.0, 10.0]);
    }

    /// A hexahedron in version 4.1, as text and as bytes.
    fn v41(binary: bool) -> Vec<u8> {
        let corners: [[f64; 3]; 8] = [[0., 0., 0.], [1., 0., 0.], [1., 1., 0.], [0., 1., 0.], [0., 0., 1.], [1., 0., 1.], [1., 1., 1.], [0., 1., 1.]];
        let mut out = vec![];
        if binary {
            out.extend(b"$MeshFormat\n4.1 1 8\n");
            out.extend(1i32.to_le_bytes());
            out.extend(b"\n$EndMeshFormat\n$Nodes\n");
            for v in [1u64, 8, 1, 8] {
                out.extend(v.to_le_bytes());
            }
            for v in [3i32, 1, 0] {
                out.extend(v.to_le_bytes());
            }
            out.extend(8u64.to_le_bytes());
            (1..=8u64).for_each(|t| out.extend(t.to_le_bytes()));
            corners.iter().flatten().for_each(|x| out.extend(x.to_le_bytes()));
            out.extend(b"\n$EndNodes\n$Elements\n");
            for v in [1u64, 1, 1, 1] {
                out.extend(v.to_le_bytes());
            }
            for v in [3i32, 1, 5] {
                out.extend(v.to_le_bytes());
            }
            out.extend(1u64.to_le_bytes()); // one element in the block
            out.extend(1u64.to_le_bytes()); // its tag
            (1..=8u64).for_each(|t| out.extend(t.to_le_bytes()));
            out.extend(b"\n$EndElements\n");
        } else {
            let nodes: String = corners.iter().map(|c| format!("{} {} {}\n", c[0], c[1], c[2])).collect();
            out.extend(format!("$MeshFormat\n4.1 0 8\n$EndMeshFormat\n$Nodes\n1 8 1 8\n3 1 0 8\n1\n2\n3\n4\n5\n6\n7\n8\n{nodes}$EndNodes\n$Elements\n1 1 1 1\n3 1 5 1\n1 1 2 3 4 5 6 7 8\n$EndElements\n").as_bytes());
        }
        out
    }

    #[test]
    fn a_version_4_hexahedron_is_read_as_text_and_as_binary() {
        for binary in [false, true] {
            let g = crate::load(&write(if binary { "b.msh" } else { "t.msh" }, &v41(binary))).unwrap();
            let v = volume(&g);
            assert_eq!((v.types.to_vec(), v.positions.len(), v.positions[6]), (vec![HEX], 8, Vec3::ONE), "binary: {binary}");
            assert_eq!(v.cell_attrs.iter().find(|a| a.name == "entity").unwrap().values, vec![1.0]);
        }
    }

    #[test]
    fn unsupported_files_are_refused() {
        assert!(crate::load(&write("c.msh", b"$MeshFormat\n3.0 0 8\n$EndMeshFormat\n")).is_err());
        assert!(crate::load(&write("d.msh", b"hello")).is_err());
    }
}
