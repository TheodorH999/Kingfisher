//! A dataset: its files, what is loaded of them and what is made from that.
use super::*;

pub enum Scan {
    Idle,
    Running { done: usize },
    Done,
}

/// What determines the color of a dataset.
#[derive(Clone, PartialEq, Debug)]
pub enum ColorBy {
    Solid,
    FileColors,
    /// Colormap over a coordinate axis.
    Coordinate(Axis),
    Attribute(String),
}

/// What a volume mesh is drawn with besides the surface it was loaded with: the new outer surface
/// of the cells a threshold keeps, and the cut face where clip planes pass through it.
pub(in crate::session) struct Derived {
    /// Renderer object; `None` when nothing is left to draw.
    pub(in crate::session) object: Option<u64>,
    /// What it was made with, to know when to make it again.
    pub(in crate::session) key: DerivedKey,
    pub(in crate::session) attrs: Vec<Attribute>,
    /// The attribute uploaded for colouring.
    pub(in crate::session) scalar: Option<String>,
    /// The cells that were kept (a shell only).
    pub(in crate::session) mask: Option<Arc<Vec<bool>>>,
    /// The vertices that may carry arrows, if not all (the face cut through a volume: see `Section::on_cell_edges`).
    pub(in crate::session) arrow_places: Option<Vec<u32>>,
}

/// Clip planes (a cap only), crinkle clips, the threshold (name, low, high) and the calculators.
#[derive(PartialEq, Clone, Debug)]
pub(in crate::session) struct DerivedKey {
    pub(in crate::session) planes: Vec<[f32; 4]>,
    /// Planes of crinkle clips.
    pub(in crate::session) crinkle: Vec<[f32; 4]>,
    /// (name, low, high, whether it keeps what is outside)
    pub(in crate::session) threshold: Option<(String, f32, f32, bool)>,
    pub(in crate::session) calcs: Vec<(String, String)>,
    /// Slice line only: every clip plane in force, and the object or frame the lines were cut from.
    pub(in crate::session) all: Vec<[f32; 4]>,
    /// Slices only: the planes of each chain of slices, the first cutting the data, the next cutting what is left.
    pub(in crate::session) chains: Vec<Vec<[f32; 4]>>,
    pub(in crate::session) source: u64,
}

pub(in crate::session) struct Cached {
    pub(in crate::session) data: FrameData,
    pub(in crate::session) last_used: u64,
    /// How many of the dataset's calculator attributes this frame already has.
    pub(in crate::session) calcs_done: usize,
}

/// How long making the iso-surfaces took, in milliseconds: the values they are cut from, the surfaces themselves
/// (the levels side by side), and putting them together and uploading.
#[derive(Clone, Copy, Debug)]
pub(in crate::session) struct IsoTiming {
    pub(in crate::session) total: f32,
    pub(in crate::session) values: f32,
    pub(in crate::session) surfaces: f32,
    pub(in crate::session) upload: f32,
    /// How many levels were made again.
    pub(in crate::session) levels: usize,
}

/// How long making the streamlines took, in milliseconds, and what it made.
#[derive(Clone, Copy, Debug)]
pub(in crate::session) struct StreamTiming {
    pub(in crate::session) total: f32,
    /// The grid for finding cells (0 when the one of an earlier frame was used again).
    pub(in crate::session) grid: f32,
    pub(in crate::session) reused: bool,
    /// The vector at every point.
    pub(in crate::session) field: f32,
    /// Following the lines.
    pub(in crate::session) lines: f32,
    /// Putting them together and uploading.
    pub(in crate::session) upload: f32,
}

/// An attribute derived from the others by an expression (see `kf_core::Expr`).
#[derive(Clone, Debug, PartialEq)]
pub struct Calc {
    /// The calculator modifier it comes from.
    pub id: u64,
    pub name: String,
    pub expr: String,
    /// Why it could not be computed, if it could not.
    pub error: Option<String>,
    /// It has made its attribute (so removing it must remove that, and only then: a calculation whose
    /// name clashed with a file attribute never made one, and must leave the file's alone).
    pub produced: bool,
    /// Set for an attribute made by comparing with another sequence (then `expr` only says what it is made of).
    pub compare: Option<CompareSpec>,
}

/// What an attribute made by a compare modifier is made of.
#[derive(Clone, Debug, PartialEq)]
pub struct CompareSpec {
    /// The dataset compared with.
    pub other: u64,
    pub attribute: String,
    pub method: CompareMethod,
    pub reach: f32,
    /// It holds the values of the other sequence at these places, not the difference.
    pub values: bool,
    /// For a difference: the attribute that holds those values already, if the modifier keeps them.
    pub from: Option<String>,
    /// Where there is no value the difference is 0.
    pub zero: bool,
}

/// What keeps a tensor an expression asks for from being used, if anything. `found`: whether it is there, and
/// then whether with all 9 components.
pub fn tensor_problem(t: &kf_core::TensorUse, found: Option<bool>) -> Option<String> {
    let name = &t.name;
    match found {
        None => Some(format!("there is no tensor called {name} (components like {name}_xx, {name}_xy, ... or {name}_0, {name}_1, ...)")),
        Some(false) if t.full => Some(format!("{} needs all 9 components, {name} has only the 6 of a symmetric tensor", t.function)),
        Some(_) => None,
    }
}

/// Evaluate a calculator attribute over `attrs` (and the positions, for `x`, `y` and `z`).
pub(in crate::session) fn compute_calc(c: &mut Calc, attrs: &[Attribute], positions: Option<&[Vec3]>) -> Option<Attribute> {
    use std::borrow::Cow;
    c.error = None;
    let fail = |c: &mut Calc, e: String| {
        c.error = Some(e);
        None
    };
    let expr = match kf_core::Expr::parse(&c.expr) {
        Ok(e) => e,
        Err(e) => return fail(c, e),
    };
    if attrs.iter().any(|a| a.name == c.name) {
        return fail(c, "an attribute with this name already exists".into());
    }
    let n = attrs.first().map(|a| a.values.len()).or(positions.map(|p| p.len())).unwrap_or(0);
    let mut cols: Vec<Cow<[f32]>> = vec![];
    for v in expr.variables() {
        if let Some(a) = attrs.iter().find(|a| a.name == *v) {
            cols.push(Cow::Borrowed(&a.values));
        } else if let (Some(k), Some(p)) = (["x", "y", "z"].iter().position(|c| c == v), positions) {
            cols.push(Cow::Owned(p.iter().map(|p| p[k]).collect()));
        } else {
            return fail(c, format!("unknown name {v}"));
        }
    }
    if cols.iter().any(|col| col.len() != n) {
        return fail(c, "the values do not line up with the points".into());
    }
    let names: Vec<String> = attrs.iter().map(|a| a.name.clone()).collect();
    let mut tensors: Vec<[&[f32]; 9]> = vec![];
    for t in expr.tensors() {
        let found = kf_core::tensor_components(&names, &t.name);
        if let Some(problem) = tensor_problem(t, found.map(|f| f.1)) {
            return fail(c, problem);
        }
        let Some((at, _)) = found else { continue };
        let columns = at.map(|i| &attrs[i].values[..]);
        if columns.iter().any(|col| col.len() != n) {
            return fail(c, "the values do not line up with the points".into());
        }
        tensors.push(columns);
    }
    let refs: Vec<&[f32]> = cols.iter().map(|c| &**c).collect();
    Some(Attribute::new(c.name.clone(), expr.eval_with_tensors(&refs, &tensors, n)))
}

/// What the cells with the sizes, the quality and the gradients were made for.
/// The measures of the shape of the cells (sizes, quality) of a mesh, kept while the next frame has the same cells: they depend on
/// the points and the connectivity only, not on the data.
pub(in crate::session) struct MeasureCache {
    pub(in crate::session) positions: Arc<Vec<Vec3>>,
    pub(in crate::session) types: Arc<Vec<u8>>,
    pub(in crate::session) conn: Arc<Vec<u32>>,
    pub(in crate::session) grid: Option<[u32; 3]>,
    pub(in crate::session) model: glam::Mat4,
    pub(in crate::session) sizes: bool,
    pub(in crate::session) quality: bool,
    pub(in crate::session) attrs: Vec<Attribute>,
    pub(in crate::session) report: Option<Arc<kf_core::QualityReport>>,
}

/// The outer faces of the cells a threshold or a crinkle clip keeps, for the next frame that has the same cells and keeps the same.
pub(in crate::session) struct OuterCache {
    pub(in crate::session) positions: Arc<Vec<Vec3>>,
    pub(in crate::session) types: Arc<Vec<u8>>,
    pub(in crate::session) conn: Arc<Vec<u32>>,
    pub(in crate::session) grid: Option<[u32; 3]>,
    /// What cells are kept: a number made of the mask.
    pub(in crate::session) kept: u64,
    pub(in crate::session) faces: Arc<Vec<(u32, u8)>>,
}

pub(in crate::session) type SizedKey = (bool, bool, Vec<(u64, Gradient)>);

/// A static dataset's points as loaded, and its cells if it has them.
pub(in crate::session) type Rest = (Arc<Vec<Vec3>>, Option<Arc<Volume>>);

/// The geometry of a dataset as its displace modifiers leave it.
pub(in crate::session) struct Displaced {
    /// What it was made with: the vectors and factors, and the calculators (which may make the vectors).
    pub(in crate::session) key: (displace::Steps, Vec<(String, String)>),
    pub(in crate::session) positions: Arc<Vec<Vec3>>,
    pub(in crate::session) normals: Option<Arc<Vec<Vec3>>>,
}

/// What the arrows on the GPU were made from: shown frame, settings, colormap, reversed, dataset size.
/// What the arrows were made from: the shown frame, the settings, the colormap and whether it is reversed, the size, and
/// the attribute a threshold filters by (the arrows carry its values).
/// The shown frame, the settings, colormap, whether reversed, the size of the data, and the objects with arrows
/// (each with the attribute it is thresholded by).
pub(in crate::session) type GlyphKey = (Option<usize>, Glyphs, Colormap, bool, u32, Vec<(u64, Option<String>)>);

pub struct Dataset {
    pub id: u64,
    /// The group this dataset belongs to, if any.
    pub group: Option<u64>,
    /// The dataset's pipeline: modifiers applied to it when drawing, in order.
    pub modifiers: Vec<Modifier>,
    pub name: String,
    /// The name the dataset was created with (the file name). Shown again if the name is cleared.
    pub default_name: String,
    pub info: String,
    pub frames: Vec<FrameFile>,
    /// How the files were when last looked at, to tell which were written again.
    pub(in crate::session) stamps: HashMap<PathBuf, Stamp>,
    /// Which of the data in the files is read (all, or the attributes chosen).
    pub select: kf_io::Select,
    /// The attributes the files have, when they have been listed (see `Session::list_data`).
    pub available: Option<Vec<String>>,
    /// The listing is on its way.
    pub listing: bool,
    /// The choice being made in the panel: the names ticked.
    pub select_draft: Option<std::collections::BTreeSet<String>>,
    /// The part of the points or cells being chosen in the panel: a box, and how many in it.
    /// What was read before, while the files are read again with a new choice (nothing else is read meanwhile: the first
    /// frame read sets which points or cells the others take); put back if the reading fails.
    pub(in crate::session) select_before: Option<kf_io::Select>,
    pub part_draft: Option<(Option<[glam::Vec3; 2]>, kf_io::Thin)>,
    /// Loading it does not move the camera (a reload brought it).
    pub(in crate::session) keep_view: bool,
    /// Renderer object; `None` until the first frame has loaded.
    pub object: Option<u64>,
    pub load_error: Option<String>,
    pub failed: HashMap<usize, String>,
    /// Union of the bounds of all frames seen so far (exact after a scan).
    pub bounds_union: Bounds,
    /// Use `bounds_union` for camera fit and height coloring instead of the current frame.
    pub lock_range: bool,
    /// How its values are written.
    pub notation: Notation,
    pub scan: Scan,
    /// Names of the scalar attributes of the first frame.
    pub attr_names: Vec<String>,
    /// Union of each attribute's range over all frames seen so far.
    pub attr_ranges: HashMap<String, (f32, f32)>,
    pub color_by: ColorBy,
    /// User-chosen value range for scalar coloring; overrides auto and lock.
    pub manual_range: Option<[f32; 2]>,
    /// Make the automatic range symmetric about zero (-m .. m, m the larger magnitude).
    pub symmetric: bool,
    /// Attribute values of a static (single-frame) dataset; animated ones live in the frame cache.
    pub(in crate::session) static_attrs: Vec<Attribute>,
    pub(in crate::session) applied: Option<ColorBy>,
    /// A restored session's range is kept when its color source is applied for the first time.
    pub(in crate::session) keep_range: bool,
    pub(in crate::session) hist_cache: Option<(HistKey, Arc<Vec<u32>>)>,
    /// How many values a threshold keeps, with what it was worked out for.
    pub(in crate::session) kept_cache: Option<(KeptKey, (usize, usize))>,
    /// What is shown, when modifiers have cut it down (see [`ShownValues`]).
    pub(in crate::session) shown_set: Option<ShownValues>,
    /// The vertices of a static dataset, copied back from the GPU while clip planes or a coordinate colouring need them.
    pub(in crate::session) pos_cache: Option<Arc<Vec<Vec3>>>,
    /// One coordinate of the vertices as values, for the histogram of a threshold on it: of which frame, and them.
    pub(in crate::session) coordinate: Option<(Option<usize>, Arc<Attribute>)>,
    /// The calculator attributes the dataset currently has (those of its active calculator modifiers
    /// and its groups'), computed for every frame as it arrives; `sync_calcs` keeps this in line.
    pub calcs: Vec<Calc>,
    /// How many `calcs` a static dataset has already computed.
    pub(in crate::session) static_calc_done: usize,
    /// The displaced geometry on screen, if displace modifiers act.
    pub(in crate::session) displaced: Option<Displaced>,
    /// A static dataset's points as loaded (and its cells), kept while it is displaced.
    pub(in crate::session) rest: Option<Rest>,
    pub(in crate::session) glyph_key: Option<GlyphKey>,
    /// Normals of a static mesh, copied back from the GPU while arrows need them.
    pub(in crate::session) glyph_normals: Option<Arc<Vec<Vec3>>>,
    /// Positions of a static dataset, copied back from the GPU while arrows need them.
    pub(in crate::session) glyph_positions: Option<Arc<Vec<Vec3>>>,
    /// The cells of a static volume mesh, which clip planes cut through.
    pub(in crate::session) volume: Option<Arc<Volume>>,
    /// The same cells with the size of each cell as data (while a size modifier is on).
    pub(in crate::session) sized_volume: Option<Arc<Volume>>,
    /// The transform the sizes of `sized_volume` were measured with.
    pub(in crate::session) sized_model: glam::Mat4,
    /// What `sized_volume` was made for: sizes, quality, and the gradients (by modifier).
    pub(in crate::session) sized_key: Option<SizedKey>,
    /// The sizes and the quality of the cells of the last mesh measured, to use again for a frame with the same cells.
    pub(in crate::session) measure_cache: Option<MeasureCache>,
    /// The outer faces of the cells shown, to use again for a frame with the same cells.
    pub(in crate::session) outer_cache: Option<OuterCache>,
    /// Whether the surface (the connectivity, by the address of its list) is closed.
    pub(in crate::session) closed_cache: Option<(usize, bool)>,
    /// The data each gradient modifier made on the cells: its id and the names.
    pub(in crate::session) made: Vec<(u64, Vec<String>)>,
    /// The grid of the cells while the dataset is shown as a volume.
    pub(in crate::session) volume_view: Option<VolumeView>,
    /// What a size modifier found out, and for which frame.
    pub(in crate::session) size_report: Option<(u64, Arc<kf_core::SizeReport>)>,
    /// What an element quality modifier measured (and for which frame).
    pub(in crate::session) quality_report: Option<(u64, Arc<kf_core::QualityReport>)>,
    /// What an integral modifier worked out (or why not), for what it was worked out from.
    pub(in crate::session) integral: Option<(u64, Result<Arc<IntegralReport>, String>)>,
    /// The outer surface of the cells a threshold keeps. It replaces the loaded surface.
    pub(in crate::session) shell: Option<Derived>,
    /// The cross-section where clip planes cut the volume.
    pub(in crate::session) cap: Option<Derived>,
    /// The lines where slice planes cut the surface that is shown.
    pub(in crate::session) slice: Option<Derived>,
    /// The cut face of a slice through a volume mesh.
    pub(in crate::session) slice_cap: Option<Derived>,
    /// The points where a slice of a slice of a surface cuts.
    pub(in crate::session) slice_points: Option<Derived>,
    /// The surface of an iso-surface modifier.
    pub(in crate::session) iso: Vec<Derived>,
    /// The lines of a streamlines modifier, and what they were made from.
    pub(in crate::session) streams: Option<Derived>,
    /// The marks at the seeds of the streamlines.
    pub(in crate::session) stream_seeds: Option<Derived>,
    /// The grid that finds the cell of a point, kept from frame to frame while the mesh stays as it is (see `Locator::fits`).
    pub(in crate::session) stream_locator: Option<Arc<kf_core::streamline::Locator>>,
    /// How long the streamlines took the last time they were made.
    pub(in crate::session) stream_timing: Option<StreamTiming>,
    /// How long the iso-surfaces took the last time they were made.
    pub(in crate::session) iso_timing: Option<IsoTiming>,
    /// The lines of pathlines, and what they were made from: shown frame, frames, tracked particles, points.
    pub(in crate::session) paths: Option<Derived>,
    pub(in crate::session) paths_key: Option<(usize, usize, usize, usize)>,
    /// Streaklines: the state they are kept in, the lines made from it and the version of the state they were made from.
    pub(in crate::session) streak_run: Option<StreakRun>,
    pub(in crate::session) streak_lines: Option<Derived>,
    pub(in crate::session) streak_built: Option<u64>,
    /// What an outliers modifier found, and its search through the frames.
    pub(in crate::session) outliers: Option<OutlierState>,
    pub(in crate::session) outlier_search: Option<OutlierSearch>,
    /// Positions of the tracked particles by frame, which particles they are (count, points), the frames being
    /// read for them and the ones that cannot be used.
    pub(in crate::session) tracks: HashMap<usize, TrackFrame>,
    pub(in crate::session) tracks_key: Option<TrackKey>,
    pub(in crate::session) track_loading: HashSet<usize>,
    pub(in crate::session) track_failed: HashSet<usize>,
    /// Where the dataset sits in the world: its transform modifiers (and its groups') multiplied.
    pub model: Mat4,
    /// Positions of a static mesh, copied back from the GPU while a slice needs them.
    pub(in crate::session) slice_positions: Option<Arc<Vec<Vec3>>>,
    pub(in crate::session) topology: Option<Arc<Topology>>,
    pub(in crate::session) cache: HashMap<usize, Cached>,
    pub(in crate::session) loading: HashSet<usize>,
    pub(in crate::session) shown: Option<usize>,
    /// Vertex/point count of the frame currently shown.
    pub shown_count: usize,
    /// Whether a frame with real extent has been shown (the camera is re-fit once, when that happens).
    pub(in crate::session) has_extent: bool,
    pub(in crate::session) cancel: Arc<AtomicBool>,
}

impl Dataset {
    /// A dataset of these files with nothing loaded yet.
    pub(in crate::session) fn blank(id: u64, g: FileGroup) -> Self {
        Self {
            id,
            group: None,
            modifiers: vec![],
            default_name: g.name.clone(),
            name: g.name,
            info: "loading…".into(),
            frames: g.frames,
            stamps: HashMap::new(),
            select: kf_io::Select::all(),
            available: None,
            listing: false,
            select_draft: None,
            part_draft: None,
            select_before: None,
            keep_view: false,
            object: None,
            load_error: None,
            failed: HashMap::new(),
            bounds_union: Bounds::EMPTY,
            lock_range: false,
            notation: Notation::Auto,
            scan: Scan::Idle,
            attr_names: vec![],
            attr_ranges: HashMap::new(),
            color_by: ColorBy::Solid,
            manual_range: None,
            symmetric: false,
            static_attrs: vec![],
            applied: None,
            keep_range: false,
            hist_cache: None,
            kept_cache: None,
            sized_volume: None,
            sized_model: glam::Mat4::IDENTITY,
            sized_key: None,
            measure_cache: None,
            outer_cache: None,
            closed_cache: None,
            made: vec![],
            volume_view: None,
            size_report: None,
            quality_report: None,
            integral: None,
            shown_set: None,
            pos_cache: None,
            coordinate: None,
            calcs: vec![],
            static_calc_done: 0,
            displaced: None,
            rest: None,
            glyph_key: None,
            glyph_normals: None,
            glyph_positions: None,
            volume: None,
            shell: None,
            slice: None,
            slice_cap: None,
            slice_points: None,
            iso: vec![],
            streams: None,
            stream_seeds: None,
            stream_locator: None,
            stream_timing: None,
            iso_timing: None,
            paths: None,
            paths_key: None,
            streak_run: None,
            streak_lines: None,
            streak_built: None,
            outliers: None,
            outlier_search: None,
            tracks: HashMap::new(),
            tracks_key: None,
            track_loading: HashSet::new(),
            track_failed: HashSet::new(),
            model: Mat4::IDENTITY,
            slice_positions: None,
            cap: None,
            topology: None,
            cache: HashMap::new(),
            loading: HashSet::new(),
            shown: None,
            shown_count: 0,
            has_extent: false,
            cancel: Arc::new(AtomicBool::new(false)),
        }
    }

    /// The renderer object that shows the dataset: the surface of the kept cells of a volume mesh, else the loaded one.
    /// Whether the cells of a volume mesh are all tetrahedra (`None` if it has no cells).
    /// The cells to cut: with their sizes as data when a size modifier is on.
    pub(in crate::session) fn active_volume(&self) -> Option<Arc<Volume>> {
        self.sized_volume.clone().or_else(|| self.volume.clone())
    }

    /// What a size modifier measured (if it is on and has run), of the data as it is shown (transformed).
    pub fn size_report(&self) -> Option<Arc<kf_core::SizeReport>> {
        self.size_report.as_ref().map(|(_, r)| r.clone())
    }

    /// What an element quality modifier measured, if it is on and has run.
    pub fn quality_report(&self) -> Option<Arc<kf_core::QualityReport>> {
        self.quality_report.as_ref().map(|(_, r)| r.clone())
    }

    /// What an integral modifier found, or why it could not, if it is on and has run.
    pub fn integral_report(&self) -> Option<Result<Arc<IntegralReport>, String>> {
        self.integral.as_ref().map(|(_, r)| r.clone())
    }

    /// The per-cell values that modifiers add to what the files hold: sizes, quality, gradients (empty when there are none).
    pub fn size_attr_names(&self) -> Vec<String> {
        self.sized_volume.as_ref().map(|v| v.cell_attrs.iter().map(|a| a.name.clone()).filter(|n| !self.in_files(n)).collect()).unwrap_or_default()
    }

    /// Whether the cells of the volume mesh as loaded have data of this name.
    fn in_files(&self, name: &str) -> bool {
        self.volume.as_ref().is_some_and(|v| v.cell_attrs.iter().any(|a| a.name == name))
    }

    /// The names of the data the gradient modifier `id` made.
    pub fn made_by(&self, id: u64) -> Vec<String> {
        self.made.iter().find(|m| m.0 == id).map(|m| m.1.clone()).unwrap_or_default()
    }

    /// The positions of the frame of a sequence on screen, as drawn.
    pub(in crate::session) fn frame_positions(&self) -> Option<&Vec<Vec3>> {
        match &self.displaced {
            Some(x) => Some(&x.positions),
            None => self.shown.and_then(|s| self.cache.get(&s)).map(|c| &c.data.positions),
        }
    }

    /// Forget everything worked out from where the points are: it is made again from where they are now.
    pub(in crate::session) fn forget_geometry(&mut self, renderer: &mut Renderer) {
        for c in [
            self.shell.take(),
            self.cap.take(),
            self.slice.take(),
            self.slice_cap.take(),
            self.slice_points.take(),
            self.streams.take(),
            self.stream_seeds.take(),
        ]
        .into_iter()
        .flatten()
        .chain(self.iso.drain(..))
        {
            if let Some(o) = c.object {
                renderer.remove(o);
            }
        }
        if let Some(key) = self.glyph_key.take() {
            for (o, _) in key.5 {
                renderer.clear_glyphs(o);
            }
        }
        (self.glyph_positions, self.glyph_normals, self.pos_cache, self.slice_positions) = (None, None, None, None);
        (self.shown_set, self.size_report, self.sized_volume, self.outliers, self.hist_cache) = (None, None, None, None, None);
        self.kept_cache = None;
        self.quality_report = None;
        self.integral = None;
        self.coordinate = None;
        self.volume_view = None;
    }

    pub fn volume_is_tetrahedral(&self) -> Option<bool> {
        self.volume.as_ref().map(|v| v.is_tetrahedral())
    }

    pub fn shown(&self) -> Option<u64> {
        self.shell.as_ref().map_or(self.object, |s| s.object)
    }

    pub fn is_animated(&self) -> bool {
        self.frames.len() > 1
    }
    pub fn shown_frame(&self) -> Option<usize> {
        self.shown
    }

    /// Index of the frame displayed at time `t`: the latest frame numbered <= t.
    pub fn target_frame(&self, t: i64) -> usize {
        if !self.is_animated() {
            return 0;
        }
        self.frames.partition_point(|f| f.number <= t).saturating_sub(1)
    }

    #[cfg(test)]
    pub fn modifier_tree(&self) -> Vec<(usize, usize)> {
        modifier_tree(&self.modifiers)
    }

    #[cfg(test)]
    pub fn is_below(&self, id: u64, ancestor: u64) -> bool {
        modifiers_below(&self.modifiers, id, ancestor)
    }

    #[cfg(test)]
    pub fn modifier_active(&self, id: u64) -> bool {
        modifiers_active(&self.modifiers, id)
    }

    /// The dataset's attributes with their value ranges (over the whole sequence when known).
    /// A calculation that never produced anything was removed: just keep the progress counters right.
    pub(in crate::session) fn forget_calc_progress(&mut self, i: usize) {
        if i < self.static_calc_done {
            self.static_calc_done -= 1;
        }
        for f in self.cache.values_mut() {
            if i < f.calcs_done {
                f.calcs_done -= 1;
            }
        }
    }

    /// Remove calculator attribute number `i` again, from every frame.
    pub fn remove_calc(&mut self, i: usize) {
        if i >= self.calcs.len() {
            return;
        }
        let c = self.calcs.remove(i);
        if !c.produced {
            return self.forget_calc_progress(i);
        }
        self.attr_names.retain(|n| *n != c.name);
        self.attr_ranges.remove(&c.name);
        self.static_attrs.retain(|a| a.name != c.name);
        if i < self.static_calc_done {
            self.static_calc_done -= 1;
        }
        for f in self.cache.values_mut() {
            f.data.attrs.retain(|a| a.name != c.name);
            if i < f.calcs_done {
                f.calcs_done -= 1;
            }
        }
        if self.color_by == ColorBy::Attribute(c.name.clone()) {
            self.color_by = ColorBy::Solid;
        }
    }

    pub fn attribute_ranges(&self) -> Vec<(String, (f32, f32))> {
        let mut out: Vec<(String, (f32, f32))> = self
            .attr_names
            .iter()
            .filter_map(|n| self.attr_ranges.get(n).copied().or_else(|| self.shown_attr(n).map(|a| a.range)).map(|r| (n.clone(), r)))
            .collect();
        if let Some(v) = &self.sized_volume {
            out.extend(v.cell_attrs.iter().filter(|a| !self.in_files(&a.name)).map(|a| (a.name.clone(), a.range)));
        }
        // The coordinates of the vertices can be filtered by too (a threshold on "x" works like a clip plane),
        // unless the file has an attribute of that name.
        let b = self.bounds_union;
        if self.object.is_some() && b.min.is_finite() && b.max.is_finite() {
            for (k, name) in COORDINATES.iter().enumerate() {
                if !out.iter().any(|(n, _)| n == name) {
                    out.push((name.to_string(), (b.min[k], b.max[k])));
                }
            }
        }
        out
    }

    /// Histogram of the attribute's current values over `axis` ([`crate::hist::BINS`] bins), kept
    /// until the values or the axis change. `None` if the attribute has no values right now.
    pub fn histogram(&mut self, name: &str, axis: [f32; 2], log: bool, shown_only: bool) -> Option<Arc<Vec<u32>>> {
        // Of what is shown (after clips, thresholds and slices) when asked to and the colouring is by this attribute.
        let set = self.shown_set.as_ref().filter(|_| shown_only && self.color_by == ColorBy::Attribute(name.to_string()));
        let key = (name.to_string(), self.shown, [axis[0].to_bits(), axis[1].to_bits()], log, set.map_or(0, |s| s.key));
        if let Some((k, h)) = &self.hist_cache
            && *k == key
        {
            return Some(h.clone());
        }
        let counts = Arc::new(match set {
            Some(s) => crate::hist::bin_values(&s.values, axis, log, crate::hist::BINS),
            None => crate::hist::bin_values(&self.any_attr(name)?.values, axis, log, crate::hist::BINS),
        });
        self.hist_cache = Some((key, counts.clone()));
        Some(counts)
    }

    /// How many of the attribute's values a threshold keeps, of how many there are, and what they are values of (points,
    /// vertices or cells). `None` if the attribute has no values right now.
    pub fn kept_by(&mut self, name: &str, lo: f32, hi: f32, invert: bool) -> Option<(usize, usize, &'static str)> {
        let what = if self.is_points() {
            "points"
        } else if self.in_files(name) || self.size_attr_names().iter().any(|n| n == name) {
            "cells"
        } else {
            "vertices"
        };
        let key: KeptKey = (name.to_string(), self.shown, lo.to_bits(), hi.to_bits(), invert);
        if let Some((k, (kept, total))) = &self.kept_cache
            && *k == key
        {
            return Some((*kept, *total, what));
        }
        let values = &self.any_attr(name)?.values;
        let total = values.len();
        let kept = values.iter().filter(|v| (**v >= lo && **v <= hi) != invert && !v.is_nan()).count();
        self.kept_cache = Some((key, (kept, total)));
        Some((kept, total, what))
    }

    /// The frame where the paths of pathlines break: the nearest one at or before the shown frame that has another
    /// number of points than the shown one, as its number.
    pub fn paths_break(&self) -> Option<i64> {
        self.track_failed.iter().max().and_then(|i| self.frames.get(*i)).map(|f| f.number)
    }

    /// The histogram of a threshold: of all the attribute's values over `range`, its whole range. With
    /// `log` (and something above zero) the bins and the axis run logarithmically from the smallest value
    /// above zero.
    pub(in crate::session) fn attr_histogram(&mut self, name: &str, range: [f32; 2], log: bool) -> Option<ThresholdHistogram> {
        let (smallest, below) = if log { crate::hist::positive_part(&self.any_attr(name)?.values) } else { (None, 0) };
        let log = log && range[1] > 0.0;
        // Nothing above zero in this frame: six decades below the sequence's highest.
        let axis = if log { [smallest.unwrap_or(range[1] * 1e-6).max(range[0]).min(range[1]), range[1]] } else { range };
        let counts = self.histogram(name, axis, log, false)?;
        Some(ThresholdHistogram { counts, axis, log, below: if log { below } else { 0 }, kept: None })
    }

    /// The values of what the dataset's colouring shows right now: the cut face of a slice or clip, the
    /// surface of kept cells, or the loaded surface with what clip planes and the threshold removed (judged
    /// by the vertices). `None` if nothing is coloured by a range, or the values are not known. `positions`
    /// are the loaded vertices (needed to judge clip planes and to colour by a coordinate).
    pub(in crate::session) fn collect_shown(&self, renderer: &Renderer, positions: Option<&[Vec3]>) -> Option<Vec<f32>> {
        let parent = self.object?;
        let derived = |c: &Option<Derived>, name: &str| c.as_ref().and_then(|c| c.attrs.iter().find(|a| a.name == name).map(|a| a.values.clone()));
        let name = match &self.color_by {
            ColorBy::Attribute(n) => Some(n.as_str()),
            ColorBy::Coordinate(_) => None,
            _ => return None,
        };
        // A slice shows only its cut face.
        if self.slice.is_some() || self.slice_cap.is_some() {
            return name.and_then(|n| derived(&self.slice_cap, n));
        }
        let mut out = vec![];
        if self.shell.is_some() {
            // The surface of kept cells stands in for the loaded one.
            out.extend(derived(&self.shell, name?)?);
        } else {
            let obj = renderer.object(parent)?;
            let values: &[f32] = match (name, &self.color_by) {
                (Some(n), _) => &self.shown_attr(n)?.values,
                _ => &[],
            };
            let axis = if let ColorBy::Coordinate(a) = &self.color_by { Some(*a as usize) } else { None };
            let invert = obj.threshold_invert;
            let filter = obj.active_filter.as_deref().zip(obj.threshold).and_then(|(f, t)| self.shown_attr(f).map(|a| (&a.values, t)));
            let count = if axis.is_some() { positions?.len() } else { values.len() };
            #[allow(clippy::needless_range_loop)]
            for i in 0..count {
                if let Some(p) = positions.and_then(|p| p.get(i)) {
                    let w = self.model.transform_point3(*p);
                    if obj.clip_planes.iter().any(|c| c[0] * w.x + c[1] * w.y + c[2] * w.z + c[3] < 0.0) {
                        continue;
                    }
                }
                if filter.is_some_and(|(f, t)| f.get(i).is_some_and(|v| kf_core::filtered_out(*v, t[0], t[1], invert))) {
                    continue;
                }
                out.push(match axis {
                    Some(a) => self.model.transform_point3(positions?[i])[a],
                    None => values[i],
                });
            }
        }
        if let Some(n) = name
            && let Some(v) = derived(&self.cap, n)
        {
            out.extend(v);
        }
        Some(out)
    }

    /// The lowest and highest value of what is shown, if modifiers have cut it down.
    pub fn shown_range(&self) -> Option<[f32; 2]> {
        self.shown_set.as_ref().map(|s| s.range)
    }

    pub fn shown_attr(&self, name: &str) -> Option<&Attribute> {
        if self.is_animated() {
            self.shown.and_then(|s| self.cache.get(&s)).and_then(|c| c.data.attrs.iter().find(|a| a.name == name))
        } else {
            self.static_attrs.iter().find(|a| a.name == name)
        }
    }

    /// The attribute of that name: a shown one, one of the per-cell values of a size modifier, or the
    /// coordinate that [`Session::threshold_histogram`] last made values of.
    pub fn any_attr(&self, name: &str) -> Option<&Attribute> {
        self.shown_attr(name)
            .or_else(|| self.sized_volume.as_ref()?.cell_attrs.iter().find(|a| a.name == name && !self.in_files(name)))
            .or_else(|| self.coordinate.as_ref().map(|c| &*c.1).filter(|a| a.name == name))
    }

    pub(in crate::session) fn note_ranges<'a>(&mut self, attrs: impl IntoIterator<Item = &'a Attribute>) {
        for a in attrs {
            self.union_range(&a.name, a.range);
        }
    }

    pub(in crate::session) fn union_range(&mut self, name: &str, r: (f32, f32)) {
        let e = self.attr_ranges.entry(name.to_string()).or_insert(r);
        *e = (e.0.min(r.0), e.1.max(r.1));
    }

    pub fn is_points(&self) -> bool {
        self.topology.as_ref().is_some_and(|t| t.indices.is_none())
    }

    /// Bytes of CPU memory this dataset keeps: the cached frames of a sequence, or the attribute
    /// values a static dataset holds on to so it can be recolored.
    pub fn cpu_bytes(&self) -> usize {
        kf_core::total_byte_size(self.cache.values().map(|c| &c.data))
            + self.static_attrs.iter().map(|a| a.values.len() * 4).sum::<usize>()
            + self.volume_view.as_ref().and_then(|v| v.grid.as_ref()).map_or(0, |g| g.values.len() * 4)
    }

    /// Bytes one frame holds of the attribute `name` (those it has that the files had), if it is loaded.
    pub fn attr_bytes(&self, name: &str) -> Option<usize> {
        let find = |attrs: &[kf_core::Attribute]| attrs.iter().find(|a| a.name == name).map(|a| a.values.len() * 4);
        find(&self.static_attrs).or_else(|| self.cache.values().find_map(|c| find(&c.data.attrs)))
    }

    /// Number of frames of a sequence currently held in the cache.
    pub fn cached_frame_count(&self) -> usize {
        self.cache.len()
    }

    pub(in crate::session) fn animated_ready(&self) -> bool {
        self.is_animated() && self.object.is_some() && self.topology.is_some() && self.select_before.is_none()
    }
}

pub(in crate::session) fn has_extent(b: &Bounds) -> bool {
    !b.is_empty() && b.radius() > 1e-9
}
