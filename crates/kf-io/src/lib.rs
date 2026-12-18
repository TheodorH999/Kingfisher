//! File loaders (STL, PLY, SU2, legacy VTK, VTK XML `.vtu` and `.vtp`, OpenFOAM cases; HDF5 later).
use kf_core::{FrameData, Geometry, Topology};
use std::path::Path;

mod ensight;
mod foam;
mod gmsh;
mod grid;
mod highorder;
mod highorder_tables;
mod obj;
mod ply;
mod select;
mod sequence;
mod stl;
mod su2;
mod su2_solution;
mod subset;
mod vtk;
mod vtu;

#[cfg(test)]
mod hostile;

/// What a file is not believed beyond. A few bytes of compressed data can stand for gigabytes, and a few bytes that only
/// give the sizes of a grid can stand for any number of points, so these are set by the machine (or by the user).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Limits {
    /// The most that one array of a file may inflate to (bytes).
    pub inflated: usize,
    /// The most points a grid that is only given by its sizes may have.
    pub grid_points: usize,
}

impl Limits {
    /// What can be set at all: below the lowest a real file does not fit, above the highest there is no protection.
    pub const INFLATED_RANGE: (usize, usize) = (64 << 20, 64 << 30);
    pub const GRID_POINTS_RANGE: (usize, usize) = (1 << 20, 1 << 31);

    /// The limits that suit a machine with `total` bytes of memory: an array may inflate to a quarter of it, and a grid
    /// may have as many points as take that much at about 48 bytes each (the points, the cells and their data).
    pub fn for_memory(total: u64) -> Limits {
        let inflated = (total / 4).clamp(256 << 20, 16 << 30) as usize;
        Limits { inflated, grid_points: inflated / 48 }.clamped()
    }

    /// The same, brought into [`Self::INFLATED_RANGE`] and [`Self::GRID_POINTS_RANGE`].
    pub fn clamped(self) -> Limits {
        Limits {
            inflated: self.inflated.clamp(Self::INFLATED_RANGE.0, Self::INFLATED_RANGE.1),
            grid_points: self.grid_points.clamp(Self::GRID_POINTS_RANGE.0, Self::GRID_POINTS_RANGE.1),
        }
    }
}

impl Default for Limits {
    /// Before anything is set: what suits a machine of 16 GB.
    fn default() -> Self {
        Limits { inflated: 4 << 30, grid_points: 1 << 28 }
    }
}

static INFLATED: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(4 << 30);
static GRID_POINTS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(1 << 28);

/// Set the limits the readers keep to (for readers that are running, from the next array on).
pub fn set_limits(l: Limits) {
    let l = l.clamped();
    INFLATED.store(l.inflated, std::sync::atomic::Ordering::Relaxed);
    GRID_POINTS.store(l.grid_points, std::sync::atomic::Ordering::Relaxed);
}

/// The limits the readers keep to now.
pub fn limits() -> Limits {
    Limits { inflated: INFLATED.load(std::sync::atomic::Ordering::Relaxed), grid_points: GRID_POINTS.load(std::sync::atomic::Ordering::Relaxed) }
}

pub(crate) fn max_inflated() -> usize {
    limits().inflated
}

/// How much to reserve for a list that a file says has `n` items, when `left` bytes of the file are left to hold them:
/// no more than they could be, so that a file that lies about its counts runs out of data, not memory.
pub(crate) fn reserve(n: usize, left: usize) -> usize {
    n.min(left)
}

/// The file `name` that a file in `dir` points at, if it lies in `dir` or below it: an absolute path, or one that goes
/// up out of `dir` with `..`, is not followed (a data file must not make the program read where it was not pointed).
pub(crate) fn inside(dir: &Path, name: &str) -> Option<std::path::PathBuf> {
    use std::path::Component;
    let rel = Path::new(name);
    let mut depth = 0i32;
    for c in rel.components() {
        match c {
            Component::Normal(_) => depth += 1,
            Component::ParentDir => depth -= 1,
            Component::CurDir => {}
            Component::RootDir | Component::Prefix(_) => return None,
        }
        if depth < 0 {
            return None;
        }
    }
    (depth > 0).then(|| dir.join(rel))
}

pub use select::{Attrs, Select};
pub use sequence::{FrameFile, Group, expand_dirs, find_siblings, group, is_supported, sequence_of};
pub use subset::{Subset, Thin};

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
    load_select(path, &Select::all())
}

/// Like [`load`], reading only the attributes `select` wants.
pub fn load_select(path: &Path, select: &Select) -> Result<Geometry, LoadError> {
    let mut g = load_lite_select(path, select)?;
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
    load_lite_select(path, &Select::all())
}

/// Like [`load_lite`], reading only the attributes `select` wants.
pub fn load_lite_select(path: &Path, select: &Select) -> Result<Geometry, LoadError> {
    // A reader that fails on a file it did not expect (a bug) is an error of that file, not of the program.
    guarded(|| read_file(path, select))
}

/// Run a reader; if it panics, that is an error of the file.
fn guarded(read: impl FnOnce() -> Result<Geometry, LoadError> + std::panic::UnwindSafe) -> Result<Geometry, LoadError> {
    std::panic::catch_unwind(read).unwrap_or_else(|_| Err(LoadError::Format("the file could not be read (the reader failed on it)".into())))
}

/// [`load_lite`] without the net that catches a failing reader, for the fuzz targets (a panic is what they look for).
#[doc(hidden)]
pub fn load_unguarded(path: &Path) -> Result<Geometry, LoadError> {
    read_file(path, &Select::all())
}

/// [`load_unguarded`] reading only what `select` says.
#[doc(hidden)]
pub fn load_unguarded_select(path: &Path, select: &Select) -> Result<Geometry, LoadError> {
    read_file(path, select)
}

/// The names of the attributes a file has (before vectors get a magnitude), so that some can be chosen to be read.
pub fn attribute_names(path: &Path) -> Result<Vec<String>, LoadError> {
    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
    let skips = foam::case_of(path).is_some()
        || ensight::case_of(path).is_some()
        || matches!(ext.as_str(), "ply" | "vtk" | "vtu" | "vtp" | "vti" | "vts" | "vtr" | "pvtu" | "pvtp" | "pvti" | "pvts" | "pvtr");
    if !skips {
        // (The readers of the other formats read everything anyway.)
        return guarded(|| read_raw(path, &Select::all())).map(|g| g.attrs().iter().map(|a| a.name.clone()).collect());
    }
    let names = select::Names::default();
    let scan = Select::scan(names.clone());
    guarded(|| read_raw(path, &scan)).map(|_| names.list())
}

fn read_file(path: &Path, select: &Select) -> Result<Geometry, LoadError> {
    let mut g = read_raw(path, select)?;
    // Vectors stored as three scalar properties also get a magnitude to colour or filter by.
    kf_core::add_vector_magnitudes(g.attrs_mut());
    Ok(g)
}

fn read_raw(path: &Path, select: &Select) -> Result<Geometry, LoadError> {
    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
    // (The readers of cases choose among the fields, which the scan lists by their name without the component: what they
    // read is what is wanted.)
    let chooses_itself = foam::case_of(path).is_some() || ensight::case_of(path).is_some();
    let mut part_read = false;
    let mut g = if foam::case_of(path).is_some() {
        foam::load(path, select)
    } else if ensight::case_of(path).is_some() {
        ensight::load(path, select)
    } else if su2_solution::is_solution(path) {
        su2_solution::load(path)
    } else {
        match ext.as_str() {
            "stl" => stl::load(path),
            "ply" => match ply::load_part(path, select)? {
                // (A reader that read only the part has done what the subset does.)
                Some(g) => {
                    part_read = true;
                    Ok(g)
                }
                None => ply::load(path, select),
            },
            "obj" => obj::load(path),
            "msh" => gmsh::load(path),
            "su2" => su2::load(path),
            "vtk" => vtk::load(path, select),
            "vtu" | "vtp" | "vti" | "vts" | "vtr" | "pvtu" | "pvtp" | "pvti" | "pvts" | "pvtr" => vtu::load(path, select),
            _ => Err(LoadError::UnsupportedExtension(ext)),
        }
    }?;
    if !chooses_itself {
        select.apply(&mut g);
    }
    if !part_read {
        select.subset.apply(&mut g)?;
    }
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
    load_frame_select(path, topology, &Select::all())
}

/// Like [`load_frame`], reading only the attributes `select` wants.
pub fn load_frame_select(path: &Path, topology: &Topology, select: &Select) -> Result<FrameData, LoadError> {
    let g = load_lite_select(path, select)?;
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
