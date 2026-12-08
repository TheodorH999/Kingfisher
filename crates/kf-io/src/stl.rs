use crate::LoadError;
use glam::Vec3;
use kf_core::{Geometry, TriMesh};
use std::{fs::File, io::BufReader, path::Path};

pub fn load(path: &Path) -> Result<Geometry, LoadError> {
    let mut r = BufReader::new(File::open(path)?);
    // stl_io merges identical vertices while reading.
    let m = stl_io::read_stl(&mut r).map_err(|e| LoadError::Format(e.to_string()))?;
    let mut mesh = TriMesh {
        positions: m.vertices.iter().map(|v| Vec3::from(v.0)).collect(),
        normals: Vec::new(),
        attrs: Vec::new(),
        edges: Vec::new(),
        volume: None,
        indices: m.faces.iter().flat_map(|f| f.vertices.map(|i| i as u32)).collect(),
    };
    mesh.compute_normals();
    Ok(Geometry::Mesh(mesh))
}
