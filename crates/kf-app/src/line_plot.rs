//! Plot over line: fields sampled at evenly spaced places along a ruler, drawn against the distance from its start and
//! set against a reference table (an experiment, another code's result). The session reads the values; this keeps what
//! was read, reads the reference, and draws and writes the curves.
use crate::plot::{Line, ticks, value_range};
use crate::session::Notation;
use eframe::egui::{self, Color32, Pos2, Rect, Sense, Stroke, pos2, vec2};
use glam::Vec3;
use kf_core::compare::Method;
use kf_core::locate::Locator;
use std::collections::HashMap;
use std::sync::Arc;

/// The colors the curves take in turn.
pub const COLORS: [Color32; 8] = [
    Color32::from_rgb(110, 170, 240),
    Color32::from_rgb(240, 130, 90),
    Color32::from_rgb(120, 210, 130),
    Color32::from_rgb(225, 200, 90),
    Color32::from_rgb(190, 140, 240),
    Color32::from_rgb(90, 210, 200),
    Color32::from_rgb(240, 120, 170),
    Color32::from_rgb(180, 180, 180),
];

/// What is sampled, and how.
#[derive(Clone, Debug, PartialEq)]
pub struct Spec {
    /// How many places, the ends included.
    pub count: usize,
    /// Which datasets, by id, and which of their attributes.
    pub datasets: Vec<u64>,
    pub attributes: Vec<String>,
    /// How the values of point clouds and surfaces are brought to the places (a volume mesh is read where it is).
    pub method: Method,
    /// How far from a place a particle or a surface counts, in times their spacing.
    pub reach: f32,
}

impl Default for Spec {
    fn default() -> Self {
        Self { count: 200, datasets: vec![], attributes: vec![], method: Method::Average, reach: 1.5 }
    }
}

/// One curve: an attribute of a dataset along the line (NaN where the line is outside the data).
#[derive(Clone, Debug)]
pub struct Curve {
    pub dataset: String,
    pub attribute: String,
    pub values: Vec<f32>,
}

/// The smallest, the mean and the largest value of a curve.
pub type Stats = (f32, f32, f32);

impl Curve {
    /// The smallest, the mean and the largest of the values along the line (those that there are: not where the line
    /// is outside the data).
    pub fn stats(&self) -> Option<Stats> {
        let mut values = self.values.iter().copied().filter(|v| v.is_finite()).peekable();
        values.peek()?;
        let (mut lo, mut hi, mut sum, mut n) = (f32::INFINITY, f32::NEG_INFINITY, 0.0f64, 0usize);
        for v in values {
            (lo, hi, sum, n) = (lo.min(v), hi.max(v), sum + f64::from(v), n + 1);
        }
        Some((lo, (sum / n as f64) as f32, hi))
    }

    /// The name and what `stats` has, as a line of the legend.
    pub fn legend(&self, datasets: usize, notation: Notation) -> String {
        match self.stats() {
            Some((lo, mean, hi)) => format!("{}   min {}  mean {}  max {}", self.label(datasets), notation.short(lo), notation.short(mean), notation.short(hi)),
            None => self.label(datasets),
        }
    }

    pub fn label(&self, datasets: usize) -> String {
        if datasets > 1 { format!("{} {}", self.dataset, self.attribute) } else { self.attribute.clone() }
    }
}

/// What the last sampling found.
#[derive(Clone, Debug, Default)]
pub struct Samples {
    /// Where the places are, and how far from the start along the line.
    pub points: Vec<Vec3>,
    pub distance: Vec<f32>,
    pub curves: Vec<Curve>,
}

/// A table read from a file, to draw next to the samples.
#[derive(Clone, Debug)]
pub struct Reference {
    pub name: String,
    /// The file it was read from (so that a session can read it again).
    pub path: Option<std::path::PathBuf>,
    pub columns: Vec<String>,
    /// One list of numbers per column (NaN where a field was empty).
    pub data: Vec<Vec<f32>>,
    pub x_column: usize,
    pub y_column: usize,
    /// The table's x is mapped to `x * x_scale + x_shift` along the line, and its y to `y * y_scale`.
    pub x_shift: f32,
    pub x_scale: f32,
    pub y_scale: f32,
}

impl Reference {
    /// The reference as points along the line, drawn in order of x.
    pub fn curve(&self) -> (Vec<f32>, Vec<f32>) {
        let (Some(x), Some(y)) = (self.data.get(self.x_column), self.data.get(self.y_column)) else { return (vec![], vec![]) };
        let mut rows: Vec<(f32, f32)> = x.iter().zip(y).map(|(x, y)| (x * self.x_scale + self.x_shift, y * self.y_scale)).filter(|r| r.0.is_finite()).collect();
        rows.sort_by(|a, b| a.0.total_cmp(&b.0));
        rows.into_iter().unzip()
    }
}

/// A table of numbers from text: comma, semicolon, tab or blank separated, with any lines before the numbers (a title,
/// the names of the columns, comments) left out. The last of those lines that has as many fields as the numbers do
/// names the columns.
pub fn parse_table(name: &str, text: &str) -> Result<Reference, String> {
    let split = |line: &str| -> Vec<String> {
        let sep = ['\t', ';', ','].into_iter().find(|c| line.contains(*c));
        match sep {
            Some(c) => line.split(c).map(|f| f.trim().trim_matches('"').to_string()).collect(),
            None => line.split_whitespace().map(str::to_string).collect(),
        }
    };
    let number = |f: &str| -> Option<f32> { f.trim().replace(',', ".").parse::<f32>().ok() };
    let mut columns: Vec<String> = vec![];
    let mut data: Vec<Vec<f32>> = vec![];
    for line in text.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#') && !l.starts_with('%')) {
        let fields = split(line);
        let values: Vec<Option<f32>> = fields.iter().map(|f| number(f)).collect();
        if values.iter().all(Option::is_none) {
            // Text before the numbers: perhaps the names.
            if data.is_empty() {
                columns = fields;
            }
            continue;
        }
        if data.is_empty() {
            data = vec![vec![]; fields.len()];
        }
        if fields.len() != data.len() {
            continue;
        }
        for (column, v) in data.iter_mut().zip(values) {
            column.push(v.unwrap_or(f32::NAN));
        }
    }
    if data.len() < 2 || data[0].is_empty() {
        return Err(format!("{name}: no table of at least two columns of numbers"));
    }
    if columns.len() != data.len() {
        columns = (1..=data.len()).map(|i| format!("column {i}")).collect();
    }
    Ok(Reference { name: name.to_string(), path: None, columns, data, x_column: 0, y_column: 1, x_shift: 0.0, x_scale: 1.0, y_scale: 1.0 })
}

/// How the plot shows what the line had at the times before.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum TimeView {
    /// Only the current time.
    #[default]
    Now,
    /// The curves of the times before drawn under the current ones, fainter the older they are.
    Ghosts,
    /// Distance across, value up, and time going away from the screen, in perspective.
    Waterfall,
}

impl TimeView {
    pub const ALL: [TimeView; 3] = [TimeView::Now, TimeView::Ghosts, TimeView::Waterfall];
    pub fn label(self) -> &'static str {
        match self {
            TimeView::Now => "Now",
            TimeView::Ghosts => "Fading past",
            TimeView::Waterfall => "3D over time",
        }
    }
    pub fn code(self) -> u8 {
        self as u8
    }
    pub fn from_code(c: u8) -> TimeView {
        Self::ALL.get(c as usize).copied().unwrap_or_default()
    }
}

/// Which of the smallest, the mean and the largest value of each point of the line over all the times that were sampled
/// are drawn along with the curves.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Envelope {
    pub min: bool,
    pub mean: bool,
    pub max: bool,
}

/// One curve's values over all the times, at each point of the line (empty if not drawn).
#[derive(Clone, Debug, Default)]
pub struct Band {
    pub min: Vec<f32>,
    pub mean: Vec<f32>,
    pub max: Vec<f32>,
}

/// What the line had at a time that has passed.
#[derive(Clone, Debug)]
pub struct Past {
    pub time: i64,
    pub samples: Samples,
}

/// The most times that are kept.
pub const MAX_KEPT: usize = 200;

/// What the plot over a line keeps: its settings, the reference, and what was last sampled.
pub struct LinePlot {
    /// The ruler whose line it is.
    pub ruler: u64,
    pub spec: Spec,
    pub reference: Option<Reference>,
    /// The lowest and highest value of the vertical axis when it is fixed; `None` fits it to the curves as they are.
    pub y_range: Option<(f32, f32)>,
    pub samples: Samples,
    /// What the samples were made from, so that they are made again when it changes.
    pub key: Option<u64>,
    /// The cells of each volume mesh sorted for finding places (by dataset, for the mesh it was made for).
    pub locators: HashMap<u64, (usize, Arc<Locator>)>,
    /// A reference that could not be read, or what else went wrong.
    pub problem: Option<String>,
    pub view: TimeView,
    /// The smallest, mean and largest values over the times, as curves.
    pub envelope: Envelope,
    /// How many of the times before are shown (the fading ones, the slices of the 3D view).
    pub keep: usize,
    /// The time (frame number) of `samples`, and the earlier times that were sampled while the line and the settings
    /// stayed the same, in the order of time.
    pub time: Option<i64>,
    pub history: Vec<Past>,
    /// What the line and the settings were when the history was begun.
    pub shape: Option<u64>,
    /// How the 3D view is turned.
    pub yaw: f32,
    pub pitch: f32,
    /// Set while the timeline is being stepped through to sample every frame.
    pub sweep: Option<Sweep>,
}

/// Stepping through the frames of the timeline to fill the times before and after: which frame is wanted, where the
/// timeline was, and since when this one has been waited for (a frame that cannot be read is given up on).
#[derive(Clone, Debug)]
pub struct Sweep {
    pub target: usize,
    pub of: usize,
    pub original: usize,
    pub since: std::time::Instant,
}

/// How far the eye is from the middle of the box (the box is about 1 across).
const EYE: f32 = 6.0;
/// How strongly the times far behind the current one, and the ones ahead of it, are drawn.
const FAINT: f32 = 0.1;
/// The furthest up or down that the box can be turned.
const PITCH_LIMIT: f32 = 1.55;
pub const DEFAULT_YAW: f32 = -0.55;
pub const DEFAULT_PITCH: f32 = 0.3;

impl LinePlot {
    /// Remember the samples of a time that is now over (the same time again replaces it).
    pub fn remember(&mut self, time: i64, samples: Samples) {
        self.history.retain(|p| p.time != time);
        let at = self.history.partition_point(|p| p.time < time);
        self.history.insert(at, Past { time, samples });
        // Past the limit, what is furthest from the present goes first.
        while self.history.len() > MAX_KEPT {
            let now = self.time.unwrap_or(time);
            let far = (0..self.history.len()).max_by_key(|&i| (self.history[i].time - now).abs()).unwrap_or(0);
            self.history.remove(far);
        }
    }

    /// At each point of the line, the smallest, the mean and the largest value of each curve over all the times that
    /// were sampled and the current one (the ones that are switched on; the others are left empty). It grows as the
    /// timeline is played or stepped through.
    pub fn bands(&self) -> Vec<Band> {
        let on = self.envelope;
        if !(on.min || on.mean || on.max) {
            return vec![];
        }
        let n = self.samples.distance.len();
        (0..self.samples.curves.len())
            .map(|i| {
                let (mut lo, mut hi, mut sum, mut count) = (vec![f32::INFINITY; n], vec![f32::NEG_INFINITY; n], vec![0.0f64; n], vec![0u32; n]);
                for samples in self.history.iter().map(|p| &p.samples).chain(std::iter::once(&self.samples)) {
                    let Some(c) = samples.curves.get(i).filter(|c| c.values.len() == n) else { continue };
                    for (k, &v) in c.values.iter().enumerate().filter(|(_, v)| v.is_finite()) {
                        (lo[k], hi[k], sum[k], count[k]) = (lo[k].min(v), hi[k].max(v), sum[k] + f64::from(v), count[k] + 1);
                    }
                }
                let pick = |wanted: bool, f: &dyn Fn(usize) -> f32| {
                    if wanted { (0..n).map(|k| if count[k] == 0 { f32::NAN } else { f(k) }).collect() } else { vec![] }
                };
                Band { min: pick(on.min, &|k| lo[k]), mean: pick(on.mean, &|k| (sum[k] / f64::from(count[k])) as f32), max: pick(on.max, &|k| hi[k]) }
            })
            .collect()
    }

    /// The times before the current one that are shown, the nearest first, with how strongly (1 is the current one).
    pub fn past(&self) -> Vec<(&Past, f32)> {
        let now = self.time.unwrap_or(i64::MAX);
        let keep = self.keep.clamp(1, MAX_KEPT);
        let before = self.history.iter().rev().filter(|p| p.time < now).take(keep);
        before.enumerate().map(|(i, p)| (p, 0.75 * (keep - i) as f32 / (keep + 1) as f32)).collect()
    }

    /// The times kept that the 3D view shows, the oldest first, with how strongly each is drawn (1 is the current one,
    /// which the caller adds): the `keep` before the current time, fading quickly with their age, down to what the ones
    /// ahead of it have (they are drawn that faintly, and the oldest are not fainter).
    pub fn around(&self) -> Vec<(&Past, f32)> {
        let now = self.time.unwrap_or(0);
        let keep = self.keep.clamp(1, MAX_KEPT);
        let before = self.history.iter().rev().filter(|p| p.time < now).take(keep);
        let mut shown: Vec<(&Past, f32)> = before
            .enumerate()
            .map(|(i, p)| {
                let left = (keep - i) as f32 / (keep + 1) as f32;
                (p, FAINT + (0.8 - FAINT) * left * left * left)
            })
            .collect();
        shown.extend(self.history.iter().filter(|p| p.time > now).take(keep).map(|p| (p, FAINT)));
        shown.sort_by_key(|(p, _)| p.time);
        shown
    }

    pub fn new(ruler: u64, spec: Spec) -> Self {
        Self {
            ruler,
            spec,
            reference: None,
            y_range: None,
            samples: Samples::default(),
            key: None,
            locators: HashMap::new(),
            problem: None,
            view: TimeView::Now,
            envelope: Envelope::default(),
            keep: 8,
            time: None,
            history: vec![],
            shape: None,
            yaw: DEFAULT_YAW,
            pitch: DEFAULT_PITCH,
            sweep: None,
        }
    }
}

/// The samples as a CSV table: the distance, the place, and a column for each curve.
pub fn csv(s: &Samples, datasets: usize) -> String {
    let field = |text: String| if text.contains([',', '"', '\n', '\r']) { format!("\"{}\"", text.replace('"', "\"\"")) } else { text };
    let mut out = String::from("distance,x,y,z");
    for c in &s.curves {
        out.push(',');
        out.push_str(&field(c.label(datasets)));
    }
    out.push('\n');
    for (i, d) in s.distance.iter().enumerate() {
        let p = s.points[i];
        out.push_str(&format!("{d:?},{:?},{:?},{:?}", p.x, p.y, p.z));
        for c in &s.curves {
            out.push(',');
            if let Some(v) = c.values.get(i).filter(|v| v.is_finite()) {
                out.push_str(&format!("{v:?}"));
            }
        }
        out.push('\n');
    }
    out
}

/// The range of values that holds the curves and the reference, with some room around: what the plot shows unless a
/// range is fixed.
pub fn auto_range(s: &Samples, past: &[(&Past, f32)], reference: Option<&Reference>) -> Option<(f32, f32)> {
    let ref_y = reference.map(|r| r.curve().1).unwrap_or_default();
    let before = past.iter().flat_map(|(p, _)| p.samples.curves.iter().flat_map(|c| c.values.iter().copied()));
    value_range(s.curves.iter().flat_map(|c| c.values.iter().copied()).chain(before).chain(ref_y))
}

/// Draw the curves over the distance along the line, and the reference, if there is one.
pub fn draw(ui: &mut egui::Ui, plot: &LinePlot, past: &[(&Past, f32)], bands: &[Band], notation: Notation) {
    let (s, datasets, reference, y_range) = (&plot.samples, plot.spec.datasets.len(), plot.reference.as_ref(), plot.y_range);
    let size = ui.available_size().max(vec2(160.0, 90.0));
    let (outer, response) = ui.allocate_exact_size(size, Sense::hover());
    let painter = ui.painter().with_clip_rect(outer);
    let area = Rect::from_min_max(outer.min + vec2(64.0, 4.0), outer.max - vec2(10.0, 18.0));
    let ink = ui.visuals().weak_text_color();
    let grid = Stroke::new(1.0, ink.gamma_multiply(0.25));
    painter.rect_stroke(area, 0.0, Stroke::new(1.0, ink.gamma_multiply(0.5)), egui::StrokeKind::Inside);
    let font = egui::FontId::proportional(11.0);
    let (ref_x, ref_y) = reference.map(Reference::curve).unwrap_or_default();
    let length = s.distance.last().copied().unwrap_or(0.0);
    let (mut lo_x, mut hi_x) = (0.0f64, f64::from(length));
    if let (Some(a), Some(b)) = (ref_x.first(), ref_x.last()) {
        (lo_x, hi_x) = (lo_x.min(f64::from(*a)), hi_x.max(f64::from(*b)));
    }
    if hi_x <= lo_x {
        painter.text(area.center(), egui::Align2::CENTER_CENTER, "No line yet", font, ink);
        return;
    }
    let fit = || {
        let base = auto_range(s, past, reference);
        let more = value_range(bands.iter().flat_map(|b| b.min.iter().chain(&b.mean).chain(&b.max)).copied());
        match (base, more) {
            (Some(a), Some(b)) => Some((a.0.min(b.0), a.1.max(b.1))),
            (a, b) => a.or(b),
        }
    };
    let Some((lo_y, hi_y)) = y_range.filter(|r| r.1 > r.0).or_else(fit) else {
        painter.text(area.center(), egui::Align2::CENTER_CENTER, "The line is outside the data", font, ink);
        return;
    };
    let x = |v: f64| area.left() + ((v - lo_x) / (hi_x - lo_x)) as f32 * area.width();
    let y = |v: f32| area.bottom() - (v - lo_y) / (hi_y - lo_y) * area.height();
    for v in ticks(lo_x, hi_x, (area.width() / 90.0).max(2.0) as f64) {
        painter.line_segment([pos2(x(v), area.top()), pos2(x(v), area.bottom())], grid);
        painter.text(pos2(x(v), area.bottom() + 3.0), egui::Align2::CENTER_TOP, notation.short(v as f32), font.clone(), ink);
    }
    for v in ticks(lo_y as f64, hi_y as f64, (area.height() / 35.0).max(2.0) as f64) {
        painter.line_segment([pos2(area.left(), y(v as f32)), pos2(area.right(), y(v as f32))], grid);
        painter.text(pos2(area.left() - 4.0, y(v as f32)), egui::Align2::RIGHT_CENTER, notation.short(v as f32), font.clone(), ink);
    }
    // (What lies outside a fixed range is cut off at the frame.)
    let painter = painter.with_clip_rect(area);
    let draw_line = |xs: &[f32], ys: &[f32], color: Color32, style: Line| {
        let stroke = Stroke::new(1.5, color);
        let mut run: Vec<Pos2> = vec![];
        let flush = |run: &mut Vec<Pos2>| {
            match (run.len(), style) {
                (0, _) => {}
                (1, _) => {
                    painter.circle_filled(run[0], 2.0, color);
                }
                (_, Line::Solid) => {
                    painter.add(egui::Shape::line(run.clone(), stroke));
                }
                (_, Line::Dotted) => {
                    painter.extend(egui::Shape::dashed_line(run, stroke, 1.5, 3.5));
                }
                (_, _) => {
                    painter.extend(egui::Shape::dashed_line(run, stroke, 7.0, 4.0));
                }
            }
            run.clear();
        };
        for (&px, &py) in xs.iter().zip(ys) {
            if py.is_finite() {
                run.push(pos2(x(f64::from(px)), y(py)));
            } else {
                flush(&mut run);
            }
        }
        flush(&mut run);
    };
    // The older the fainter, and the oldest first, so that the newer ones lie over them.
    for (p, strength) in past.iter().rev() {
        for (i, c) in p.samples.curves.iter().enumerate() {
            draw_line(&p.samples.distance, &c.values, COLORS[i % COLORS.len()].gamma_multiply(*strength), Line::Solid);
        }
    }
    for (i, c) in s.curves.iter().enumerate() {
        draw_line(&s.distance, &c.values, COLORS[i % COLORS.len()], Line::Solid);
    }
    // What each curve has now: its smallest, mean and largest value along the line.
    for (i, c) in s.curves.iter().enumerate() {
        painter.text(
            area.left_top() + vec2(6.0, 4.0 + 14.0 * i as f32),
            egui::Align2::LEFT_TOP,
            c.legend(datasets, notation),
            font.clone(),
            COLORS[i % COLORS.len()],
        );
    }
    // The envelope of the times: the smallest and the largest dashed, the mean dotted, in the colour of their curve.
    for (i, b) in bands.iter().enumerate() {
        let color = COLORS[i % COLORS.len()].gamma_multiply(0.85);
        // (One series: min, mean and max have their colors, as in the plot over time. Several: the color tells the series.)
        let single = bands.len() == 1;
        for (values, style, part) in
            [(&b.min, Line::Dashed, crate::plot::MIN), (&b.max, Line::Dashed, crate::plot::MAX), (&b.mean, Line::Dotted, crate::plot::MEAN)]
        {
            if !values.is_empty() {
                let color = if single { crate::ui::plot_color(part) } else { color };
                draw_line(&s.distance, values, color, style);
            }
        }
    }
    if reference.is_some() {
        // (Drawn as points joined by a dashed line, so that where the table has few it can be told.)
        draw_line(&ref_x, &ref_y, Color32::WHITE, Line::Dashed);
        for (px, py) in ref_x.iter().zip(&ref_y).filter(|(_, py)| py.is_finite()) {
            painter.circle_filled(pos2(x(f64::from(*px)), y(*py)), 2.5, Color32::WHITE);
        }
    }
    // The place under the pointer: its distance and what every curve has there.
    if let Some(p) = response.hover_pos().filter(|p| area.contains(*p))
        && !s.distance.is_empty()
    {
        let at = lo_x + f64::from((p.x - area.left()) / area.width()) * (hi_x - lo_x);
        let nearest =
            (0..s.distance.len()).min_by(|&a, &b| (f64::from(s.distance[a]) - at).abs().total_cmp(&(f64::from(s.distance[b]) - at).abs())).unwrap_or(0);
        painter
            .line_segment([pos2(x(f64::from(s.distance[nearest])), area.top()), pos2(x(f64::from(s.distance[nearest])), area.bottom())], Stroke::new(1.0, ink));
        let mut lines = vec![format!("distance {}", notation.exact(s.distance[nearest]))];
        let q = s.points[nearest];
        lines.push(format!("at ({}, {}, {})", notation.short(q.x), notation.short(q.y), notation.short(q.z)));
        for c in &s.curves {
            lines.push(format!("{} {}", c.label(datasets), c.values.get(nearest).filter(|v| v.is_finite()).map_or("-".to_string(), |v| notation.exact(*v))));
        }
        response.clone().on_hover_text_at_pointer(lines.join("\n"));
    }
}

/// The curves over the distance along the line and the time, in perspective: the distance across, the value up, and
/// the time away from the screen (the present nearest). Dragging turns it, a double click puts it back.
pub fn draw_waterfall(ui: &mut egui::Ui, plot: &mut LinePlot, datasets: usize, notation: Notation) {
    let size = ui.available_size().max(vec2(160.0, 120.0));
    let (outer, response) = ui.allocate_exact_size(size, Sense::click_and_drag());
    let painter = ui.painter().with_clip_rect(outer);
    let ink = ui.visuals().weak_text_color();
    let font = egui::FontId::proportional(11.0);
    if response.dragged() {
        let d = response.drag_delta();
        // Like turning the box on a table: all the way round, and up or down to straight above or below (never on its side).
        plot.yaw = (plot.yaw + d.x * 0.01).rem_euclid(std::f32::consts::TAU);
        plot.pitch = (plot.pitch + d.y * 0.01).clamp(-PITCH_LIMIT, PITCH_LIMIT);
    }
    if response.double_clicked() {
        (plot.yaw, plot.pitch) = (DEFAULT_YAW, DEFAULT_PITCH);
    }
    let past = plot.around();
    let s = &plot.samples;
    let length = s.distance.last().copied().unwrap_or(0.0);
    let bands = plot.bands();
    let range = plot.y_range.filter(|r| r.1 > r.0).or_else(|| {
        let more = value_range(bands.iter().flat_map(|b| b.min.iter().chain(&b.mean).chain(&b.max)).copied());
        match (auto_range(s, &past, None), more) {
            (Some(a), Some(b)) => Some((a.0.min(b.0), a.1.max(b.1))),
            (a, b) => a.or(b),
        }
    });
    let (Some((lo_y, hi_y)), true) = (range, length > 0.0) else {
        painter.text(outer.center(), egui::Align2::CENTER_CENTER, "The line is outside the data", font, ink);
        return;
    };
    // The slices, the oldest first. Time is its own number when the frames are not evenly spaced; the box is as deep
    // as the span, or square if there is only one time.
    let mut slices: Vec<(i64, &Samples, f32)> = past.iter().map(|(p, k)| (p.time, &p.samples, *k)).collect();
    let now = plot.time.unwrap_or(0);
    let at = slices.partition_point(|s| s.0 < now);
    slices.insert(at, (now, s, 1.0));
    let (first, last) = (slices[0].0, slices[slices.len() - 1].0);
    let span = (last - first).max(0) as f32;
    // The box is 1 wide, 0.6 high and as deep as it is wide at most.
    let (w, h, depth) = (1.0f32, 0.6f32, if span > 0.0 { 0.9 } else { 0.0 });
    let (sy, cy) = plot.yaw.sin_cos();
    let (sp, cp) = plot.pitch.sin_cos();
    let scale = outer.width().min(outer.height() * 1.4) * 0.62;
    let centre = outer.center();
    // The point at (x, y, z) of the box: along, up, and away; the box is centred on the origin. Turned, then in
    // perspective: the eye is `EYE` in front of the middle of the box (whose corners are at most 0.75 from it), and what
    // is further away is smaller.
    let turned = |x: f32, y: f32, z: f32| -> (f32, f32, f32) {
        let (x, y, z) = (x - w / 2.0, y - h / 2.0, z - depth / 2.0);
        let (x, z) = (x * cy + z * sy, -x * sy + z * cy);
        let (y, z) = (y * cp - z * sp, y * sp + z * cp);
        // (Turned so that a bigger z is further from the eye.)
        (x, y, -z)
    };
    let project = |x: f32, y: f32, z: f32| -> Pos2 {
        let (x, y, z) = turned(x, y, z);
        let k = EYE / (EYE + z);
        pos2(centre.x + x * k * scale, centre.y - y * k * scale)
    };
    let along = |d: f32| d / length * w;
    let up = |v: f32| (v - lo_y) / (hi_y - lo_y) * h;
    let depth_of = |t: i64| if span > 0.0 { (last - t) as f32 / span * depth } else { 0.0 };
    let frame = Stroke::new(1.0, ink.gamma_multiply(0.45));
    let faint = Stroke::new(1.0, ink.gamma_multiply(0.2));
    // The floor and the two walls that are behind the data seen from where the box is turned to, with the ticks of the
    // value and the distance on them; the labels go on the edges that are nearest.
    let far_z = if turned(0.0, 0.0, 0.0).2 > turned(0.0, 0.0, depth).2 { 0.0 } else { depth };
    let far_x = if turned(0.0, 0.0, 0.0).2 > turned(w, 0.0, 0.0).2 { 0.0 } else { w };
    let (near_z, near_x) = (depth - far_z, w - far_x);
    let edge = |a: (f32, f32, f32), b: (f32, f32, f32), stroke: Stroke| painter.line_segment([project(a.0, a.1, a.2), project(b.0, b.1, b.2)], stroke);
    let rect_z = |z: f32| [((0.0, 0.0, z), (w, 0.0, z)), ((w, 0.0, z), (w, h, z)), ((w, h, z), (0.0, h, z)), ((0.0, h, z), (0.0, 0.0, z))];
    let rect_x = |x: f32| [((x, 0.0, 0.0), (x, 0.0, depth)), ((x, 0.0, depth), (x, h, depth)), ((x, h, depth), (x, h, 0.0)), ((x, h, 0.0), (x, 0.0, 0.0))];
    for (a, b) in rect_z(far_z).into_iter().chain(rect_x(far_x)) {
        edge(a, b, frame);
    }
    let floor = [(0.0, 0.0), (w, 0.0), (w, depth), (0.0, depth)];
    for i in 0..4 {
        let (a, b) = (floor[i], floor[(i + 1) % 4]);
        edge((a.0, 0.0, a.1), (b.0, 0.0, b.1), frame);
    }
    // The edge that is leftmost on the screen takes the values.
    let (cx, cz) = [(0.0, 0.0), (w, 0.0), (w, depth), (0.0, depth)]
        .into_iter()
        .min_by(|a, b| project(a.0, 0.0, a.1).x.total_cmp(&project(b.0, 0.0, b.1).x))
        .unwrap_or((0.0, 0.0));
    for v in ticks(f64::from(lo_y), f64::from(hi_y), 4.0) {
        let y = up(v as f32);
        if (0.0..=h).contains(&y) {
            edge((0.0, y, far_z), (w, y, far_z), faint);
            edge((far_x, y, 0.0), (far_x, y, depth), faint);
            painter.text(project(cx, y, cz) + vec2(-4.0, 0.0), egui::Align2::RIGHT_CENTER, notation.short(v as f32), font.clone(), ink);
        }
    }
    for v in ticks(0.0, f64::from(length), 4.0) {
        let x = along(v as f32);
        if (0.0..=w).contains(&x) {
            edge((x, 0.0, 0.0), (x, 0.0, depth), faint);
            edge((x, 0.0, far_z), (x, h, far_z), faint);
            painter.text(project(x, 0.0, near_z) + vec2(0.0, 4.0), egui::Align2::CENTER_TOP, notation.short(v as f32), font.clone(), ink);
        }
    }
    // The title of the value (the attributes that are plotted) above its edge.
    let mut attributes: Vec<&str> = vec![];
    for c in &s.curves {
        if !attributes.contains(&c.attribute.as_str()) {
            attributes.push(&c.attribute);
        }
    }
    if !attributes.is_empty() {
        painter.text(project(cx, h, cz) + vec2(-4.0, -8.0), egui::Align2::RIGHT_BOTTOM, attributes.join(", "), font.clone(), ink);
    }
    // The title of the distance below the numbers, in the middle of their edge.
    painter.text(project(w / 2.0, 0.0, near_z) + vec2(0.0, 20.0), egui::Align2::CENTER_TOP, "distance", font.clone(), ink);
    if span > 0.0 {
        // The times at the ends of the edge of the time, outside of the box.
        for (z, t) in [(depth, first), (0.0, last)] {
            let p = project(near_x, 0.0, z);
            let (side, align) = if p.x >= centre.x { (6.0, egui::Align2::LEFT_CENTER) } else { (-6.0, egui::Align2::RIGHT_CENTER) };
            painter.text(p + vec2(side, 14.0), align, format!("time {t}"), font.clone(), ink);
        }
    }
    // The envelope of the times, on the wall behind the data: the smallest and the largest dashed, the mean dotted.
    for (i, b) in bands.iter().enumerate() {
        let color = COLORS[i % COLORS.len()].gamma_multiply(0.85);
        for (values, (dash, gap)) in [(&b.min, (7.0, 4.0)), (&b.max, (7.0, 4.0)), (&b.mean, (1.5, 3.5))] {
            let mut run: Vec<Pos2> = vec![];
            for (&d, &v) in s.distance.iter().zip(values).chain(std::iter::once((&f32::NAN, &f32::NAN))) {
                if v.is_finite() {
                    run.push(project(along(d), up(v).clamp(0.0, h), far_z));
                } else if run.len() > 1 {
                    painter.extend(egui::Shape::dashed_line(&std::mem::take(&mut run), Stroke::new(1.5, color), dash, gap));
                } else {
                    run.clear();
                }
            }
        }
    }
    // The oldest (furthest) first, so that the nearer curves are drawn over them.
    // (Seen from the other side, the oldest are the nearest and go last.)
    let mut order: Vec<usize> = (0..slices.len()).collect();
    if turned(0.0, 0.0, depth).2 < turned(0.0, 0.0, 0.0).2 {
        order.reverse();
    }
    for (t, samples, strength) in order.into_iter().map(|i| &slices[i]) {
        let z = depth_of(*t);
        for (i, c) in samples.curves.iter().enumerate() {
            let color = COLORS[i % COLORS.len()].gamma_multiply(*strength);
            let mut run: Vec<Pos2> = vec![];
            for (&d, &v) in samples.distance.iter().zip(&c.values).chain(std::iter::once((&f32::NAN, &f32::NAN))) {
                if v.is_finite() {
                    run.push(project(along(d), up(v).clamp(0.0, h), z));
                } else if !run.is_empty() {
                    painter.add(egui::Shape::line(std::mem::take(&mut run), Stroke::new(1.5, color)));
                }
            }
        }
    }
    if plot.samples.curves.is_empty() {
        painter.text(outer.center(), egui::Align2::CENTER_CENTER, "Choose data and attributes to plot.", font.clone(), ink);
    }
    let names: Vec<String> = s.curves.iter().map(|c| c.legend(datasets, notation)).collect();
    for (i, n) in names.iter().enumerate() {
        painter.text(outer.left_top() + vec2(6.0, 4.0 + 14.0 * i as f32), egui::Align2::LEFT_TOP, n, font.clone(), COLORS[i % COLORS.len()]);
    }
}

impl LinePlot {
    /// What a session keeps of it. `ruler` is the place of its ruler in the session's list, `number` its tile.
    pub fn saved(&self, number: u32, ruler: usize) -> crate::persist::SavedLinePlot {
        crate::persist::SavedLinePlot {
            number,
            ruler,
            datasets: self.spec.datasets.clone(),
            attributes: self.spec.attributes.clone(),
            count: self.spec.count,
            nearest: self.spec.method == Method::Nearest,
            reach: self.spec.reach,
            reference: self.reference.as_ref().and_then(|r| {
                Some(crate::persist::SavedReference {
                    path: r.path.clone()?,
                    x_column: r.x_column,
                    y_column: r.y_column,
                    x_shift: r.x_shift,
                    x_scale: r.x_scale,
                    y_scale: r.y_scale,
                })
            }),
            y_range: self.y_range.map(|r| [r.0, r.1]),
            time_view: self.view.code(),
            keep: self.keep,
            envelope: [self.envelope.min, self.envelope.mean, self.envelope.max],
        }
    }
}

/// A plot over a line from a session, on the ruler and datasets that the session's ones became (`None` if its ruler
/// did not come back). A table that cannot be read again is left out.
pub fn restore(saved: &crate::persist::SavedLinePlot, rulers: &HashMap<usize, u64>, datasets: &HashMap<u64, u64>) -> Option<(u32, LinePlot)> {
    let ruler = *rulers.get(&saved.ruler)?;
    let spec = Spec {
        count: saved.count.clamp(2, 20_000),
        datasets: saved.datasets.iter().filter_map(|d| datasets.get(d).copied()).collect(),
        attributes: saved.attributes.clone(),
        method: if saved.nearest { Method::Nearest } else { Method::Average },
        reach: if saved.reach.is_finite() { saved.reach.clamp(0.1, 20.0) } else { 1.5 },
    };
    let mut plot = LinePlot::new(ruler, spec);
    plot.view = TimeView::from_code(saved.time_view);
    plot.keep = saved.keep.clamp(1, MAX_KEPT);
    plot.envelope = Envelope { min: saved.envelope[0], mean: saved.envelope[1], max: saved.envelope[2] };
    plot.y_range = saved.y_range.filter(|r| r[0].is_finite() && r[1].is_finite() && r[1] > r[0]).map(|r| (r[0], r[1]));
    plot.reference = saved.reference.as_ref().and_then(|r| {
        let name = r.path.file_name()?.to_string_lossy().into_owned();
        let mut table = parse_table(&name, &std::fs::read_to_string(&r.path).ok()?).ok()?;
        table.path = Some(r.path.clone());
        if r.x_column < table.data.len() && r.y_column < table.data.len() {
            (table.x_column, table.y_column) = (r.x_column, r.y_column);
        }
        (table.x_shift, table.x_scale, table.y_scale) = (r.x_shift, r.x_scale, r.y_scale);
        Some(table)
    });
    Some((saved.number, plot))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(time: i64) -> Samples {
        Samples {
            points: vec![Vec3::ZERO; 2],
            distance: vec![0.0, 1.0],
            curves: vec![Curve { dataset: "d".into(), attribute: "p".into(), values: vec![time as f32, 1.0] }],
        }
    }

    #[test]
    fn the_times_before_fade_with_age_and_the_nearest_come_first() {
        let mut plot = LinePlot::new(1, Spec::default());
        plot.keep = 3;
        for t in [5, 1, 3, 2, 4] {
            plot.remember(t, at(t));
        }
        // Remembered in the order of time, and the same time again replaces it.
        plot.remember(3, at(3));
        assert_eq!(plot.history.iter().map(|p| p.time).collect::<Vec<_>>(), vec![1, 2, 3, 4, 5]);
        plot.time = Some(5);
        let past = plot.past();
        assert_eq!(past.iter().map(|(p, _)| p.time).collect::<Vec<_>>(), vec![4, 3, 2], "the last three");
        assert!(past[0].1 > past[1].1 && past[1].1 > past[2].1 && past[2].1 > 0.0 && past[0].1 < 1.0);
        // Going back in time shows what came before that time, not what came after.
        plot.time = Some(2);
        assert_eq!(plot.past().iter().map(|(p, _)| p.time).collect::<Vec<_>>(), vec![1]);
        // At most MAX_KEPT are kept, those furthest from now going first.
        for t in 0..300 {
            plot.remember(1000 + t, at(t));
        }
        assert_eq!(plot.history.len(), MAX_KEPT);
        assert!(plot.history.iter().any(|p| p.time == 1299) || plot.history.iter().any(|p| p.time == 2));
        assert_eq!(TimeView::from_code(TimeView::Waterfall.code()), TimeView::Waterfall);
        assert_eq!(TimeView::from_code(99), TimeView::Now);
    }

    #[test]
    fn the_3d_view_shows_the_times_behind_the_current_one_fading_fast_and_the_ones_ahead_faintly() {
        let mut plot = LinePlot::new(1, Spec::default());
        plot.keep = 4;
        for t in 1..=10 {
            plot.remember(t, at(t));
        }
        plot.time = Some(5);
        let shown = plot.around();
        assert_eq!(shown.iter().map(|(p, _)| p.time).collect::<Vec<_>>(), vec![1, 2, 3, 4, 6, 7, 8, 9]);
        let strength = |t: i64| shown.iter().find(|(p, _)| p.time == t).unwrap().1;
        assert!(strength(4) > strength(3) && strength(3) > strength(2) && strength(2) > strength(1));
        // Quickly: the second one back has less than half of the first.
        assert!(strength(3) < strength(4) * 0.6);
        assert!(strength(6) < 0.15 && strength(9) == strength(6));
    }

    #[test]
    fn a_curve_has_its_smallest_mean_and_largest_value_where_it_is_inside_the_data() {
        let curve = |values: Vec<f32>| Curve { dataset: "d".into(), attribute: "p".into(), values };
        assert_eq!(curve(vec![1.0, f32::NAN, 3.0, 5.0]).stats(), Some((1.0, 3.0, 5.0)));
        assert_eq!(curve(vec![f32::NAN, f32::NAN]).stats(), None);
        assert_eq!(curve(vec![]).stats(), None);
        assert!(curve(vec![1.0, 2.0]).legend(1, Notation::Auto).starts_with("p   min 1  mean 1.5  max 2"));
    }

    #[test]
    fn the_envelope_of_the_times_has_the_smallest_mean_and_largest_at_each_point() {
        let mut plot = LinePlot::new(1, Spec::default());
        let at = |a: f32, b: f32| Samples {
            distance: vec![0.0, 1.0],
            curves: vec![Curve { dataset: "d".into(), attribute: "p".into(), values: vec![a, b] }],
            ..Default::default()
        };
        plot.remember(1, at(1.0, 10.0));
        plot.remember(2, at(3.0, f32::NAN));
        plot.samples = at(2.0, 30.0);
        plot.time = Some(3);
        assert!(plot.bands().is_empty(), "nothing is made when none is switched on");
        plot.envelope = Envelope { min: true, mean: true, max: false };
        let b = &plot.bands()[0];
        assert_eq!((b.min.clone(), b.mean.clone(), b.max.clone()), (vec![1.0, 10.0], vec![2.0, 20.0], vec![]));
        plot.envelope.max = true;
        assert_eq!(plot.bands()[0].max, vec![3.0, 30.0]);
    }

    #[test]
    fn a_reference_table_is_read_whatever_separates_it_and_whatever_comes_before_it() {
        let t = parse_table("exp", "# measured\ny/H, u/U\n0.0, 0.1\n0.5, 0.9\n1.0, 1.0\n").unwrap();
        assert_eq!((t.columns.clone(), t.data[1].clone()), (vec!["y/H".to_string(), "u/U".to_string()], vec![0.1, 0.9, 1.0]));
        let t = parse_table("x", "1;2;3\n4;5;6\n").unwrap();
        assert_eq!((t.columns[0].as_str(), t.data.len(), t.data[2][1]), ("column 1", 3, 6.0));
        let t = parse_table("x", "0.5 1.5\n1.5 2.5\n").unwrap();
        assert_eq!(t.data[0], vec![0.5, 1.5]);
        // A decimal comma, a row with the wrong number of fields (left out), a field that is not a number.
        let t = parse_table("x", "a\tb\n1,5\t2,5\n3\n4,5\tx\n").unwrap();
        assert_eq!(t.data[0][0], 1.5);
        assert!(t.data[1][1].is_nan() && t.data[0].len() == 2);
        assert!(parse_table("x", "just words\nmore words\n").is_err());
        assert!(parse_table("x", "1\n2\n3\n").is_err(), "one column is no curve");
    }

    #[test]
    fn the_reference_is_placed_along_the_line_by_its_shift_and_scales() {
        let mut t = parse_table("x", "0 1\n2 3\n1 2\n").unwrap();
        let (x, y) = t.curve();
        assert_eq!((x, y), (vec![0.0, 1.0, 2.0], vec![1.0, 2.0, 3.0]), "in order of x");
        (t.x_shift, t.x_scale, t.y_scale) = (10.0, 2.0, 0.5);
        assert_eq!(t.curve(), (vec![10.0, 12.0, 14.0], vec![0.5, 1.0, 1.5]));
        t.x_column = 5;
        assert!(t.curve().0.is_empty());
    }

    #[test]
    fn the_samples_become_a_table_with_gaps_left_empty() {
        let s = Samples {
            points: vec![Vec3::new(0.0, 0.0, 0.0), Vec3::new(1.0, 0.0, 0.0), Vec3::new(2.0, 0.0, 0.0)],
            distance: vec![0.0, 1.0, 2.0],
            curves: vec![
                Curve { dataset: "a".into(), attribute: "p".into(), values: vec![1.5, f32::NAN, 3.0] },
                Curve { dataset: "a".into(), attribute: "U, x".into(), values: vec![0.0, 1.0, 2.0] },
            ],
        };
        assert_eq!(csv(&s, 1), "distance,x,y,z,p,\"U, x\"\n0.0,0.0,0.0,0.0,1.5,0.0\n1.0,1.0,0.0,0.0,,1.0\n2.0,2.0,0.0,0.0,3.0,2.0\n");
        assert!(csv(&s, 2).starts_with("distance,x,y,z,a p,"), "named after the dataset when there are several");
    }

    #[test]
    fn a_plot_comes_back_from_a_session_on_the_ruler_and_datasets_that_replaced_the_saved_ones() {
        let dir = std::env::temp_dir().join(format!("kf_line_plot_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("exp.csv");
        std::fs::write(&file, "y,u,v\n0,1,2\n1,3,4\n").unwrap();
        let mut plot = LinePlot::new(7, Spec { count: 50, datasets: vec![3, 9], attributes: vec!["p".into()], method: Method::Nearest, reach: 2.0 });
        plot.y_range = Some((-1.0, 4.0));
        let mut table = parse_table("exp.csv", &std::fs::read_to_string(&file).unwrap()).unwrap();
        table.path = Some(file.clone());
        (table.y_column, table.x_shift, table.x_scale, table.y_scale) = (2, 0.5, 2.0, 0.25);
        plot.reference = Some(table);
        let saved = plot.saved(4, 1);
        // Through the file the session is kept in.
        let saved: crate::persist::SavedLinePlot = serde_json::from_str(&serde_json::to_string(&saved).unwrap()).unwrap();
        let rulers = HashMap::from([(1usize, 20u64)]);
        let datasets = HashMap::from([(3u64, 30u64)]); // the dataset 9 did not come back
        let (number, back) = restore(&saved, &rulers, &datasets).unwrap();
        assert_eq!((number, back.ruler, back.spec.count, back.spec.method, back.spec.reach), (4, 20, 50, Method::Nearest, 2.0));
        assert_eq!((back.spec.datasets.clone(), back.spec.attributes.clone(), back.y_range), (vec![30], vec!["p".to_string()], Some((-1.0, 4.0))));
        let r = back.reference.unwrap();
        assert_eq!((r.x_column, r.y_column, r.x_shift, r.x_scale, r.y_scale, r.data[2][1]), (0, 2, 0.5, 2.0, 0.25, 4.0));
        // A ruler that did not come back, or a table that is gone, leaves no plot or no reference.
        assert!(restore(&saved, &HashMap::new(), &datasets).is_none());
        std::fs::remove_file(&file).unwrap();
        assert!(restore(&saved, &rulers, &datasets).unwrap().1.reference.is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
