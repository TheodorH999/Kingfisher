//! SU2 meshes (`.su2`): the native mesh format of the SU2 solver. Text, with `NDIME=`, `NELEM=` and `NPOIN=` blocks
//! (and `NMARK=` blocks for the boundaries).
//!
//! The elements use the VTK numbers (line 3, triangle 5, quadrilateral 9, tetrahedron 10, hexahedron 12, prism 13,
//! pyramid 14). The boundary markers are not drawn (they would lie on the surface of the cells, or in 2D on their
//! edges); they become cell data instead: `marker <name>` is 1 for the cells with a face (an edge in 2D) on that
//! marker, and `marker` numbers the first marker of a cell by its place in the file (1, 2, ...; 0 for the cells that
//! touch none). A mesh of several zones shows the first one.
use crate::LoadError;
use crate::vtk::{Cells, Section, build, volume_faces};
use glam::Vec3;
use kf_core::Geometry;
use rustc_hash::FxHashMap;
use std::path::Path;

fn err<T>(s: impl Into<String>) -> Result<T, LoadError> {
    Err(LoadError::Format(format!("SU2: {}", s.into())))
}

/// The number of nodes of an element type, if it is one SU2 uses.
fn nodes_of(ty: u8) -> Option<usize> {
    Some(match ty {
        3 => 2,
        5 => 3,
        9 | 10 => 4,
        12 => 8,
        13 => 6,
        14 => 5,
        _ => return None,
    })
}

/// A boundary marker: its name and its elements, as lists of nodes.
struct Marker {
    name: String,
    elements: Vec<Vec<u32>>,
}

/// What identifies a face or an edge, whatever its corners are numbered from.
fn face_key(nodes: &[u32]) -> [u32; 4] {
    let mut key = [u32::MAX; 4];
    key[..nodes.len().min(4)].copy_from_slice(&nodes[..nodes.len().min(4)]);
    key.sort_unstable();
    key
}

/// The cell data the markers make: one 0/1 attribute for each marker that touches a cell, and the number of the first.
fn marker_data(cells: &Cells, markers: &[Marker]) -> Vec<(String, Vec<f32>)> {
    let mut at: FxHashMap<[u32; 4], Vec<usize>> = FxHashMap::default();
    for (m, marker) in markers.iter().enumerate() {
        for e in &marker.elements {
            at.entry(face_key(e)).or_default().push(m);
        }
    }
    let n = cells.len();
    let mut columns = vec![vec![0.0f32; n]; markers.len()];
    let mut first = vec![0.0f32; n];
    for c in 0..n {
        let conn = cells.cell(c);
        let faces: Vec<Vec<u32>> = match volume_faces(cells.types[c]) {
            Some(f) => f.iter().map(|f| f.iter().map(|&i| conn[i]).collect()).collect(),
            // A flat cell has the edges between its corners.
            None => (0..conn.len()).map(|i| vec![conn[i], conn[(i + 1) % conn.len()]]).collect(),
        };
        for f in faces {
            for &m in at.get(&face_key(&f)).into_iter().flatten() {
                columns[m][c] = 1.0;
                if first[c] == 0.0 {
                    first[c] = m as f32 + 1.0;
                }
            }
        }
    }
    let mut out = vec![];
    for (marker, column) in markers.iter().zip(columns) {
        if column.contains(&1.0) {
            let mut name = format!("marker {}", marker.name);
            if out.iter().any(|(n, _)| n == &name) {
                name += " (2)";
            }
            out.push((name, column));
        }
    }
    if !out.is_empty() {
        out.push(("marker".to_string(), first));
    }
    out
}

/// A line without its comment (from a `%`) and the blanks around it.
fn clean(line: &str) -> &str {
    line.split('%').next().unwrap_or("").trim()
}

/// The value of a `NAME= value` line, if this is one.
fn keyword<'a>(line: &'a str, name: &str) -> Option<&'a str> {
    let rest = line.strip_prefix(name)?;
    Some(rest.trim_start().strip_prefix('=')?.trim())
}

/// A mesh as the file has it: the points, the cells and the data the markers make of them.
pub(crate) struct Mesh {
    pub points: Vec<Vec3>,
    pub cells: Cells,
    marker_cells: Vec<(String, Vec<f32>)>,
}

impl Mesh {
    /// The mesh to show, with data at its points (the values of a solution, one for each point).
    pub fn build(&self, point: Vec<(String, Vec<f32>)>) -> Geometry {
        build(self.points.clone(), &self.cells, Section { cell: self.marker_cells.clone(), point })
    }
}

pub fn load(path: &Path) -> Result<Geometry, LoadError> {
    Ok(read(path)?.build(vec![]))
}

/// The mesh of a file, which is read again only when it changed: the frames of a solution sequence share one.
pub(crate) fn read_cached(path: &Path) -> Result<std::sync::Arc<Mesh>, LoadError> {
    use std::sync::{Arc, Mutex};
    type Last = Option<(std::path::PathBuf, Option<std::time::SystemTime>, Arc<Mesh>)>;
    static LAST: Mutex<Last> = Mutex::new(None);
    let stamp = std::fs::metadata(path).and_then(|m| m.modified()).ok();
    if let Some((p, t, m)) = LAST.lock().unwrap_or_else(|e| e.into_inner()).as_ref()
        && p == path
        && *t == stamp
    {
        return Ok(m.clone());
    }
    let mesh = Arc::new(read(path)?);
    *LAST.lock().unwrap_or_else(|e| e.into_inner()) = Some((path.to_path_buf(), stamp, mesh.clone()));
    Ok(mesh)
}

fn read(path: &Path) -> Result<Mesh, LoadError> {
    let text = String::from_utf8_lossy(&std::fs::read(path)?).into_owned();
    let mut lines = text.lines().map(clean).filter(|l| !l.is_empty());

    let mut dims = 3usize;
    let mut points: Vec<Vec3> = vec![];
    let mut cells = Cells { offsets: vec![0], ..Default::default() };
    let (mut seen_elements, mut seen_points) = (false, false);
    let mut markers: Vec<Marker> = vec![];
    while let Some(line) = lines.next() {
        if let Some(v) = keyword(line, "NDIME") {
            dims = match v.parse::<usize>() {
                Ok(d @ (2 | 3)) => d,
                _ => return err(format!("NDIME= {v}: only 2 and 3 are possible")),
            };
        } else if keyword(line, "IZONE").is_some() && (seen_elements || seen_points) {
            // The next zone.
            break;
        } else if let Some(v) = keyword(line, "NELEM") {
            let n = v.split_whitespace().next().and_then(|n| n.parse::<usize>().ok()).ok_or_else(|| LoadError::Format("SU2: NELEM= needs a number".into()))?;
            cells.types.reserve(n.min(1 << 26));
            for i in 0..n {
                let Some(l) = lines.next() else { return err(format!("the file ends after {i} of {n} elements")) };
                let mut w = l.split_whitespace();
                let ty = w.next().and_then(|t| t.parse::<u8>().ok());
                let Some(nodes) = ty.and_then(nodes_of) else { return err(format!("element {i}: '{l}' is not an element type SU2 uses")) };
                for _ in 0..nodes {
                    match w.next().and_then(|t| t.parse::<u32>().ok()) {
                        Some(p) => cells.conn.push(p),
                        None => return err(format!("element {i} has too few node numbers")),
                    }
                }
                cells.types.push(ty.expect("checked"));
                cells.offsets.push(cells.conn.len());
            }
            seen_elements = true;
        } else if let Some(v) = keyword(line, "NPOIN") {
            // (A second number, the number of points without halo, may follow.)
            let n = v.split_whitespace().next().and_then(|n| n.parse::<usize>().ok()).ok_or_else(|| LoadError::Format("SU2: NPOIN= needs a number".into()))?;
            points.reserve(n.min(1 << 26));
            for i in 0..n {
                let Some(l) = lines.next() else { return err(format!("the file ends after {i} of {n} points")) };
                let mut w = l.split_whitespace().map(|t| t.parse::<f32>());
                let mut coord = || w.next().and_then(Result::ok);
                let (x, y) = (coord(), coord());
                let z = if dims == 3 { coord() } else { Some(0.0) };
                let (Some(x), Some(y), Some(z)) = (x, y, z) else { return err(format!("point {i}: '{l}' has no {dims} coordinates")) };
                points.push(Vec3::new(x, y, z));
            }
            seen_points = true;
        } else if let Some(name) = keyword(line, "MARKER_TAG") {
            markers.push(Marker { name: name.to_string(), elements: vec![] });
        } else if let Some(v) = keyword(line, "MARKER_ELEMS") {
            let n = v.parse::<usize>().map_err(|_| LoadError::Format("SU2: MARKER_ELEMS= needs a number".into()))?;
            let Some(marker) = markers.last_mut() else { return err("MARKER_ELEMS= comes before a MARKER_TAG=") };
            for i in 0..n {
                let Some(l) = lines.next() else { return err(format!("marker {}: the file ends after {i} of {n} elements", marker.name)) };
                let mut w = l.split_whitespace();
                let Some(nodes) = w.next().and_then(|t| t.parse::<u8>().ok()).and_then(nodes_of) else {
                    return err(format!("marker {}: '{l}' is not an element type SU2 uses", marker.name));
                };
                let ids: Vec<u32> = w.take(nodes).filter_map(|t| t.parse().ok()).collect();
                if ids.len() != nodes {
                    return err(format!("marker {}: element {i} has too few node numbers", marker.name));
                }
                marker.elements.push(ids);
            }
        }
    }
    if points.is_empty() {
        return err("the file has no points (NPOIN=)");
    }
    if cells.types.is_empty() {
        return err("the file has no elements (NELEM=)");
    }
    if let Some(p) = cells.conn.iter().find(|&&p| p as usize >= points.len()) {
        return err(format!("an element uses point {p}, but there are {} points", points.len()));
    }
    let marker_cells = marker_data(&cells, &markers);
    Ok(Mesh { points, cells, marker_cells })
}

#[cfg(test)]
mod tests {
    use super::*;
    use kf_core::volume::{HEX, TET};

    fn write(name: &str, text: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("kf_su2_{}_{name}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join(name);
        std::fs::write(&p, text).unwrap();
        p
    }

    /// Two tetrahedra that share a face, with the triangles of a boundary marker.
    const TETS: &str = "% a comment\nNDIME= 3\nNELEM= 2\n10 0 1 2 3 0\n10 1 2 3 4 1\nNPOIN= 5\n0 0 0 0\n1 0 0 1\n0 1 0 2\n0 0 1 3\n1 1 1 4\n\
        NMARK= 1\nMARKER_TAG= wall\nMARKER_ELEMS= 1\n5 0 1 2\n";

    #[test]
    fn a_3d_mesh_shows_its_cells_and_does_not_draw_the_boundary_markers() {
        let g = crate::load(&write("a.su2", TETS)).unwrap();
        let Geometry::Mesh(m) = &g else { panic!("a mesh") };
        assert_eq!(*m.volume.as_ref().expect("cells").types, vec![TET, TET]);
        // Six outer faces: the shared one is inside. The marker adds none.
        assert_eq!(m.indices.len() / 3, 6);
    }

    #[test]
    fn the_markers_become_cell_data() {
        // The triangle of the marker is the face 0 1 2 of the first tetrahedron; the second touches it only at an edge.
        let text = TETS.to_string() + "MARKER_TAG= inlet\nMARKER_ELEMS= 1\n5 1 2 4\n";
        let Geometry::Mesh(m) = crate::load(&write("e.su2", &text)).unwrap() else { panic!() };
        let v = m.volume.as_ref().unwrap();
        let cell = |n: &str| v.cell_attrs.iter().find(|a| a.name == n).map(|a| a.values.clone());
        assert_eq!(cell("marker wall"), Some(vec![1.0, 0.0]));
        assert_eq!(cell("marker inlet"), Some(vec![0.0, 1.0]));
        assert_eq!(cell("marker"), Some(vec![1.0, 2.0]));
        // Without markers there is no such data.
        let Geometry::Mesh(m) = crate::load(&write("f.su2", "NDIME= 3\nNELEM= 1\n10 0 1 2 3\nNPOIN= 4\n0 0 0\n1 0 0\n0 1 0\n0 0 1\n")).unwrap() else {
            panic!()
        };
        assert!(m.volume.as_ref().unwrap().cell_attrs.is_empty());
    }

    #[test]
    fn the_edges_of_a_2d_mesh_carry_the_markers() {
        let flat = "NDIME= 2\nNELEM= 2\n5 0 1 2\n5 1 3 2\nNPOIN= 4\n0 0\n1 0\n0 1\n1 1\nNMARK= 2\nMARKER_TAG= bottom\nMARKER_ELEMS= 1\n3 0 1\nMARKER_TAG= far\nMARKER_ELEMS= 1\n3 1 3\n";
        let Geometry::Mesh(m) = crate::load(&write("g.su2", flat)).unwrap() else { panic!() };
        // (A flat mesh has its cell data at its vertices, which a cell has to itself when its data differs.)
        let names: Vec<_> = m.attrs.iter().map(|a| a.name.as_str()).collect();
        assert_eq!(names, vec!["marker bottom", "marker far", "marker"], "{names:?}");
        let mut seen: Vec<f32> = m.attrs[2].values.clone();
        seen.sort_by(f32::total_cmp);
        seen.dedup();
        assert_eq!(seen, vec![1.0, 2.0]);
    }

    #[test]
    fn a_2d_mesh_lies_in_the_plane_and_a_hexahedron_is_a_hexahedron() {
        let flat = "NDIME= 2\nNELEM= 2\n5 0 1 2 0\n9 1 3 4 2 1\nNPOIN= 5\n0.0 0.0 0\n1.0 0.0 1\n0.0 1.0 2\n2.0 0.0 3\n2.0 1.0 4\n";
        let Geometry::Mesh(m) = crate::load(&write("b.su2", flat)).unwrap() else { panic!() };
        assert!(m.positions.iter().all(|p| p.z == 0.0));
        assert_eq!(m.indices.len() / 3, 3, "a triangle and a quadrilateral cut in two");
        let cube = "NDIME= 3\nNELEM= 1\n12 0 1 3 2 4 5 7 6 0\nNPOIN= 8\n0 0 0\n1 0 0\n0 1 0\n1 1 0\n0 0 1\n1 0 1\n0 1 1\n1 1 1\n";
        let Geometry::Mesh(m) = crate::load(&write("c.su2", cube)).unwrap() else { panic!() };
        assert_eq!(*m.volume.as_ref().unwrap().types, vec![HEX]);
    }

    #[test]
    fn a_broken_file_gives_a_message() {
        let msg = |t: &str| match crate::load(&write("d.su2", t)) {
            Err(LoadError::Format(m)) => m,
            other => panic!("an error, got {:?}", other.map(|_| ())),
        };
        assert!(msg("NDIME= 3\nNPOIN= 1\n0 0 0 0\n").contains("no elements"));
        assert!(msg("NDIME= 3\nNELEM= 1\n10 0 1 2 3\nNPOIN= 2\n0 0 0\n1 0 0\n").contains("point 2, but there are 2"));
        assert!(msg("NDIME= 3\nNELEM= 1\n99 0 1 2\nNPOIN= 3\n0 0 0\n1 0 0\n0 1 0\n").contains("not an element type"));
        assert!(msg("NDIME= 3\nNELEM= 2\n5 0 1 2\n").contains("ends after 1 of 2"));
    }
}
