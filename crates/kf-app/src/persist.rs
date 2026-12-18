//! The saved session: what is open and how it is set up, written as JSON so that the next run can
//! pick up where this one left off. Files are referenced by path, never copied.
use crate::session::{
    Axes, Calculator, ClipPlane, ClipShape, ColorBy, Compare, Displace, Glyphs, Gradient, Integrate, IntegrateOver, IsoLevel, Isosurface, Modifier,
    ModifierKind, Outliers, Pathlines, Streaklines, Streamlines, Threshold, Transform, Uncovered,
};
use glam::Vec3;
use kf_render::{Axis, Camera, Colormap, ObjectStyle, Representation};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Serialize, Deserialize, Default, Clone, Debug, PartialEq)]
pub struct SavedSession {
    pub version: u32,
    pub groups: Vec<SavedGroup>,
    pub datasets: Vec<SavedDataset>,
    /// Camera: target x, y, z, distance, yaw, pitch.
    pub camera: Option<[f32; 6]>,
    /// Orthographic instead of perspective camera.
    #[serde(default)]
    pub ortho: bool,
    /// Which world axis is up (0 X, 1 Y, 2 Z); `None`: Z.
    #[serde(default)]
    pub up_axis: Option<u8>,
    /// The frame number shown on the timeline.
    pub frame_number: Option<i64>,
    pub fps: Option<f32>,
    pub looping: Option<bool>,
    /// The range that plays (frame numbers).
    #[serde(default)]
    pub start_frame: Option<i64>,
    #[serde(default)]
    pub end_frame: Option<i64>,
    pub show_axes: [bool; 3],
    /// Only read, for sessions saved when face orientation was a viewport switch; it is a modifier now.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub face_orientation: bool,
    /// Viewport background: top and bottom colour.
    #[serde(default)]
    pub background: Option<[[f32; 3]; 2]>,
    /// Files of the colormaps loaded by the user.
    #[serde(default)]
    pub custom_colormaps: Vec<String>,
    /// Folders that were opened, with the files seen in each (a reload opens what is new there).
    #[serde(default)]
    pub folders: Vec<(PathBuf, Vec<PathBuf>)>,
    /// Text written into renders.
    #[serde(default)]
    pub overlay: Option<crate::overlay::Overlay>,
    /// Rulers placed in the viewport.
    #[serde(default)]
    pub rulers: Vec<SavedRuler>,
    /// The plots over a line, each in a tile of its own.
    #[serde(default)]
    pub line_plots: Vec<SavedLinePlot>,
    /// The viewport's view mode (0 normal, 1 wireframe, 2 translucent) and floor grid; `None` in older sessions.
    #[serde(default)]
    pub view: Option<SavedView>,
    /// How the window is laid out (the tiles and the extra views); `None` in older sessions, which keep the layout
    /// that is there.
    #[serde(default, deserialize_with = "lenient")]
    pub layout: Option<Layout>,
}

/// A plot over a line: what it is of and how it is drawn. The line is the place of a ruler in the session's list, the
/// data are ids of its datasets; the table of values it is set against is read again from its file.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct SavedLinePlot {
    /// Which tile it is in (the layout has the tiles).
    pub number: u32,
    pub ruler: usize,
    pub datasets: Vec<u64>,
    pub attributes: Vec<String>,
    pub count: usize,
    pub nearest: bool,
    pub reach: f32,
    #[serde(default)]
    pub reference: Option<SavedReference>,
    #[serde(default)]
    pub y_range: Option<[f32; 2]>,
    /// How the times before are shown (`TimeView::code`) and how many.
    #[serde(default)]
    pub time_view: u8,
    #[serde(default = "default_keep")]
    pub keep: usize,
    /// Whether the smallest, the mean and the largest value over the times are drawn.
    #[serde(default)]
    pub envelope: [bool; 3],
}

fn default_keep() -> usize {
    8
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct SavedReference {
    pub path: PathBuf,
    pub x_column: usize,
    pub y_column: usize,
    pub x_shift: f32,
    pub x_scale: f32,
    pub y_scale: f32,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct SavedRuler {
    pub name: String,
    pub a: [f32; 3],
    pub b: [f32; 3],
    /// Set for a protractor.
    #[serde(default)]
    pub corner: Option<[f32; 3]>,
    /// Set for a line to plot along (a ruler that shows no length).
    #[serde(default)]
    pub line: bool,
    pub visible: bool,
    /// Its color; older sessions have none, and the ruler gets a new one.
    #[serde(default)]
    pub color: Option<[u8; 3]>,
    /// The group it is listed in (an id from the session's groups).
    #[serde(default)]
    pub group: Option<u64>,
    /// Where it is listed: above all datasets of its group, or below this one (an id from the session's datasets).
    #[serde(default)]
    pub at_top: bool,
    #[serde(default)]
    pub after: Option<u64>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct SavedView {
    pub mode: u8,
    pub grid: bool,
    pub grid_scale: f32,
    pub grid_subdivisions: u32,
    pub stats: bool,
    /// The ruler of orthographic views.
    #[serde(default = "yes")]
    pub ruler: bool,
    /// Screen space cavity (off by default) and its strengths, and random object colours.
    #[serde(default)]
    pub cavity: bool,
    #[serde(default = "one")]
    pub ridge: f32,
    #[serde(default = "one")]
    pub valley: f32,
    #[serde(default)]
    pub random_colors: bool,
    /// The shine of surfaces.
    #[serde(default = "yes")]
    pub highlights: bool,
    /// Where the colour bar's middle is, as fractions of the viewport.
    #[serde(default = "colorbar_home")]
    pub colorbar: [f32; 2],
    /// Its length and thickness as shares of the view; `None`: never resized.
    #[serde(default)]
    pub colorbar_size: Option<[f32; 2]>,
    /// The orange line around the selected dataset.
    #[serde(default = "yes")]
    pub outline: bool,
}

fn colorbar_home() -> [f32; 2] {
    [0.5, 1.0]
}

fn one() -> f32 {
    1.0
}
fn path_color() -> [f32; 3] {
    [0.55, 0.85, 1.0]
}
fn streak_color() -> [f32; 3] {
    [1.0, 0.78, 0.35]
}

fn stream_grid() -> [u32; 3] {
    [5, 3, 3]
}

fn first_jitter_seed() -> u32 {
    1
}

fn yes() -> bool {
    true
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct SavedGroup {
    /// Modifiers applied to everything in the group.
    #[serde(default)]
    pub modifiers: Vec<SavedModifier>,
    pub id: u64,
    pub name: String,
    pub visible: bool,
    pub parent: Option<u64>,
    pub collapsed: bool,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct SavedDataset {
    /// The id the dataset has in the running session (meaningless in a later run; used by undo).
    #[serde(default)]
    pub id: u64,
    /// Every file of the dataset (all frames of a sequence), the first one identifies it.
    pub files: Vec<PathBuf>,
    pub name: String,
    pub group: Option<u64>,
    pub color_by: SavedColor,
    pub manual_range: Option<[f32; 2]>,
    pub lock_range: bool,
    /// How values are written: 0 automatic, 1 scientific, 2 decimal.
    #[serde(default)]
    pub notation: u8,
    #[serde(default)]
    pub symmetric: bool,
    /// Only read, for sessions saved when glyphs were a dataset setting; they are modifiers now.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub glyphs: Option<SavedGlyphs>,
    /// Only read, for sessions saved when the calculator was a dataset setting; it is a modifier now.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub calcs: Vec<SavedCalc>,
    /// Style of the renderer object; absent if the data had not loaded yet.
    pub style: Option<SavedStyle>,
    pub modifiers: Vec<SavedModifier>,
    /// The attributes of the files that are read, if not all of them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub load_only: Option<Vec<String>>,
    /// The part of the points or cells that is read, if not all of them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub load_part: Option<SavedPart>,
}

/// Which points or cells of the files are read: those inside a box, of those every `every`th, or one in `spaced`
/// (random but evenly spread). (0 is not thinned.)
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
pub struct SavedPart {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub region: Option<[[f32; 3]; 2]>,
    #[serde(default)]
    pub every: u32,
    #[serde(default)]
    pub spaced: u32,
}

impl SavedPart {
    pub fn of(part: &kf_io::Subset) -> Option<SavedPart> {
        if part.is_all() {
            return None;
        }
        let (every, spaced) = match part.thin {
            kf_io::Thin::All => (0, 0),
            kf_io::Thin::Every(n) => (n, 0),
            kf_io::Thin::Spaced(n) => (0, n),
        };
        Some(SavedPart { region: part.region.map(|r| r.map(|v| v.to_array())), every, spaced })
    }

    pub fn to_subset(&self) -> kf_io::Subset {
        let thin = match (self.every, self.spaced) {
            (0, 0) => kf_io::Thin::All,
            (n, 0) => kf_io::Thin::Every(n),
            (_, n) => kf_io::Thin::Spaced(n),
        };
        kf_io::Subset::new(self.region.map(|r| r.map(glam::Vec3::from_array)), thin)
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct SavedCalc {
    pub name: String,
    pub expr: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct SavedGlyphs {
    pub enabled: bool,
    pub vector: Option<String>,
    pub scale: f32,
    pub normalize: bool,
    pub max_count: u32,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub enum SavedColor {
    Solid,
    FileColors,
    Coordinate(u8),
    Attribute(String),
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct SavedStyle {
    pub visible: bool,
    pub color: [f32; 4],
    pub point_size: f32,
    pub flat_shading: bool,
    pub edge_color: [f32; 3],
    pub representation: String,
    pub feature_angle: f32,
    pub boundary_edges: bool,
    pub colormap: String,
    #[serde(default)]
    pub log_scale: bool,
    #[serde(default)]
    pub reverse_map: bool,
    /// Colors of values below and above the range.
    #[serde(default)]
    pub below: Option<[f32; 3]>,
    #[serde(default)]
    pub above: Option<[f32; 3]>,
    #[serde(default = "opaque")]
    pub opacity: f32,
    /// `PointLook` as its number.
    #[serde(default)]
    pub point_look: u32,
    /// Points sized in the world (their diameter is `point_world_size`).
    #[serde(default)]
    pub point_world: bool,
    #[serde(default)]
    pub point_world_size: f32,
    /// Settings of volume rendering: density, where opacity starts and is full, and the grid's resolution.
    #[serde(default = "one")]
    pub volume_density: f32,
    #[serde(default)]
    pub volume_from: f32,
    #[serde(default = "one")]
    pub volume_to: f32,
    #[serde(default = "volume_resolution")]
    pub volume_resolution: u32,
}

fn volume_resolution() -> u32 {
    256
}

fn opaque() -> f32 {
    1.0
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct SavedModifier {
    pub id: u64,
    pub parent: Option<u64>,
    pub enabled: bool,
    pub kind: SavedKind,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub enum SavedKind {
    Axes {
        box_lines: bool,
        ticks: bool,
        unit: String,
        color: [u8; 3],
        size: f32,
    },
    ClipPlane {
        origin: [f32; 3],
        normal: [f32; 3],
        invert: bool,
        show_widget: bool,
        #[serde(default)]
        crinkle: bool,
        #[serde(default)]
        clip_box: Option<[[f32; 3]; 2]>,
        /// The first file of the dataset a mesh clip cuts with.
        #[serde(default)]
        clip_mesh: Option<std::path::PathBuf>,
    },
    Slice {
        origin: [f32; 3],
        normal: [f32; 3],
        show_widget: bool,
    },
    Mirror {
        origin: [f32; 3],
        normal: [f32; 3],
        show_widget: bool,
    },
    Quality,
    Isosurface {
        attribute: Option<String>,
        /// The first level (what sessions had before there were several).
        level: f32,
        /// Value and opacity of each level.
        #[serde(default)]
        levels: Vec<[f32; 2]>,
        #[serde(default = "yes")]
        hide_data: bool,
        #[serde(default = "yes")]
        smooth: bool,
    },
    Transform {
        pivot: [f32; 3],
        translate: [f32; 3],
        rotation: [f32; 4],
        /// One number for all axes (what older sessions have); `scale_xyz` says it per axis.
        scale: f32,
        #[serde(default)]
        scale_xyz: Option<[f32; 3]>,
        #[serde(default = "yes")]
        uniform: bool,
        show_widget: bool,
    },
    Threshold {
        attribute: Option<String>,
        lo: f32,
        hi: f32,
        #[serde(default)]
        log: bool,
        #[serde(default)]
        invert: bool,
    },
    Glyphs {
        vector: Option<String>,
        scale: f32,
        normalize: bool,
        max_count: u32,
        #[serde(default = "yes")]
        show_data: bool,
    },
    Calculator {
        name: String,
        expr: String,
    },
    FaceOrientation,
    Size,
    Displace {
        vector: Option<String>,
        factor: f32,
    },
    Integrate {
        attribute: Option<String>,
        /// "data", "plane" or "iso".
        #[serde(default)]
        over: String,
        #[serde(default)]
        origin: [f32; 3],
        #[serde(default)]
        normal: [f32; 3],
        #[serde(default)]
        iso_attribute: Option<String>,
        #[serde(default)]
        level: f32,
    },
    Gradient {
        attribute: Option<String>,
        #[serde(default)]
        least_squares: bool,
        #[serde(default = "yes")]
        q: bool,
        #[serde(default = "yes")]
        vorticity: bool,
        #[serde(default = "yes")]
        lambda2: bool,
        #[serde(default)]
        divergence: bool,
        #[serde(default)]
        tensor: bool,
    },
    Streamlines {
        vector: Option<String>,
        center: [f32; 3],
        size: [f32; 3],
        #[serde(default = "yes")]
        show_widget: bool,
        seeds: u32,
        #[serde(default)]
        jittered: bool,
        #[serde(default = "stream_grid")]
        grid: [u32; 3],
        #[serde(default = "first_jitter_seed")]
        jitter_seed: u32,
        #[serde(default = "yes")]
        both: bool,
        #[serde(default)]
        cutoff: Option<f32>,
        #[serde(default)]
        show_seeds: bool,
        #[serde(default = "yes")]
        show_data: bool,
    },
    Streaklines {
        center: [f32; 3],
        size: [f32; 3],
        #[serde(default = "yes")]
        show_widget: bool,
        count: u32,
        length: u32,
        #[serde(default = "streak_color")]
        color: [f32; 3],
        #[serde(default = "yes")]
        show_particles: bool,
    },
    Outliers {
        broken: bool,
        far: bool,
        reach: f32,
        /// Above `limit` (the file says "fast" for what is now any attribute: a vector by its length).
        fast: bool,
        /// The attribute: a vector (its name without the axis) or a scalar.
        vector: Option<String>,
        limit: f32,
        /// Below `floor` (older files have none).
        #[serde(default)]
        below: bool,
        #[serde(default)]
        floor: f32,
        outside: bool,
        center: [f32; 3],
        size: [f32; 3],
        #[serde(default = "yes")]
        show_widget: bool,
    },
    Pathlines {
        count: u32,
        length: u32,
        #[serde(default = "path_color")]
        color: [f32; 3],
        #[serde(default = "yes")]
        show_particles: bool,
    },
    Compare {
        /// The first file of the other sequence.
        file: Option<std::path::PathBuf>,
        attribute: Option<String>,
        average: bool,
        reach: f32,
        #[serde(default)]
        name: String,
        #[serde(default)]
        keep_other: bool,
        #[serde(default)]
        uncovered: SavedUncovered,
    },
}

/// What a compare modifier does with the particles that have no value.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq)]
pub enum SavedUncovered {
    #[default]
    Hide,
    Color([u8; 3]),
    Zero,
}

const REPRESENTATIONS: [(Representation, &str); 6] = [
    (Representation::Surface, "surface"),
    (Representation::SurfaceEdges, "surface-edges"),
    (Representation::Wireframe, "wireframe"),
    (Representation::SurfaceFeatureEdges, "surface-feature-edges"),
    (Representation::FeatureEdges, "feature-edges"),
    (Representation::Volume, "volume"),
];

impl SavedStyle {
    pub fn of(s: &ObjectStyle, customs: &[(Colormap, String)]) -> Self {
        Self {
            visible: s.visible,
            color: s.color,
            point_size: s.point_size,
            point_look: s.point_look as u32,
            point_world: s.point_world,
            point_world_size: s.point_world_size,
            volume_density: s.volume_density,
            volume_from: s.volume_from,
            volume_to: s.volume_to,
            volume_resolution: s.volume_resolution,
            flat_shading: s.flat_shading,
            edge_color: s.edge_color,
            representation: REPRESENTATIONS.iter().find(|r| r.0 == s.representation).map_or("surface", |r| r.1).to_string(),
            feature_angle: s.feature_angle,
            boundary_edges: s.boundary_edges,
            colormap: match s.colormap {
                // A loaded map is identified by its file.
                Colormap::Custom(_) => customs.iter().find(|c| c.0 == s.colormap).map_or("Turbo".into(), |c| format!("custom:{}", c.1)),
                other => other.name().to_string(),
            },
            log_scale: s.log_scale,
            reverse_map: s.reverse_map,
            below: s.below,
            above: s.above,
            opacity: s.opacity,
        }
    }

    /// Put the saved settings on a style. Values that make no sense are skipped, so a hand-edited
    /// or older file can't break the display.
    pub fn apply(&self, s: &mut ObjectStyle, customs: &[(Colormap, String)]) {
        s.visible = self.visible;
        if self.color.iter().all(|c| c.is_finite()) {
            s.color = self.color;
        }
        if self.point_size.is_finite() && self.point_size > 0.0 {
            s.point_size = self.point_size.min(100.0);
        }
        s.flat_shading = self.flat_shading;
        if self.volume_density.is_finite() {
            s.volume_density = self.volume_density.clamp(0.0, 1000.0);
        }
        if self.volume_from.is_finite() {
            s.volume_from = self.volume_from.clamp(0.0, 1.0);
        }
        if self.volume_to.is_finite() {
            s.volume_to = self.volume_to.clamp(0.0, 1.0);
        }
        s.volume_resolution = self.volume_resolution.clamp(32, 512);
        // (Point clouds are sized in the world; what an older file says about pixels is left, the size they start with stays.)
        s.point_world = s.point_world || self.point_world;
        if self.point_world && self.point_world_size.is_finite() && self.point_world_size > 0.0 {
            s.point_world_size = self.point_world_size;
        }
        s.point_look = kf_render::PointLook::ALL.get(self.point_look as usize).copied().unwrap_or_default();
        if self.edge_color.iter().all(|c| c.is_finite()) {
            s.edge_color = self.edge_color;
        }
        if let Some(r) = REPRESENTATIONS.iter().find(|r| r.1 == self.representation) {
            s.representation = r.0;
        }
        if self.feature_angle.is_finite() {
            s.feature_angle = self.feature_angle.clamp(1.0, 179.0);
        }
        s.boundary_edges = self.boundary_edges;
        if let Some(src) = self.colormap.strip_prefix("custom:") {
            if let Some((c, _)) = customs.iter().find(|(_, p)| p == src) {
                s.colormap = *c;
            }
        } else if let Some(c) = Colormap::ALL.iter().find(|c| c.name() == self.colormap) {
            s.colormap = *c;
        }
        s.log_scale = self.log_scale;
        s.reverse_map = self.reverse_map;
        let ok = |c: [f32; 3]| c.iter().all(|v| v.is_finite()).then(|| c.map(|v| v.clamp(0.0, 1.0)));
        (s.below, s.above) = (self.below.and_then(ok), self.above.and_then(ok));
        if self.opacity.is_finite() {
            s.opacity = self.opacity.clamp(0.0, 1.0);
        }
    }
}

impl SavedColor {
    pub fn of(c: &ColorBy) -> Self {
        match c {
            ColorBy::Solid => SavedColor::Solid,
            ColorBy::FileColors => SavedColor::FileColors,
            ColorBy::Coordinate(a) => SavedColor::Coordinate(*a as u8),
            ColorBy::Attribute(n) => SavedColor::Attribute(n.clone()),
        }
    }
    pub fn to_color_by(&self) -> ColorBy {
        match self {
            SavedColor::Solid => ColorBy::Solid,
            SavedColor::FileColors => ColorBy::FileColors,
            SavedColor::Coordinate(a) => ColorBy::Coordinate(Axis::ALL[(*a as usize).min(2)]),
            SavedColor::Attribute(n) => ColorBy::Attribute(n.clone()),
        }
    }
}

impl SavedModifier {
    pub fn of(m: &Modifier) -> Self {
        let kind = match &m.kind {
            ModifierKind::Axes(a) => SavedKind::Axes { box_lines: a.box_lines, ticks: a.ticks, unit: a.unit.clone(), color: a.color, size: a.size },
            ModifierKind::ClipPlane(c) => SavedKind::ClipPlane {
                origin: c.origin.to_array(),
                normal: c.normal.to_array(),
                invert: c.invert,
                show_widget: c.show_widget,
                crinkle: c.crinkle,
                clip_box: match &c.shape {
                    ClipShape::Box { center, size } => Some([center.to_array(), size.to_array()]),
                    ClipShape::Plane => None,
                    ClipShape::Mesh { .. } => None,
                },
                clip_mesh: match &c.shape {
                    ClipShape::Mesh { file, .. } => file.clone(),
                    _ => None,
                },
            },
            ModifierKind::Transform(t) => SavedKind::Transform {
                pivot: t.pivot.to_array(),
                translate: t.translate.to_array(),
                rotation: t.rotation.to_array(),
                scale: t.scale.x,
                scale_xyz: Some(t.scale.to_array()),
                uniform: t.uniform,
                show_widget: t.show_widget,
            },
            ModifierKind::Slice(c) => SavedKind::Slice { origin: c.origin.to_array(), normal: c.normal.to_array(), show_widget: c.show_widget },
            ModifierKind::Isosurface(i) => SavedKind::Isosurface {
                attribute: i.attribute.clone(),
                level: i.levels.first().map_or(0.0, |l| l.value),
                levels: i.levels.iter().map(|l| [l.value, l.opacity]).collect(),
                hide_data: i.hide_data,
                smooth: i.smooth,
            },
            ModifierKind::Mirror(c) => SavedKind::Mirror { origin: c.origin.to_array(), normal: c.normal.to_array(), show_widget: c.show_widget },
            ModifierKind::Threshold(t) => SavedKind::Threshold { attribute: t.attribute.clone(), lo: t.lo, hi: t.hi, log: t.log, invert: t.invert },
            ModifierKind::Calculator(c) => SavedKind::Calculator { name: c.name.clone(), expr: c.expr.clone() },
            ModifierKind::FaceOrientation => SavedKind::FaceOrientation,
            ModifierKind::Size => SavedKind::Size,
            ModifierKind::Quality => SavedKind::Quality,
            ModifierKind::Streamlines(s) => {
                let (center, size) = match &s.region.shape {
                    ClipShape::Box { center, size } => (*center, *size),
                    _ => (Vec3::ZERO, Vec3::ONE),
                };
                SavedKind::Streamlines {
                    vector: s.vector.clone(),
                    center: center.to_array(),
                    size: size.to_array(),
                    show_widget: s.region.show_widget,
                    seeds: s.seeds,
                    jittered: s.jittered,
                    grid: s.grid,
                    jitter_seed: s.jitter_seed,
                    both: s.both,
                    cutoff: s.cutoff,
                    show_seeds: s.show_seeds,
                    show_data: s.show_data,
                }
            }
            ModifierKind::Streaklines(s) => {
                let (center, size) = match &s.region.shape {
                    ClipShape::Box { center, size } => (*center, *size),
                    _ => (Vec3::ZERO, Vec3::ONE),
                };
                SavedKind::Streaklines {
                    center: center.to_array(),
                    size: size.to_array(),
                    show_widget: s.region.show_widget,
                    count: s.count,
                    length: s.length,
                    color: s.color,
                    show_particles: s.show_particles,
                }
            }
            ModifierKind::Outliers(o) => {
                let (center, size) = match &o.region.shape {
                    ClipShape::Box { center, size } => (*center, *size),
                    _ => (Vec3::ZERO, Vec3::ONE),
                };
                SavedKind::Outliers {
                    broken: o.broken,
                    far: o.far,
                    reach: o.reach,
                    fast: o.above,
                    vector: o.attribute.clone(),
                    limit: o.ceiling,
                    below: o.below,
                    floor: o.floor,
                    outside: o.outside,
                    center: center.to_array(),
                    size: size.to_array(),
                    show_widget: o.region.show_widget,
                }
            }
            ModifierKind::Displace(x) => SavedKind::Displace { vector: x.vector.clone(), factor: x.factor },
            ModifierKind::Integrate(x) => {
                let (over, origin, normal, iso_attribute, level) = match &x.over {
                    IntegrateOver::Data => ("data", Vec3::ZERO, Vec3::Z, None, 0.0),
                    IntegrateOver::Plane { origin, normal } => ("plane", *origin, *normal, None, 0.0),
                    IntegrateOver::Iso { attribute, level } => ("iso", Vec3::ZERO, Vec3::Z, attribute.clone(), *level),
                };
                SavedKind::Integrate {
                    attribute: x.attribute.clone(),
                    over: over.into(),
                    origin: origin.to_array(),
                    normal: normal.to_array(),
                    iso_attribute,
                    level,
                }
            }
            ModifierKind::Gradient(g) => SavedKind::Gradient {
                attribute: g.attribute.clone(),
                least_squares: g.method == kf_core::gradient::Method::LeastSquares,
                q: g.outputs.q,
                vorticity: g.outputs.vorticity,
                lambda2: g.outputs.lambda2,
                divergence: g.outputs.divergence,
                tensor: g.outputs.tensor,
            },
            ModifierKind::Compare(c) => SavedKind::Compare {
                file: c.file.clone(),
                attribute: c.attribute.clone(),
                average: c.method == kf_core::compare::Method::Average,
                reach: c.reach,
                name: c.name.clone(),
                keep_other: c.keep_other,
                uncovered: match c.uncovered {
                    Uncovered::Hide => SavedUncovered::Hide,
                    Uncovered::Color(c) => SavedUncovered::Color(c),
                    Uncovered::Zero => SavedUncovered::Zero,
                },
            },
            ModifierKind::Pathlines(p) => SavedKind::Pathlines { count: p.count, length: p.length, color: p.color, show_particles: p.show_particles },
            ModifierKind::Glyphs(g) => {
                SavedKind::Glyphs { vector: g.vector.clone(), scale: g.scale, normalize: g.normalize, max_count: g.max_count, show_data: g.show_data }
            }
        };
        Self { id: m.id, parent: m.parent, enabled: m.enabled, kind }
    }
    pub fn to_kind(&self) -> ModifierKind {
        match &self.kind {
            SavedKind::Axes { box_lines, ticks, unit, color, size } => ModifierKind::Axes(Axes {
                box_lines: *box_lines,
                ticks: *ticks,
                unit: unit.clone(),
                color: *color,
                size: if size.is_finite() { size.clamp(0.5, 4.0) } else { 1.0 },
            }),
            SavedKind::ClipPlane { origin, normal, invert, show_widget, crinkle, clip_box, clip_mesh } => ModifierKind::ClipPlane(ClipPlane {
                origin: Vec3::from(*origin),
                normal: Vec3::from(*normal),
                invert: *invert,
                show_widget: *show_widget,
                crinkle: *crinkle,
                shape: match (clip_box, clip_mesh) {
                    (Some([c, s]), _) => ClipShape::Box { center: Vec3::from(*c), size: Vec3::from(*s) },
                    (None, Some(f)) => ClipShape::Mesh { dataset: None, file: Some(f.clone()) },
                    _ => ClipShape::Plane,
                },
            }),
            SavedKind::Displace { vector, factor } => ModifierKind::Displace(Displace::sanitised(vector.clone(), *factor)),
            SavedKind::Integrate { attribute, over, origin, normal, iso_attribute, level } => {
                let (origin, normal) = (Vec3::from(*origin), Vec3::from(*normal));
                let over = match over.as_str() {
                    "plane" if origin.is_finite() && normal.is_finite() && normal.length_squared() > 1e-12 => IntegrateOver::Plane { origin, normal },
                    "iso" => IntegrateOver::Iso { attribute: iso_attribute.clone(), level: if level.is_finite() { *level } else { 0.0 } },
                    _ => IntegrateOver::Data,
                };
                ModifierKind::Integrate(Integrate { attribute: attribute.clone(), over })
            }
            SavedKind::Gradient { attribute, least_squares, q, vorticity, lambda2, divergence, tensor } => ModifierKind::Gradient(Gradient {
                attribute: attribute.clone(),
                method: if *least_squares { kf_core::gradient::Method::LeastSquares } else { kf_core::gradient::Method::GreenGauss },
                outputs: kf_core::gradient::Outputs { tensor: *tensor, vorticity: *vorticity, q: *q, lambda2: *lambda2, divergence: *divergence },
            }),
            SavedKind::Transform { pivot, translate, rotation, scale, scale_xyz, uniform, show_widget } => {
                let q = glam::Quat::from_array(*rotation);
                ModifierKind::Transform(Transform {
                    pivot: Vec3::from(*pivot),
                    translate: Vec3::from(*translate),
                    rotation: if q.is_finite() && q.length_squared() > 1e-12 { q.normalize() } else { glam::Quat::IDENTITY },
                    scale: {
                        let ok = |s: f32| if s.is_finite() && s > 0.0 { s } else { 1.0 };
                        scale_xyz.map_or(Vec3::splat(ok(*scale)), |s| Vec3::from(s.map(ok)))
                    },
                    uniform: *uniform,
                    show_widget: *show_widget,
                })
            }
            SavedKind::Slice { origin, normal, show_widget } => ModifierKind::Slice(ClipPlane {
                origin: Vec3::from(*origin),
                normal: Vec3::from(*normal),
                invert: false,
                show_widget: *show_widget,
                crinkle: false,
                shape: ClipShape::Plane,
            }),
            SavedKind::Isosurface { attribute, level, levels, hide_data, smooth } => {
                let levels = if levels.is_empty() {
                    vec![IsoLevel { value: *level, opacity: 1.0 }]
                } else {
                    levels.iter().map(|l| IsoLevel { value: l[0], opacity: l[1] }).collect()
                };
                ModifierKind::Isosurface(Isosurface::sanitised(attribute.clone(), levels, *hide_data, *smooth))
            }
            SavedKind::Mirror { origin, normal, show_widget } => ModifierKind::Mirror(ClipPlane {
                origin: Vec3::from(*origin),
                normal: Vec3::from(*normal),
                invert: false,
                show_widget: *show_widget,
                crinkle: false,
                shape: ClipShape::Plane,
            }),
            SavedKind::Threshold { attribute, lo, hi, log, invert } => {
                ModifierKind::Threshold(Threshold { attribute: attribute.clone(), lo: *lo, hi: *hi, log: *log, invert: *invert })
            }
            SavedKind::Calculator { name, expr } => ModifierKind::Calculator(Calculator { name: name.clone(), expr: expr.clone() }),
            SavedKind::FaceOrientation => ModifierKind::FaceOrientation,
            SavedKind::Size => ModifierKind::Size,
            SavedKind::Quality => ModifierKind::Quality,
            SavedKind::Streamlines { vector, center, size, show_widget, seeds, jittered, grid, jitter_seed, both, cutoff, show_seeds, show_data } => {
                ModifierKind::Streamlines(
                    Streamlines {
                        vector: vector.clone(),
                        region: ClipPlane {
                            show_widget: *show_widget,
                            shape: ClipShape::Box { center: Vec3::from(*center), size: Vec3::from(*size) },
                            ..ClipPlane::plane(Vec3::ZERO, Vec3::X)
                        },
                        jittered: *jittered,
                        grid: *grid,
                        seeds: *seeds,
                        jitter_seed: *jitter_seed,
                        both: *both,
                        cutoff: *cutoff,
                        show_seeds: *show_seeds,
                        show_data: *show_data,
                    }
                    .clamped(),
                )
            }
            SavedKind::Streaklines { center, size, show_widget, count, length, color, show_particles } => ModifierKind::Streaklines(Streaklines::sanitised(
                Vec3::from(*center),
                Vec3::from(*size),
                *show_widget,
                *count,
                *length,
                *color,
                *show_particles,
            )),
            SavedKind::Outliers { broken, far, reach, fast, vector, limit, below, floor, outside, center, size, show_widget } => {
                ModifierKind::Outliers(Outliers::sanitised(
                    *broken,
                    *far,
                    *reach,
                    *fast,
                    *below,
                    vector.clone(),
                    *limit,
                    *floor,
                    *outside,
                    Vec3::from(*center),
                    Vec3::from(*size),
                    *show_widget,
                ))
            }
            SavedKind::Compare { file, attribute, average, reach, name, keep_other, uncovered } => {
                let uncovered = match uncovered {
                    SavedUncovered::Hide => Uncovered::Hide,
                    SavedUncovered::Color(c) => Uncovered::Color(*c),
                    SavedUncovered::Zero => Uncovered::Zero,
                };
                ModifierKind::Compare(Compare::sanitised(file.clone(), attribute.clone(), *average, *reach, name.clone(), *keep_other, uncovered))
            }
            SavedKind::Pathlines { count, length, color, show_particles } => {
                ModifierKind::Pathlines(Pathlines::sanitised(*count, *length, *color, *show_particles))
            }
            SavedKind::Glyphs { vector, scale, normalize, max_count, show_data } => {
                ModifierKind::Glyphs(Glyphs::sanitised(vector.clone(), *scale, *normalize, *max_count, *show_data))
            }
        }
    }
}

pub fn camera_to_saved(c: &Camera) -> [f32; 6] {
    [c.target.x, c.target.y, c.target.z, c.distance, c.yaw, c.pitch]
}

/// A camera from saved numbers, or `None` if they are unusable.
pub fn camera_from_saved(v: [f32; 6]) -> Option<Camera> {
    if v.iter().any(|x| !x.is_finite()) || v[3] <= 0.0 {
        return None;
    }
    Some(Camera {
        target: Vec3::new(v[0], v[1], v[2]),
        distance: v[3],
        yaw: v[4],
        pitch: v[5].clamp(-std::f32::consts::FRAC_PI_2, std::f32::consts::FRAC_PI_2),
        ..Camera::default()
    })
}

/// Where the session is kept. `KF_SESSION_FILE` overrides it (used by the tests).
pub fn session_path() -> Option<PathBuf> {
    if let Some(p) = std::env::var_os("KF_SESSION_FILE") {
        return Some(PathBuf::from(p));
    }
    Some(config_dir(std::env::consts::OS, |name| std::env::var_os(name))?.join("session.json"))
}

/// What the user has changed about the program itself (not about a session).
#[derive(Serialize, Deserialize, Default, Clone, PartialEq)]
pub struct Settings {
    /// Names of the built-in colormaps the user deleted from the menu.
    #[serde(default)]
    pub hidden_colormaps: Vec<String>,
    /// How the window is laid out.
    #[serde(default)]
    pub layout: Layout,
    /// What a data file is not believed beyond.
    #[serde(default)]
    pub limits: SavedLimits,
}

/// The limits that the readers keep to, which are the program's own (kept with its settings, never in a session: a
/// session that came from somebody else must not be able to raise them).
#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
#[serde(default)]
pub struct SavedLimits {
    /// Taken from the machine's memory (the choice, unless the user sets them).
    pub automatic: bool,
    /// The most that one array of a file may inflate to, in megabytes.
    pub inflated_mb: u32,
    /// The most points a grid that is only given by its sizes may have, in millions.
    pub grid_million: u32,
}

impl Default for SavedLimits {
    fn default() -> Self {
        Self { automatic: true, inflated_mb: 4096, grid_million: 268 }
    }
}

impl SavedLimits {
    /// What the readers are to keep to, on a machine with `total` bytes of memory.
    pub fn limits(&self, total: u64) -> kf_io::Limits {
        if self.automatic {
            return kf_io::Limits::for_memory(total);
        }
        kf_io::Limits { inflated: (self.inflated_mb as usize) << 20, grid_points: (self.grid_million as usize) * 1_000_000 }.clamped()
    }
}

/// A value that is `None` when it cannot be read, so that one thing that changed does not lose the rest of the settings.
fn lenient<'de, D: serde::Deserializer<'de>, T: serde::de::DeserializeOwned>(d: D) -> Result<Option<T>, D::Error> {
    Ok(serde_json::from_value(serde_json::Value::deserialize(d)?).ok())
}

/// A view besides the main one: its number and its camera.
#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
pub struct SavedExtraView {
    pub number: u32,
    pub camera: [f32; 6],
    pub ortho: bool,
    pub up_axis: u8,
}

/// How the window is laid out: the tiles of the views and the panels, and what is in them.
#[derive(Serialize, Deserialize, Clone, PartialEq, Default)]
#[serde(default)]
pub struct Layout {
    /// The panels the user hid from the Layout menu (the datasets, the plot, the timeline).
    pub hidden: [bool; 3],
    /// The tiles, as the user arranged them (a layout that cannot be read is left out, not an error).
    #[serde(deserialize_with = "lenient")]
    pub tiles: Option<egui_tiles::Tree<crate::app::Pane>>,
    /// The views besides the main one that the tiles hold.
    pub views: Vec<SavedExtraView>,
}

impl std::fmt::Debug for Layout {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Layout").field("hidden", &self.hidden).field("views", &self.views).finish_non_exhaustive()
    }
}

fn settings_path() -> Option<PathBuf> {
    Some(session_path()?.parent()?.join("settings.json"))
}

/// Where the colormaps made in the program are kept.
pub fn colormap_dir() -> Option<PathBuf> {
    Some(session_path()?.parent()?.join("colormaps"))
}

pub fn load_settings() -> Settings {
    settings_path().and_then(|p| std::fs::read_to_string(p).ok()).and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
}

pub fn save_settings(s: &Settings) {
    if let Some(p) = settings_path() {
        if let Some(dir) = p.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        if let Ok(json) = serde_json::to_string_pretty(s) {
            let _ = std::fs::write(p, json);
        }
    }
}

/// The folder for what the program keeps between runs, on the system `os`, with `var` reading the environment.
fn config_dir(os: &str, var: impl Fn(&str) -> Option<std::ffi::OsString>) -> Option<PathBuf> {
    let dir = |name: &str| var(name).filter(|v| !v.is_empty()).map(PathBuf::from);
    Some(match os {
        "windows" => dir("APPDATA")?.join("Kingfisher"),
        "macos" => dir("HOME")?.join("Library/Application Support/Kingfisher"),
        _ => dir("XDG_CONFIG_HOME").or_else(|| Some(dir("HOME")?.join(".config")))?.join("kingfisher"),
    })
}

/// Whether a dropped or chosen file is a session file rather than data (a `.json` file).
pub fn is_session_file(path: &std::path::Path) -> bool {
    path.extension().and_then(|e| e.to_str()).is_some_and(|e| e.eq_ignore_ascii_case("json"))
}

pub fn save(path: &std::path::Path, s: &SavedSession) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let json = serde_json::to_string_pretty(s).map_err(std::io::Error::other)?;
    // Write beside the file and rename, so a crash mid-write never leaves a broken session behind.
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, json)?;
    std::fs::rename(&tmp, path)
}

pub fn load(path: &std::path::Path) -> Result<SavedSession, String> {
    let text = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
    serde_json::from_str(&text).map_err(|e| format!("not a readable session: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_system_has_its_own_config_folder() {
        let env = |set: &'static [(&str, &str)]| move |name: &str| set.iter().find(|v| v.0 == name).map(|v| v.1.into());
        // Windows usually has no HOME.
        assert_eq!(config_dir("windows", env(&[("APPDATA", "roaming")])), Some(PathBuf::from("roaming").join("Kingfisher")));
        assert_eq!(config_dir("macos", env(&[("HOME", "/h")])), Some(PathBuf::from("/h/Library/Application Support/Kingfisher")));
        assert_eq!(config_dir("linux", env(&[("HOME", "/h")])), Some(PathBuf::from("/h/.config/kingfisher")));
        assert_eq!(config_dir("linux", env(&[("HOME", "/h"), ("XDG_CONFIG_HOME", "/c")])), Some(PathBuf::from("/c/kingfisher")));
        assert_eq!(config_dir("linux", env(&[("HOME", "/h"), ("XDG_CONFIG_HOME", "")])), Some(PathBuf::from("/h/.config/kingfisher")));
        assert_eq!(config_dir("windows", env(&[("HOME", "/h")])), None);
    }

    fn sample() -> SavedSession {
        SavedSession {
            version: 1,
            groups: vec![SavedGroup {
                modifiers: vec![SavedModifier {
                    id: 7,
                    parent: None,
                    enabled: true,
                    kind: SavedKind::ClipPlane {
                        origin: [0.0, 0.0, 1.0],
                        normal: [0.0, 0.0, 1.0],
                        invert: false,
                        show_widget: true,
                        crinkle: false,
                        clip_box: None,
                        clip_mesh: None,
                    },
                }],
                id: 1,
                name: "A".into(),
                visible: false,
                parent: None,
                collapsed: true,
            }],
            datasets: vec![SavedDataset {
                id: 0,
                files: vec!["/data/a_0001.ply".into(), "/data/a_0002.ply".into()],
                name: "fluid".into(),
                group: Some(1),
                color_by: SavedColor::Attribute("speed".into()),
                manual_range: Some([0.0, 2.0]),
                lock_range: true,
                notation: 1,
                symmetric: true,
                calcs: vec![],
                glyphs: None,
                style: Some(SavedStyle::of(
                    &{
                        let mut s = ObjectStyle {
                            visible: true,
                            color: [1.0; 4],
                            point_size: 3.0,
                            color_mode: kf_render::ColorMode::Solid,
                            axis: Axis::Z,
                            flat_shading: true,
                            edge_color: [0.5, 0.0, 0.0],
                            representation: Representation::SurfaceFeatureEdges,
                            feature_angle: 45.0,
                            boundary_edges: false,
                            colormap: Colormap::Plasma,
                            scalar_range: [0.0, 1.0],
                            log_scale: true,
                            reverse_map: true,
                            below: None,
                            above: None,
                            opacity: 0.4,
                            face_orientation: false,
                            point_look: Default::default(),
                            point_world: true,
                            point_world_size: 0.25,
                            volume_density: 1.0,
                            volume_from: 0.0,
                            volume_to: 1.0,
                            volume_resolution: 256,
                        };
                        s.visible = false;
                        s
                    },
                    &[],
                )),
                load_only: Some(vec!["t".to_string(), "vx".to_string()]),
                load_part: Some(SavedPart { region: Some([[0.0, 1.0, 2.0], [3.0, 4.0, 5.0]]), every: 0, spaced: 20 }),
                modifiers: vec![
                    SavedModifier {
                        id: 1,
                        parent: None,
                        enabled: true,
                        kind: SavedKind::ClipPlane {
                            origin: [1.0, 2.0, 3.0],
                            normal: [0.0, 1.0, 0.0],
                            invert: true,
                            show_widget: false,
                            crinkle: true,
                            clip_box: Some([[1.0, 2.0, 3.0], [4.0, 5.0, 6.0]]),
                            clip_mesh: None,
                        },
                    },
                    SavedModifier {
                        id: 2,
                        parent: Some(1),
                        enabled: false,
                        kind: SavedKind::Threshold { attribute: Some("speed".into()), lo: 0.5, hi: 1.5, log: true, invert: true },
                    },
                    SavedModifier { id: 4, parent: None, enabled: true, kind: SavedKind::FaceOrientation },
                    SavedModifier {
                        id: 13,
                        parent: None,
                        enabled: true,
                        kind: SavedKind::Axes { box_lines: false, ticks: true, unit: "m".into(), color: [10, 20, 30], size: 1.5 },
                    },
                    SavedModifier { id: 7, parent: None, enabled: false, kind: SavedKind::Size },
                    SavedModifier {
                        id: 6,
                        parent: None,
                        enabled: true,
                        kind: SavedKind::Transform {
                            pivot: [1.0, 2.0, 3.0],
                            translate: [0.5, 0.0, -2.0],
                            rotation: [0.5, 0.5, 0.5, 0.5],
                            scale: 2.0,
                            scale_xyz: Some([2.0, 1.0, 0.5]),
                            uniform: false,
                            show_widget: false,
                        },
                    },
                    SavedModifier {
                        id: 5,
                        parent: Some(1),
                        enabled: true,
                        kind: SavedKind::Slice { origin: [0.5, 0.0, 2.0], normal: [0.0, 0.0, 1.0], show_widget: false },
                    },
                    SavedModifier { id: 5, parent: Some(3), enabled: true, kind: SavedKind::Calculator { name: "speed2".into(), expr: "vx^2 + vy^2".into() } },
                    SavedModifier {
                        id: 3,
                        parent: None,
                        enabled: true,
                        kind: SavedKind::Glyphs { vector: Some("v".into()), scale: 0.1, normalize: true, max_count: 500, show_data: false },
                    },
                    SavedModifier {
                        id: 9,
                        parent: None,
                        enabled: true,
                        kind: SavedKind::Streamlines {
                            vector: Some("v".into()),
                            center: [1.0, 2.0, 3.0],
                            size: [0.5, 0.5, 2.0],
                            show_widget: false,
                            seeds: 77,
                            jittered: true,
                            grid: [2, 3, 4],
                            jitter_seed: 9,
                            both: false,
                            cutoff: Some(2.5),
                            show_seeds: true,
                            show_data: false,
                        },
                    },
                    SavedModifier {
                        id: 10,
                        parent: None,
                        enabled: true,
                        kind: SavedKind::Streaklines {
                            center: [1.0, 2.0, 3.0],
                            size: [0.5, 0.5, 2.0],
                            show_widget: false,
                            count: 40,
                            length: 12,
                            color: [0.2, 0.4, 0.6],
                            show_particles: false,
                        },
                    },
                    SavedModifier {
                        id: 11,
                        parent: None,
                        enabled: true,
                        kind: SavedKind::Outliers {
                            broken: false,
                            far: true,
                            reach: 1.5,
                            fast: true,
                            vector: Some("v".into()),
                            limit: 7.5,
                            below: true,
                            floor: -2.5,
                            outside: true,
                            center: [1.0, 2.0, 3.0],
                            size: [4.0, 5.0, 6.0],
                            show_widget: false,
                        },
                    },
                    SavedModifier { id: 12, parent: None, enabled: true, kind: SavedKind::Displace { vector: Some("u".into()), factor: 250.0 } },
                    SavedModifier {
                        id: 13,
                        parent: None,
                        enabled: true,
                        kind: SavedKind::Gradient {
                            attribute: Some("U".into()),
                            least_squares: true,
                            q: false,
                            vorticity: true,
                            lambda2: true,
                            divergence: true,
                            tensor: true,
                        },
                    },
                    SavedModifier {
                        id: 9,
                        parent: None,
                        enabled: true,
                        kind: SavedKind::Pathlines { count: 120, length: 45, color: [1.0, 0.5, 0.0], show_particles: false },
                    },
                ],
            }],
            folders: vec![("/data".into(), vec!["/data/a_0001.ply".into()])],
            overlay: Some(crate::overlay::Overlay {
                frame: true,
                labels: vec![crate::overlay::Label { text: "run 1".into(), place: crate::overlay::Place::Bottom }],
                ..Default::default()
            }),
            camera: Some([1.0, 2.0, 3.0, 10.0, 0.5, 0.25]),
            frame_number: Some(12),
            fps: Some(24.0),
            looping: Some(false),
            start_frame: Some(3),
            end_frame: None,
            show_axes: [true, false, true],
            layout: None,
            face_orientation: false,
            ortho: true,
            up_axis: Some(1),
            background: Some([[0.2, 0.3, 0.4], [0.0, 0.1, 0.2]]),
            custom_colormaps: vec![],
            line_plots: vec![SavedLinePlot {
                number: 2,
                ruler: 0,
                datasets: vec![1, 4],
                attributes: vec!["p".into(), "U magnitude".into()],
                count: 120,
                nearest: true,
                reach: 2.5,
                reference: Some(SavedReference { path: "exp.csv".into(), x_column: 0, y_column: 2, x_shift: 0.5, x_scale: 2.0, y_scale: 0.1 }),
                y_range: Some([-1.0, 3.0]),
                time_view: 2,
                keep: 12,
                envelope: [true, false, true],
            }],
            rulers: vec![SavedRuler {
                name: "Ruler 1".into(),
                a: [0.0, 1.0, 2.0],
                b: [3.0, 1.0, 2.0],
                corner: Some([0.0, 0.0, 2.0]),
                line: false,
                visible: false,
                color: Some([10, 200, 30]),
                group: None,
                at_top: true,
                after: None,
            }],
            view: Some(SavedView {
                mode: 2,
                grid: true,
                grid_scale: 2.5,
                grid_subdivisions: 4,
                stats: false,
                ruler: false,
                cavity: true,
                ridge: 0.5,
                valley: 2.0,
                random_colors: true,
                highlights: true,
                colorbar: [0.25, 0.5],
                colorbar_size: Some([0.6, 0.05]),
                outline: false,
            }),
        }
    }

    #[test]
    fn an_integral_modifier_survives_saving_and_a_bad_plane_in_a_file_becomes_the_data() {
        let kinds = [
            IntegrateOver::Data,
            IntegrateOver::Plane { origin: Vec3::new(1.0, 2.0, 3.0), normal: Vec3::Y },
            IntegrateOver::Iso { attribute: Some("p".into()), level: 2.5 },
        ];
        for over in kinds {
            let m = Modifier { id: 1, enabled: true, parent: None, kind: ModifierKind::Integrate(Integrate { attribute: Some("u".into()), over }) };
            let saved = SavedModifier::of(&m);
            let json = serde_json::to_string(&saved).unwrap();
            let back: SavedModifier = serde_json::from_str(&json).unwrap();
            assert_eq!(back.to_kind(), m.kind);
        }
        let flat = SavedKind::Integrate { attribute: None, over: "plane".into(), origin: [0.0; 3], normal: [0.0; 3], iso_attribute: None, level: f32::NAN };
        let flat = SavedModifier { id: 1, parent: None, enabled: true, kind: flat };
        assert_eq!(flat.to_kind(), ModifierKind::Integrate(Integrate { attribute: None, over: IntegrateOver::Data }));
    }

    #[test]
    fn a_session_survives_a_round_trip_through_the_file() {
        let dir = std::env::temp_dir().join(format!("kf-session-test-{}", std::process::id()));
        let path = dir.join("nested/session.json");
        let s = sample();
        save(&path, &s).unwrap();
        assert!(!path.with_extension("json.tmp").exists(), "no half-written file is left behind");
        assert_eq!(load(&path).unwrap(), s);
        std::fs::write(&path, "{ this is not json").unwrap();
        assert!(load(&path).is_err());
        assert!(load(&dir.join("missing.json")).is_err());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_session_can_be_written_anywhere_and_read_back_and_json_files_count_as_sessions() {
        let dir = std::env::temp_dir().join(format!("kf-named-{}", std::process::id()));
        let file = dir.join("deeper/by name.json");
        let s = sample();
        save(&file, &s).unwrap();
        assert_eq!(load(&file).unwrap(), s);
        assert!(is_session_file(&file) && is_session_file(std::path::Path::new("/x/A.JSON")));
        assert!(!is_session_file(std::path::Path::new("/x/frame.ply")) && !is_session_file(std::path::Path::new("/x/folder")));
        std::fs::write(&file, "{}").unwrap();
        assert!(load(&file).is_err(), "a json file that is no session is reported, not half-loaded");
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn loaded_colormaps_are_saved_by_file_and_found_again() {
        let st = |c| ObjectStyle {
            visible: true,
            color: [0.0; 4],
            point_size: 1.0,
            color_mode: kf_render::ColorMode::Solid,
            axis: Axis::X,
            flat_shading: false,
            edge_color: [0.0; 3],
            representation: Representation::Surface,
            feature_angle: 30.0,
            boundary_edges: true,
            colormap: c,
            scalar_range: [0.0, 1.0],
            log_scale: false,
            reverse_map: false,
            below: None,
            above: None,
            opacity: 1.0,
            face_orientation: false,
            point_look: Default::default(),
            point_world: false,
            point_world_size: 0.0,
            volume_density: 1.0,
            volume_from: 0.0,
            volume_to: 1.0,
            volume_resolution: 256,
        };
        let before = [(Colormap::Custom(3), "/maps/a.txt".to_string())];
        let saved = SavedStyle::of(&st(Colormap::Custom(3)), &before);
        assert_eq!(saved.colormap, "custom:/maps/a.txt");
        // In the next run the same file sits in another slot.
        let mut target = st(Colormap::Viridis);
        saved.apply(&mut target, &[(Colormap::Custom(0), "/maps/a.txt".to_string())]);
        assert_eq!(target.colormap, Colormap::Custom(0));
        // A file that did not load leaves the colormap alone.
        let mut target = st(Colormap::Plasma);
        saved.apply(&mut target, &[]);
        assert_eq!(target.colormap, Colormap::Plasma);
        // Built-ins round-trip by name, including the new diverging ones.
        let mut target = st(Colormap::Viridis);
        SavedStyle::of(&st(Colormap::Spectral), &[]).apply(&mut target, &[]);
        assert_eq!(target.colormap, Colormap::Spectral);
    }

    #[test]
    fn style_color_and_modifier_conversions_are_lossless_and_forgiving() {
        let s = sample();
        let d = &s.datasets[0];
        let mut style = SavedStyle::of(
            &ObjectStyle {
                visible: true,
                color: [0.0; 4],
                point_size: 1.0,
                color_mode: kf_render::ColorMode::Solid,
                axis: Axis::X,
                flat_shading: false,
                edge_color: [0.0; 3],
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
                point_look: Default::default(),
                point_world: false,
                point_world_size: 0.0,
                volume_density: 1.0,
                volume_from: 0.0,
                volume_to: 1.0,
                volume_resolution: 256,
            },
            &[],
        );
        assert_eq!(style.representation, "surface");
        let mut target = ObjectStyle {
            visible: true,
            color: [0.0; 4],
            point_size: 1.0,
            color_mode: kf_render::ColorMode::Solid,
            axis: Axis::X,
            flat_shading: false,
            edge_color: [0.0; 3],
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
            point_look: Default::default(),
            point_world: false,
            point_world_size: 0.0,
            volume_density: 1.0,
            volume_from: 0.0,
            volume_to: 1.0,
            volume_resolution: 256,
        };
        d.style.as_ref().unwrap().apply(&mut target, &[]);
        assert_eq!(target.representation, Representation::SurfaceFeatureEdges);
        assert!(target.log_scale && target.reverse_map, "colormap options survive");
        assert_eq!(target.opacity, 0.4);
        assert_eq!((target.colormap, target.feature_angle, target.visible, target.flat_shading), (Colormap::Plasma, 45.0, false, true));
        // Nonsense is skipped rather than applied.
        style.representation = "banana".into();
        style.colormap = "nope".into();
        style.point_size = f32::NAN;
        style.feature_angle = 1000.0;
        style.apply(&mut target, &[]);
        assert_eq!((target.representation, target.colormap, target.point_size), (Representation::SurfaceFeatureEdges, Colormap::Plasma, 3.0));
        assert_eq!(target.feature_angle, 179.0);

        for c in [ColorBy::Solid, ColorBy::FileColors, ColorBy::Coordinate(Axis::Y), ColorBy::Attribute("t".into())] {
            assert_eq!(SavedColor::of(&c).to_color_by(), c);
        }
        assert_eq!(SavedColor::Coordinate(9).to_color_by(), ColorBy::Coordinate(Axis::Z), "out-of-range axis is clamped");
        for m in &d.modifiers {
            let kind = m.to_kind();
            let back = SavedModifier::of(&Modifier { id: m.id, enabled: m.enabled, parent: m.parent, kind });
            assert_eq!(&back, m);
        }
        let cam = camera_from_saved(s.camera.unwrap()).unwrap();
        assert_eq!(camera_to_saved(&cam), s.camera.unwrap());
        assert!(camera_from_saved([f32::NAN, 0.0, 0.0, 1.0, 0.0, 0.0]).is_none());
        assert!(camera_from_saved([0.0, 0.0, 0.0, -1.0, 0.0, 0.0]).is_none());
    }

    #[test]
    fn axes_saved_with_a_scale_bar_still_load() {
        let old: SavedKind =
            serde_json::from_str(r#"{"Axes":{"box_lines":true,"ticks":false,"scale_bar":true,"unit":"mm","color":[1,2,3],"size":2.0}}"#).unwrap();
        let ModifierKind::Axes(a) = (SavedModifier { id: 1, parent: None, enabled: true, kind: old }).to_kind() else { panic!("axes") };
        assert_eq!((a.box_lines, a.ticks, a.unit.as_str(), a.size), (true, false, "mm", 2.0));
    }

    #[test]
    fn a_transform_saved_with_one_scale_scales_all_axes_alike() {
        let old: SavedKind =
            serde_json::from_str(r#"{"Transform":{"pivot":[0,0,0],"translate":[0,0,0],"rotation":[0,0,0,1],"scale":3.0,"show_widget":true}}"#).unwrap();
        let ModifierKind::Transform(t) = (SavedModifier { id: 1, parent: None, enabled: true, kind: old }).to_kind() else { panic!("a transform") };
        assert_eq!((t.scale, t.uniform), (Vec3::splat(3.0), true));
    }

    #[test]
    fn the_file_limits_are_automatic_unless_set_and_set_ones_stay_in_range() {
        // Settings from before there were limits: from the machine.
        let old: Settings = serde_json::from_str(r#"{"hidden_colormaps":[]}"#).unwrap();
        assert!(old.limits.automatic);
        let gb = |n: u64| n << 30;
        assert_eq!(old.limits.limits(gb(32)), kf_io::Limits::for_memory(gb(32)));
        assert!(old.limits.limits(gb(8)).inflated < old.limits.limits(gb(64)).inflated);
        // Set by the user: as set, but only within what can be set (a settings file may say anything).
        let set = SavedLimits { automatic: false, inflated_mb: 1000, grid_million: 50 };
        assert_eq!(set.limits(gb(2)), kf_io::Limits { inflated: 1000 << 20, grid_points: 50_000_000 });
        let wild = SavedLimits { automatic: false, inflated_mb: 0, grid_million: u32::MAX };
        let l = wild.limits(gb(2));
        assert_eq!((l.inflated, l.grid_points), (kf_io::Limits::INFLATED_RANGE.0, kf_io::Limits::GRID_POINTS_RANGE.1));
        // They survive the file.
        let back: Settings = serde_json::from_str(&serde_json::to_string(&Settings { limits: set.clone(), ..Default::default() }).unwrap()).unwrap();
        assert_eq!(back.limits, set);
    }
}
