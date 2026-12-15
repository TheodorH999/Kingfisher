//! File loaders (STL, PLY, SU2, legacy VTK, VTK XML `.vtu` and `.vtp`, OpenFOAM cases; HDF5 later).
use kf_core::{FrameData, Geometry, Topology};
use std::path::Path;

mod ensight;
mod foam;
mod gmsh;
mod grid;
mod obj;
mod ply;
mod sequence;
mod stl;
mod su2;
mod su2_solution;
mod vtk;
mod vtu;

pub use sequence::{FrameFile, Group, expand_dirs, find_siblings, group, is_supported, sequence_of};

#[derive(Debug)]
pub enum LoadError {
    Io(std::io::Error),
    Format(String),
    UnsupportedExtension(String),
}

impl std::fmt::Display for LoadError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            LoadError::Io(e) => write!(f, "I/O error: {e}"),
            LoadError::Format(s) => write!(f, "format error: {s}"),
            LoadError::UnsupportedExtension(e) => write!(f, "unsupported file type: .{e}"),
        }
    }
}
impl std::error::Error for LoadError {}
impl From<std::io::Error> for LoadError {
    fn from(e: std::io::Error) -> Self {
        LoadError::Io(e)
    }
}

/// Load a geometry file, dispatching on the extension. Meshes also get their edge
/// adjacency (used for wireframe and feature edges).
pub fn load(path: &Path) -> Result<Geometry, LoadError> {
    let mut g = load_lite(path)?;
    // (A volume mesh brings its own: the outlines of its cells' faces.)
    if let Geometry::Mesh(m) = &mut g
        && m.edges.is_empty()
    {
        m.compute_edges();
    }
    Ok(g)
}

/// Like [`load`] but without edge adjacency: for per-frame data that reuses the first frame's edges.
pub fn load_lite(path: &Path) -> Result<Geometry, LoadError> {
    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
    let mut g = if foam::case_of(path).is_some() {
        foam::load(path)
    } else if ensight::case_of(path).is_some() {
        ensight::load(path)
    } else if su2_solution::is_solution(path) {
        su2_solution::load(path)
    } else {
        match ext.as_str() {
            "stl" => stl::load(path),
            "ply" => ply::load(path),
            "obj" => obj::load(path),
            "msh" => gmsh::load(path),
            "su2" => su2::load(path),
            "vtk" => vtk::load(path),
            "vtu" | "vtp" | "vti" | "vts" | "vtr" | "pvtu" | "pvtp" | "pvti" | "pvts" | "pvtr" => vtu::load(path),
            _ => Err(LoadError::UnsupportedExtension(ext)),
        }
    }?;
    // Vectors stored as three scalar properties also get a magnitude to colour or filter by.
    kf_core::add_vector_magnitudes(g.attrs_mut());
    Ok(g)
}

/// Whether the meshes of a sequence in this format may differ from frame to frame (the cell formats, where a
/// solver may remesh). Their frames bring their own connectivity.
pub fn meshes_may_change(path: &Path) -> bool {
    foam::case_of(path).is_some()
        || ensight::case_of(path).is_some()
        || matches!(
            path.extension().and_then(|e| e.to_str()).map(str::to_ascii_lowercase).as_deref(),
            Some("vtk" | "vtu" | "vtp" | "vti" | "vts" | "vtr" | "pvtu" | "pvtp" | "pvti" | "pvts" | "pvtr")
        )
}

/// A loaded geometry as a frame of the sequence it belongs to.
pub fn frame_of(path: &Path, g: Geometry) -> FrameData {
    if meshes_may_change(path) { g.into_frame_with_mesh() } else { g.into_frame() }
}

/// Load one frame of a sequence, validating it against the sequence topology.
pub fn load_frame(path: &Path, topology: &Topology) -> Result<FrameData, LoadError> {
    let g = load_lite(path)?;
    topology.check(&g, meshes_may_change(path)).map_err(LoadError::Format)?;
    Ok(frame_of(path, g))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The time series of parallel files `gen_testdata` writes (`vtk/parallel_series`): one sequence of ten frames for each kind,
    /// whose pieces are not opened besides it, and the same as a ParaView collection.
    #[test]
    fn parallel_files_make_sequences_by_their_numbers_or_a_collection() {
        let Some(root) = std::env::var_os("KF_TESTDATA").map(|d| std::path::PathBuf::from(d).join("vtk").join("parallel_series")).filter(|d| d.is_dir()) else {
            eprintln!("skipped: no KF_TESTDATA with the parallel series");
            return;
        };
        let wave = |f: &kf_core::FrameData| f.attrs.iter().find(|a| a.name == "wave").expect("wave").values.clone();
        for (ext, parallel) in [("vti", "pvti"), ("vtr", "pvtr"), ("vts", "pvts"), ("vtu", "pvtu"), ("vtp", "pvtp")] {
            // The pieces of every frame are in the folder too, and stay out.
            let files = expand_dirs(vec![root.join(ext)]);
            assert_eq!(files.len(), 10, "{ext}: {files:?}");
            assert!(files.iter().all(|f| f.extension().is_some_and(|e| e == parallel)), "{ext}");
            let groups = group(&files);
            assert_eq!(groups.len(), 1, "{ext}");
            assert_eq!((groups[0].name.as_str(), groups[0].frames.len()), ("wave", 10), "{ext}");
            let first = load(&groups[0].frames[0].path).unwrap();
            let topology = Topology::of(&first);
            let frames: Vec<_> = groups[0].frames.iter().map(|f| load_frame(&f.path, &topology).unwrap_or_else(|e| panic!("{ext}: {e}"))).collect();
            // The wave travels: the data differs from frame to frame, over the same points.
            assert!(frames.iter().all(|f| f.positions.len() == frames[0].positions.len()), "{ext}");
            assert!(wave(&frames[0]) != wave(&frames[5]), "{ext}");
        }
        // A collection of the `.pvtu` files of the time steps: ten frames, by their times.
        let pvd = root.join("pvd").join("run.pvd");
        let groups = group(std::slice::from_ref(&pvd));
        assert_eq!((groups.len(), groups[0].frames.len()), (1, 10));
        assert!(groups[0].frames.iter().all(|f| f.path.extension().is_some_and(|e| e == "pvtu")));
        assert!(groups[0].frames.windows(2).all(|w| w[0].number < w[1].number));
        assert!(load(&groups[0].frames[9].path).is_ok());
        // The folder with only the collection opens as that and nothing else.
        assert_eq!(expand_dirs(vec![root.join("pvd")]), vec![pvd]);
    }

    #[test]
    fn loaded_vectors_come_with_a_magnitude_attribute() {
        let dir = std::env::temp_dir().join(format!("kf-io-vec-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("v.ply");
        std::fs::write(&path, "ply\nformat ascii 1.0\nelement vertex 2\nproperty float x\nproperty float y\nproperty float z\nproperty float vx\nproperty float vy\nproperty float vz\nend_header\n0 0 0 3 4 0\n1 1 1 0 0 2\n").unwrap();
        let g = load(&path).unwrap();
        let names: Vec<_> = g.attrs().iter().map(|a| a.name.as_str()).collect();
        assert_eq!(names, vec!["vx", "vy", "vz", "v magnitude"]);
        assert_eq!(g.attrs()[3].values, vec![5.0, 2.0]);
        // Sequence frames go through the same path.
        let f = load_frame(&path, &Topology::of(&g)).unwrap();
        assert_eq!(f.attrs.len(), 4);
        std::fs::remove_dir_all(dir).ok();
    }
}
