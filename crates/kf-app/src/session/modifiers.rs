//! The settings of every modifier, which of them fit which data, and the tree they form.
use super::*;

/// The names under which the coordinates of the vertices can be filtered by.
pub const COORDINATES: [&str; 3] = ["x", "y", "z"];

/// A plane that cuts away everything on one side of it.
#[derive(Clone, Debug, PartialEq)]
pub struct ClipPlane {
    /// A point on the plane.
    pub origin: Vec3,
    /// Direction of the side that is kept (need not be unit length; it is normalized when used).
    pub normal: Vec3,
    /// Keep the opposite side instead.
    pub invert: bool,
    /// Draw the plane in the viewport while it is selected.
    pub show_widget: bool,
    /// For volume meshes: keep every cell the plane touches whole, instead of cutting through it.
    pub crinkle: bool,
    /// What the clip cuts with: the plane, or a box (then `origin`, `normal` and `invert` are not used).
    pub shape: ClipShape,
}

/// The shape of a clip.
#[derive(Clone, Debug, PartialEq)]
pub enum ClipShape {
    Plane,
    /// Keeps what lies inside an axis-aligned box (in the world, after a transform).
    Box {
        center: Vec3,
        size: Vec3,
    },
    /// Keeps what lies inside a closed surface, another dataset (`invert` keeps what is outside). The dataset is
    /// named by its id, or by its first file until a restored session has opened it.
    Mesh {
        dataset: Option<u64>,
        file: Option<std::path::PathBuf>,
    },
}

impl ClipPlane {
    /// A plane through `origin` that keeps the side `normal` points to.
    pub fn plane(origin: Vec3, normal: Vec3) -> Self {
        Self { origin, normal, invert: false, show_widget: true, crinkle: false, shape: ClipShape::Plane }
    }

    /// The half-spaces that are kept together: one for a plane, six for a box.
    pub fn equations(&self) -> Vec<[f32; 4]> {
        match &self.shape {
            ClipShape::Plane => kf_render::clip_plane_equation(self.origin, self.normal, self.invert).into_iter().collect(),
            ClipShape::Mesh { .. } => vec![],
            ClipShape::Box { center, size } => {
                let half = size.abs() * 0.5;
                [Vec3::X, Vec3::Y, Vec3::Z]
                    .into_iter()
                    .flat_map(|axis| [(center - axis * half.dot(axis), axis), (center + axis * half.dot(axis), -axis)])
                    .filter_map(|(origin, normal)| kf_render::clip_plane_equation(origin, normal, false))
                    .collect()
            }
        }
    }
}

/// What an axes modifier shows.
#[derive(Clone, Debug, PartialEq)]
pub struct Axes {
    pub box_lines: bool,
    /// Numbered ticks and the names of the axes.
    pub ticks: bool,
    /// Unit of the coordinates, written with the names.
    pub unit: String,
    pub color: [u8; 3],
    /// How large the lines and numbers are, 1 being normal.
    pub size: f32,
}

impl Default for Axes {
    fn default() -> Self {
        Self { box_lines: true, ticks: true, unit: "m".into(), color: [200; 3], size: 1.0 }
    }
}

/// Keep only what has an attribute value inside a range (ParaView's Threshold).
#[derive(Clone, Debug, PartialEq)]
pub struct Threshold {
    /// The attribute to filter by; `None` if the dataset has no attributes.
    pub attribute: Option<String>,
    pub lo: f32,
    pub hi: f32,
    /// The histogram and its handles run logarithmically (what passes is not changed by it).
    pub log: bool,
    /// Keep what lies outside the range, not inside it.
    pub invert: bool,
}

/// Moves, turns and scales what it works on: first the scale and the rotation about `pivot`, then the
/// move. (The scale may differ along the axes of the data: it is applied before the rotation.)
#[derive(Clone, Debug, PartialEq)]
pub struct Transform {
    /// What the rotation and the scale turn and grow around, in world space before the move.
    pub pivot: Vec3,
    pub translate: Vec3,
    pub rotation: Quat,
    pub scale: Vec3,
    /// Keep the scale the same along all three axes when one is changed.
    pub uniform: bool,
    /// Draw the move, turn and scale handles in the viewport while the modifier is selected.
    pub show_widget: bool,
}

impl Transform {
    pub fn new(pivot: Vec3) -> Self {
        Self { pivot, translate: Vec3::ZERO, rotation: Quat::IDENTITY, scale: Vec3::ONE, uniform: true, show_widget: true }
    }

    /// Where the handles sit: the pivot, moved.
    pub fn center(&self) -> Vec3 {
        self.pivot + self.translate
    }

    /// Object space to world space.
    pub fn matrix(&self) -> Mat4 {
        Mat4::from_translation(self.center()) * Mat4::from_quat(self.rotation.normalize()) * Mat4::from_scale(self.scale) * Mat4::from_translation(-self.pivot)
    }

    /// Rotation as angles about X, Y and Z in degrees (applied in that order), for typing in.
    pub fn euler_degrees(&self) -> Vec3 {
        let (x, y, z) = self.rotation.normalize().to_euler(glam::EulerRot::XYZ);
        Vec3::new(x, y, z).map(f32::to_degrees)
    }

    pub fn set_euler_degrees(&mut self, e: Vec3) {
        let r = e.map(f32::to_radians);
        self.rotation = Quat::from_euler(glam::EulerRot::XYZ, r.x, r.y, r.z);
    }
}

/// A world-space plane `[a, b, c, d]` as the plane of an object that sits at `model` in the world.
/// The size a length of the data has in the world, as far as one number can say it when `model` scales the axes unevenly: the
/// mean of the three.
pub fn mean_scale(model: &Mat4) -> f32 {
    (model.x_axis.truncate().length() + model.y_axis.truncate().length() + model.z_axis.truncate().length()) / 3.0
}

pub fn plane_to_object(plane: [f32; 4], model: &Mat4) -> [f32; 4] {
    (model.transpose() * Vec4::from(plane)).to_array()
}

#[derive(Clone, Debug, PartialEq)]
pub enum ModifierKind {
    /// A box with ticks around the data, and a scale bar.
    Axes(Axes),
    ClipPlane(ClipPlane),
    /// Move, rotate and scale.
    Transform(Transform),
    /// The line where a plane cuts the surface (only `origin`, `normal` and `show_widget` count).
    Slice(ClipPlane),
    /// A mirror image of the data in a plane (only `origin`, `normal` and `show_widget` count).
    Mirror(ClipPlane),
    /// The surface where an attribute has one value, inside a volume mesh.
    Isosurface(Isosurface),
    /// Lines that follow a vector field through a volume mesh from seed points in a box.
    Streamlines(Streamlines),
    /// How good the elements are: their shapes measured, as data on the cells.
    Quality,
    Threshold(Threshold),
    Glyphs(Glyphs),
    /// A new attribute computed from the others by an expression.
    Calculator(Calculator),
    /// Shade triangles green from the front and red from behind.
    FaceOrientation,
    /// Measure the data: area, volume, and the size of every element (cells get it as data to colour by).
    Size,
    /// The paths of some of the particles of a sequence over the last frames.
    Pathlines(Pathlines),
    /// The paths of the particles that pass through a box, from the moment they are in it.
    Streaklines(Streaklines),
    /// Mark the points that look wrong.
    /// Moves the points by a vector among their attributes.
    Displace(Displace),
    Outliers(Outliers),
    /// The gradient of a field, and the vorticity, Q-criterion and λ₂ of a velocity, as data on the cells.
    Gradient(Gradient),
    /// The integral of a field over the data, a plane through it, or an iso-surface: area or volume, total, mean, flux.
    Integrate(Integrate),
    /// An attribute compared with the one of another sequence.
    Compare(Compare),
}

impl ModifierKind {
    /// The attribute of the files that this modifier works on, if it has one chosen.
    pub fn attribute_used(&self) -> Option<&str> {
        match self {
            ModifierKind::Threshold(m) => m.attribute.as_deref(),
            ModifierKind::Isosurface(m) => m.attribute.as_deref(),
            ModifierKind::Streamlines(m) => m.vector.as_deref(),
            ModifierKind::Glyphs(m) => m.vector.as_deref(),
            ModifierKind::Displace(m) => m.vector.as_deref(),
            ModifierKind::Gradient(m) => m.attribute.as_deref(),
            ModifierKind::Integrate(m) => m.attribute.as_deref(),
            ModifierKind::Outliers(m) => m.attribute.as_deref(),
            ModifierKind::Compare(m) => m.attribute.as_deref(),
            _ => None,
        }
    }

    /// The sort of modifier this is, as one would ask for a new one.
    pub fn sort(&self) -> NewModifier {
        match self {
            ModifierKind::Axes(_) => NewModifier::Axes,
            ModifierKind::ClipPlane(_) => NewModifier::ClipPlane,
            ModifierKind::Transform(_) => NewModifier::Transform,
            ModifierKind::Slice(_) => NewModifier::Slice,
            ModifierKind::Mirror(_) => NewModifier::Mirror,
            ModifierKind::Isosurface(_) => NewModifier::Isosurface,
            ModifierKind::Streamlines(_) => NewModifier::Streamlines,
            ModifierKind::Quality => NewModifier::Quality,
            ModifierKind::Threshold(_) => NewModifier::Threshold,
            ModifierKind::Glyphs(_) => NewModifier::Glyphs,
            ModifierKind::Calculator(_) => NewModifier::Calculator,
            ModifierKind::FaceOrientation => NewModifier::FaceOrientation,
            ModifierKind::Size => NewModifier::Size,
            ModifierKind::Pathlines(_) => NewModifier::Pathlines,
            ModifierKind::Streaklines(_) => NewModifier::Streaklines,
            ModifierKind::Outliers(_) => NewModifier::Outliers,
            ModifierKind::Displace(_) => NewModifier::Displace,
            ModifierKind::Compare(_) => NewModifier::Compare,
            ModifierKind::Gradient(_) => NewModifier::Gradient,
            ModifierKind::Integrate(_) => NewModifier::Integrate,
        }
    }

    pub fn name(&self) -> &'static str {
        match self {
            ModifierKind::Axes(_) => "Axes",
            ModifierKind::ClipPlane(_) => "Clip",
            ModifierKind::Transform(_) => "Transform",
            ModifierKind::Slice(_) => "Slice",
            ModifierKind::Mirror(_) => "Mirror",
            ModifierKind::Isosurface(_) => "Iso-surface",
            ModifierKind::Streamlines(_) => "Streamlines",
            ModifierKind::Quality => "Element quality",
            ModifierKind::Threshold(_) => "Threshold",
            ModifierKind::Glyphs(_) => "Glyphs",
            ModifierKind::Calculator(_) => "Calculator",
            ModifierKind::FaceOrientation => "Face orientation",
            ModifierKind::Size => "Size",
            ModifierKind::Pathlines(_) => "Pathlines",
            ModifierKind::Streaklines(_) => "Streaklines",
            ModifierKind::Outliers(_) => "Outliers",
            ModifierKind::Displace(_) => "Displace",
            ModifierKind::Compare(_) => "Compare",
            ModifierKind::Gradient(_) => "Gradient",
            ModifierKind::Integrate(_) => "Integral",
        }
    }
}

/// Which modifier to create.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NewModifier {
    Axes,
    Transform,
    Slice,
    Mirror,
    Isosurface,
    Streamlines,
    Quality,
    ClipPlane,
    Threshold,
    Glyphs,
    Calculator,
    FaceOrientation,
    Size,
    Pathlines,
    Streaklines,
    Outliers,
    Displace,
    Compare,
    Gradient,
    Integrate,
}

/// One step of a dataset's pipeline: the dataset's data goes through its modifiers, top to bottom,
/// on its way to the screen.
#[derive(Clone, Debug, PartialEq)]
pub struct Modifier {
    pub id: u64,
    pub enabled: bool,
    /// The modifier this one works on; `None` if it works on the dataset itself. A modifier only
    /// does anything while everything above it in the tree is switched on.
    pub parent: Option<u64>,
    pub kind: ModifierKind,
}

/// Whether a modifier can do anything with a (loaded) dataset.
pub fn dataset_fits(d: &Dataset, which: NewModifier) -> bool {
    match which {
        // These need a surface.
        NewModifier::Slice | NewModifier::FaceOrientation => !d.is_points(),
        NewModifier::Outliers => d.is_points(),
        // Elements to measure.
        NewModifier::Quality => !d.is_points(),
        // Needs the cells of a volume mesh.
        NewModifier::Isosurface => d.active_volume().is_some(),
        // Needs a volume mesh with a vector among its data.
        NewModifier::Streamlines => d.active_volume().is_some() && !kf_core::vector_groups(&d.attr_names).is_empty(),
        // Compares two sequences, or two single files, of particles or of surfaces.
        NewModifier::Compare => true,
        // Differentiates data on the cells of a volume mesh.
        NewModifier::Gradient => d.active_volume().is_some() && !d.attr_names.is_empty(),
        // Integrates over a surface or the cells of a volume mesh.
        NewModifier::Integrate => !d.is_points() && !d.attr_names.is_empty(),
        // These follow particles from frame to frame.
        NewModifier::Pathlines | NewModifier::Streaklines => d.is_points() && d.is_animated(),
        // Arrows stand on the normals of a mesh, or show a vector among the attributes.
        NewModifier::Glyphs => !d.is_points() || !kf_core::vector_groups(&d.attr_names).is_empty(),
        // Moves points by a vector among their attributes.
        NewModifier::Displace => !kf_core::vector_groups(&d.attr_names).is_empty(),
        NewModifier::Axes
        | NewModifier::ClipPlane
        | NewModifier::Mirror
        | NewModifier::Transform
        | NewModifier::Threshold
        | NewModifier::Calculator
        | NewModifier::Size => true,
    }
}

/// Whether a modifier that acts on `d` (its own, or one of a group around it) has anything to do there. One that
/// has not is passed over, so it also does not stand in the way of another of its sort.
pub fn applies(d: &Dataset, kind: &ModifierKind) -> bool {
    let has_vector = |v: &str| kf_core::vector_groups(&d.attr_names).iter().any(|g| g.0 == v);
    // Read from the files or calculated, the sizes of cells, or a coordinate.
    let has = |a: &str| d.attr_names.iter().any(|n| n == a) || d.size_attr_names().iter().any(|n| n == a) || COORDINATES.contains(&a);
    match kind {
        // What it judges by or shows has to be there. (With nothing chosen it does nothing anywhere.)
        ModifierKind::Threshold(t) => t.attribute.as_deref().is_none_or(has),
        ModifierKind::Glyphs(g) => g.vector.as_ref().is_none_or(|v| if v == SURFACE_NORMAL { !d.is_points() } else { has_vector(v) }),
        ModifierKind::Pathlines(_) | ModifierKind::Streaklines(_) | ModifierKind::Compare(_) | ModifierKind::Isosurface(_) | ModifierKind::Streamlines(_) => {
            dataset_fits(d, kind.sort())
        }
        ModifierKind::Integrate(i) => {
            dataset_fits(d, NewModifier::Integrate) && i.attribute.as_deref().is_none_or(|a| d.attr_names.iter().any(|n| n == a) || has_vector(a))
        }
        ModifierKind::Gradient(g) => {
            dataset_fits(d, NewModifier::Gradient) && g.attribute.as_deref().is_none_or(|a| d.attr_names.iter().any(|n| n == a) || has_vector(a))
        }
        // These work on anything, or see to it themselves: a slice and outliers only cut meshes and mark points,
        // faces are shaded on meshes only, and a displacement skips vectors that are not there.
        ModifierKind::Axes(_)
        | ModifierKind::ClipPlane(_)
        | ModifierKind::Transform(_)
        | ModifierKind::Slice(_)
        | ModifierKind::Mirror(_)
        | ModifierKind::Quality
        | ModifierKind::Outliers(_)
        | ModifierKind::FaceOrientation
        | ModifierKind::Displace(_)
        | ModifierKind::Calculator(_)
        | ModifierKind::Size => true,
    }
}

/// Whether a modifier is worth offering for these datasets: it fits one of those that have loaded, or none
/// has loaded yet (then there is no telling).
pub fn any_fits<'a>(datasets: impl IntoIterator<Item = &'a Dataset>, which: NewModifier) -> bool {
    let mut loaded = datasets.into_iter().filter(|d| d.object.is_some()).peekable();
    loaded.peek().is_none() || loaded.any(|d| dataset_fits(d, which))
}

/// Whose modifier list: a dataset's own, or a group's (applied to all of its members).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ModOwner {
    Dataset(u64),
    Group(u64),
}

impl From<u64> for ModOwner {
    /// A plain id means a dataset.
    fn from(id: u64) -> Self {
        ModOwner::Dataset(id)
    }
}

/// The vector of a glyphs modifier that means "the surface normal of a mesh" rather than an attribute.
pub const SURFACE_NORMAL: &str = "@normal";

/// A calculator modifier: the attribute `name` computed from `expr` (see `kf_core::Expr`).
#[derive(Clone, Debug, PartialEq)]
pub struct Calculator {
    pub name: String,
    pub expr: String,
}

/// How the values of the other sequence are brought to the places of this one.
pub use kf_core::compare::Method as CompareMethod;

/// An attribute of a sequence set against the same attribute of another sequence, frame by frame (the frames with the
/// same number). The other sequence has other particles, so its values are brought to the places of these.
#[derive(Clone, Debug, PartialEq)]
pub struct Compare {
    /// The other sequence, by its id, or by its first file until a restored session has opened it.
    pub other: Option<u64>,
    pub file: Option<std::path::PathBuf>,
    pub attribute: Option<String>,
    pub method: CompareMethod,
    /// How far a particle of the other sequence reaches, in times the typical distance between its particles.
    pub reach: f32,
    /// The name of the difference (empty: the attribute's name and " diff").
    pub name: String,
    /// Also keep the values of the other sequence as an attribute (the name of the difference and " (other)").
    pub keep_other: bool,
    /// What is done with the particles that have no value (none of the other sequence within reach).
    pub uncovered: Uncovered,
}

/// What a compare modifier does with the particles that have no value.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Uncovered {
    /// Leave them out of the picture and of the numbers (unless a threshold decides).
    Hide,
    /// Draw them in this color, whatever is colored.
    Color([u8; 3]),
    /// Let the difference be 0 there.
    Zero,
}

impl Uncovered {
    pub const GREY: [u8; 3] = [140, 140, 140];
}

impl Compare {
    pub fn new(attribute: Option<String>) -> Self {
        Self {
            other: None,
            file: None,
            attribute,
            method: CompareMethod::Average,
            reach: 2.0,
            name: String::new(),
            keep_other: false,
            uncovered: Uncovered::Hide,
        }
    }

    /// Settings from saved values, kept inside what makes sense.
    pub fn sanitised(
        file: Option<std::path::PathBuf>,
        attribute: Option<String>,
        average: bool,
        reach: f32,
        name: String,
        keep_other: bool,
        uncovered: Uncovered,
    ) -> Self {
        let method = if average { CompareMethod::Average } else { CompareMethod::Nearest };
        Self { other: None, file, attribute, method, reach: if reach.is_finite() { reach.clamp(0.5, 20.0) } else { 2.0 }, name, keep_other, uncovered }
    }

    /// What the difference is called.
    pub fn difference_name(&self) -> String {
        match (self.name.trim(), &self.attribute) {
            ("", Some(a)) => format!("{a} diff"),
            ("", None) => "diff".to_string(),
            (n, _) => n.to_string(),
        }
    }

    /// What the values of the other sequence are called.
    pub fn other_name(&self) -> String {
        format!("{} (other)", self.difference_name())
    }
}

/// The paths of some particles of a sequence: a line through every position a particle had in the last frames.
#[derive(Clone, Debug, PartialEq)]
pub struct Pathlines {
    /// How many particles get a path, spread evenly through the data.
    pub count: u32,
    /// How many frames a path stays: the line reaches this far back from the frame shown.
    pub length: u32,
    pub color: [f32; 3],
    /// Whether the particles themselves are drawn too.
    pub show_particles: bool,
}

impl Pathlines {
    /// Settings from saved numbers, kept inside what makes sense.
    pub fn sanitised(count: u32, length: u32, color: [f32; 3], show_particles: bool) -> Self {
        let color = if color.iter().all(|c| c.is_finite()) { color.map(|c| c.clamp(0.0, 1.0)) } else { Self::default().color };
        Self { count: count.clamp(1, 100_000), length: length.clamp(1, 10_000), color, show_particles }
    }
}

impl Default for Pathlines {
    fn default() -> Self {
        Self { count: 200, length: 30, color: [0.55, 0.85, 1.0], show_particles: true }
    }
}

/// Streaks for the particles that pass through a box (see `streaks`).
#[derive(Clone, Debug, PartialEq)]
pub struct Streaklines {
    /// The box (`shape` is always a box here), with the widget flag of the viewport box.
    pub region: ClipPlane,
    /// At most this many streaks at a time.
    pub count: u32,
    /// How many frames a streak stays, from the frame its particle was first in the box.
    pub length: u32,
    pub color: [f32; 3],
    /// Whether the particles themselves are drawn too.
    pub show_particles: bool,
}

impl Streaklines {
    /// A box of a quarter of the size of `bounds` in its middle.
    pub fn around(bounds: Option<Bounds>) -> Self {
        let (center, size) = bounds.map_or((Vec3::ZERO, Vec3::ONE), |b| (b.center(), (b.max - b.min) * 0.25));
        Self {
            region: ClipPlane { shape: ClipShape::Box { center, size }, ..ClipPlane::plane(center, Vec3::X) },
            count: 100,
            length: 30,
            color: [1.0, 0.78, 0.35],
            show_particles: true,
        }
    }

    /// Settings from saved numbers, kept inside what makes sense.
    pub fn sanitised(center: Vec3, size: Vec3, show_widget: bool, count: u32, length: u32, color: [f32; 3], show_particles: bool) -> Self {
        let ok = |v: Vec3| v.is_finite();
        let (center, size) = if ok(center) && ok(size) { (center, size.abs()) } else { (Vec3::ZERO, Vec3::ONE) };
        let color = if color.iter().all(|c| c.is_finite()) { color.map(|c| c.clamp(0.0, 1.0)) } else { Self::around(None).color };
        Self {
            region: ClipPlane { show_widget, shape: ClipShape::Box { center, size }, ..ClipPlane::plane(center, Vec3::X) },
            count: count.clamp(1, 100_000),
            length: length.clamp(1, 10_000),
            color,
            show_particles,
        }
    }
}

/// Which points of a cloud are marked as wrong (see `outliers`).
#[derive(Clone, Debug, PartialEq)]
pub struct Outliers {
    /// NaN or infinite coordinates and values.
    pub broken: bool,
    /// Points that left the rest, farther than `reach` times the size of where the rest is.
    pub far: bool,
    pub reach: f32,
    /// Points whose value of `attribute` is above `ceiling` (for a vector: its length, so faster than it) ...
    pub above: bool,
    /// ... or below `floor`. The attribute is a scalar or a vector.
    pub below: bool,
    pub attribute: Option<String>,
    pub ceiling: f32,
    pub floor: f32,
    /// Points outside the box `region`.
    pub outside: bool,
    pub region: ClipPlane,
}

impl Outliers {
    /// Settings that work at once: the box a good deal larger than `bounds`, and the velocity among `attrs`.
    pub fn around(bounds: Option<Bounds>, attrs: &[String]) -> Self {
        let (center, size) = bounds.map_or((Vec3::ZERO, Vec3::ONE), |b| (b.center(), (b.max - b.min) * 1.5));
        let vectors: Vec<String> = kf_core::vector_groups(attrs).into_iter().map(|g| g.0).collect();
        let velocity = |n: &str| {
            let n = n.to_ascii_lowercase();
            n == "v" || n == "u" || n.starts_with("vel")
        };
        let vector = vectors.iter().find(|n| velocity(n)).or(vectors.first()).cloned();
        Self {
            broken: true,
            far: true,
            reach: 0.5,
            above: vector.is_some(),
            below: false,
            attribute: vector,
            ceiling: 10.0,
            floor: 0.0,
            outside: false,
            region: ClipPlane { shape: ClipShape::Box { center, size }, ..ClipPlane::plane(center, Vec3::X) },
        }
    }

    /// Settings from saved numbers, kept inside what makes sense.
    #[allow(clippy::too_many_arguments)]
    pub fn sanitised(
        broken: bool,
        far: bool,
        reach: f32,
        above: bool,
        below: bool,
        attribute: Option<String>,
        ceiling: f32,
        floor: f32,
        outside: bool,
        center: Vec3,
        size: Vec3,
        show_widget: bool,
    ) -> Self {
        let (center, size) = if center.is_finite() && size.is_finite() { (center, size.abs()) } else { (Vec3::ZERO, Vec3::ONE) };
        let reach = if reach.is_finite() { reach.clamp(0.0, 1000.0) } else { 0.5 };
        // (A scalar can be negative, so the limits can be too.)
        let ceiling = if ceiling.is_finite() { ceiling } else { 10.0 };
        let floor = if floor.is_finite() { floor } else { 0.0 };
        Self {
            broken,
            far,
            reach,
            above,
            below,
            attribute,
            ceiling,
            floor,
            outside,
            region: ClipPlane { show_widget, shape: ClipShape::Box { center, size }, ..ClipPlane::plane(center, Vec3::X) },
        }
    }

    /// The rules in the coordinates of data that `model` moves into the world (where the box is).
    pub(in crate::session) fn rules(&self, model: &Mat4) -> outliers::Rules {
        outliers::Rules {
            broken: self.broken,
            far: self.far.then_some(self.reach),
            outside: self.outside.then(|| self.region.equations().into_iter().map(|p| plane_to_object(p, model)).collect()),
            above: self.attribute.as_ref().filter(|_| self.above).map(|a| (a.clone(), self.ceiling)),
            below: self.attribute.as_ref().filter(|_| self.below).map(|a| (a.clone(), self.floor)),
        }
    }
}

/// One value of an iso-surface, and how opaque its surface is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct IsoLevel {
    pub value: f32,
    pub opacity: f32,
}

/// The most levels one iso-surface modifier has.
pub const MAX_ISO_LEVELS: usize = 16;

/// The surfaces where `attribute` has each of the values `levels`, inside the cells of a volume mesh.
#[derive(Clone, Debug, PartialEq)]
pub struct Isosurface {
    /// The attribute, `None` until one is chosen.
    pub attribute: Option<String>,
    pub levels: Vec<IsoLevel>,
    /// Show only the surfaces: the data they lie in steps aside.
    pub hide_data: bool,
    /// Shade them smooth, from the normals at their vertices, instead of facet by facet.
    pub smooth: bool,
}

impl Isosurface {
    pub fn sanitised(attribute: Option<String>, levels: Vec<IsoLevel>, hide_data: bool, smooth: bool) -> Self {
        let mut levels: Vec<IsoLevel> = levels
            .into_iter()
            .filter(|l| l.value.is_finite())
            .map(|l| IsoLevel { value: l.value, opacity: if l.opacity.is_finite() { l.opacity.clamp(0.0, 1.0) } else { 1.0 } })
            .take(MAX_ISO_LEVELS)
            .collect();
        if levels.is_empty() {
            levels.push(IsoLevel { value: 0.0, opacity: 1.0 });
        }
        Self { attribute, levels, hide_data, smooth }
    }
}

/// The most seed points one streamlines modifier has.
pub const MAX_STREAM_SEEDS: u32 = 5000;
/// The most cells of a seed grid along one axis.
pub const MAX_STREAM_GRID: u32 = 100;

/// Lines that follow a vector attribute through a volume mesh, from seed points spread through a box.
#[derive(Clone, Debug, PartialEq)]
pub struct Streamlines {
    /// Name of the vector group, `None` until one is chosen.
    pub vector: Option<String>,
    /// The box the seeds are spread in (`shape` is always a box here), with the widget flag of the viewport box.
    pub region: ClipPlane,
    /// Seeds in the middle of the cells of a grid (`grid` cells along each axis), or, if `jittered`, `seeds` of them at
    /// random places, an even spread but not a regular one.
    pub jittered: bool,
    pub grid: [u32; 3],
    pub seeds: u32,
    /// Decides the places of the jittered seeds, and nothing else does: they stay where they are while frames change.
    pub jitter_seed: u32,
    /// Follow the flow back to where it came from as well as forward.
    pub both: bool,
    /// No line is longer than this from its seed (in each direction), measured where the data is shown.
    pub cutoff: Option<f32>,
    /// Mark the seed points.
    pub show_seeds: bool,
    /// Draw the mesh the lines run through; off shows only the lines.
    pub show_data: bool,
}

impl Streamlines {
    /// A box that fits `bounds`, so that the seeds are spread over the whole dataset.
    pub fn around(bounds: Option<Bounds>, vector: Option<String>) -> Self {
        let (center, size) = bounds.map_or((Vec3::ZERO, Vec3::ONE), |b| (b.center(), (b.max - b.min)));
        Self {
            vector,
            region: ClipPlane { shape: ClipShape::Box { center, size }, ..ClipPlane::plane(center, Vec3::X) },
            jittered: false,
            grid: [5, 3, 3],
            seeds: 100,
            jitter_seed: 1,
            both: true,
            cutoff: None,
            show_seeds: false,
            show_data: false,
        }
    }

    /// The settings with every number kept inside what makes sense.
    pub fn clamped(mut self) -> Self {
        let (center, size) = match self.region.shape {
            ClipShape::Box { center, size } if center.is_finite() && size.is_finite() => (center, size.abs()),
            _ => (Vec3::ZERO, Vec3::ONE),
        };
        self.region = ClipPlane { show_widget: self.region.show_widget, shape: ClipShape::Box { center, size }, ..ClipPlane::plane(center, Vec3::X) };
        self.grid = self.grid.map(|n| n.clamp(1, MAX_STREAM_GRID));
        self.seeds = self.seeds.clamp(1, MAX_STREAM_SEEDS);
        self.cutoff = self.cutoff.filter(|c| c.is_finite() && *c > 0.0);
        self
    }

    /// How many seeds there are.
    pub fn seed_count(&self) -> usize {
        if self.jittered { self.seeds as usize } else { (self.grid.iter().map(|&n| n as usize).product::<usize>()).min(MAX_STREAM_SEEDS as usize) }
    }
}

/// What a displace modifier does: every point moves by its value of `vector`, times `factor`.
#[derive(Clone, Debug, PartialEq)]
pub struct Displace {
    /// Name of the vector group, `None` until one is chosen.
    pub vector: Option<String>,
    pub factor: f32,
}

impl Displace {
    pub fn sanitised(vector: Option<String>, factor: f32) -> Self {
        Self { vector, factor: if factor.is_finite() { factor.clamp(-1e12, 1e12) } else { 1.0 } }
    }
}

/// What a gradient modifier works out: the gradient of `attribute` (a vector group, or a scalar) in every cell.
#[derive(Clone, Debug, PartialEq)]
pub struct Gradient {
    /// A vector group or a scalar attribute, `None` until one is chosen.
    pub attribute: Option<String>,
    pub method: kf_core::gradient::Method,
    /// What is made of the gradient of a vector (a scalar's gradient is always one vector).
    pub outputs: kf_core::gradient::Outputs,
}

impl Gradient {
    /// For data with these attributes: the velocity if there is one, else the first vector, else the first scalar.
    pub fn for_names(names: &[String]) -> Self {
        let groups = kf_core::vector_groups(names);
        let attribute = groups
            .iter()
            .find(|g| ["u", "v", "vel", "velocity"].contains(&g.0.to_ascii_lowercase().as_str()) || g.0.to_ascii_lowercase().contains("velocity"))
            .or(groups.first())
            .map(|g| g.0.clone())
            .or_else(|| names.iter().find(|n| !n.ends_with("magnitude")).cloned());
        Self { attribute, method: Default::default(), outputs: Default::default() }
    }
}

/// What an integral modifier integrates over.
#[derive(Clone, Debug, PartialEq)]
pub enum IntegrateOver {
    /// The surface of a mesh, or the cells of a volume mesh.
    Data,
    /// The face where a plane cuts a volume mesh; the flux is through it, towards where `normal` points.
    Plane { origin: Vec3, normal: Vec3 },
    /// The surface in a volume mesh where `attribute` has the value `level`; the flux is towards higher values.
    Iso { attribute: Option<String>, level: f32 },
}

/// What an integral modifier works out: the integral of `attribute` (a vector group, or a scalar) over `over`.
#[derive(Clone, Debug, PartialEq)]
pub struct Integrate {
    /// A vector group or a scalar attribute, `None` until one is chosen.
    pub attribute: Option<String>,
    pub over: IntegrateOver,
}

impl Integrate {
    /// For data with these attributes: the first vector, else the first scalar.
    pub fn for_names(names: &[String]) -> Self {
        let attribute = kf_core::vector_groups(names).first().map(|g| g.0.clone()).or_else(|| names.iter().find(|n| !n.ends_with("magnitude")).cloned());
        Self { attribute, over: IntegrateOver::Data }
    }
}

/// An integral worked out: of `names` (one component, or the three of a vector) over `over`.
#[derive(Clone, Debug, PartialEq)]
pub struct IntegralReport {
    pub attribute: String,
    pub names: Vec<String>,
    /// What it is over: "the cells", "the surface", "the plane", "the iso-surface".
    pub over: String,
    /// The measure is a volume (the cells of a mesh), not an area.
    pub volume: bool,
    pub integral: kf_core::Integral,
}

impl IntegralReport {
    /// The numbers as text for a spreadsheet: tab separated, a line for each.
    pub fn text(&self) -> String {
        let (i, means) = (&self.integral, self.integral.means());
        let mut out = format!("{} of {} over {}\n", if self.volume { "volume" } else { "area" }, self.attribute, self.over);
        out += &format!("{}\t{}\n", if self.volume { "volume" } else { "area" }, i.measure);
        out += &format!("{}\t{}\n", if self.volume { "cells" } else { "triangles" }, i.count);
        out += "component\tintegral\tmean\n";
        for ((name, total), mean) in self.names.iter().zip(&i.totals).zip(means) {
            out += &format!("{name}\t{total}\t{mean}\n");
        }
        if let (Some(m), Some(mean)) = (i.magnitude, i.mean_magnitude()) {
            out += &format!("{} magnitude\t{m}\t{mean}\n", self.attribute);
        }
        if let Some(flux) = i.flux {
            out += &format!("flux\t{flux}\n");
        }
        out
    }
}

/// Arrows drawn for a vector attribute (see `kf_core::vector_groups`).
#[derive(Clone, Debug, PartialEq)]
pub struct Glyphs {
    /// Name of the vector group, `None` until one is chosen.
    pub vector: Option<String>,
    /// Arrow length, as a fraction of the dataset's size: of the longest arrow, or of every arrow
    /// when `normalize` is set.
    pub scale: f32,
    /// Draw all arrows the same length instead of scaling them by the vector's length.
    pub normalize: bool,
    /// At most this many arrows are drawn; the data is thinned evenly.
    pub max_count: u32,
    /// Draw the mesh or the particles the arrows sit on, besides the arrows.
    pub show_data: bool,
}

impl Glyphs {
    /// Settings from saved numbers, kept inside what makes sense.
    pub fn sanitised(vector: Option<String>, scale: f32, normalize: bool, max_count: u32, show_data: bool) -> Self {
        Self { vector, scale: if scale.is_finite() { scale.clamp(0.001, 1.0) } else { 0.05 }, normalize, max_count: max_count.clamp(1, 1_000_000), show_data }
    }
}

impl Default for Glyphs {
    fn default() -> Self {
        Self { vector: None, scale: 0.05, normalize: false, max_count: 20_000, show_data: true }
    }
}

/// The modifiers in tree order (each followed by what works on it) with their depth, as
/// `(index into mods, depth)`. Modifiers whose parent is missing count as top level.
pub fn modifier_tree(mods: &[Modifier]) -> Vec<(usize, usize)> {
    fn walk(mods: &[Modifier], parent: Option<u64>, depth: usize, out: &mut Vec<(usize, usize)>) {
        for (i, m) in mods.iter().enumerate() {
            let top = m.parent.is_none_or(|p| !mods.iter().any(|x| x.id == p));
            if (parent.is_none() && top) || (parent.is_some() && m.parent == parent) {
                out.push((i, depth));
                walk(mods, Some(m.id), depth + 1, out);
            }
        }
    }
    let mut out = vec![];
    walk(mods, None, 0, &mut out);
    out
}

/// Is modifier `id` somewhere below `ancestor` in the tree of `mods`?
pub fn modifiers_below(mods: &[Modifier], id: u64, ancestor: u64) -> bool {
    let mut cur = mods.iter().find(|m| m.id == id).and_then(|m| m.parent);
    for _ in 0..mods.len() {
        match cur {
            Some(p) if p == ancestor => return true,
            Some(p) => cur = mods.iter().find(|m| m.id == p).and_then(|m| m.parent),
            None => return false,
        }
    }
    false
}

/// A modifier acts only while it and everything above it is switched on.
pub fn modifiers_active(mods: &[Modifier], id: u64) -> bool {
    let mut cur = Some(id);
    for _ in 0..=mods.len() {
        let Some(m) = cur.and_then(|c| mods.iter().find(|m| m.id == c)) else { return true };
        if !m.enabled {
            return false;
        }
        cur = m.parent;
    }
    true
}

pub fn active_modifiers(groups: &[Group], d: &Dataset) -> Vec<Modifier> {
    let mut chain = vec![];
    let mut cur = d.group;
    for _ in 0..=groups.len() {
        let Some(g) = cur.and_then(|c| groups.iter().find(|g| g.id == c)) else { break };
        chain.push(g);
        cur = g.parent;
    }
    let from = |mods: &[Modifier]| -> Vec<Modifier> { mods.iter().filter(|m| modifiers_active(mods, m.id)).cloned().collect() };
    chain.iter().rev().flat_map(|g| from(&g.modifiers)).chain(from(&d.modifiers)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn new_streamlines_are_seeded_over_the_whole_dataset() {
        let b = Bounds { min: Vec3::new(-1.0, 0.0, 2.0), max: Vec3::new(3.0, 2.0, 3.0) };
        let s = Streamlines::around(Some(b), None);
        let ClipShape::Box { center, size } = s.region.shape else { panic!("a box") };
        assert_eq!((center, size), (b.center(), b.max - b.min));
    }

    #[test]
    fn a_transform_scales_each_axis_of_the_data_before_it_turns_it() {
        let mut t = Transform::new(Vec3::ZERO);
        t.scale = Vec3::new(2.0, 1.0, 3.0);
        assert!((t.matrix().transform_point3(Vec3::ONE) - Vec3::new(2.0, 1.0, 3.0)).length() < 1e-5);
        // Turned a quarter about z: the data's x, stretched, now runs along y.
        t.rotation = Quat::from_rotation_z(std::f32::consts::FRAC_PI_2);
        assert!((t.matrix().transform_point3(Vec3::X) - Vec3::new(0.0, 2.0, 0.0)).length() < 1e-5);
        assert!((mean_scale(&t.matrix()) - 2.0).abs() < 1e-5);
    }

    /// The normal matrix the mesh shader works out (the cofactors of the columns) is the inverse transposed.
    #[test]
    fn the_mesh_shaders_normals_stay_square_to_a_surface_whatever_the_scale() {
        let mut t = Transform::new(Vec3::new(1.0, 2.0, 3.0));
        t.scale = Vec3::new(2.0, 0.5, 3.0);
        t.rotation = Quat::from_euler(glam::EulerRot::XYZ, 0.4, -0.7, 1.1);
        t.translate = Vec3::new(5.0, 0.0, -1.0);
        let m = t.matrix();
        let (c0, c1, c2) = (m.x_axis.truncate(), m.y_axis.truncate(), m.z_axis.truncate());
        let shader = |n: Vec3| {
            let a = c1.cross(c2);
            let w = a * n.x + c2.cross(c0) * n.y + c0.cross(c1) * n.z;
            if c0.dot(a) >= 0.0 { w } else { -w }
        };
        // A plane through the data: two directions in it, and its normal.
        let (u, v) = (Vec3::new(1.0, 0.2, -0.4), Vec3::new(-0.3, 1.0, 0.5));
        let n = shader(u.cross(v));
        for d in [u, v] {
            let world = m.transform_vector3(d);
            assert!(n.normalize().dot(world.normalize()).abs() < 1e-5, "square to the surface in the world");
        }
    }
}
