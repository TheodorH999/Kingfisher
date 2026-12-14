//! GPU-independent data model.
pub mod compare;
pub mod expr;
pub mod inside;
mod iso;
pub mod quality;
mod resample;
pub mod size;
pub mod slice;
pub mod streamline;
pub mod tensor;
pub use resample::{CellValues, VolumeGrid, resample};
pub mod volume;
pub use expr::{CONSTANTS, Expr, FunctionInfo, OPERATORS, TensorUse, functions};
pub use inside::{InsideGrid, inside_grid};
pub use quality::{EDGE_RATIO, MAX_ANGLE, MIN_ANGLE, QUALITY_NAMES, Quality, QualityReport, SCALED_JACOBIAN, triangle_quality, worst_at_vertices};
pub use size::{CELL_MAX_EDGE, CELL_MIN_EDGE, CELL_VOLUME, SizeKind, SizeReport, Stat, points_report, surface_report};
pub use slice::{slice_points, slice_segments};
pub use tensor::{tensor_components, tensors};
pub use volume::{Section, Volume};

use glam::Vec3;
use rustc_hash::FxHashMap;

#[derive(Clone, Copy, Debug)]
pub struct Bounds {
    pub min: Vec3,
    pub max: Vec3,
}

impl Bounds {
    pub const EMPTY: Bounds = Bounds { min: Vec3::splat(f32::INFINITY), max: Vec3::splat(f32::NEG_INFINITY) };

    pub fn from_points(p: &[Vec3]) -> Bounds {
        p.iter().fold(Self::EMPTY, |b, &v| Bounds { min: b.min.min(v), max: b.max.max(v) })
    }
    pub fn union(&self, o: &Bounds) -> Bounds {
        Bounds { min: self.min.min(o.min), max: self.max.max(o.max) }
    }
    /// The box around this one after `m` moved it (the corners are moved, so a rotated box grows).
    pub fn transformed(&self, m: &glam::Mat4) -> Bounds {
        if self.is_empty() {
            return *self;
        }
        let corner = |i: u32| {
            Vec3::new(
                if i & 1 == 0 { self.min.x } else { self.max.x },
                if i & 2 == 0 { self.min.y } else { self.max.y },
                if i & 4 == 0 { self.min.z } else { self.max.z },
            )
        };
        (0..8).fold(Self::EMPTY, |b, i| {
            let p = m.transform_point3(corner(i));
            Bounds { min: b.min.min(p), max: b.max.max(p) }
        })
    }
    pub fn is_empty(&self) -> bool {
        self.min.x > self.max.x
    }
    pub fn center(&self) -> Vec3 {
        (self.min + self.max) * 0.5
    }
    pub fn radius(&self) -> f32 {
        (self.max - self.min).length() * 0.5
    }
}

/// A named per-vertex scalar field.
#[derive(Clone, Debug)]
pub struct Attribute {
    pub name: String,
    pub values: Vec<f32>,
    /// (min, max) over finite values; (0, 1) if there are none.
    pub range: (f32, f32),
}

impl Attribute {
    pub fn new(name: impl Into<String>, values: Vec<f32>) -> Self {
        let (mut lo, mut hi) = (f32::INFINITY, f32::NEG_INFINITY);
        for &v in &values {
            if v.is_finite() {
                lo = lo.min(v);
                hi = hi.max(v);
            }
        }
        let range = if lo <= hi { (lo, hi) } else { (0.0, 1.0) };
        Self { name: name.into(), values, range }
    }
}

/// Groups of three scalar attributes that form a vector: `vx vy vz`, `velocity_x velocity_y velocity_z`,
/// `force.x force.y force.z` and so on. Returns each group's name (the common prefix without a
/// trailing separator) and the indices of its x, y and z components in `names`. Groups come in
/// the order of their x component.
pub fn vector_groups(names: &[String]) -> Vec<(String, [usize; 3])> {
    let split = |n: &str| -> Option<(String, usize)> {
        let last = n.chars().last()?.to_ascii_lowercase();
        let axis = ['x', 'y', 'z'].iter().position(|&c| c == last)?;
        let head = &n[..n.len() - last.len_utf8()];
        (!head.trim_end_matches(['_', '.']).is_empty()).then(|| (head.to_string(), axis))
    };
    let mut out = vec![];
    for (i, n) in names.iter().enumerate() {
        let Some((head, 0)) = split(n) else { continue };
        let find = |axis: usize| names.iter().position(|m| split(m) == Some((head.clone(), axis)));
        if let (Some(y), Some(z)) = (find(1), find(2)) {
            out.push((head.trim_end_matches(['_', '.']).to_string(), [i, y, z]));
        }
    }
    out
}

/// Name of the derived attribute holding the length of the vector `group`.
pub fn magnitude_name(group: &str) -> String {
    format!("{group} magnitude")
}

/// Add a `"<group> magnitude"` attribute for every vector group among `attrs` that has none yet.
pub fn add_vector_magnitudes(attrs: &mut Vec<Attribute>) {
    let names: Vec<String> = attrs.iter().map(|a| a.name.clone()).collect();
    for (group, [x, y, z]) in vector_groups(&names) {
        let name = magnitude_name(&group);
        if names.contains(&name) {
            continue;
        }
        let len = attrs[x].values.len();
        if attrs[y].values.len() != len || attrs[z].values.len() != len {
            continue;
        }
        let values = (0..len).map(|i| (attrs[x].values[i].powi(2) + attrs[y].values[i].powi(2) + attrs[z].values[i].powi(2)).sqrt()).collect();
        attrs.push(Attribute::new(name, values));
    }
}

/// Indexed triangle mesh with per-vertex normals.
#[derive(Default, Clone)]
pub struct TriMesh {
    pub positions: Vec<Vec3>,
    pub normals: Vec<Vec3>,
    pub indices: Vec<u32>,
    pub attrs: Vec<Attribute>,
    /// Unique edges with their adjacent triangles, see [`build_edges`]. May be empty
    /// (the renderer then builds them itself).
    pub edges: Vec<Edge>,
    /// The cells behind the surface, if the mesh is the outside of a volume mesh.
    pub volume: Option<std::sync::Arc<Volume>>,
}

/// A unique mesh edge: `[v0, v1, tri_a, tri_b]`. `tri_b` is [`EDGE_BOUNDARY`] for an edge
/// used by one triangle only and [`EDGE_NONMANIFOLD`] if three or more triangles share it.
pub type Edge = [u32; 4];
pub const EDGE_BOUNDARY: u32 = u32::MAX;
pub const EDGE_NONMANIFOLD: u32 = u32::MAX - 1;

/// Unique edges of an indexed triangle mesh together with their adjacent triangles.
pub fn build_edges(indices: &[u32]) -> Vec<Edge> {
    let mut map: FxHashMap<(u32, u32), Edge> = FxHashMap::default();
    map.reserve(indices.len() / 2);
    for (t, tri) in indices.as_chunks::<3>().0.iter().enumerate() {
        for (a, b) in [(tri[0], tri[1]), (tri[1], tri[2]), (tri[2], tri[0])] {
            let key = (a.min(b), a.max(b));
            map.entry(key).and_modify(|e| e[3] = if e[3] == EDGE_BOUNDARY { t as u32 } else { EDGE_NONMANIFOLD }).or_insert([
                key.0,
                key.1,
                t as u32,
                EDGE_BOUNDARY,
            ]);
        }
    }
    let mut edges: Vec<Edge> = map.into_values().collect();
    edges.sort_unstable(); // deterministic order, better memory locality
    edges
}

impl TriMesh {
    pub fn compute_edges(&mut self) {
        self.edges = build_edges(&self.indices);
    }

    /// Area-weighted smooth vertex normals.
    pub fn compute_normals(&mut self) {
        let mut n = vec![Vec3::ZERO; self.positions.len()];
        for t in self.indices.as_chunks::<3>().0 {
            let (a, b, c) = (t[0] as usize, t[1] as usize, t[2] as usize);
            let face_n = (self.positions[b] - self.positions[a]).cross(self.positions[c] - self.positions[a]);
            n[a] += face_n;
            n[b] += face_n;
            n[c] += face_n;
        }
        for v in &mut n {
            *v = v.try_normalize().unwrap_or(Vec3::Z);
        }
        self.normals = n;
    }
}

/// Point cloud with optional per-point RGBA colors.
#[derive(Default, Clone)]
pub struct PointCloud {
    pub positions: Vec<Vec3>,
    pub colors: Option<Vec<[u8; 4]>>,
    pub attrs: Vec<Attribute>,
}

#[derive(Clone)]
pub enum Geometry {
    Mesh(TriMesh),
    Points(PointCloud),
}

impl Geometry {
    pub fn positions(&self) -> &[Vec3] {
        match self {
            Geometry::Mesh(m) => &m.positions,
            Geometry::Points(p) => &p.positions,
        }
    }
    pub fn bounds(&self) -> Bounds {
        Bounds::from_points(self.positions())
    }
    pub fn attrs(&self) -> &[Attribute] {
        match self {
            Geometry::Mesh(m) => &m.attrs,
            Geometry::Points(p) => &p.attrs,
        }
    }
    pub fn attrs_mut(&mut self) -> &mut Vec<Attribute> {
        match self {
            Geometry::Mesh(m) => &mut m.attrs,
            Geometry::Points(p) => &mut p.attrs,
        }
    }
}

/// Per-frame data of a time sequence: only what changes between frames.
#[derive(Clone)]
pub struct FrameData {
    pub positions: Vec<Vec3>,
    /// Present for meshes (recomputed per frame).
    pub normals: Option<Vec<Vec3>>,
    /// Scalar fields of this frame (may change from frame to frame).
    pub attrs: Vec<Attribute>,
    pub bounds: Bounds,
    /// The frame's own surface, for the formats whose meshes may change from frame to frame (`.vtk`, `.vtu`, `.vtp`).
    pub mesh: Option<std::sync::Arc<FrameMesh>>,
}

/// The connectivity of one frame of a sequence whose meshes change, and the cells behind its surface.
#[derive(Clone, Default)]
pub struct FrameMesh {
    pub indices: Vec<u32>,
    pub edges: Vec<Edge>,
    pub volume: Option<std::sync::Arc<Volume>>,
}

impl FrameData {
    pub fn byte_size(&self) -> usize {
        (self.positions.len() + self.normals.as_ref().map_or(0, Vec::len)) * std::mem::size_of::<Vec3>()
            + self.attrs.iter().map(|a| a.values.len() * 4).sum::<usize>()
            + self
                .mesh
                .as_ref()
                .map_or(0, |m| m.indices.len() * 4 + m.edges.len() * std::mem::size_of::<Edge>() + m.volume.as_ref().map_or(0, |v| v.byte_size()))
    }
}

/// What must stay identical across the frames of a sequence
/// (for point clouds: nothing, the point count may change per frame).
#[derive(Clone, Debug)]
pub struct Topology {
    pub vertex_count: usize,
    /// `Some` for meshes, `None` for point clouds.
    pub indices: Option<Vec<u32>>,
}

impl Topology {
    pub fn of(g: &Geometry) -> Self {
        match g {
            Geometry::Mesh(m) => Topology { vertex_count: m.positions.len(), indices: Some(m.indices.clone()) },
            Geometry::Points(p) => Topology { vertex_count: p.positions.len(), indices: None },
        }
    }

    /// Bytes of one frame (positions + normals if mesh).
    pub fn frame_bytes(&self) -> usize {
        self.vertex_count * std::mem::size_of::<Vec3>() * if self.indices.is_some() { 2 } else { 1 }
    }

    /// Meshes must keep vertex count and connectivity (unless `may_change`: the format's meshes may differ from
    /// frame to frame); point clouds may change size freely.
    pub fn check(&self, g: &Geometry, may_change: bool) -> Result<(), String> {
        match (g, &self.indices) {
            (Geometry::Mesh(_), Some(_)) if may_change => Ok(()),
            (Geometry::Mesh(m), Some(idx)) => {
                if m.positions.len() != self.vertex_count {
                    Err(format!("vertex count changed ({} vs {})", m.positions.len(), self.vertex_count))
                } else if &m.indices != idx {
                    Err("mesh connectivity changed".into())
                } else {
                    Ok(())
                }
            }
            (Geometry::Points(_), None) => Ok(()),
            _ => Err("geometry type changed (mesh vs points)".into()),
        }
    }
}

impl Geometry {
    /// Keep only the per-frame data (drops indices and colors).
    pub fn into_frame(self) -> FrameData {
        let bounds = self.bounds();
        match self {
            Geometry::Mesh(m) => FrameData { positions: m.positions, normals: Some(m.normals), attrs: m.attrs, bounds, mesh: None },
            Geometry::Points(p) => FrameData { positions: p.positions, normals: None, attrs: p.attrs, bounds, mesh: None },
        }
    }

    /// Like [`Geometry::into_frame`], but a mesh keeps its connectivity too.
    pub fn into_frame_with_mesh(self) -> FrameData {
        let bounds = self.bounds();
        match self {
            Geometry::Mesh(m) => FrameData {
                mesh: Some(std::sync::Arc::new(FrameMesh { indices: m.indices, edges: m.edges, volume: m.volume })),
                positions: m.positions,
                normals: Some(m.normals),
                attrs: m.attrs,
                bounds,
            },
            Geometry::Points(p) => FrameData { positions: p.positions, normals: None, attrs: p.attrs, bounds, mesh: None },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn vector_groups_are_found_by_component_suffix() {
        let n = names(&["id", "vx", "pressure", "vy", "vz", "force_x", "force_y", "force_z", "x", "y", "z", "wx", "wy"]);
        assert_eq!(vector_groups(&n), vec![("v".to_string(), [1, 3, 4]), ("force".to_string(), [5, 6, 7])]);
        // Bare x/y/z are coordinates, an incomplete triple is no vector, mixed prefixes do not combine.
        assert!(vector_groups(&names(&["x", "y", "z", "ax", "ay", "bz"])).is_empty());
        assert_eq!(vector_groups(&names(&["Pos.X", "Pos.Y", "Pos.Z"])), vec![("Pos".to_string(), [0, 1, 2])]);
    }

    #[test]
    fn magnitudes_are_added_once_for_each_vector() {
        let a = |n: &str, v: &[f32]| Attribute::new(n, v.to_vec());
        let mut attrs = vec![a("vx", &[3.0, 0.0]), a("vy", &[4.0, 0.0]), a("vz", &[0.0, 2.0]), a("t", &[1.0, 2.0])];
        add_vector_magnitudes(&mut attrs);
        let m = attrs.iter().find(|a| a.name == "v magnitude").expect("added");
        assert_eq!(m.values, vec![5.0, 2.0]);
        assert_eq!(m.range, (2.0, 5.0));
        let count = attrs.len();
        add_vector_magnitudes(&mut attrs);
        assert_eq!(attrs.len(), count, "not added twice");
    }

    #[test]
    fn cube_edges_have_two_triangles_each_and_no_boundary() {
        // 8 vertices, 12 triangles (two per face).
        let idx: Vec<u32> = vec![
            0, 2, 1, 0, 3, 2, // -z
            4, 5, 6, 4, 6, 7, // +z
            0, 1, 5, 0, 5, 4, // -y
            2, 3, 7, 2, 7, 6, // +y
            1, 2, 6, 1, 6, 5, // +x
            3, 0, 4, 3, 4, 7, // -x
        ];
        let e = build_edges(&idx);
        assert_eq!(e.len(), 18, "12 cube edges + 6 face diagonals");
        assert!(e.iter().all(|e| e[2] != EDGE_BOUNDARY && e[3] != EDGE_BOUNDARY && e[3] != EDGE_NONMANIFOLD && e[2] != e[3]));
    }

    #[test]
    fn open_and_nonmanifold_edges_are_flagged() {
        // Single triangle: all three edges are boundary.
        let e = build_edges(&[0, 1, 2]);
        assert_eq!(e.len(), 3);
        assert!(e.iter().all(|e| e[3] == EDGE_BOUNDARY));
        // Three triangles sharing edge (0, 1): non-manifold.
        let e = build_edges(&[0, 1, 2, 1, 0, 3, 0, 1, 4]);
        let shared = e.iter().find(|e| e[0] == 0 && e[1] == 1).unwrap();
        assert_eq!(shared[3], EDGE_NONMANIFOLD);
    }

    #[test]
    fn attribute_range_ignores_non_finite() {
        let a = Attribute::new("a", vec![3.0, f32::NAN, -1.0, f32::INFINITY, 2.0]);
        assert_eq!(a.range, (-1.0, 3.0));
        assert_eq!(Attribute::new("b", vec![f32::NAN]).range, (0.0, 1.0));
        assert_eq!(Attribute::new("c", vec![]).range, (0.0, 1.0));
    }
}
