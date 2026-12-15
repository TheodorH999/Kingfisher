use crate::camera::Camera;
use crate::colormap::{self, Colormap};
use crate::viewport::{COLOR_FORMAT, DEPTH_FORMAT, MSAA_SAMPLES, OIT_ACCUM_FORMAT, OIT_FRONT_FORMAT, OIT_REVEAL_FORMAT, Viewport};
use bytemuck::{Pod, Zeroable};
use eframe::wgpu::{self, util::DeviceExt};
use glam::Vec3;
use kf_core::{Bounds, FrameData, Geometry, build_edges};

/// How many clip planes one object can have.
/// How many objects can be outlined at once.
pub const MAX_OUTLINED: usize = 8;

pub const MAX_CLIP_PLANES: usize = 8;

/// Voxels along each side of the grid a clip mesh is sampled on, and how many such grids (clip meshes) the
/// renderer holds at once. They are stacked into one 3D texture.
pub const CLIP_VOLUME_RES: usize = 128;
pub const CLIP_VOLUME_SLOTS: usize = 4;

/// Clipping by the inside of a closed mesh: `slot` is the grid it was sampled into (see [`Renderer::set_clip_volume`]),
/// `from_world` maps world positions into 0..1 over that grid's box.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ClipVolume {
    pub slot: usize,
    pub from_world: glam::Mat4,
    /// Keep what is inside the mesh (else what is outside).
    pub keep_inside: bool,
}

/// Plane equation `[a, b, c, d]` that keeps the points with `a*x + b*y + c*z + d >= 0`, for a plane
/// through `origin` whose kept side is where `normal` points (or the opposite side if `invert`).
/// `None` if `normal` has no direction.
pub fn clip_plane_equation(origin: Vec3, normal: Vec3, invert: bool) -> Option<[f32; 4]> {
    let n = normal.try_normalize()?;
    let n = if invert { -n } else { n };
    Some([n.x, n.y, n.z, -n.dot(origin)])
}

/// A size for points in world units to start from: about the distance between neighbouring points if they were
/// spread evenly through the box around them (through its area, if the points lie in a plane).
pub fn typical_point_spacing(b: &Bounds, count: usize) -> f32 {
    let e = b.max - b.min;
    let longest = e.max_element();
    if count == 0 || !longest.is_finite() || longest <= 0.0 {
        return 0.01;
    }
    let spread: Vec<f32> = e.to_array().into_iter().filter(|x| *x > longest * 1e-4).collect();
    let volume: f32 = spread.iter().product();
    (volume / count as f32).powf(1.0 / spread.len() as f32).max(longest * 1e-6)
}

/// Points at or below this diameter (px) are drawn as squares via a cheaper shader.
const SQUARE_POINT_MAX: f32 = 2.5;

/// Points per GPU buffer chunk. Chunking keeps individual buffers small and is
/// the hook for future level-of-detail / culling work.
const POINT_CHUNK: usize = 1 << 20;

/// A coordinate axis, for coloring by position.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Axis {
    X = 0,
    Y = 1,
    Z = 2,
}

impl Axis {
    pub const ALL: [Axis; 3] = [Axis::X, Axis::Y, Axis::Z];
    pub fn name(self) -> &'static str {
        ["X", "Y", "Z"][self as usize]
    }
}

/// How a point of a point cloud is drawn.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum PointLook {
    /// A flat disc.
    #[default]
    Disc = 0,
    /// A disc with a black rim.
    Outlined = 1,
    /// A lit ball.
    Sphere = 2,
}

impl PointLook {
    pub const ALL: [PointLook; 3] = [PointLook::Disc, PointLook::Outlined, PointLook::Sphere];
    pub fn name(self) -> &'static str {
        ["Disc", "Outlined disc", "Sphere"][self as usize]
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ColorMode {
    Solid = 0,
    PerPoint = 1,
    /// Colormap over one coordinate axis (see `ObjectStyle::axis`).
    Coordinate = 2,
    /// Colormap over the active scalar attribute.
    Scalar = 3,
}

/// How a mesh is drawn (point clouds ignore this).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Representation {
    Surface,
    /// Surface with every mesh edge drawn on top.
    SurfaceEdges,
    Wireframe,
    /// Surface with only feature edges (sharp creases, open boundaries) drawn on top.
    SurfaceFeatureEdges,
    /// Only feature edges.
    FeatureEdges,
    /// The inside of a volume mesh, seen through (see [`Renderer::set_volume`]). Without a grid it is drawn as a surface.
    Volume,
}

impl Representation {
    fn draws_surface(self) -> bool {
        !matches!(self, Representation::Wireframe | Representation::FeatureEdges)
    }
    fn feature_only(self) -> bool {
        matches!(self, Representation::FeatureEdges | Representation::SurfaceFeatureEdges)
    }
}

/// The colour of new parts and point clouds: a very light grey (241, 241, 241).
pub const DEFAULT_PART_COLOR: [f32; 4] = [241.0 / 255.0, 241.0 / 255.0, 241.0 / 255.0, 1.0];

/// A colour for the object with this seed, picked at random but always the same one: a hue that follows the
/// golden angle (so the next objects differ clearly), with saturation and brightness kept in a middle range, not too
/// dark and not too light.
pub fn random_color(seed: u64) -> [f32; 3] {
    // A mix of the seed for the variation of saturation and value (splitmix64).
    let mut z = seed.wrapping_add(0x9E37_79B9_7F4A_7C15);
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^= z >> 31;
    let unit = |shift: u32| ((z >> shift) & 0xFFFF) as f32 / 65535.0;
    let hue = (seed as f32 * 0.618_034 + 0.11).fract();
    let (s, v) = (0.45 + 0.2 * unit(0), 0.78 + 0.14 * unit(16));
    let h = hue * 6.0;
    let (i, f) = (h.floor() as i32, h.fract());
    let (p, q, t) = (v * (1.0 - s), v * (1.0 - s * f), v * (1.0 - s * (1.0 - f)));
    match i.rem_euclid(6) {
        0 => [v, t, p],
        1 => [q, v, p],
        2 => [p, v, t],
        3 => [p, q, v],
        4 => [t, p, v],
        _ => [v, p, q],
    }
}

/// Whether objects show their own colour or a random one each.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum ObjectColors {
    #[default]
    Own,
    /// Plain-coloured objects get a colour of their own, picked at random (see [`random_color`]).
    Random,
}

/// Screen space cavity: creases darker, edges that stick out lighter.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Cavity {
    pub on: bool,
    pub ridge: f32,
    pub valley: f32,
}

impl Default for Cavity {
    fn default() -> Self {
        Self { on: false, ridge: 1.0, valley: 1.0 }
    }
}

/// How the whole scene is drawn, whatever the objects' own settings are.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum ViewMode {
    /// Every object as its own settings say.
    #[default]
    Normal,
    /// Every mesh as a wireframe.
    Wireframe,
    /// Every mesh seen through (at most [`TRANSLUCENT_OPACITY`] opaque).
    Translucent,
}

/// How opaque meshes are at most in [`ViewMode::Translucent`].
pub const TRANSLUCENT_OPACITY: f32 = 0.35;

/// The floor grid in the XY plane.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct GridSettings {
    pub show: bool,
    /// Distance between the main lines.
    pub scale: f32,
    /// Fainter lines between the main ones: this many cells per main cell.
    pub subdivisions: u32,
}

impl Default for GridSettings {
    fn default() -> Self {
        Self { show: true, scale: 1.0, subdivisions: 10 }
    }
}

#[derive(Clone, Debug)]
pub struct ObjectStyle {
    pub visible: bool,
    pub color: [f32; 4],
    pub point_size: f32,
    pub color_mode: ColorMode,
    /// Axis used by `ColorMode::Coordinate`.
    pub axis: Axis,
    pub flat_shading: bool,
    /// Color of the edges drawn over a shaded surface ("surface with edges", "surface with feature edges").
    pub edge_color: [f32; 3],
    pub representation: Representation,
    /// Feature edges are edges whose adjacent faces differ in normal by more than this many degrees.
    pub feature_angle: f32,
    /// Include open (boundary) edges in the feature-edge modes.
    pub boundary_edges: bool,
    pub colormap: Colormap,
    /// Value range mapped onto the colormap in `ColorMode::Scalar` and `ColorMode::Coordinate`
    /// (the caller decides it: data extent, whole sequence or user-chosen).
    pub scalar_range: [f32; 2],
    /// Map values onto the colormap logarithmically (only takes effect while the range is positive).
    pub log_scale: bool,
    /// Run the colormap backwards.
    pub reverse_map: bool,
    /// The colors of values below and above the range, instead of the ends of the colormap.
    pub below: Option<[f32; 3]>,
    pub above: Option<[f32; 3]>,
    /// 1 = opaque; less lets what is behind show through (surfaces only).
    pub opacity: f32,
    /// Shade triangles green when they face the camera and red when seen from behind.
    pub face_orientation: bool,
    /// How points are drawn (point clouds only).
    pub point_look: PointLook,
    /// Point clouds: the points have a size in the world (`point_world_size`, their diameter, scaled with the
    /// object) and shrink with distance, instead of being `point_size` pixels wide.
    pub point_world: bool,
    pub point_world_size: f32,
    /// Volume rendering: how thick the fog is (1: usual), where in the colour range (0..1) it starts to show and
    /// where it is full (the other way round for fog of the low values), and samples along the longest side.
    pub volume_density: f32,
    pub volume_from: f32,
    pub volume_to: f32,
    pub volume_resolution: u32,
}

impl ObjectStyle {
    /// How an object is drawn when it is added (and after a reset): `natural_point_size` is the size of its points in the world.
    pub fn standard(is_points: bool, has_colors: bool, natural_point_size: f32) -> Self {
        Self {
            visible: true,
            color: DEFAULT_PART_COLOR,
            point_size: 2.5,
            color_mode: if !is_points {
                ColorMode::Solid
            } else if has_colors {
                ColorMode::PerPoint
            } else {
                ColorMode::Coordinate
            },
            axis: Axis::Z,
            flat_shading: true,
            edge_color: [0.04, 0.05, 0.07],
            representation: Representation::Surface,
            feature_angle: 30.0,
            boundary_edges: true,
            colormap: Colormap::Turbo,
            scalar_range: [0.0, 1.0],
            log_scale: false,
            reverse_map: false,
            below: None,
            above: None,
            opacity: 1.0,
            face_orientation: false,
            point_look: PointLook::Disc,
            // Point clouds start with a size in the world, about the distance between their points.
            point_world: is_points,
            point_world_size: natural_point_size,
            volume_density: 1.0,
            volume_from: 0.0,
            volume_to: 1.0,
            volume_resolution: 256,
        }
    }

    /// Whether the colormap is really logarithmic: asked for, and the range allows it.
    pub fn is_log(&self) -> bool {
        self.log_scale && self.scalar_range[0] > 0.0
    }
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Globals {
    view_proj: [[f32; 4]; 4],
    eye: [f32; 4],
    viewport: [f32; 2],
    grid_axis: u32,
    axes: u32,
    axes_far: f32,
    view_scale: f32,
    grid: [f32; 2],
    bg_top: [f32; 4],
    bg_bottom: [f32; 4],
    inv_view_proj: [[f32; 4]; 4],
    cam_right: [f32; 4],
    cam_up: [f32; 4],
    specular: f32,
    up_axis: u32,
    _pad: [f32; 2],
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct ObjectUniform {
    color: [f32; 4],
    point_size: f32,
    color_mode: u32,
    flat_shading: u32,
    colormap: u32,
    range: [f32; 2],
    feature_cos: f32,
    edge_flags: u32,
    clip_count: u32,
    edge_color: [f32; 3],
    threshold: [f32; 2],
    /// bit 0: a threshold is on, bit 1: it keeps what is outside the range
    threshold_on: u32,
    /// bit 0: colormap reversed, bit 1: logarithmic
    cmap_flags: u32,
    opacity: f32,
    face_orient: u32,
    /// The object's id, written by the picking pass.
    pick_id: u32,
    /// `PointLook` of the points.
    point_look: u32,
    clip_planes: [[f32; 4]; MAX_CLIP_PLANES],
    /// Object space to world space.
    model: [[f32; 4]; 4],
    /// World space to 0..1 over the clip mesh's grid.
    vol_from_world: [[f32; 4]; 4],
    /// Slot + 1 of the clip mesh's grid (0: none), whether to keep what is outside, padding.
    vol: [u32; 4],
    /// The color of a value that is no number (red, green, blue, and 1 if there is one).
    missing: [f32; 4],
    /// The color of values below and above the range (red, green, blue, and 1 if there is one).
    below: [f32; 4],
    above: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct VolumeUniform {
    inv_model: [[f32; 4]; 4],
    lo: [f32; 4],
    hi: [f32; 4],
    params: [f32; 4],
}

/// The grid of a volume on the GPU.
struct VolumeGpu {
    texture: wgpu::Texture,
    view: wgpu::TextureView,
    uniform: wgpu::Buffer,
    dims: [u32; 3],
    min: Vec3,
    max: Vec3,
}

/// A finite `f32` of moderate size as the bits of an `f16`; what is too small for a normal one becomes zero.
fn half(v: f32) -> u16 {
    let bits = v.to_bits();
    let sign = ((bits >> 16) & 0x8000) as u16;
    let rounded = (bits & 0x7fff_ffff) + 0x1000;
    let exponent = (rounded >> 23) as i32 - 112;
    if exponent <= 0 {
        return sign;
    }
    if exponent >= 31 {
        return sign | 0x7bff;
    }
    sign | ((exponent as u16) << 10) | ((rounded >> 13) & 0x3ff) as u16
}

/// One arrow: where it sits, the vector it shows (its length is the arrow's length in world units)
/// and its colour.
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable, Debug, PartialEq)]
pub struct GlyphInstance {
    pub pos: [f32; 3],
    pub dir: [f32; 3],
    pub color: [f32; 3],
    /// The value a threshold judges the arrow by (that of the vertex or point it sits at).
    pub filt: f32,
}

/// The arrow every glyph is drawn with: unit length along +X, as a flat triangle list.
fn arrow_vertices() -> Vec<MeshVertex> {
    const SEG: usize = 10;
    const SHAFT_R: f32 = 0.035;
    const HEAD_R: f32 = 0.1;
    const NECK: f32 = 0.72;
    let v = |p: [f32; 3], n: [f32; 3]| MeshVertex { pos: p, normal: n };
    let ring = |i: usize| {
        let a = i as f32 / SEG as f32 * std::f32::consts::TAU;
        (a.cos(), a.sin())
    };
    let head_h = 1.0 - NECK;
    let slant = |c: f32, s: f32| {
        let l = (HEAD_R * HEAD_R + head_h * head_h).sqrt();
        [HEAD_R / l, head_h * c / l, head_h * s / l]
    };
    let mut out = vec![];
    for i in 0..SEG {
        let ((c0, s0), (c1, s1)) = (ring(i), ring(i + 1));
        let (n0, n1) = ([0.0, c0, s0], [0.0, c1, s1]);
        // Shaft side.
        out.extend([v([0.0, SHAFT_R * c0, SHAFT_R * s0], n0), v([NECK, SHAFT_R * c0, SHAFT_R * s0], n0), v([NECK, SHAFT_R * c1, SHAFT_R * s1], n1)]);
        out.extend([v([0.0, SHAFT_R * c0, SHAFT_R * s0], n0), v([NECK, SHAFT_R * c1, SHAFT_R * s1], n1), v([0.0, SHAFT_R * c1, SHAFT_R * s1], n1)]);
        // Shaft end cap, and the ring between shaft and head, both facing backwards.
        let back = [-1.0, 0.0, 0.0];
        out.extend([v([0.0, 0.0, 0.0], back), v([0.0, SHAFT_R * c1, SHAFT_R * s1], back), v([0.0, SHAFT_R * c0, SHAFT_R * s0], back)]);
        out.extend([v([NECK, SHAFT_R * c0, SHAFT_R * s0], back), v([NECK, HEAD_R * c1, HEAD_R * s1], back), v([NECK, HEAD_R * c0, HEAD_R * s0], back)]);
        out.extend([v([NECK, SHAFT_R * c0, SHAFT_R * s0], back), v([NECK, SHAFT_R * c1, SHAFT_R * s1], back), v([NECK, HEAD_R * c1, HEAD_R * s1], back)]);
        // Head.
        let (m, sm) = ((c0 + c1) * 0.5, (s0 + s1) * 0.5);
        out.extend([v([NECK, HEAD_R * c0, HEAD_R * s0], slant(c0, s0)), v([NECK, HEAD_R * c1, HEAD_R * s1], slant(c1, s1)), v([1.0, 0.0, 0.0], slant(m, sm))]);
    }
    out
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct MeshVertex {
    pos: [f32; 3],
    normal: [f32; 3],
}

fn zeros_buffer(device: &wgpu::Device, label: &str, floats: usize, extra: wgpu::BufferUsages) -> wgpu::Buffer {
    device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some(label),
        contents: bytemuck::cast_slice(&vec![0f32; floats.max(1)]),
        usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST | extra,
    })
}

struct PointChunk {
    pos: wgpu::Buffer,
    col: wgpu::Buffer,
    scalar: wgpu::Buffer,
    /// Second per-point value, used by the threshold filter.
    filter: wgpu::Buffer,
    /// Points currently drawn.
    count: u32,
    /// Points the buffers can hold.
    cap: u32,
}

impl PointChunk {
    /// Empty chunk with room for `cap` points, white colors and zero scalars.
    fn alloc(device: &wgpu::Device, cap: u32) -> Self {
        let cap = cap.max(1);
        let usage = wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::COPY_SRC;
        let pos = device.create_buffer(&wgpu::BufferDescriptor { label: Some("points pos"), size: cap as u64 * 12, usage, mapped_at_creation: false });
        let col = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("points col"),
            contents: bytemuck::cast_slice(&vec![[255u8; 4]; cap as usize]),
            usage,
        });
        Self {
            pos,
            col,
            scalar: zeros_buffer(device, "points scalar", cap as usize, wgpu::BufferUsages::empty()),
            filter: zeros_buffer(device, "points filter", cap as usize, wgpu::BufferUsages::empty()),
            count: 0,
            cap,
        }
    }
}

enum Gpu {
    Mesh {
        vb: wgpu::Buffer,
        ib: wgpu::Buffer,
        index_count: u32,
        /// Storage buffers for drawing edges by vertex pulling; `None` if the mesh is too
        /// large for a storage-buffer binding on this device.
        edge_bg: Option<wgpu::BindGroup>,
        edge_count: u32,
        /// Size of the edge buffer (it lives inside the bind group, so remember it here).
        edge_bytes: u64,
        scalar: wgpu::Buffer,
        filter: wgpu::Buffer,
    },
    Points {
        chunks: Vec<PointChunk>,
    },
}

pub struct SceneObject {
    pub id: u64,
    pub style: ObjectStyle,
    pub bounds: Bounds,
    /// When set, used instead of `bounds` for camera fitting and height coloring
    /// (e.g. the union over all frames of a sequence).
    pub locked_bounds: Option<Bounds>,
    /// Hidden from outside, e.g. because its group is hidden. Independent of `style.visible`, so
    /// showing the group again restores each object's own visibility.
    pub suppressed: bool,
    /// Not drawn because something else is shown instead (the surface of kept cells, a slice). Unlike
    /// `suppressed` this does not count as hidden by the user: see [`SceneObject::wanted`].
    pub masked: bool,
    /// Only the object's arrows are drawn, not its surface or points; it still counts as shown.
    pub glyphs_only: bool,
    /// Clip planes (see [`clip_plane_equation`]); geometry on the negative side is not drawn.
    /// Only the first [`MAX_CLIP_PLANES`] are used.
    pub clip_planes: Vec<[f32; 4]>,
    /// Clipping by the inside of a mesh, besides the planes.
    pub clip_volume: Option<ClipVolume>,
    /// The color of points whose value (the one they are colored by) is no number; they follow the colormap's range otherwise.
    pub missing_color: Option<[f32; 3]>,
    /// Where the object sits in the world: its geometry is in object space and this moves it. Clip
    /// planes are in world space.
    pub model: glam::Mat4,
    /// What picks the colour in [`ObjectColors::Random`]; objects made from another one (its cut faces) share its seed.
    pub color_seed: u64,
    pub has_colors: bool,
    pub is_points: bool,
    /// The size of its points in the world that it started with (point clouds).
    pub natural_point_size: f32,
    /// Whether edge-based representations (wireframe, feature edges) are available.
    pub has_edges: bool,
    /// Name of the attribute currently uploaded to the GPU scalar buffer.
    pub active_scalar: Option<String>,
    /// Keep only what has a filter value inside this range (see [`Renderer::set_filter`]).
    pub threshold: Option<[f32; 2]>,
    /// Keep what lies outside the range instead (the threshold inverted).
    pub threshold_invert: bool,
    /// Name of the attribute currently uploaded to the GPU filter buffer.
    pub active_filter: Option<String>,
    /// Arrow instances drawn at the object's vertices or points (see [`Renderer::set_glyphs`]).
    glyphs: Option<(wgpu::Buffer, u32)>,
    volume: Option<VolumeGpu>,
    /// The object's surface is not painted because a volume rendering shows the data (it can still be picked).
    pub as_volume: bool,
    gpu: Gpu,
    uniform: wgpu::Buffer,
    bind_group: wgpu::BindGroup,
    /// What the object is drawn through a second time: a reflection in the world (a mirror image), after `model`.
    /// It is a copy of what is drawn, so it shows whatever the object shows, but it cannot be picked, and an
    /// object shown as a volume has none.
    pub mirror: Option<glam::Mat4>,
    mirror_uniform: wgpu::Buffer,
    mirror_bind_group: wgpu::BindGroup,
}

impl SceneObject {
    /// Bytes of GPU memory held by this object's geometry buffers (positions, normals, indices,
    /// edges, colors and the scalar attribute). Buffers are counted at their allocated size, so a
    /// point cloud that shrank still counts its full capacity.
    pub fn gpu_bytes(&self) -> u64 {
        let glyphs = self.glyphs.as_ref().map_or(0, |g| g.0.size());
        let volume = self.volume.as_ref().map_or(0, |v| v.dims.iter().map(|&d| d as u64).product::<u64>() * 4);
        glyphs
            + volume
            + match &self.gpu {
                Gpu::Mesh { vb, ib, edge_bytes, scalar, filter, .. } => vb.size() + ib.size() + edge_bytes + scalar.size() + filter.size(),
                Gpu::Points { chunks } => chunks.iter().map(|c| c.pos.size() + c.col.size() + c.scalar.size() + c.filter.size()).sum(),
            }
    }

    /// Drawn, and counted for camera fitting.
    /// The box the object occupies in the world (the locked box of a sequence, if there is one).
    pub fn display_bounds(&self) -> Bounds {
        self.locked_bounds.unwrap_or(self.bounds).transformed(&self.model)
    }

    pub fn is_visible(&self) -> bool {
        self.style.visible && !self.suppressed && !self.masked
    }

    /// Whether its surface or points are on screen (not so if only its arrows are).
    pub fn draws_geometry(&self) -> bool {
        self.is_visible() && !self.glyphs_only
    }

    /// Whether the user wants it seen (eye on, group shown), even if another object stands in for it.
    pub fn wanted(&self) -> bool {
        self.style.visible && !self.suppressed
    }
}

/// A colormap loaded from a file, living in one slot of the lookup texture.
struct CustomColormap {
    name: String,
    /// Where it came from (a file path); loading the same source again replaces it.
    source: String,
    lut: Vec<[u8; 3]>,
}

/// Format of the target the picking pass draws object ids into.
const PICK_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::R32Uint;

/// The viewport background of a fresh renderer: flat dark blue-grey.
pub const DEFAULT_BACKGROUND: [[f32; 3]; 2] = [[0.10, 0.12, 0.15]; 2];

pub struct Renderer {
    mesh_pipeline: wgpu::RenderPipeline,
    edge_color_pipeline: wgpu::RenderPipeline,
    edge_dark_pipeline: wgpu::RenderPipeline,
    point_pipeline: wgpu::RenderPipeline,
    point_mask_pipeline: wgpu::RenderPipeline,
    point_pipeline_square: wgpu::RenderPipeline,
    lut: wgpu::Texture,
    custom_maps: Vec<CustomColormap>,
    oit_mesh_pipeline: wgpu::RenderPipeline,
    oit_front_pipeline: wgpu::RenderPipeline,
    front_layout: wgpu::BindGroupLayout,
    pick_mesh_pipeline: wgpu::RenderPipeline,
    pick_points_pipeline: wgpu::RenderPipeline,
    composite_pipeline: wgpu::RenderPipeline,
    composite_layout: wgpu::BindGroupLayout,
    outline_pipeline: wgpu::RenderPipeline,
    outline_layout: wgpu::BindGroupLayout,
    outline_buf: wgpu::Buffer,
    cavity_pipeline: wgpu::RenderPipeline,
    cavity_layout: wgpu::BindGroupLayout,
    cavity_buf: wgpu::Buffer,
    glyph_pipeline: wgpu::RenderPipeline,
    volume_pipeline: wgpu::RenderPipeline,
    volume_layout: wgpu::BindGroupLayout,
    arrow_vb: wgpu::Buffer,
    arrow_count: u32,
    axes_pipeline: wgpu::RenderPipeline,
    grid_pipeline: wgpu::RenderPipeline,
    view_grid_pipeline: wgpu::RenderPipeline,
    background_pipeline: wgpu::RenderPipeline,
    globals_buf: wgpu::Buffer,
    globals_bg: wgpu::BindGroup,
    clip_volumes: wgpu::Texture,
    object_layout: wgpu::BindGroupLayout,
    edge_layout: wgpu::BindGroupLayout,
    objects: Vec<SceneObject>,
    next_id: u64,
    /// World axes (X, Y, Z) drawn through the origin out to infinity, depth-tested against the scene.
    pub axes: [bool; 3],
    /// Draw the grids and the axes at all. Off for pictures that are to show the data only.
    pub overlays: bool,
    /// The scene-wide override of how meshes are drawn.
    pub view_mode: ViewMode,
    pub grid: GridSettings,
    pub cavity: Cavity,
    pub object_colors: ObjectColors,
    /// The shine of lit surfaces: a bright spot where they face the viewer.
    pub highlights: bool,
    /// Viewport background: colour at the top and at the bottom (equal for a flat background).
    pub background: [[f32; 3]; 2],
    /// The objects (ids `add` returned) to draw an outline around, all together as one (at most [`MAX_OUTLINED`]).
    pub outline: Vec<u64>,
}

fn uniform_entry(binding: u32) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::VERTEX | wgpu::ShaderStages::FRAGMENT,
        ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None },
        count: None,
    }
}

/// Write per-vertex values into the GPU scalar buffer(s), or into the filter buffer(s) if `filter`.
/// False if the length doesn't match.
/// Write the values of the attribute an object is colored by, and the one it is filtered by, from a frame's data.
fn write_active(o: &SceneObject, queue: &wgpu::Queue, positions: &[Vec3], attrs: &[kf_core::Attribute]) {
    if let Some(a) = o.active_scalar.as_deref().and_then(|name| attrs.iter().find(|a| a.name == name)) {
        write_scalars(&o.gpu, queue, &a.values, false);
    }
    if let Some(name) = o.active_filter.as_deref() {
        if let Some(a) = attrs.iter().find(|a| a.name == name) {
            write_scalars(&o.gpu, queue, &a.values, true);
        } else if let Some(k) = ["x", "y", "z"].iter().position(|c| *c == name) {
            // Filtering by a coordinate of the vertices.
            let values: Vec<f32> = positions.iter().map(|p| p[k]).collect();
            write_scalars(&o.gpu, queue, &values, true);
        }
    }
}

fn write_scalars(gpu: &Gpu, queue: &wgpu::Queue, values: &[f32], filter: bool) -> bool {
    // A value that is no number lies in no range, but the shader's comparisons with it are all false, which would let it
    // through: it becomes infinity, which is outside any.
    let cleaned: std::borrow::Cow<[f32]> = if filter && values.iter().any(|v| v.is_nan()) {
        std::borrow::Cow::Owned(values.iter().map(|v| if v.is_nan() { f32::INFINITY } else { *v }).collect())
    } else {
        std::borrow::Cow::Borrowed(values)
    };
    let values = &*cleaned;
    match gpu {
        Gpu::Mesh { scalar, filter: fb, .. } => {
            let buf = if filter { fb } else { scalar };
            if buf.size() != (values.len().max(1) * 4) as u64 {
                return false;
            }
            queue.write_buffer(buf, 0, bytemuck::cast_slice(values));
            true
        }
        Gpu::Points { chunks } => {
            if chunks.iter().map(|c| c.count as usize).sum::<usize>() != values.len() {
                return false;
            }
            for (i, c) in chunks.iter().enumerate() {
                if c.count > 0 {
                    let start = i * POINT_CHUNK;
                    let buf = if filter { &c.filter } else { &c.scalar };
                    queue.write_buffer(buf, 0, bytemuck::cast_slice(&values[start..start + c.count as usize]));
                }
            }
            true
        }
    }
}

impl Renderer {
    pub fn new(device: &wgpu::Device, queue: &wgpu::Queue) -> Self {
        let tex_entry =
            |binding, ty| wgpu::BindGroupLayoutEntry { binding, visibility: wgpu::ShaderStages::VERTEX | wgpu::ShaderStages::FRAGMENT, ty, count: None };
        let globals_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("globals layout"),
            entries: &[
                uniform_entry(0),
                tex_entry(
                    1,
                    wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                ),
                tex_entry(2, wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering)),
                tex_entry(
                    3,
                    wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D3,
                        multisampled: false,
                    },
                ),
            ],
        });
        let object_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor { label: Some("object layout"), entries: &[uniform_entry(0)] });

        // Colormap lookup texture: one row per colormap.
        let lut = device.create_texture_with_data(
            queue,
            &wgpu::TextureDescriptor {
                label: Some("colormap lut"),
                size: wgpu::Extent3d { width: colormap::LUT_WIDTH as u32, height: colormap::LUT_ROWS as u32, depth_or_array_layers: 1 },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba8Unorm,
                usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                view_formats: &[],
            },
            wgpu::util::TextureDataOrder::default(),
            &colormap::lut_rgba8(),
        );
        let lut_view = lut.create_view(&Default::default());
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            ..Default::default()
        });

        // The grids that clip meshes are sampled on, stacked along the depth (nothing is inside at first).
        let clip_volumes = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("clip volumes"),
            size: wgpu::Extent3d {
                width: CLIP_VOLUME_RES as u32,
                height: CLIP_VOLUME_RES as u32,
                depth_or_array_layers: (CLIP_VOLUME_RES * CLIP_VOLUME_SLOTS) as u32,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D3,
            format: wgpu::TextureFormat::R8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        let clip_volumes_view = clip_volumes.create_view(&Default::default());
        let globals_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("globals"),
            size: std::mem::size_of::<Globals>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let globals_bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("globals bg"),
            layout: &globals_layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: globals_buf.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&lut_view) },
                wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::Sampler(&sampler) },
                wgpu::BindGroupEntry { binding: 3, resource: wgpu::BindingResource::TextureView(&clip_volumes_view) },
            ],
        });
        let storage_entry = |binding| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::VERTEX,
            ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Storage { read_only: true }, has_dynamic_offset: false, min_binding_size: None },
            count: None,
        };
        let edge_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("edge layout"),
            entries: &[storage_entry(0), storage_entry(1), storage_entry(2), storage_entry(3), storage_entry(4)],
        });
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("pipeline layout"),
            bind_group_layouts: &[Some(&globals_layout), Some(&object_layout)],
            immediate_size: 0,
        });
        let edge_pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("edge pipeline layout"),
            bind_group_layouts: &[Some(&globals_layout), Some(&object_layout), Some(&edge_layout)],
            immediate_size: 0,
        });

        let common = include_str!("shaders/common.wgsl");
        let make = |label: &str, layout: &wgpu::PipelineLayout, src: &str, vs: &str, fs: &str, topology, buffers: &[Option<wgpu::VertexBufferLayout>]| {
            let module = device
                .create_shader_module(wgpu::ShaderModuleDescriptor { label: Some(label), source: wgpu::ShaderSource::Wgsl([common, src].concat().into()) });
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(label),
                layout: Some(layout),
                vertex: wgpu::VertexState { module: &module, entry_point: Some(vs), compilation_options: Default::default(), buffers },
                fragment: Some(wgpu::FragmentState {
                    module: &module,
                    entry_point: Some(fs),
                    compilation_options: Default::default(),
                    targets: &[Some(COLOR_FORMAT.into())],
                }),
                primitive: wgpu::PrimitiveState { topology, cull_mode: None, ..Default::default() },
                depth_stencil: Some(wgpu::DepthStencilState {
                    format: DEPTH_FORMAT,
                    // Lines (axes, mesh edges) are tested against the depth but leave none: thin things in the depth
                    // picture would show up as creases in the cavity pass.
                    depth_write_enabled: Some(topology != wgpu::PrimitiveTopology::LineList),
                    depth_compare: Some(wgpu::CompareFunction::Greater), // reversed-Z
                    stencil: Default::default(),
                    bias: Default::default(),
                }),
                multisample: wgpu::MultisampleState { count: MSAA_SAMPLES, ..Default::default() },
                multiview_mask: None,
                cache: None,
            })
        };

        // Mesh: slot 0 interleaved pos+normal, slot 1 scalar.
        let mesh_attrs = wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x3];
        let mesh_scalar_attrs = wgpu::vertex_attr_array![2 => Float32];
        let mesh_filter_attrs = wgpu::vertex_attr_array![3 => Float32];
        let mesh_buffers = [
            Some(wgpu::VertexBufferLayout {
                array_stride: std::mem::size_of::<MeshVertex>() as u64,
                step_mode: wgpu::VertexStepMode::Vertex,
                attributes: &mesh_attrs,
            }),
            Some(wgpu::VertexBufferLayout { array_stride: 4, step_mode: wgpu::VertexStepMode::Vertex, attributes: &mesh_scalar_attrs }),
            Some(wgpu::VertexBufferLayout { array_stride: 4, step_mode: wgpu::VertexStepMode::Vertex, attributes: &mesh_filter_attrs }),
        ];
        let mesh_src = include_str!("shaders/mesh.wgsl");
        let mesh_pipeline = make("mesh", &layout, mesh_src, "vs", "fs", wgpu::PrimitiveTopology::TriangleList, &mesh_buffers);
        // Edges: no vertex buffers, vertices are pulled from storage buffers.
        let edge_src = include_str!("shaders/edges.wgsl");
        let edge_color_pipeline = make("edges colored", &edge_pipeline_layout, edge_src, "vs_edge", "fs_edge_color", wgpu::PrimitiveTopology::LineList, &[]);
        let edge_dark_pipeline = make("edges dark", &edge_pipeline_layout, edge_src, "vs_edge", "fs_edge_dark", wgpu::PrimitiveTopology::LineList, &[]);

        // Points: slot 0 position, slot 1 rgba8, slot 2 scalar; all per instance.
        let pos_attrs = wgpu::vertex_attr_array![0 => Float32x3];
        let col_attrs = wgpu::vertex_attr_array![1 => Unorm8x4];
        let sc_attrs = wgpu::vertex_attr_array![2 => Float32];
        let flt_attrs = wgpu::vertex_attr_array![3 => Float32];
        let point_buffers = [
            Some(wgpu::VertexBufferLayout { array_stride: 12, step_mode: wgpu::VertexStepMode::Instance, attributes: &pos_attrs }),
            Some(wgpu::VertexBufferLayout { array_stride: 4, step_mode: wgpu::VertexStepMode::Instance, attributes: &col_attrs }),
            Some(wgpu::VertexBufferLayout { array_stride: 4, step_mode: wgpu::VertexStepMode::Instance, attributes: &sc_attrs }),
            Some(wgpu::VertexBufferLayout { array_stride: 4, step_mode: wgpu::VertexStepMode::Instance, attributes: &flt_attrs }),
        ];
        let point_src = include_str!("shaders/points.wgsl");
        let point_pipeline = make("points", &layout, point_src, "vs", "fs", wgpu::PrimitiveTopology::TriangleStrip, &point_buffers);
        // The discs of the points in a depth picture of their own, with no color: see the cavity pass.
        let point_mask_module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("points mask"),
            source: wgpu::ShaderSource::Wgsl([common, point_src].concat().into()),
        });
        let point_mask_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("points mask"),
            layout: Some(&layout),
            vertex: wgpu::VertexState { module: &point_mask_module, entry_point: Some("vs"), compilation_options: Default::default(), buffers: &point_buffers },
            fragment: Some(wgpu::FragmentState {
                module: &point_mask_module,
                entry_point: Some("fs_mask"),
                compilation_options: Default::default(),
                targets: &[],
            }),
            primitive: wgpu::PrimitiveState { topology: wgpu::PrimitiveTopology::TriangleStrip, cull_mode: None, ..Default::default() },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: DEPTH_FORMAT,
                depth_write_enabled: Some(true),
                depth_compare: Some(wgpu::CompareFunction::Greater),
                stencil: Default::default(),
                bias: Default::default(),
            }),
            multisample: wgpu::MultisampleState { count: MSAA_SAMPLES, ..Default::default() },
            multiview_mask: None,
            cache: None,
        });
        let point_pipeline_square = make("points square", &layout, point_src, "vs", "fs_square", wgpu::PrimitiveTopology::TriangleStrip, &point_buffers);

        let axes_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("axes pipeline layout"),
            bind_group_layouts: &[Some(&globals_layout)],
            immediate_size: 0,
        });
        let axes_pipeline = make("axes", &axes_layout, include_str!("shaders/axes.wgsl"), "vs_axes", "fs_axes", wgpu::PrimitiveTopology::LineList, &[]);

        // The floor grid: blended over the scene, tested against its depth but not writing any.
        let grid_module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("grid"),
            source: wgpu::ShaderSource::Wgsl([common, include_str!("shaders/grid.wgsl")].concat().into()),
        });
        let grid_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("grid"),
            layout: Some(&axes_layout),
            vertex: wgpu::VertexState { module: &grid_module, entry_point: Some("vs_grid"), compilation_options: Default::default(), buffers: &[] },
            fragment: Some(wgpu::FragmentState {
                module: &grid_module,
                entry_point: Some("fs_grid"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format: COLOR_FORMAT,
                    blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: Some(wgpu::DepthStencilState {
                format: DEPTH_FORMAT,
                depth_write_enabled: Some(false),
                depth_compare: Some(wgpu::CompareFunction::Greater),
                stencil: Default::default(),
                bias: Default::default(),
            }),
            multisample: wgpu::MultisampleState { count: MSAA_SAMPLES, ..Default::default() },
            multiview_mask: None,
            cache: None,
        });

        let view_grid_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("view grid"),
            layout: Some(&axes_layout),
            vertex: wgpu::VertexState { module: &grid_module, entry_point: Some("vs_grid"), compilation_options: Default::default(), buffers: &[] },
            fragment: Some(wgpu::FragmentState {
                module: &grid_module,
                entry_point: Some("fs_view_grid"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format: COLOR_FORMAT,
                    blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: Some(wgpu::DepthStencilState {
                format: DEPTH_FORMAT,
                depth_write_enabled: Some(false),
                depth_compare: Some(wgpu::CompareFunction::Always),
                stencil: Default::default(),
                bias: Default::default(),
            }),
            multisample: wgpu::MultisampleState { count: MSAA_SAMPLES, ..Default::default() },
            multiview_mask: None,
            cache: None,
        });

        let background_pipeline =
            make("background", &axes_layout, include_str!("shaders/background.wgsl"), "vs_bg", "fs_bg", wgpu::PrimitiveTopology::TriangleList, &[]);

        let glyph_attrs = wgpu::vertex_attr_array![2 => Float32x3, 3 => Float32x3, 4 => Float32x3, 5 => Float32];
        let glyph_buffers = [
            Some(wgpu::VertexBufferLayout {
                array_stride: std::mem::size_of::<MeshVertex>() as u64,
                step_mode: wgpu::VertexStepMode::Vertex,
                attributes: &mesh_attrs,
            }),
            Some(wgpu::VertexBufferLayout {
                array_stride: std::mem::size_of::<GlyphInstance>() as u64,
                step_mode: wgpu::VertexStepMode::Instance,
                attributes: &glyph_attrs,
            }),
        ];
        let glyph_pipeline = make("glyphs", &layout, include_str!("shaders/glyphs.wgsl"), "vs", "fs", wgpu::PrimitiveTopology::TriangleList, &glyph_buffers);
        let arrow = arrow_vertices();
        let arrow_vb = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("arrow"),
            contents: bytemuck::cast_slice(&arrow),
            usage: wgpu::BufferUsages::VERTEX,
        });

        // Translucent surfaces: accumulate into two extra targets, testing against (not writing) depth.
        let oit_module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("mesh oit"),
            source: wgpu::ShaderSource::Wgsl([common, mesh_src].concat().into()),
        });
        let add = wgpu::BlendComponent { src_factor: wgpu::BlendFactor::One, dst_factor: wgpu::BlendFactor::One, operation: wgpu::BlendOperation::Add };
        let product =
            wgpu::BlendComponent { src_factor: wgpu::BlendFactor::Zero, dst_factor: wgpu::BlendFactor::OneMinusSrc, operation: wgpu::BlendOperation::Add };
        let msaa_tex = |binding| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Texture {
                sample_type: wgpu::TextureSampleType::Float { filterable: false },
                view_dimension: wgpu::TextureViewDimension::D2,
                multisampled: true,
            },
            count: None,
        };
        // Every translucent surface learns whether it is the nearest one at its pixel: a pass that keeps the
        // nearest distance comes first (max blending of 1 / distance), the accumulation reads it.
        let front_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor { label: Some("oit front layout"), entries: &[msaa_tex(0)] });
        let oit_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("oit pipeline layout"),
            bind_group_layouts: &[Some(&globals_layout), Some(&object_layout), Some(&front_layout)],
            immediate_size: 0,
        });
        let maxop = wgpu::BlendComponent { src_factor: wgpu::BlendFactor::One, dst_factor: wgpu::BlendFactor::One, operation: wgpu::BlendOperation::Max };
        let oit_front_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("mesh oit front"),
            layout: Some(&layout),
            vertex: wgpu::VertexState { module: &oit_module, entry_point: Some("vs"), compilation_options: Default::default(), buffers: &mesh_buffers },
            fragment: Some(wgpu::FragmentState {
                module: &oit_module,
                entry_point: Some("fs_front"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format: OIT_FRONT_FORMAT,
                    blend: Some(wgpu::BlendState { color: maxop, alpha: maxop }),
                    write_mask: wgpu::ColorWrites::RED,
                })],
            }),
            primitive: wgpu::PrimitiveState { topology: wgpu::PrimitiveTopology::TriangleList, cull_mode: None, ..Default::default() },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: DEPTH_FORMAT,
                depth_write_enabled: Some(false),
                depth_compare: Some(wgpu::CompareFunction::Greater),
                stencil: Default::default(),
                bias: Default::default(),
            }),
            multisample: wgpu::MultisampleState { count: MSAA_SAMPLES, ..Default::default() },
            multiview_mask: None,
            cache: None,
        });
        let oit_mesh_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("mesh oit"),
            layout: Some(&oit_layout),
            vertex: wgpu::VertexState { module: &oit_module, entry_point: Some("vs"), compilation_options: Default::default(), buffers: &mesh_buffers },
            fragment: Some(wgpu::FragmentState {
                module: &oit_module,
                entry_point: Some("fs_oit"),
                compilation_options: Default::default(),
                targets: &[
                    Some(wgpu::ColorTargetState {
                        format: OIT_ACCUM_FORMAT,
                        blend: Some(wgpu::BlendState { color: add, alpha: add }),
                        write_mask: wgpu::ColorWrites::ALL,
                    }),
                    Some(wgpu::ColorTargetState {
                        format: OIT_REVEAL_FORMAT,
                        blend: Some(wgpu::BlendState { color: product, alpha: product }),
                        write_mask: wgpu::ColorWrites::ALL,
                    }),
                ],
            }),
            primitive: wgpu::PrimitiveState { topology: wgpu::PrimitiveTopology::TriangleList, cull_mode: None, ..Default::default() },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: DEPTH_FORMAT,
                depth_write_enabled: Some(false),
                depth_compare: Some(wgpu::CompareFunction::Greater),
                stencil: Default::default(),
                bias: Default::default(),
            }),
            multisample: wgpu::MultisampleState { count: MSAA_SAMPLES, ..Default::default() },
            multiview_mask: None,
            cache: None,
        });
        let composite_layout =
            device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor { label: Some("composite layout"), entries: &[msaa_tex(0), msaa_tex(1)] });
        let composite_pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("composite pipeline layout"),
            bind_group_layouts: &[Some(&composite_layout)],
            immediate_size: 0,
        });
        let composite_module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("composite"),
            source: wgpu::ShaderSource::Wgsl(include_str!("shaders/composite.wgsl").into()),
        });
        let over = wgpu::BlendComponent {
            src_factor: wgpu::BlendFactor::SrcAlpha,
            dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha,
            operation: wgpu::BlendOperation::Add,
        };
        let composite_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("composite"),
            layout: Some(&composite_pl),
            vertex: wgpu::VertexState { module: &composite_module, entry_point: Some("vs"), compilation_options: Default::default(), buffers: &[] },
            fragment: Some(wgpu::FragmentState {
                module: &composite_module,
                entry_point: Some("fs"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format: COLOR_FORMAT,
                    blend: Some(wgpu::BlendState {
                        color: over,
                        alpha: wgpu::BlendComponent {
                            src_factor: wgpu::BlendFactor::One,
                            dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha,
                            operation: wgpu::BlendOperation::Add,
                        },
                    }),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState { count: MSAA_SAMPLES, ..Default::default() },
            multiview_mask: None,
            cache: None,
        });

        // Outline of the selected object: an edge pass over the id picture.
        let outline_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("outline layout"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Uint,
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None },
                    count: None,
                },
            ],
        });
        let outline_pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("outline pipeline layout"),
            bind_group_layouts: &[Some(&outline_layout)],
            immediate_size: 0,
        });
        let outline_module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("outline"),
            source: wgpu::ShaderSource::Wgsl(include_str!("shaders/outline.wgsl").into()),
        });
        let outline_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("outline"),
            layout: Some(&outline_pl),
            vertex: wgpu::VertexState { module: &outline_module, entry_point: Some("vs"), compilation_options: Default::default(), buffers: &[] },
            fragment: Some(wgpu::FragmentState {
                module: &outline_module,
                entry_point: Some("fs"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format: COLOR_FORMAT,
                    blend: Some(wgpu::BlendState {
                        color: over,
                        alpha: wgpu::BlendComponent {
                            src_factor: wgpu::BlendFactor::One,
                            dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha,
                            operation: wgpu::BlendOperation::Add,
                        },
                    }),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            multiview_mask: None,
            cache: None,
        });
        let outline_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("outline uniform"),
            size: 64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        // Cavity: a pass over the finished picture that reads the depth.
        let cavity_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("cavity layout"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Depth,
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: true,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Depth,
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: true,
                    },
                    count: None,
                },
            ],
        });
        let cavity_pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("cavity pipeline layout"),
            bind_group_layouts: &[Some(&cavity_layout)],
            immediate_size: 0,
        });
        let cavity_module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("cavity"),
            source: wgpu::ShaderSource::Wgsl(include_str!("shaders/cavity.wgsl").into()),
        });
        let cavity_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("cavity"),
            layout: Some(&cavity_pl),
            vertex: wgpu::VertexState { module: &cavity_module, entry_point: Some("vs"), compilation_options: Default::default(), buffers: &[] },
            fragment: Some(wgpu::FragmentState {
                module: &cavity_module,
                entry_point: Some("fs"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format: COLOR_FORMAT,
                    // picture * (1 - valley) + ridge, and the picture's own alpha stays.
                    blend: Some(wgpu::BlendState {
                        color: wgpu::BlendComponent {
                            src_factor: wgpu::BlendFactor::One,
                            dst_factor: wgpu::BlendFactor::SrcAlpha,
                            operation: wgpu::BlendOperation::Add,
                        },
                        alpha: wgpu::BlendComponent {
                            src_factor: wgpu::BlendFactor::Zero,
                            dst_factor: wgpu::BlendFactor::One,
                            operation: wgpu::BlendOperation::Add,
                        },
                    }),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            multiview_mask: None,
            cache: None,
        });
        let cavity_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("cavity uniform"),
            size: 32,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        // Volume rendering: a pass over the finished picture that reads the depth and steps through a grid.
        let volume_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("volume layout"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D3,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Depth,
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: true,
                    },
                    count: None,
                },
            ],
        });
        let volume_pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("volume pipeline layout"),
            bind_group_layouts: &[Some(&globals_layout), Some(&object_layout), Some(&volume_layout)],
            immediate_size: 0,
        });
        let volume_module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("volume"),
            source: wgpu::ShaderSource::Wgsl([common, include_str!("shaders/volume.wgsl")].concat().into()),
        });
        let premultiplied =
            wgpu::BlendComponent { src_factor: wgpu::BlendFactor::One, dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha, operation: wgpu::BlendOperation::Add };
        let volume_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("volume"),
            layout: Some(&volume_pl),
            vertex: wgpu::VertexState { module: &volume_module, entry_point: Some("vs"), compilation_options: Default::default(), buffers: &[] },
            fragment: Some(wgpu::FragmentState {
                module: &volume_module,
                entry_point: Some("fs"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format: COLOR_FORMAT,
                    blend: Some(wgpu::BlendState { color: premultiplied, alpha: premultiplied }),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            multiview_mask: None,
            cache: None,
        });

        // Picking: the same shapes drawn into a single-sample target of object ids.
        let make_pick = |label: &str, src: &str, topology, buffers: &[Option<wgpu::VertexBufferLayout>]| {
            let module = device
                .create_shader_module(wgpu::ShaderModuleDescriptor { label: Some(label), source: wgpu::ShaderSource::Wgsl([common, src].concat().into()) });
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(label),
                layout: Some(&layout),
                vertex: wgpu::VertexState { module: &module, entry_point: Some("vs"), compilation_options: Default::default(), buffers },
                fragment: Some(wgpu::FragmentState {
                    module: &module,
                    entry_point: Some("fs_pick"),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState { format: PICK_FORMAT, blend: None, write_mask: wgpu::ColorWrites::ALL })],
                }),
                primitive: wgpu::PrimitiveState { topology, cull_mode: None, ..Default::default() },
                depth_stencil: Some(wgpu::DepthStencilState {
                    format: DEPTH_FORMAT,
                    depth_write_enabled: Some(true),
                    depth_compare: Some(wgpu::CompareFunction::Greater),
                    stencil: Default::default(),
                    bias: Default::default(),
                }),
                multisample: wgpu::MultisampleState::default(),
                multiview_mask: None,
                cache: None,
            })
        };
        let pick_mesh_pipeline = make_pick("pick mesh", mesh_src, wgpu::PrimitiveTopology::TriangleList, &mesh_buffers);
        let pick_points_pipeline = make_pick("pick points", point_src, wgpu::PrimitiveTopology::TriangleStrip, &point_buffers);

        Self {
            pick_mesh_pipeline,
            pick_points_pipeline,
            oit_mesh_pipeline,
            oit_front_pipeline,
            front_layout,
            composite_pipeline,
            composite_layout,
            outline_pipeline,
            outline_layout,
            outline_buf,
            cavity_pipeline,
            cavity_layout,
            cavity_buf,
            glyph_pipeline,
            volume_pipeline,
            volume_layout,
            arrow_vb,
            arrow_count: arrow.len() as u32,
            lut,
            custom_maps: vec![],
            background_pipeline,
            axes_pipeline,
            grid_pipeline,
            view_grid_pipeline,
            mesh_pipeline,
            edge_color_pipeline,
            edge_dark_pipeline,
            point_pipeline,
            point_mask_pipeline,
            point_pipeline_square,
            globals_buf,
            globals_bg,
            clip_volumes,
            object_layout,
            edge_layout,
            objects: vec![],
            next_id: 1,
            axes: [false; 3],
            overlays: true,
            view_mode: ViewMode::Normal,
            grid: GridSettings::default(),
            cavity: Cavity::default(),
            object_colors: ObjectColors::Own,
            highlights: true,
            background: DEFAULT_BACKGROUND,
            outline: vec![],
        }
    }

    /// Put everything that is chosen about how the scene is shown back to how it starts: the background, grids,
    /// axes, shading and the look of every object.
    pub fn reset_view_settings(&mut self) {
        self.axes = [false; 3];
        self.overlays = true;
        self.view_mode = ViewMode::Normal;
        self.grid = GridSettings::default();
        self.cavity = Cavity::default();
        self.object_colors = ObjectColors::Own;
        self.highlights = true;
        self.background = DEFAULT_BACKGROUND;
        for o in &mut self.objects {
            // (What an object shows or hides, and its clips, belong to the modifiers, not to this.)
            let visible = o.style.visible;
            o.style = ObjectStyle::standard(o.is_points, o.has_colors, o.natural_point_size);
            o.style.visible = visible;
        }
    }

    /// Make a colormap from `lut` (`LUT_WIDTH` colours) available under `name`. Adding the same
    /// `source` again replaces its colours. Fails when all slots are taken.
    pub fn add_custom_colormap(&mut self, queue: &wgpu::Queue, name: &str, source: &str, lut: Vec<[u8; 3]>) -> Result<Colormap, String> {
        if lut.len() != colormap::LUT_WIDTH {
            return Err("a colormap needs a full row of colours".into());
        }
        let slot = match self.custom_maps.iter().position(|m| m.source == source) {
            Some(i) => i,
            // A slot a deleted map left.
            None if self.custom_maps.iter().any(|m| m.source.is_empty()) => self.custom_maps.iter().position(|m| m.source.is_empty()).unwrap_or(0),
            None if self.custom_maps.len() < colormap::MAX_CUSTOM => {
                self.custom_maps.push(CustomColormap { name: String::new(), source: String::new(), lut: vec![] });
                self.custom_maps.len() - 1
            }
            None => return Err(format!("at most {} colormaps can be loaded", colormap::MAX_CUSTOM)),
        };
        let cm = Colormap::Custom(slot as u8);
        let rgba: Vec<u8> = lut.iter().flat_map(|c| [c[0], c[1], c[2], 255]).collect();
        queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &self.lut,
                mip_level: 0,
                origin: wgpu::Origin3d { x: 0, y: cm.index(), z: 0 },
                aspect: wgpu::TextureAspect::All,
            },
            &rgba,
            wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(colormap::LUT_WIDTH as u32 * 4), rows_per_image: Some(1) },
            wgpu::Extent3d { width: colormap::LUT_WIDTH as u32, height: 1, depth_or_array_layers: 1 },
        );
        self.custom_maps[slot] = CustomColormap { name: name.to_string(), source: source.to_string(), lut };
        Ok(cm)
    }

    /// The colormaps loaded from files: (colormap, display name, source).
    pub fn custom_colormaps(&self) -> Vec<(Colormap, &str, &str)> {
        self.custom_maps
            .iter()
            .enumerate()
            .filter(|(_, m)| !m.source.is_empty())
            .map(|(i, m)| (Colormap::Custom(i as u8), m.name.as_str(), m.source.as_str()))
            .collect()
    }

    /// Forget a colormap loaded from a file: its slot is free for another. Whatever uses it has to be given another.
    pub fn remove_custom_colormap(&mut self, cm: Colormap) -> bool {
        let Colormap::Custom(i) = cm else { return false };
        match self.custom_maps.get_mut(i as usize) {
            Some(m) if !m.source.is_empty() => {
                *m = CustomColormap { name: String::new(), source: String::new(), lut: vec![] };
                true
            }
            _ => false,
        }
    }

    /// Name of any colormap, loaded ones included.
    pub fn colormap_name(&self, cm: Colormap) -> String {
        match cm {
            Colormap::Custom(i) => self.custom_maps.get(i as usize).map_or("Custom".into(), |m| m.name.clone()),
            _ => cm.name().to_string(),
        }
    }

    /// Colour of any colormap at `t` in [0, 1].
    pub fn colormap_sample(&self, cm: Colormap, t: f32) -> [u8; 3] {
        match cm {
            Colormap::Custom(i) => self.custom_maps.get(i as usize).map_or([128; 3], |m| colormap::sample_stops(&m.lut, t)),
            _ => cm.sample(t),
        }
    }

    /// Show an arrow at each instance of `instances` for object `id` (replacing earlier ones); an empty
    /// slice removes them. Arrows are clipped by the object's clip planes and hide with the object.
    pub fn set_glyphs(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, id: u64, instances: &[GlyphInstance]) {
        let Some(o) = self.objects.iter_mut().find(|o| o.id == id) else { return };
        if instances.is_empty() {
            o.glyphs = None;
            return;
        }
        let bytes: &[u8] = bytemuck::cast_slice(instances);
        match &mut o.glyphs {
            Some((buf, count)) if buf.size() == bytes.len() as u64 => {
                queue.write_buffer(buf, 0, bytes);
                *count = instances.len() as u32;
            }
            slot => {
                let buf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                    label: Some("glyph instances"),
                    contents: bytes,
                    usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::COPY_SRC,
                });
                *slot = Some((buf, instances.len() as u32));
            }
        }
    }

    pub fn clear_glyphs(&mut self, id: u64) {
        if let Some(o) = self.objects.iter_mut().find(|o| o.id == id) {
            o.glyphs = None;
        }
    }

    /// Copy the arrows of the object back from the GPU (for tests and checks).
    pub fn read_glyphs(&self, device: &wgpu::Device, queue: &wgpu::Queue, id: u64) -> Option<Vec<GlyphInstance>> {
        let (buf, count) = self.object(id)?.glyphs.as_ref()?;
        let bytes = *count as u64 * std::mem::size_of::<GlyphInstance>() as u64;
        let staging = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("glyph readback"),
            size: bytes,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut enc = device.create_command_encoder(&Default::default());
        enc.copy_buffer_to_buffer(buf, 0, &staging, 0, bytes);
        queue.submit([enc.finish()]);
        staging.slice(..).map_async(wgpu::MapMode::Read, |r| r.unwrap());
        device.poll(wgpu::PollType::wait_indefinitely()).ok()?;
        let data = staging.slice(..).get_mapped_range().ok()?;
        Some(bytemuck::cast_slice(&data).to_vec())
    }

    /// Whether the object currently shows arrows.
    pub fn has_glyphs(&self, id: u64) -> bool {
        self.object(id).is_some_and(|o| o.glyphs.is_some())
    }

    /// Copy the object's vertex or point positions back from the GPU (the CPU keeps no copy of a
    /// static dataset's positions).
    pub fn read_positions(&self, device: &wgpu::Device, queue: &wgpu::Queue, id: u64) -> Option<Vec<Vec3>> {
        self.read_vec3s(device, queue, id, 0)
    }

    /// Copy a mesh's vertex normals back from the GPU; `None` for point clouds.
    pub fn read_normals(&self, device: &wgpu::Device, queue: &wgpu::Queue, id: u64) -> Option<Vec<Vec3>> {
        if self.object(id)?.is_points {
            return None;
        }
        self.read_vec3s(device, queue, id, 3)
    }

    /// Read three floats per vertex or point, starting `skip` floats into each element.
    fn read_vec3s(&self, device: &wgpu::Device, queue: &wgpu::Queue, id: u64, skip: usize) -> Option<Vec<Vec3>> {
        let o = self.object(id)?;
        // (buffer, bytes per element, used bytes)
        let parts: Vec<(&wgpu::Buffer, u64, u64)> = match &o.gpu {
            Gpu::Mesh { vb, .. } => vec![(vb, 24, vb.size())],
            Gpu::Points { chunks } => chunks.iter().filter(|c| c.count > 0).map(|c| (&c.pos, 12, c.count as u64 * 12)).collect(),
        };
        let total: u64 = parts.iter().map(|p| p.2).sum();
        if total == 0 {
            return Some(vec![]);
        }
        let staging = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("position readback"),
            size: total,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut enc = device.create_command_encoder(&Default::default());
        let mut at = 0;
        for (buf, _, bytes) in &parts {
            enc.copy_buffer_to_buffer(buf, 0, &staging, at, *bytes);
            at += bytes;
        }
        queue.submit([enc.finish()]);
        staging.slice(..).map_async(wgpu::MapMode::Read, |r| r.unwrap());
        device.poll(wgpu::PollType::wait_indefinitely()).ok()?;
        let data = staging.slice(..).get_mapped_range().ok()?;
        let floats: &[f32] = bytemuck::cast_slice(&data);
        let mut out = Vec::with_capacity((total / 12) as usize);
        let mut f = 0usize;
        for (_, stride, bytes) in &parts {
            let stride_f = (*stride / 4) as usize;
            for _ in 0..(*bytes / *stride) {
                out.push(Vec3::new(floats[f + skip], floats[f + skip + 1], floats[f + skip + 2]));
                f += stride_f;
            }
        }
        Some(out)
    }

    /// Which object is at pixel `at` of a viewport of `size` seen through `camera`: the id that
    /// `add` returned, or `None` if there is nothing. Pixels within `radius` of `at` count too, the
    /// nearest first, so thin lines and single points can be hit. Only what is drawn can be picked:
    /// hidden objects, clipped-away parts and thresholded-away parts do not.
    pub fn pick(&self, device: &wgpu::Device, queue: &wgpu::Queue, size: [u32; 2], camera: &Camera, at: [u32; 2], radius: u32) -> Option<u64> {
        let size = [size[0].max(1), size[1].max(1)];
        if at[0] >= size[0] || at[1] >= size[1] {
            return None;
        }
        self.upload_uniforms(queue, size, camera, false);
        let extent = wgpu::Extent3d { width: size[0], height: size[1], depth_or_array_layers: 1 };
        let tex = |label, format, usage| {
            device.create_texture(&wgpu::TextureDescriptor {
                label: Some(label),
                size: extent,
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format,
                usage,
                view_formats: &[],
            })
        };
        let ids = tex("pick ids", PICK_FORMAT, wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC);
        let depth = tex("pick depth", DEPTH_FORMAT, wgpu::TextureUsages::RENDER_ATTACHMENT);
        let (ids_view, depth_view) = (ids.create_view(&Default::default()), depth.create_view(&Default::default()));
        let mut enc = device.create_command_encoder(&Default::default());
        self.draw_ids(&mut enc, &ids_view, &depth_view);
        // Read back the window around the pixel.
        let (x0, y0) = (at[0].saturating_sub(radius), at[1].saturating_sub(radius));
        let (x1, y1) = ((at[0] + radius + 1).min(size[0]), (at[1] + radius + 1).min(size[1]));
        let (w, h) = (x1 - x0, y1 - y0);
        let bpr = (w * 4).next_multiple_of(256);
        let staging = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("pick readback"),
            size: (bpr * h) as u64,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        enc.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo { texture: &ids, mip_level: 0, origin: wgpu::Origin3d { x: x0, y: y0, z: 0 }, aspect: wgpu::TextureAspect::All },
            wgpu::TexelCopyBufferInfo {
                buffer: &staging,
                layout: wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(bpr), rows_per_image: Some(h) },
            },
            wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
        );
        queue.submit([enc.finish()]);
        staging.slice(..).map_async(wgpu::MapMode::Read, |r| r.unwrap());
        device.poll(wgpu::PollType::wait_indefinitely()).ok()?;
        let data = staging.slice(..).get_mapped_range().ok()?;
        let mut best: Option<(u32, u32)> = None; // (squared distance, id)
        for row in 0..h {
            for col in 0..w {
                let o = (row * bpr + col * 4) as usize;
                let id = u32::from_le_bytes([data[o], data[o + 1], data[o + 2], data[o + 3]]);
                if id == 0 {
                    continue;
                }
                let (dx, dy) = ((x0 + col).abs_diff(at[0]), (y0 + row).abs_diff(at[1]));
                let d = dx * dx + dy * dy;
                if best.is_none_or(|b| d < b.0) {
                    best = Some((d, id));
                }
            }
        }
        best.map(|b| b.1 as u64)
    }

    /// Draw every visible object into `ids_view` as its id (0 where nothing is), depth-tested.
    fn draw_ids(&self, enc: &mut wgpu::CommandEncoder, ids_view: &wgpu::TextureView, depth_view: &wgpu::TextureView) {
        {
            let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("pick pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: ids_view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT), store: wgpu::StoreOp::Store },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: depth_view,
                    depth_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Clear(0.0), store: wgpu::StoreOp::Discard }),
                    stencil_ops: None,
                }),
                ..Default::default()
            });
            pass.set_bind_group(0, &self.globals_bg, &[]);
            for o in self.objects.iter().filter(|o| o.draws_geometry()) {
                pass.set_bind_group(1, &o.bind_group, &[]);
                match &o.gpu {
                    Gpu::Mesh { vb, ib, index_count, scalar, filter, .. } => {
                        pass.set_pipeline(&self.pick_mesh_pipeline);
                        pass.set_vertex_buffer(0, vb.slice(..));
                        pass.set_vertex_buffer(1, scalar.slice(..));
                        pass.set_vertex_buffer(2, filter.slice(..));
                        pass.set_index_buffer(ib.slice(..), wgpu::IndexFormat::Uint32);
                        pass.draw_indexed(0..*index_count, 0, 0..1);
                    }
                    Gpu::Points { chunks } => {
                        pass.set_pipeline(&self.pick_points_pipeline);
                        for c in chunks.iter().filter(|c| c.count > 0) {
                            pass.set_vertex_buffer(0, c.pos.slice(..));
                            pass.set_vertex_buffer(1, c.col.slice(..));
                            pass.set_vertex_buffer(2, c.scalar.slice(..));
                            pass.set_vertex_buffer(3, c.filter.slice(..));
                            pass.draw(0..4, 0..c.count);
                        }
                    }
                }
            }
        }
    }

    /// The buffers of a mesh.
    fn mesh_gpu(&self, device: &wgpu::Device, positions: &[Vec3], normals: &[Vec3], indices: &[u32], edges: &[kf_core::Edge]) -> Gpu {
        let buf = |label, contents: &[u8], usage| device.create_buffer_init(&wgpu::util::BufferInitDescriptor { label: Some(label), contents, usage });
        let verts: Vec<MeshVertex> = positions.iter().zip(normals).map(|(p, n)| MeshVertex { pos: p.to_array(), normal: n.to_array() }).collect();
        let storage = wgpu::BufferUsages::STORAGE;
        let vb =
            buf("mesh vb", bytemuck::cast_slice(&verts), wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::COPY_SRC | storage);
        let ib = buf("mesh ib", bytemuck::cast_slice(indices), wgpu::BufferUsages::INDEX | storage);
        let scalar = zeros_buffer(device, "mesh scalar", positions.len(), storage);
        let filter = zeros_buffer(device, "mesh filter", positions.len(), storage);
        // Edge records come from the loader; build them here if the mesh didn't bring any.
        let built;
        let edge_records: &[[u32; 4]] = if edges.is_empty() && !indices.is_empty() {
            built = build_edges(indices);
            &built
        } else {
            edges
        };
        let edge_buf = buf("mesh edges", bytemuck::cast_slice(edge_records), storage);
        let edge_bytes = edge_buf.size();
        let max = device.limits().max_storage_buffer_binding_size;
        let edge_bg = (vb.size() <= max && ib.size() <= max && scalar.size() <= max && filter.size() <= max && edge_buf.size() <= max).then(|| {
            device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("edge bg"),
                layout: &self.edge_layout,
                entries: &[
                    wgpu::BindGroupEntry { binding: 0, resource: vb.as_entire_binding() },
                    wgpu::BindGroupEntry { binding: 1, resource: ib.as_entire_binding() },
                    wgpu::BindGroupEntry { binding: 2, resource: edge_buf.as_entire_binding() },
                    wgpu::BindGroupEntry { binding: 3, resource: scalar.as_entire_binding() },
                    wgpu::BindGroupEntry { binding: 4, resource: filter.as_entire_binding() },
                ],
            })
        });
        Gpu::Mesh { vb, ib, index_count: indices.len() as u32, edge_bg, edge_count: edge_records.len() as u32, edge_bytes, scalar, filter }
    }

    /// Give a mesh object the mesh of a frame whose connectivity differs from the one it has: what it is shown
    /// with stays, what the old one held goes. Returns whether the object is a mesh and the frame has a mesh.
    pub fn replace_mesh(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, id: u64, f: &FrameData) -> bool {
        let (Some(mesh), Some(normals)) = (&f.mesh, &f.normals) else { return false };
        if normals.len() != f.positions.len() || !self.object(id).is_some_and(|o| !o.is_points) {
            return false;
        }
        let gpu = self.mesh_gpu(device, &f.positions, normals, &mesh.indices, &mesh.edges);
        let Some(o) = self.objects.iter_mut().find(|o| o.id == id) else { return false };
        o.has_edges = matches!(&gpu, Gpu::Mesh { edge_bg: Some(_), .. });
        o.gpu = gpu;
        o.bounds = f.bounds;
        write_active(o, queue, &f.positions, &f.attrs);
        true
    }

    /// Upload geometry to the GPU and add it to the scene. Returns its id.
    pub fn add(&mut self, device: &wgpu::Device, geometry: &Geometry) -> u64 {
        let bounds = geometry.bounds();
        let buf = |label, contents: &[u8], usage| device.create_buffer_init(&wgpu::util::BufferInitDescriptor { label: Some(label), contents, usage });
        let (gpu, has_colors, is_points) = match geometry {
            Geometry::Mesh(m) => (self.mesh_gpu(device, &m.positions, &m.normals, &m.indices, &m.edges), false, false),
            Geometry::Points(p) => {
                let white = vec![[255u8; 4]; POINT_CHUNK.min(p.positions.len())];
                let chunks = p
                    .positions
                    .chunks(POINT_CHUNK)
                    .enumerate()
                    .map(|(i, pos)| {
                        let col: &[[u8; 4]] = match &p.colors {
                            Some(c) => &c[i * POINT_CHUNK..i * POINT_CHUNK + pos.len()],
                            None => &white[..pos.len()],
                        };
                        PointChunk {
                            pos: buf(
                                "points pos",
                                bytemuck::cast_slice(pos),
                                wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::COPY_SRC,
                            ),
                            col: buf("points col", bytemuck::cast_slice(col), wgpu::BufferUsages::VERTEX),
                            scalar: zeros_buffer(device, "points scalar", pos.len(), wgpu::BufferUsages::empty()),
                            filter: zeros_buffer(device, "points filter", pos.len(), wgpu::BufferUsages::empty()),
                            count: pos.len() as u32,
                            cap: pos.len() as u32,
                        }
                    })
                    .collect();
                (Gpu::Points { chunks }, p.colors.is_some(), true)
            }
        };
        let uniform = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("object uniform"),
            size: std::mem::size_of::<ObjectUniform>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("object bg"),
            layout: &self.object_layout,
            entries: &[wgpu::BindGroupEntry { binding: 0, resource: uniform.as_entire_binding() }],
        });
        let mirror_uniform = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("object uniform of the mirror image"),
            size: std::mem::size_of::<ObjectUniform>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let mirror_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("object bg of the mirror image"),
            layout: &self.object_layout,
            entries: &[wgpu::BindGroupEntry { binding: 0, resource: mirror_uniform.as_entire_binding() }],
        });
        let natural_point_size = if is_points { typical_point_spacing(&bounds, geometry.positions().len()) } else { 0.0 };
        let style = ObjectStyle::standard(is_points, has_colors, natural_point_size);
        let has_edges = matches!(&gpu, Gpu::Mesh { edge_bg: Some(_), .. });
        let id = self.next_id;
        self.next_id += 1;
        self.objects.push(SceneObject {
            id,
            style,
            bounds,
            locked_bounds: None,
            suppressed: false,
            masked: false,
            glyphs_only: false,
            clip_planes: vec![],
            clip_volume: None,
            missing_color: None,
            model: glam::Mat4::IDENTITY,
            color_seed: id,
            has_colors,
            is_points,
            natural_point_size,
            has_edges,
            active_scalar: None,
            threshold: None,
            threshold_invert: false,
            active_filter: None,
            glyphs: None,
            volume: None,
            as_volume: false,
            gpu,
            uniform,
            bind_group,
            mirror: None,
            mirror_uniform,
            mirror_bind_group,
        });
        id
    }

    pub fn remove(&mut self, id: u64) {
        self.objects.retain(|o| o.id != id);
    }

    /// Upload `values` as the scalar attribute `name` of an object (one value per vertex/point).
    /// Later `update_frame` calls keep it in sync by looking the attribute up by name.
    pub fn set_scalar(&mut self, queue: &wgpu::Queue, id: u64, name: &str, values: &[f32]) -> bool {
        let Some(o) = self.objects.iter_mut().find(|o| o.id == id) else { return false };
        let ok = write_scalars(&o.gpu, queue, values, false);
        if ok {
            o.active_scalar = Some(name.to_string());
        }
        ok
    }

    /// Upload `values` as the filter attribute `name` of an object, and keep only what lies in
    /// `range` (inclusive). Like the scalar attribute it is refreshed by `update_frame`.
    pub fn set_filter(&mut self, queue: &wgpu::Queue, id: u64, name: &str, values: &[f32], range: [f32; 2]) -> bool {
        let Some(o) = self.objects.iter_mut().find(|o| o.id == id) else { return false };
        let ok = write_scalars(&o.gpu, queue, values, true);
        if ok {
            o.active_filter = Some(name.to_string());
            o.threshold = Some(range);
        }
        ok
    }

    /// Fill grid `slot` of the clip meshes with `data`: [`CLIP_VOLUME_RES`] cubed bytes, X fastest, 255 where
    /// the voxel is inside the mesh. Objects use it through [`SceneObject::clip_volume`].
    pub fn set_clip_volume(&self, queue: &wgpu::Queue, slot: usize, data: &[u8]) -> bool {
        let n = CLIP_VOLUME_RES;
        if slot >= CLIP_VOLUME_SLOTS || data.len() != n * n * n {
            return false;
        }
        queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &self.clip_volumes,
                mip_level: 0,
                origin: wgpu::Origin3d { x: 0, y: 0, z: (slot * n) as u32 },
                aspect: wgpu::TextureAspect::All,
            },
            data,
            wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(n as u32), rows_per_image: Some(n as u32) },
            wgpu::Extent3d { width: n as u32, height: n as u32, depth_or_array_layers: n as u32 },
        );
        true
    }

    /// Show the inside of object `id` as a volume: a grid of `dims` samples over a box (its lowest and highest corner) in object
    /// space, X fastest, NaN where there is nothing. `place` takes a sample to its value's place in the colour
    /// range (0 at the low end, 1 at the high end; ignored unless the object is coloured by a value). Colours, clip planes and
    /// the `volume_*` settings are the object's own. False if the data does not fit or is too large for the GPU.
    pub fn set_volume(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        id: u64,
        dims: [u32; 3],
        [min, max]: [Vec3; 2],
        (samples, place): (&[f32], impl Fn(f32) -> f32 + Sync),
    ) -> bool {
        let max_side = device.limits().max_texture_dimension_3d;
        let count = dims.iter().map(|&d| d as usize).product::<usize>();
        if count == 0 || samples.len() != count || dims.iter().any(|&d| d > max_side) {
            return false;
        }
        let Some(o) = self.objects.iter_mut().find(|o| o.id == id) else { return false };
        // Half floats: the place times 1, and 1; both zero where there is nothing. (Far outside the range
        // all places look the same.)
        let mut texels = vec![[0u16; 2]; count];
        let chunk = count.div_ceil(std::thread::available_parallelism().map_or(1, |n| n.get()));
        std::thread::scope(|scope| {
            for (out, from) in texels.chunks_mut(chunk).zip(samples.chunks(chunk)) {
                let place = &place;
                scope.spawn(move || {
                    for (t, &v) in out.iter_mut().zip(from).filter(|(_, v)| !v.is_nan()) {
                        *t = [half(place(v).clamp(-4.0, 5.0)), half(1.0)];
                    }
                });
            }
        });
        let size = wgpu::Extent3d { width: dims[0], height: dims[1], depth_or_array_layers: dims[2] };
        if o.volume.as_ref().is_none_or(|v| v.dims != dims) {
            let texture = device.create_texture(&wgpu::TextureDescriptor {
                label: Some("volume grid"),
                size,
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D3,
                format: wgpu::TextureFormat::Rg16Float,
                usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                view_formats: &[],
            });
            let view = texture.create_view(&Default::default());
            let uniform = device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("volume uniform"),
                size: std::mem::size_of::<VolumeUniform>() as u64,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            o.volume = Some(VolumeGpu { texture, view, uniform, dims, min, max });
        }
        let Some(v) = &mut o.volume else { return false };
        (v.min, v.max) = (min, max);
        queue.write_texture(
            wgpu::TexelCopyTextureInfo { texture: &v.texture, mip_level: 0, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },
            bytemuck::cast_slice(&texels),
            wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(dims[0] * 4), rows_per_image: Some(dims[1]) },
            size,
        );
        true
    }

    /// Whether the object has a volume to show.
    pub fn has_volume(&self, id: u64) -> bool {
        self.object(id).is_some_and(|o| o.volume.is_some())
    }

    pub fn clear_volume(&mut self, id: u64) {
        if let Some(o) = self.objects.iter_mut().find(|o| o.id == id) {
            o.volume = None;
        }
    }

    /// Whether the volume of `o` is drawn. (A masked surface does not matter: the volume stands for the data.)
    fn paints_volume(&self, o: &SceneObject) -> bool {
        o.volume.is_some() && o.wanted() && !o.glyphs_only && self.view_mode != ViewMode::Wireframe
    }

    /// Whether the surface or points of `o` are painted (not those a volume stands in for).
    fn paints_geometry(&self, o: &SceneObject) -> bool {
        !o.glyphs_only && !(o.as_volume && self.view_mode != ViewMode::Wireframe)
    }

    /// Stop filtering by value.
    pub fn clear_filter(&mut self, id: u64) {
        if let Some(o) = self.objects.iter_mut().find(|o| o.id == id) {
            o.active_filter = None;
            o.threshold = None;
            o.threshold_invert = false;
        }
    }

    /// Replace an object's vertex positions (and normals for meshes) in place.
    /// Meshes must keep their vertex count; point clouds may change size, in which
    /// case buffers grow as needed (and file colors are dropped).
    /// The active scalar attribute, if any, is refreshed from `f.attrs`.
    /// Returns false if the object is gone or the frame doesn't fit.
    pub fn update_frame(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, id: u64, f: &FrameData) -> bool {
        let Some(o) = self.objects.iter_mut().find(|o| o.id == id) else { return false };
        let mut colors_invalid = false;
        match &mut o.gpu {
            Gpu::Mesh { vb, .. } => {
                let Some(n) = &f.normals else { return false };
                if n.len() != f.positions.len() || vb.size() != (f.positions.len() * std::mem::size_of::<MeshVertex>()) as u64 {
                    return false;
                }
                let verts: Vec<MeshVertex> = f.positions.iter().zip(n).map(|(p, n)| MeshVertex { pos: p.to_array(), normal: n.to_array() }).collect();
                queue.write_buffer(vb, 0, bytemuck::cast_slice(&verts));
            }
            Gpu::Points { chunks } => {
                let n = f.positions.len();
                colors_invalid = chunks.iter().map(|c| c.count as usize).sum::<usize>() != n;
                while chunks.len() < n.div_ceil(POINT_CHUNK) {
                    chunks.push(PointChunk::alloc(device, 0));
                }
                for (i, c) in chunks.iter_mut().enumerate() {
                    let start = i * POINT_CHUNK;
                    let count = n.saturating_sub(start).min(POINT_CHUNK) as u32;
                    if count > c.cap {
                        // Grow geometrically so a steadily growing cloud doesn't reallocate every frame.
                        *c = PointChunk::alloc(device, (c.cap * 2).max(count).min(POINT_CHUNK as u32));
                    }
                    c.count = count;
                    if count > 0 {
                        queue.write_buffer(&c.pos, 0, bytemuck::cast_slice(&f.positions[start..start + count as usize]));
                    }
                }
            }
        }
        write_active(o, queue, &f.positions, &f.attrs);
        if colors_invalid && o.has_colors {
            // File colors belong to the first frame's points; they no longer line up.
            o.has_colors = false;
            if o.style.color_mode == ColorMode::PerPoint {
                o.style.color_mode = ColorMode::Coordinate;
            }
        }
        o.bounds = f.bounds;
        true
    }

    pub fn objects(&self) -> &[SceneObject] {
        &self.objects
    }
    pub fn object(&self, id: u64) -> Option<&SceneObject> {
        self.objects.iter().find(|o| o.id == id)
    }
    pub fn object_mut(&mut self, id: u64) -> Option<&mut SceneObject> {
        self.objects.iter_mut().find(|o| o.id == id)
    }

    /// Union of bounds of visible objects.
    pub fn scene_bounds(&self) -> Bounds {
        self.objects.iter().filter(|o| o.is_visible()).fold(Bounds::EMPTY, |b, o| {
            let ob = o.display_bounds();
            let b = Bounds { min: b.min.min(ob.min), max: b.max.max(ob.max) };
            match o.mirror {
                Some(r) if !ob.is_empty() => {
                    let corners = (0..8).map(|i| {
                        Vec3::new(
                            if i & 1 == 0 { ob.min.x } else { ob.max.x },
                            if i & 2 == 0 { ob.min.y } else { ob.max.y },
                            if i & 4 == 0 { ob.min.z } else { ob.max.z },
                        )
                    });
                    let image = Bounds::from_points(&corners.map(|c| r.transform_point3(c)).collect::<Vec<_>>());
                    Bounds { min: b.min.min(image.min), max: b.max.max(image.max) }
                }
                _ => b,
            }
        })
    }

    /// The objects to draw (those `wanted` says) with what they are drawn through: once, and again if they have a mirror image.
    fn drawn<'a>(&'a self, wanted: impl Fn(&SceneObject) -> bool + 'a) -> impl Iterator<Item = (&'a SceneObject, &'a wgpu::BindGroup)> + 'a {
        self.objects
            .iter()
            .filter(move |o| wanted(o))
            .flat_map(|o| std::iter::once((o, &o.bind_group)).chain(o.mirror.filter(|_| o.volume.is_none()).map(|_| (o, &o.mirror_bind_group))))
    }

    pub fn render(&self, device: &wgpu::Device, queue: &wgpu::Queue, vp: &Viewport, camera: &Camera) {
        self.render_pass(device, queue, vp, camera, false, true);
    }

    /// Render the scene offscreen at `size` and return straight-alpha RGBA bytes (row by row,
    /// top first). With `transparent` the background is left see-through instead of painted.
    pub fn render_to_rgba(&self, device: &wgpu::Device, queue: &wgpu::Queue, camera: &Camera, size: [u32; 2], transparent: bool) -> Vec<u8> {
        let vp = Viewport::new(device, size);
        self.render_pass(device, queue, &vp, camera, transparent, false);
        let mut rgba = vp.read_rgba(device, queue);
        if transparent {
            // The background is black with alpha 0, so edge pixels come out premultiplied.
            for px in rgba.as_chunks_mut::<4>().0 {
                let a = px[3] as u32;
                if a > 0 && a < 255 {
                    for c in &mut px[..3] {
                        *c = ((*c as u32 * 255 + a / 2) / a).min(255) as u8;
                    }
                }
            }
        }
        rgba
    }

    /// Write the camera and every object's settings to their uniform buffers.
    /// How `o` is drawn: its own representation, unless the view mode says wireframe.
    fn repr_of(&self, o: &SceneObject) -> Representation {
        if self.view_mode == ViewMode::Wireframe { Representation::Wireframe } else { o.style.representation }
    }

    /// How opaque `o` is drawn: its own opacity, at most [`TRANSLUCENT_OPACITY`] in the translucent view mode.
    fn opacity_of(&self, o: &SceneObject) -> f32 {
        let own = o.style.opacity.clamp(0.0, 1.0);
        if self.view_mode == ViewMode::Translucent { own.min(TRANSLUCENT_OPACITY) } else { own }
    }

    /// The axis (0 = X, 1 = Y, 2 = Z) the camera looks straight along, when the view grid applies: an
    /// orthographic camera on an axis. The grid of such a view is always drawn.
    fn view_grid_axis(&self, camera: &Camera) -> Option<usize> {
        if !camera.ortho {
            return None;
        }
        let d = (camera.eye() - camera.target).normalize_or_zero();
        (0..3).find(|&a| d[a].abs() > 0.999)
    }

    /// The plain colour `o` is drawn with.
    fn color_of(&self, o: &SceneObject) -> [f32; 4] {
        if self.object_colors == ObjectColors::Random && o.style.color_mode == ColorMode::Solid {
            let c = random_color(o.color_seed);
            [c[0], c[1], c[2], o.style.color[3]]
        } else {
            o.style.color
        }
    }

    fn upload_uniforms(&self, queue: &wgpu::Queue, size: [u32; 2], camera: &Camera, transparent: bool) {
        let [w, h] = size;
        let eye = camera.eye();
        let globals = Globals {
            view_proj: camera.view_proj(w as f32 / h as f32).to_cols_array_2d(),
            // Perspective: the eye position. Orthographic (w = 0): the direction toward the viewer.
            eye: if camera.ortho {
                let d = (eye - camera.target).normalize_or(Vec3::Z);
                [d.x, d.y, d.z, 0.0]
            } else {
                [eye.x, eye.y, eye.z, 1.0]
            },
            viewport: [w as f32, h as f32],
            grid_axis: self.view_grid_axis(camera).map_or(0, |a| a as u32 + 1),
            axes: self.axes.iter().enumerate().fold(0, |m, (i, on)| m | ((*on as u32) << i)),
            // "Infinity": far beyond anything visible, yet small enough to keep f32 precise.
            axes_far: (camera.distance.max(1e-6) * 1e4).max(eye.length() * 1e2),
            view_scale: camera.distance,
            grid: [self.grid.scale.max(1e-6), self.grid.subdivisions.max(1) as f32],
            bg_top: if transparent { [0.0; 4] } else { [self.background[0][0], self.background[0][1], self.background[0][2], 1.0] },
            bg_bottom: if transparent { [0.0; 4] } else { [self.background[1][0], self.background[1][1], self.background[1][2], 1.0] },
            inv_view_proj: camera.view_proj(w as f32 / h as f32).inverse().to_cols_array_2d(),
            cam_right: camera.view().row(0).truncate().extend(0.0).to_array(),
            cam_up: camera.view().row(1).truncate().extend(0.0).to_array(),
            specular: if self.highlights { 1.0 } else { 0.0 },
            up_axis: camera.up_axis.min(2) as u32,
            _pad: [0.0; 2],
        };
        queue.write_buffer(&self.globals_buf, 0, bytemuck::bytes_of(&globals));
        for o in &self.objects {
            let range = o.style.scalar_range;
            let u = ObjectUniform {
                color: self.color_of(o),
                point_size: if o.style.point_world { o.style.point_world_size } else { o.style.point_size },
                // Low byte: mode, next byte: axis for coordinate coloring.
                color_mode: o.style.color_mode as u32 | ((o.style.axis as u32) << 8),
                flat_shading: o.style.flat_shading as u32,
                colormap: o.style.colormap.index(),
                range,
                feature_cos: o.style.feature_angle.clamp(0.0, 180.0).to_radians().cos(),
                edge_flags: self.repr_of(o).feature_only() as u32 | ((o.style.boundary_edges as u32) << 1),
                clip_count: o.clip_planes.len().min(MAX_CLIP_PLANES) as u32,
                edge_color: o.style.edge_color,
                threshold: o.threshold.unwrap_or([0.0; 2]),
                threshold_on: o.threshold.is_some() as u32 | ((o.threshold_invert as u32) << 1),
                cmap_flags: o.style.reverse_map as u32 | ((o.style.is_log() as u32) << 1),
                opacity: self.opacity_of(o),
                face_orient: o.style.face_orientation as u32,
                pick_id: o.id as u32,
                point_look: o.style.point_look as u32 | ((o.style.point_world as u32) << 8),
                clip_planes: std::array::from_fn(|i| o.clip_planes.get(i).copied().unwrap_or([0.0; 4])),
                model: o.model.to_cols_array_2d(),
                vol_from_world: o.clip_volume.map_or(glam::Mat4::IDENTITY, |v| v.from_world).to_cols_array_2d(),
                vol: [o.clip_volume.map_or(0, |v| v.slot as u32 + 1), o.clip_volume.is_some_and(|v| !v.keep_inside) as u32, 0, 0],
                missing: o.missing_color.map_or([0.0; 4], |c| [c[0], c[1], c[2], 1.0]),
                below: o.style.below.map_or([0.0; 4], |c| [c[0], c[1], c[2], 1.0]),
                above: o.style.above.map_or([0.0; 4], |c| [c[0], c[1], c[2], 1.0]),
            };
            queue.write_buffer(&o.uniform, 0, bytemuck::bytes_of(&u));
            if let Some(r) = o.mirror {
                let mut m = u;
                m.model = (r * o.model).to_cols_array_2d();
                // The clipping goes with the image: the planes are reflected too (r is its own inverse).
                m.clip_planes = std::array::from_fn(|i| (r.transpose() * glam::Vec4::from_array(u.clip_planes[i])).to_array());
                m.vol_from_world = (o.clip_volume.map_or(glam::Mat4::IDENTITY, |v| v.from_world) * r).to_cols_array_2d();
                // (The winding is the other way round in a mirror image.)
                m.face_orient |= 2;
                queue.write_buffer(&o.mirror_uniform, 0, bytemuck::bytes_of(&m));
            }
            if let Some(v) = &o.volume {
                let scale = o.model.transform_vector3(Vec3::X).length().max(1e-12);
                let size = v.max - v.min;
                let voxel = (size / Vec3::new(v.dims[0] as f32, v.dims[1] as f32, v.dims[2] as f32)).min_element();
                let u = VolumeUniform {
                    inv_model: o.model.inverse().to_cols_array_2d(),
                    lo: v.min.extend(0.0).to_array(),
                    hi: v.max.extend(0.0).to_array(),
                    // At density 1, full opacity over a fifth of the box's diagonal hides about 63%.
                    params: [
                        o.style.volume_density.max(0.0) * 5.0 / (size.length() * scale).max(1e-12),
                        o.style.volume_from,
                        o.style.volume_to,
                        (voxel * scale * 0.7).max(1e-12),
                    ],
                };
                queue.write_buffer(&v.uniform, 0, bytemuck::bytes_of(&u));
            }
        }
    }

    /// Outline the object `id` on the resolved picture: draw the ids, then an edge pass over them.
    fn draw_outline(&self, device: &wgpu::Device, queue: &wgpu::Queue, enc: &mut wgpu::CommandEncoder, vp: &Viewport, objects: &[u64]) {
        let size = vp.size();
        let extent = wgpu::Extent3d { width: size[0], height: size[1], depth_or_array_layers: 1 };
        let tex = |label, format, usage| {
            device.create_texture(&wgpu::TextureDescriptor {
                label: Some(label),
                size: extent,
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format,
                usage,
                view_formats: &[],
            })
        };
        let ids = tex("outline ids", PICK_FORMAT, wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING);
        let depth = tex("outline depth", DEPTH_FORMAT, wgpu::TextureUsages::RENDER_ATTACHMENT);
        let (ids_view, depth_view) = (ids.create_view(&Default::default()), depth.create_view(&Default::default()));
        self.draw_ids(enc, &ids_view, &depth_view);
        // The color, the width and how many ids there are, then the ids (see outline.wgsl).
        let mut data = [0u8; 64];
        for (i, c) in [1.0f32, 0.62, 0.1, 1.0].iter().enumerate() {
            data[i * 4..i * 4 + 4].copy_from_slice(&c.to_le_bytes());
        }
        let objects = &objects[..objects.len().min(MAX_OUTLINED)];
        data[16..20].copy_from_slice(&2i32.to_le_bytes());
        data[20..24].copy_from_slice(&(objects.len() as u32).to_le_bytes());
        for (i, id) in objects.iter().enumerate() {
            data[32 + i * 4..36 + i * 4].copy_from_slice(&(*id as u32).to_le_bytes());
        }
        queue.write_buffer(&self.outline_buf, 0, &data);
        let bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("outline bg"),
            layout: &self.outline_layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&ids_view) },
                wgpu::BindGroupEntry { binding: 1, resource: self.outline_buf.as_entire_binding() },
            ],
        });
        let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("outline pass"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: vp.color_view(),
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations { load: wgpu::LoadOp::Load, store: wgpu::StoreOp::Store },
            })],
            ..Default::default()
        });
        pass.set_pipeline(&self.outline_pipeline);
        pass.set_bind_group(0, &bg, &[]);
        pass.draw(0..3, 0..1);
    }

    fn render_pass(&self, device: &wgpu::Device, queue: &wgpu::Queue, vp: &Viewport, camera: &Camera, transparent: bool, with_outline: bool) {
        self.upload_uniforms(queue, vp.size(), camera, transparent);

        // Translucent surfaces need their own passes: the opaque picture stays multisampled until they are blended in.
        let translucent = |o: &SceneObject| {
            o.draws_geometry()
                && self.paints_geometry(o)
                && self.opacity_of(o) < 1.0
                && matches!(&o.gpu, Gpu::Mesh { edge_bg, .. } if self.repr_of(o).draws_surface() || edge_bg.is_none())
        };
        let oit = self.objects.iter().any(translucent);
        let mut volumes: Vec<&SceneObject> = self.objects.iter().filter(|o| self.paints_volume(o)).collect();
        let mut enc = device.create_command_encoder(&Default::default());
        {
            let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("viewport pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: if MSAA_SAMPLES > 1 { &vp.msaa_view } else { vp.color_view() },
                    depth_slice: None,
                    resolve_target: if MSAA_SAMPLES > 1 && !oit { Some(vp.color_view()) } else { None },
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(if transparent {
                            wgpu::Color::TRANSPARENT
                        } else {
                            wgpu::Color { r: self.background[1][0] as f64, g: self.background[1][1] as f64, b: self.background[1][2] as f64, a: 1.0 }
                        }),
                        store: if MSAA_SAMPLES > 1 && !oit { wgpu::StoreOp::Discard } else { wgpu::StoreOp::Store },
                    },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &vp.depth_view,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(0.0),
                        store: if oit || self.cavity.on || !volumes.is_empty() { wgpu::StoreOp::Store } else { wgpu::StoreOp::Discard },
                    }),
                    stencil_ops: None,
                }),
                ..Default::default()
            });
            pass.set_bind_group(0, &self.globals_bg, &[]);
            pass.set_pipeline(&self.background_pipeline);
            pass.draw(0..3, 0..1);
            if self.overlays && self.view_grid_axis(camera).is_some() {
                pass.set_pipeline(&self.view_grid_pipeline);
                pass.draw(0..3, 0..1);
            }
            for (o, bg) in self.drawn(|o| o.is_visible()) {
                pass.set_bind_group(1, bg, &[]);
                if self.paints_geometry(o) {
                    match &o.gpu {
                        Gpu::Mesh { vb, ib, index_count, edge_bg, edge_count, scalar, filter, .. } => {
                            let repr = self.repr_of(o);
                            // Meshes too large for storage-buffer edges fall back to the plain surface.
                            if (repr.draws_surface() || edge_bg.is_none()) && self.opacity_of(o) >= 1.0 {
                                pass.set_pipeline(&self.mesh_pipeline);
                                pass.set_vertex_buffer(0, vb.slice(..));
                                pass.set_vertex_buffer(1, scalar.slice(..));
                                pass.set_vertex_buffer(2, filter.slice(..));
                                pass.set_index_buffer(ib.slice(..), wgpu::IndexFormat::Uint32);
                                pass.draw_indexed(0..*index_count, 0, 0..1);
                            }
                            if let (Some(bg), true) = (edge_bg, !matches!(repr, Representation::Surface | Representation::Volume)) {
                                pass.set_pipeline(if repr.draws_surface() { &self.edge_dark_pipeline } else { &self.edge_color_pipeline });
                                pass.set_bind_group(2, bg, &[]);
                                pass.draw(0..*edge_count * 2, 0..1);
                            }
                        }
                        Gpu::Points { chunks } => {
                            pass.set_pipeline(if !o.style.point_world && o.style.point_size <= SQUARE_POINT_MAX && o.style.point_look == PointLook::Disc {
                                &self.point_pipeline_square
                            } else {
                                &self.point_pipeline
                            });
                            for c in chunks.iter().filter(|c| c.count > 0) {
                                pass.set_vertex_buffer(0, c.pos.slice(..));
                                pass.set_vertex_buffer(1, c.col.slice(..));
                                pass.set_vertex_buffer(2, c.scalar.slice(..));
                                pass.set_vertex_buffer(3, c.filter.slice(..));
                                pass.draw(0..4, 0..c.count);
                            }
                        }
                    }
                }
                if let Some((instances, count)) = &o.glyphs {
                    pass.set_pipeline(&self.glyph_pipeline);
                    pass.set_vertex_buffer(0, self.arrow_vb.slice(..));
                    pass.set_vertex_buffer(1, instances.slice(..));
                    pass.draw(0..self.arrow_count, 0..*count);
                }
            }
            if self.overlays && self.grid.show {
                pass.set_pipeline(&self.grid_pipeline);
                pass.draw(0..3, 0..1);
            }
            if self.overlays && self.axes.iter().any(|a| *a) {
                pass.set_pipeline(&self.axes_pipeline);
                pass.draw(0..12, 0..1);
            }
        }
        if oit {
            let t = vp.oit(device);
            {
                // The distance of the nearest translucent surface at every sample.
                let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("translucent front pass"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: &t.front,
                        depth_slice: None,
                        resolve_target: None,
                        // Below anything a surface can store (see `inverse_depth` in mesh.wgsl).
                        ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color { r: -100.0, g: 0.0, b: 0.0, a: 0.0 }), store: wgpu::StoreOp::Store },
                    })],
                    depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment { view: &vp.depth_view, depth_ops: None, stencil_ops: None }),
                    ..Default::default()
                });
                pass.set_bind_group(0, &self.globals_bg, &[]);
                pass.set_pipeline(&self.oit_front_pipeline);
                for (o, bg) in self.drawn(translucent) {
                    let Gpu::Mesh { vb, ib, index_count, scalar, filter, .. } = &o.gpu else { continue };
                    pass.set_bind_group(1, bg, &[]);
                    pass.set_vertex_buffer(0, vb.slice(..));
                    pass.set_vertex_buffer(1, scalar.slice(..));
                    pass.set_vertex_buffer(2, filter.slice(..));
                    pass.set_index_buffer(ib.slice(..), wgpu::IndexFormat::Uint32);
                    pass.draw_indexed(0..*index_count, 0, 0..1);
                }
            }
            let front_bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("oit front bg"),
                layout: &self.front_layout,
                entries: &[wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&t.front) }],
            });
            {
                let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("translucent pass"),
                    color_attachments: &[
                        Some(wgpu::RenderPassColorAttachment {
                            view: &t.accum,
                            depth_slice: None,
                            resolve_target: None,
                            ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT), store: wgpu::StoreOp::Store },
                        }),
                        Some(wgpu::RenderPassColorAttachment {
                            view: &t.reveal,
                            depth_slice: None,
                            resolve_target: None,
                            ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color { r: 1.0, g: 1.0, b: 1.0, a: 1.0 }), store: wgpu::StoreOp::Store },
                        }),
                    ],
                    // The opaque depth, read only: translucent surfaces hide behind opaque ones but not each other.
                    depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment { view: &vp.depth_view, depth_ops: None, stencil_ops: None }),
                    ..Default::default()
                });
                pass.set_bind_group(0, &self.globals_bg, &[]);
                pass.set_pipeline(&self.oit_mesh_pipeline);
                pass.set_bind_group(2, &front_bg, &[]);
                for (o, bg) in self.drawn(translucent) {
                    let Gpu::Mesh { vb, ib, index_count, scalar, filter, .. } = &o.gpu else { continue };
                    pass.set_bind_group(1, bg, &[]);
                    pass.set_vertex_buffer(0, vb.slice(..));
                    pass.set_vertex_buffer(1, scalar.slice(..));
                    pass.set_vertex_buffer(2, filter.slice(..));
                    pass.set_index_buffer(ib.slice(..), wgpu::IndexFormat::Uint32);
                    pass.draw_indexed(0..*index_count, 0, 0..1);
                }
            }
            let bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("composite bg"),
                layout: &self.composite_layout,
                entries: &[
                    wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&t.accum) },
                    wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&t.reveal) },
                ],
            });
            let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("composite pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &vp.msaa_view,
                    depth_slice: None,
                    resolve_target: Some(vp.color_view()),
                    ops: wgpu::Operations { load: wgpu::LoadOp::Load, store: wgpu::StoreOp::Discard },
                })],
                ..Default::default()
            });
            pass.set_pipeline(&self.composite_pipeline);
            pass.set_bind_group(0, &bg, &[]);
            pass.draw(0..3, 0..1);
        }
        if self.cavity.on {
            // Points do not get cavity: their depth is drawn on its own to tell the pass where they are.
            let has_points = self.objects.iter().any(|o| o.draws_geometry() && matches!(o.gpu, Gpu::Points { .. }));
            let points_depth = vp.points_depth(device);
            if has_points {
                let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("points depth pass"),
                    color_attachments: &[],
                    depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                        view: points_depth,
                        depth_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Clear(0.0), store: wgpu::StoreOp::Store }),
                        stencil_ops: None,
                    }),
                    ..Default::default()
                });
                pass.set_bind_group(0, &self.globals_bg, &[]);
                pass.set_pipeline(&self.point_mask_pipeline);
                for (o, bg) in self.drawn(|o| o.draws_geometry()) {
                    let Gpu::Points { chunks } = &o.gpu else { continue };
                    pass.set_bind_group(1, bg, &[]);
                    for c in chunks.iter().filter(|c| c.count > 0) {
                        pass.set_vertex_buffer(0, c.pos.slice(..));
                        pass.set_vertex_buffer(1, c.col.slice(..));
                        pass.set_vertex_buffer(2, c.scalar.slice(..));
                        pass.set_vertex_buffer(3, c.filter.slice(..));
                        pass.draw(0..4, 0..c.count);
                    }
                }
            }
            let mut data = [0u8; 32];
            data[0..4].copy_from_slice(&self.cavity.ridge.to_le_bytes());
            data[4..8].copy_from_slice(&self.cavity.valley.to_le_bytes());
            data[8..12].copy_from_slice(&camera.distance.to_le_bytes());
            data[12..16].copy_from_slice(&(camera.ortho as u32).to_le_bytes());
            data[16..20].copy_from_slice(&(vp.size()[1] as f32).to_le_bytes());
            data[20..24].copy_from_slice(&(has_points as u32 as f32).to_le_bytes());
            queue.write_buffer(&self.cavity_buf, 0, &data);
            let bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("cavity bg"),
                layout: &self.cavity_layout,
                entries: &[
                    wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&vp.depth_view) },
                    wgpu::BindGroupEntry { binding: 1, resource: self.cavity_buf.as_entire_binding() },
                    wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::TextureView(points_depth) },
                ],
            });
            let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("cavity pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: vp.color_view(),
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations { load: wgpu::LoadOp::Load, store: wgpu::StoreOp::Store },
                })],
                ..Default::default()
            });
            pass.set_pipeline(&self.cavity_pipeline);
            pass.set_bind_group(0, &bg, &[]);
            pass.draw(0..3, 0..1);
        }
        if !volumes.is_empty() {
            // The farthest first (volumes that overlap do not mix properly).
            let toward = (camera.target - camera.eye()).normalize_or(Vec3::X);
            let depth_of = |o: &SceneObject| o.volume.as_ref().map_or(0.0, |v| o.model.transform_point3((v.min + v.max) * 0.5).dot(toward));
            volumes.sort_by(|a, b| depth_of(b).total_cmp(&depth_of(a)));
            let groups: Vec<wgpu::BindGroup> = volumes
                .iter()
                .filter_map(|o| o.volume.as_ref())
                .map(|v| {
                    device.create_bind_group(&wgpu::BindGroupDescriptor {
                        label: Some("volume bg"),
                        layout: &self.volume_layout,
                        entries: &[
                            wgpu::BindGroupEntry { binding: 0, resource: v.uniform.as_entire_binding() },
                            wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&v.view) },
                            wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::TextureView(&vp.depth_view) },
                        ],
                    })
                })
                .collect();
            let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("volume pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: vp.color_view(),
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations { load: wgpu::LoadOp::Load, store: wgpu::StoreOp::Store },
                })],
                ..Default::default()
            });
            pass.set_pipeline(&self.volume_pipeline);
            pass.set_bind_group(0, &self.globals_bg, &[]);
            for (o, bg) in volumes.iter().zip(&groups) {
                pass.set_bind_group(1, &o.bind_group, &[]);
                pass.set_bind_group(2, bg, &[]);
                pass.draw(0..3, 0..1);
            }
        }
        let outlined: Vec<u64> = self.outline.iter().copied().filter(|id| self.objects.iter().any(|o| o.id == *id && o.draws_geometry())).collect();
        if with_outline && !outlined.is_empty() {
            self.draw_outline(device, queue, &mut enc, vp, &outlined);
        }
        queue.submit([enc.finish()]);
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn half_floats_have_the_right_bits() {
        let cases = [(0.0, 0x0000), (1.0, 0x3c00), (0.5, 0x3800), (-2.0, 0xc000), (5.0, 0x4500), (0.25, 0x3400), (1e-9, 0x0000)];
        for (v, bits) in cases {
            assert_eq!(super::half(v), bits, "{v}");
        }
    }
}
