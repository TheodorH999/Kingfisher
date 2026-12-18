//! How data looks: coloring, the color bar, histograms and copying display settings.
use super::*;

/// How a dataset is displayed, copied to put it on others.
pub struct CopiedDisplay {
    pub(in crate::session) from_points: bool,
    pub(in crate::session) color_by: ColorBy,
    pub(in crate::session) manual_range: Option<[f32; 2]>,
    pub(in crate::session) symmetric: bool,
    pub(in crate::session) notation: Notation,
    pub(in crate::session) lock_range: bool,
    pub(in crate::session) style: SavedStyle,
}

/// How a dataset's values are written on its color bar, ranges and plot.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Notation {
    /// Decimals, and scientific notation for very large and very small values.
    #[default]
    Auto,
    Scientific,
    Decimal,
}

impl Notation {
    pub const ALL: [Notation; 3] = [Notation::Auto, Notation::Scientific, Notation::Decimal];

    pub fn name(self) -> &'static str {
        match self {
            Notation::Auto => "Auto",
            Notation::Scientific => "Scientific",
            Notation::Decimal => "Decimal",
        }
    }

    /// A value for a label: a few digits.
    pub fn short(self, v: f32) -> String {
        match self {
            Notation::Auto => crate::fmt_value(v),
            _ if v == 0.0 => "0".into(),
            _ if !v.is_finite() => v.to_string(),
            Notation::Scientific => format!("{v:.3e}"),
            Notation::Decimal => {
                // Four decimals, more for a value so small that they would show nothing of it.
                let digits = (3 - v.abs().log10().floor() as i32).clamp(4, 45) as usize;
                format!("{v:.digits$}").trim_end_matches('0').trim_end_matches('.').to_string()
            }
        }
    }

    /// A value to read exactly.
    pub fn exact(self, v: f32) -> String {
        match self {
            Notation::Scientific if v != 0.0 && v.is_finite() => format!("{v:.6e}"),
            Notation::Decimal if v != 0.0 && v.is_finite() && v.abs() < 1e-3 => format!("{v:.*}", (5 - v.abs().log10().floor() as i32).clamp(0, 45) as usize),
            Notation::Decimal if v.is_finite() && v.abs() >= 1e6 => format!("{v:.0}"),
            _ => crate::probe::exact(v),
        }
    }
}

/// What a cached histogram was made from: attribute, shown frame, axis (as bits) and log flag.
pub(in crate::session) type HistKey = (String, Option<usize>, [u32; 2], bool, u64);
pub(in crate::session) type KeptKey = (String, Option<usize>, u32, u32, bool);

pub struct ThresholdHistogram {
    pub counts: Arc<Vec<u32>>,
    pub axis: [f32; 2],
    pub log: bool,
    /// Values a log axis leaves out, being at or below zero.
    pub below: usize,
    /// How many values the threshold keeps, of how many, and what they are (filled in by the caller).
    pub kept: Option<(usize, usize, &'static str)>,
}

/// The values of what the colouring shows after the modifiers (clips, thresholds, slices) acted: the
/// colour range, the histogram and the data range follow them.
pub struct ShownValues {
    pub(in crate::session) key: u64,
    pub values: Arc<Vec<f32>>,
    pub range: [f32; 2],
}

pub struct Colorbar {
    pub title: String,
    /// The colours of the bar from the lowest value to the highest, already reversed if the map is.
    pub ramp: Vec<[u8; 3]>,
    pub lo: f32,
    pub hi: f32,
    /// Values run logarithmically along the bar.
    pub log: bool,
    pub notation: Notation,
}

/// The range centred on zero that covers `r`: (-m, m) with m the larger magnitude.
pub fn symmetric_range(r: [f32; 2]) -> [f32; 2] {
    let m = r[0].abs().max(r[1].abs());
    [-m, m]
}

/// Apply the dataset's color source to its renderer object and keep the scalar range current.
pub(in crate::session) fn sync_color(renderer: &mut Renderer, queue: &wgpu::Queue, obj: u64, d: &mut Dataset) {
    let Some(o) = renderer.object(obj) else { return };
    // File colors disappear when the point count changes between frames.
    if d.color_by == ColorBy::FileColors && !o.has_colors {
        d.color_by = ColorBy::Solid;
        d.applied = None;
    }
    if d.applied.as_ref() != Some(&d.color_by) {
        // A range typed for one quantity makes no sense for another.
        if !d.keep_range {
            d.manual_range = None;
        }
        let ok = match &d.color_by {
            ColorBy::Attribute(n) => match d.shown_attr(n) {
                Some(a) if renderer.set_scalar(queue, obj, n, &a.values) => {
                    if let Some(o) = renderer.object_mut(obj) {
                        o.style.color_mode = ColorMode::Scalar;
                    }
                    true
                }
                // Data of the cells that only the surface made from them has (see `sync_volume`).
                None if d.size_attr_names().contains(n) => {
                    if let Some(o) = renderer.object_mut(obj) {
                        o.style.color_mode = ColorMode::Scalar;
                    }
                    true
                }
                _ => false,
            },
            other => {
                if let Some(o) = renderer.object_mut(obj) {
                    o.style.color_mode = match other {
                        ColorBy::FileColors => ColorMode::PerPoint,
                        ColorBy::Coordinate(axis) => {
                            o.style.axis = *axis;
                            ColorMode::Coordinate
                        }
                        _ => ColorMode::Solid,
                    };
                }
                true
            }
        };
        if ok {
            d.applied = Some(d.color_by.clone());
            d.keep_range = false;
        }
    }
    // Value range mapped onto the colormap: manual > whole sequence (if locked) > current frame.
    let natural = match &d.color_by {
        ColorBy::Attribute(n) => {
            let locked = if d.lock_range { d.attr_ranges.get(n).map(|r| [r.0, r.1]) } else { None };
            locked.or_else(|| d.shown_range()).or_else(|| d.shown_attr(n).map(|a| [a.range.0, a.range.1]))
        }
        // The object's bounds already follow the lock setting.
        ColorBy::Coordinate(_) if d.shown_range().is_some() => d.shown_range(),
        ColorBy::Coordinate(axis) => renderer.object(obj).and_then(|o| {
            let b = o.display_bounds();
            let r = [b.min[*axis as usize], b.max[*axis as usize]];
            (r[0].is_finite() && r[1].is_finite()).then_some(r)
        }),
        _ => None,
    };
    let natural = natural.map(|r| if d.symmetric { symmetric_range(r) } else { r });
    if matches!(d.color_by, ColorBy::Attribute(_) | ColorBy::Coordinate(_))
        && let (Some(r), Some(o)) = (d.manual_range.or(natural), renderer.object_mut(obj))
    {
        // Keep the range non-degenerate so the shader never divides by zero.
        o.style.scalar_range = if r[1] > r[0] { r } else { [r[0], r[0] + 1e-6] };
    }
}

/// Keep [`ShownValues`] in step with what the modifiers leave on screen.
pub(in crate::session) fn sync_shown(renderer: &Renderer, device: &wgpu::Device, queue: &wgpu::Queue, d: &mut Dataset) -> bool {
    let Some(parent) = d.object else { return false };
    let Some(o) = renderer.object(parent) else { return false };
    let coordinate = matches!(d.color_by, ColorBy::Coordinate(_));
    // A volume rendering shows the inside: its values are those of the grid, not of the surface.
    if matches!(d.color_by, ColorBy::Attribute(_))
        && let Some(view) = &d.volume_view
        && let Some(grid) = &view.grid
        && let Some((lo, hi)) = grid.range
    {
        // (Apart from the hashes below by the top bit.)
        let key = view.stamp | 1 << 63;
        if d.shown_set.as_ref().is_some_and(|s| s.key == key) {
            return false;
        }
        // Every few samples are enough for the histogram.
        let stride = grid.values.len().div_ceil(1 << 21).max(1);
        let values: Vec<f32> = grid.values.iter().step_by(stride).copied().filter(|v| v.is_finite()).collect();
        d.shown_set = Some(ShownValues { key, range: [lo, hi], values: Arc::new(values) });
        return true;
    }
    let modified = d.slice.is_some() || d.shell.is_some() || d.cap.is_some() || !o.clip_planes.is_empty() || o.active_filter.is_some();
    if !(matches!(d.color_by, ColorBy::Attribute(_)) || coordinate) || !modified {
        d.pos_cache = None;
        return d.shown_set.take().is_some();
    }
    // Everything the answer depends on.
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    format!(
        "{:?}|{:?}|{:?}|{:?}|{:?}|{:?}|{:?}|{:?}|{:?}|{:?}",
        d.shown,
        d.color_by,
        o.clip_planes,
        o.active_filter,
        o.threshold,
        o.threshold_invert,
        d.model,
        d.shell.as_ref().map(|c| (&c.key, c.object)),
        d.cap.as_ref().map(|c| (&c.key, c.object)),
        (d.slice.as_ref().map(|c| &c.key), d.slice_cap.as_ref().map(|c| &c.key)),
    )
    .hash(&mut h);
    let key = h.finish();
    if d.shown_set.as_ref().is_some_and(|s| s.key == key) {
        return false;
    }
    // The loaded vertices are only needed to judge clip planes and coordinates of the loaded surface.
    let needs_positions = d.slice.is_none() && d.slice_cap.is_none() && d.shell.is_none() && (!o.clip_planes.is_empty() || coordinate);
    let values = if needs_positions && !d.is_animated() {
        if d.pos_cache.is_none() {
            d.pos_cache = renderer.read_positions(device, queue, parent).map(Arc::new);
        }
        let pos = d.pos_cache.clone();
        d.collect_shown(renderer, pos.as_deref().map(|v| v.as_slice()))
    } else if needs_positions {
        d.collect_shown(renderer, d.frame_positions().map(|v| v.as_slice()))
    } else {
        d.pos_cache = None;
        d.collect_shown(renderer, None)
    };
    d.shown_set = values.and_then(|v| {
        let (mut lo, mut hi) = (f32::INFINITY, f32::NEG_INFINITY);
        for &x in v.iter().filter(|x| x.is_finite()) {
            lo = lo.min(x);
            hi = hi.max(x);
        }
        (lo <= hi).then(|| ShownValues { key, range: [lo, hi], values: Arc::new(v) })
    });
    true
}

impl Session {
    /// Remember how `ds` is displayed, to put it on other datasets.
    pub fn copy_display(&mut self, ds: u64) {
        let customs: Vec<(Colormap, String)> = self.renderer.custom_colormaps().into_iter().map(|(c, _, src)| (c, src.to_string())).collect();
        let Some(d) = self.datasets.iter().find(|d| d.id == ds) else { return };
        let Some(o) = d.object.and_then(|o| self.renderer.object(o)) else { return };
        self.copied_display = Some(CopiedDisplay {
            from_points: o.is_points,
            color_by: d.color_by.clone(),
            manual_range: d.manual_range,
            symmetric: d.symmetric,
            notation: d.notation,
            lock_range: d.lock_range,
            style: SavedStyle::of(&o.style, &customs),
        });
        self.status = format!("Copied the display settings of {}", self.owner_name(ModOwner::Dataset(ds)));
    }

    /// Put the copied display settings on `ds`. What does not fit it is left as it is: the coloring if it has no
    /// such data, and between a point cloud and a mesh everything that only one of the two has. Whether it is
    /// shown stays too.
    pub fn paste_display(&mut self, ds: u64) {
        let name = self.owner_name(ModOwner::Dataset(ds));
        let customs: Vec<(Colormap, String)> = self.renderer.custom_colormaps().into_iter().map(|(c, _, src)| (c, src.to_string())).collect();
        let Some(copied) = &self.copied_display else { return };
        let Some(d) = self.datasets.iter_mut().find(|d| d.id == ds) else { return };
        let Some(o) = d.object.and_then(|o| self.renderer.object_mut(o)) else { return };
        let fits = match &copied.color_by {
            ColorBy::Attribute(n) => d.attr_names.contains(n) || d.size_attr_names().contains(n),
            ColorBy::FileColors => o.has_colors,
            ColorBy::Solid | ColorBy::Coordinate(_) => true,
        };
        let before = o.style.clone();
        copied.style.apply(&mut o.style, &customs);
        let s = &mut o.style;
        if s.representation == kf_render::Representation::Volume && !d.has_cells() {
            s.representation = before.representation;
        }
        s.visible = before.visible;
        // What only one kind has was never chosen on the other.
        if copied.from_points != o.is_points {
            (s.point_size, s.point_world, s.point_world_size, s.point_look) =
                (before.point_size, before.point_world, before.point_world_size, before.point_look);
            (s.flat_shading, s.edge_color, s.representation, s.feature_angle, s.boundary_edges) =
                (before.flat_shading, before.edge_color, before.representation, before.feature_angle, before.boundary_edges);
        }
        (d.symmetric, d.notation, d.lock_range) = (copied.symmetric, copied.notation, copied.lock_range);
        if fits {
            d.color_by = copied.color_by.clone();
            d.manual_range = copied.manual_range;
            d.keep_range = d.manual_range.is_some();
            d.applied = None; // sync_color puts it on the object
            self.status = format!("Pasted the display settings on {name}");
        } else {
            let missing = match &copied.color_by {
                ColorBy::Attribute(n) => format!("no '{n}'"),
                _ => "no file colors".into(),
            };
            self.status = format!("Pasted the display settings on {name}, except the coloring: it has {missing}");
        }
    }

    /// The histogram the threshold of `ds` on `name` shows over `range`, see [`Dataset::attr_histogram`]. A
    /// coordinate is read from where the vertices are.
    pub fn threshold_histogram(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        ds: u64,
        name: &str,
        range: [f32; 2],
        log: bool,
    ) -> Option<ThresholdHistogram> {
        let i = self.datasets.iter().position(|d| d.id == ds)?;
        let d = &self.datasets[i];
        let axis = COORDINATES.iter().position(|c| *c == name).filter(|_| d.shown_attr(name).is_none());
        if let Some(k) = axis
            && !d.coordinate.as_ref().is_some_and(|(frame, a)| *frame == d.shown && a.name == name)
        {
            let values: Vec<f32> = self.particle_positions(device, queue, d)?.iter().map(|p| p[k]).collect();
            let frame = d.shown;
            self.datasets[i].coordinate = Some((frame, Arc::new(Attribute::new(name.to_string(), values))));
        }
        self.datasets[i].attr_histogram(name, range, log)
    }

    /// The colours a style's colormap runs through, lowest value first.
    pub(in crate::session) fn ramp(&self, style: &kf_render::ObjectStyle) -> Vec<[u8; 3]> {
        const N: usize = 64;
        (0..=N)
            .map(|k| {
                let t = k as f32 / N as f32;
                self.renderer.colormap_sample(style.colormap, if style.reverse_map { 1.0 - t } else { t })
            })
            .collect()
    }

    /// Make a colormap from a text file available for colouring (see `kf_render::parse_colormap`).
    pub fn load_colormap(&mut self, queue: &wgpu::Queue, path: &Path) -> Result<Colormap, String> {
        let text = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
        let lut = kf_render::parse_colormap(&text)?;
        let name = path.file_stem().map_or("Custom".into(), |s| s.to_string_lossy().into_owned());
        self.renderer.add_custom_colormap(queue, &name, &path.to_string_lossy(), lut)
    }

    /// Put every display choice back to its default: how the scene is drawn, and for every dataset its look, what it
    /// is colored by, the range, and how numbers are written. (The data, the modifiers and the colormaps are not touched.)
    pub fn reset_display(&mut self) {
        self.renderer.reset_view_settings();
        for d in &mut self.datasets {
            d.notation = Notation::Auto;
            d.manual_range = None;
            d.symmetric = false;
            let Some(o) = d.object.and_then(|o| self.renderer.object(o)) else { continue };
            d.color_by = match (o.is_points, o.has_colors) {
                (false, _) => ColorBy::Solid,
                (true, true) => ColorBy::FileColors,
                (true, false) => ColorBy::Coordinate(Axis::Z),
            };
        }
    }

    /// Forget a colormap loaded from a file; what was colored by it goes back to Turbo.
    pub fn forget_colormap(&mut self, cm: Colormap) -> bool {
        if !self.renderer.remove_custom_colormap(cm) {
            return false;
        }
        for d in &self.datasets {
            if let Some(o) = d.object.and_then(|o| self.renderer.object_mut(o))
                && o.style.colormap == cm
            {
                o.style.colormap = Colormap::Turbo;
            }
        }
        true
    }

    /// What the colorbar for dataset `ds` should show, if it is colored by a colormap.
    pub fn colorbar(&self, ds: u64) -> Option<Colorbar> {
        let d = self.datasets.iter().find(|d| d.id == ds)?;
        let o = self.renderer.object(d.object?)?;
        if !o.wanted() {
            return None;
        }
        match (o.style.color_mode, &d.color_by) {
            (ColorMode::Scalar, ColorBy::Attribute(n)) => Some(Colorbar {
                title: n.clone(),
                ramp: self.ramp(&o.style),
                lo: o.style.scalar_range[0],
                hi: o.style.scalar_range[1],
                log: o.style.is_log(),
                notation: d.notation,
            }),
            (ColorMode::Coordinate, _) => {
                let b = o.display_bounds();
                (!b.is_empty()).then(|| Colorbar {
                    title: format!("{} coordinate", o.style.axis.name()),
                    ramp: self.ramp(&o.style),
                    lo: o.style.scalar_range[0],
                    hi: o.style.scalar_range[1],
                    log: o.style.is_log(),
                    notation: d.notation,
                })
            }
            _ => None,
        }
    }
}
