//! SU2 meshes (`.su2`): the native mesh format of the SU2 solver. Text, with `NDIME=`, `NELEM=` and `NPOIN=` blocks
//! (and `NMARK=` blocks for the boundaries).
//!
//! The elements use the VTK numbers (line 3, triangle 5, quadrilateral 9, tetrahedron 10, hexahedron 12, prism 13,
//! pyramid 14). The boundary markers are not shown: they would lie on the surface of the cells, or (in 2D) on their
//! edges. A mesh of several zones shows the first one.
use crate::LoadError;
use crate::vtk::{Cells, Section, build};
use glam::Vec3;
use kf_core::Geometry;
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

/// A line without its comment (from a `%`) and the blanks around it.
fn clean(line: &str) -> &str {
    line.split('%').next().unwrap_or("").trim()
}

/// The value of a `NAME= value` line, if this is one.
fn keyword<'a>(line: &'a str, name: &str) -> Option<&'a str> {
    let rest = line.strip_prefix(name)?;
    Some(rest.trim_start().strip_prefix('=')?.trim())
}

pub fn load(path: &Path) -> Result<Geometry, LoadError> {
    let text = String::from_utf8_lossy(&std::fs::read(path)?).into_owned();
    let mut lines = text.lines().map(clean).filter(|l| !l.is_empty());

    let mut dims = 3usize;
    let mut points: Vec<Vec3> = vec![];
    let mut cells = Cells { offsets: vec![0], ..Default::default() };
    let (mut seen_elements, mut seen_points) = (false, false);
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
        }
        // (The markers, and anything else, are passed over: their element lines are not keywords.)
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
    Ok(build(points, &cells, Section::default()))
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
    fn a_3d_mesh_shows_its_cells_and_not_the_boundary_markers() {
        let g = crate::load(&write("a.su2", TETS)).unwrap();
        let Geometry::Mesh(m) = &g else { panic!("a mesh") };
        assert_eq!(*m.volume.as_ref().expect("cells").types, vec![TET, TET]);
        // Six outer faces: the shared one is inside. The marker adds none.
        assert_eq!(m.indices.len() / 3, 6);
        assert_eq!(m.positions.len(), 5);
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
