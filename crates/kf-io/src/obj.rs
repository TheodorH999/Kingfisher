//! Wavefront OBJ: vertices (`v`, with a colour if they have three more numbers) and faces (`f`, polygons are cut into
//! triangles). Normals, texture coordinates, materials and groups are not used; the normals are worked out. A file
//! without faces is a point cloud.
use crate::LoadError;
use glam::Vec3;
use kf_core::{Geometry, PointCloud, TriMesh};
use std::path::Path;

fn err<T>(s: impl Into<String>) -> Result<T, LoadError> {
    Err(LoadError::Format(format!("OBJ: {}", s.into())))
}

pub fn load(path: &Path) -> Result<Geometry, LoadError> {
    let bytes = std::fs::read(path)?;
    parse(&String::from_utf8_lossy(&bytes))
}

fn parse(text: &str) -> Result<Geometry, LoadError> {
    let (mut positions, mut colors): (Vec<Vec3>, Vec<[u8; 4]>) = (vec![], vec![]);
    let mut indices: Vec<u32> = vec![];
    let mut coloured = true;
    let mut pending = String::new();
    for raw in text.lines() {
        // A backslash at the end of a line goes on in the next.
        let line = raw.split('#').next().unwrap_or("").trim_end();
        if let Some(head) = line.strip_suffix('\\') {
            pending.push_str(head);
            pending.push(' ');
            continue;
        }
        let joined;
        let line = if pending.is_empty() {
            line
        } else {
            joined = std::mem::take(&mut pending) + line;
            &joined
        };
        let mut w = line.split_ascii_whitespace();
        match w.next() {
            Some("v") => {
                let n: Vec<f32> = w.filter_map(|x| x.parse().ok()).collect();
                if n.len() < 3 {
                    return err(format!("a vertex needs three numbers: '{line}'"));
                }
                positions.push(Vec3::new(n[0], n[1], n[2]));
                if n.len() >= 6 {
                    let c = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
                    colors.push([c(n[3]), c(n[4]), c(n[5]), 255]);
                } else {
                    coloured = false;
                }
            }
            Some("f") => {
                // `7`, `7/1`, `7//2` or `7/1/2`; a negative number counts back from the last vertex so far.
                let face: Vec<u32> = w
                    .filter_map(|x| {
                        let i: i64 = x.split('/').next()?.parse().ok()?;
                        let at = if i < 0 { positions.len() as i64 + i } else { i - 1 };
                        (0..positions.len() as i64).contains(&at).then_some(at as u32)
                    })
                    .collect();
                for k in 1..face.len().saturating_sub(1) {
                    indices.extend([face[0], face[k], face[k + 1]]);
                }
            }
            _ => {}
        }
    }
    if positions.is_empty() {
        return err("the file has no vertices");
    }
    if indices.is_empty() {
        let colors = (coloured && colors.len() == positions.len()).then_some(colors);
        return Ok(Geometry::Points(PointCloud { positions, colors, attrs: vec![] }));
    }
    let mut mesh = TriMesh { positions, indices, ..Default::default() };
    mesh.compute_normals();
    Ok(Geometry::Mesh(mesh))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn faces_of_any_form_are_cut_into_triangles() {
        let g = parse("# a square and a triangle\nv 0 0 0\nv 1 0 0\nv 1 1 0\nv 0 1 0\nvt 0 0\nvn 0 0 1\nf 1/1/1 2/1/1 3//1 4\nf -4 -3 -2\n").unwrap();
        let Geometry::Mesh(m) = g else { panic!("a mesh") };
        assert_eq!(m.indices, vec![0, 1, 2, 0, 2, 3, 0, 1, 2]);
        assert!((m.normals[0] - Vec3::Z).length() < 1e-5);
    }

    #[test]
    fn no_faces_is_a_cloud_and_colours_are_kept() {
        let Geometry::Points(p) = parse("v 0 0 0 1 0 0\nv 1 1 1 0 0 0.5\n").unwrap() else { panic!("points") };
        assert_eq!(p.colors.unwrap(), vec![[255, 0, 0, 255], [0, 0, 128, 255]]);
        assert!(parse("f 1 2 3\n").is_err());
        // A line that goes on, and a face that names a vertex that is not there.
        let Geometry::Mesh(m) = parse("v 0 0 0\nv 1 0 \\\n 0\nv 0 1 0\nf 1 2 3\nf 1 2 9\n").unwrap() else { panic!("a mesh") };
        assert_eq!(m.indices.len(), 3);
    }
}
