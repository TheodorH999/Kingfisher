//! Values over the frames of a sequence: of one particle, or the lowest, mean, highest and sum of a whole dataset.
//! Here is what is kept of each frame and how the curves are drawn; the session reads the frames.
use crate::probe;
use crate::session::Notation;
use eframe::egui::{self, Color32, Pos2, Rect, Sense, Stroke, pos2, vec2};
use glam::{Mat4, Vec3};
use kf_core::Attribute;
use std::sync::Arc;

/// What a curve is about.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Subject {
    /// Every point or vertex of the dataset.
    All,
    /// One particle: where it was in the file, and its id if it has one.
    Particle(usize, Option<f32>),
}

impl Subject {
    /// Whether both mean the same particle (the file may have moved it, so ids decide where there are some).
    pub fn same(&self, other: &Subject) -> bool {
        match (self, other) {
            (Subject::Particle(_, Some(a)), Subject::Particle(_, Some(b))) => a == b,
            _ => self == other,
        }
    }
}

/// One column of one frame: [`MIN`], [`MEAN`], [`MAX`], [`SUM`], and the pair of quantiles [`LOW`] and [`HIGH`]
/// if they were asked for. For a particle all are its value. NaN: none.
pub type Cell = [f32; 6];

pub const MIN: usize = 0;
pub const MEAN: usize = 1;
pub const MAX: usize = 2;
pub const SUM: usize = 3;
pub const LOW: usize = 4;
pub const HIGH: usize = 5;

const NONE: Cell = [f32::NAN; 6];

/// What is kept of one frame.
#[derive(Clone, Debug)]
pub struct Row {
    pub cells: Vec<Cell>,
    /// The percentage its quantiles were worked out for, if they were.
    pub quantile: Option<u32>,
}

/// What the modifiers do to the points before the whole dataset is measured.
#[derive(Clone, Debug, Default)]
pub struct Cut {
    /// The displacements the points are moved by first.
    pub displace: crate::displace::Steps,
    /// Moves the points into the world, where the clips are and where their coordinates are read.
    pub model: Mat4,
    /// Clip planes in the world: points on the negative side of one are gone.
    pub planes: Vec<[f32; 4]>,
    /// An attribute (or coordinate) and the range of it that is kept.
    /// (attribute, low, high, whether it keeps what is outside)
    pub threshold: Option<(String, f32, f32, bool)>,
    /// A clip by a mesh: which mesh, as it is placed, and whether its inside is kept.
    pub mesh: Option<(u64, [u32; 16], bool)>,
    /// The grid that mesh was sampled on: from the world into it, and what it holds.
    pub grid: Option<(Mat4, Arc<Vec<u8>>)>,
}

impl PartialEq for Cut {
    /// Whether values measured with one still hold with the other. (The grid is not compared: a mesh that moves
    /// from frame to frame has another one in each, which is what cutting by it means.)
    fn eq(&self, o: &Cut) -> bool {
        self.displace == o.displace && self.model == o.model && self.planes == o.planes && self.threshold == o.threshold && self.mesh == o.mesh
    }
}

impl Cut {
    fn does_nothing(&self) -> bool {
        self.displace.is_empty() && self.model == Mat4::IDENTITY && self.planes.is_empty() && self.threshold.is_none() && self.mesh.is_none()
    }

    /// The points that are kept, where they are in the world, with their values.
    fn apply(&self, positions: &[Vec3], attrs: &[Attribute]) -> (Vec<Vec3>, Vec<Attribute>) {
        let moved = (!self.displace.is_empty()).then(|| crate::displace::apply(positions, attrs, &self.displace));
        let positions = moved.as_deref().unwrap_or(positions);
        // What the threshold judges by: an attribute, else a coordinate of the data. Without either all stay.
        let judge = self.threshold.as_ref().map(|(name, lo, hi, invert)| {
            (attrs.iter().find(|a| a.name == *name), crate::session::COORDINATES.iter().position(|c| c == name), *lo, *hi, *invert)
        });
        let kept: Vec<usize> = (0..positions.len())
            .filter(|&i| {
                if let Some((attribute, axis, lo, hi, invert)) = judge
                    && let Some(v) = attribute.and_then(|a| a.values.get(i).copied()).or_else(|| axis.map(|k| positions[i][k]))
                    && kf_core::filtered_out(v, lo, hi, invert)
                {
                    return false;
                }
                let w = self.model.transform_point3(positions[i]);
                if self.planes.iter().any(|c| c[0] * w.x + c[1] * w.y + c[2] * w.z + c[3] < 0.0) {
                    return false;
                }
                match (&self.mesh, &self.grid) {
                    (Some((.., keep_inside)), Some((from_world, data))) => {
                        let u = from_world.transform_point3(w);
                        let n = kf_render::CLIP_VOLUME_RES;
                        let inside = u.min_element() >= 0.0
                            && u.max_element() < 1.0
                            && data.get(((u.z * n as f32) as usize * n + (u.y * n as f32) as usize) * n + (u.x * n as f32) as usize).is_some_and(|&b| b > 127);
                        inside == *keep_inside
                    }
                    _ => true,
                }
            })
            .collect();
        let points = kept.iter().map(|&i| self.model.transform_point3(positions[i])).collect();
        let values = attrs
            .iter()
            .filter(|a| a.values.len() == positions.len())
            .map(|a| Attribute { name: a.name.clone(), values: kept.iter().map(|&i| a.values[i]).collect(), range: a.range })
            .collect();
        (points, values)
    }
}

/// The places (in sorted order) next to the point that `p` percent of `n` values lie below, and how far between them it is.
fn place(p: u32, n: usize) -> (usize, usize, f32) {
    let h = p as f64 / 100.0 * (n - 1) as f64;
    let below = h.floor() as usize;
    (below, (below + 1).min(n - 1), (h - below as f64) as f32)
}

/// The values that `percents` of `values` lie below, interpolating between the two next to each. Exact,
/// without sorting everything: only the places needed are put where sorting would put them.
fn percentiles<const N: usize>(values: &mut [f32], percents: [u32; N]) -> [f32; N] {
    let places = percents.map(|p| place(p, values.len()));
    let mut needed: Vec<usize> = places.iter().flat_map(|p| [p.0, p.1]).collect();
    needed.sort_unstable();
    needed.dedup();
    put_in_place(values, 0, &needed);
    places.map(|(a, b, t)| values[a] + (values[b] - values[a]) * t)
}

/// Reorder `values` (which start at place `first` of the sorted whole) so that each of the rising `places`
/// holds what it would if all were sorted.
fn put_in_place(values: &mut [f32], first: usize, places: &[usize]) {
    let Some(&middle) = places.get(places.len() / 2) else { return };
    let (below, _, above) = values.select_nth_unstable_by(middle - first, f32::total_cmp);
    put_in_place(below, first, &places[..places.partition_point(|&r| r < middle)]);
    put_in_place(above, middle + 1, &places[places.partition_point(|&r| r <= middle)..]);
}

fn stats(values: impl Iterator<Item = f32>, quantile: Option<u32>) -> Cell {
    let (mut lo, mut hi, mut sum, mut n) = (f32::INFINITY, f32::NEG_INFINITY, 0.0f64, 0u64);
    // (A copy of the values is only needed to find quantiles among them.)
    let mut finite: Vec<f32> = Vec::with_capacity(if quantile.is_some() { values.size_hint().1.unwrap_or(0) } else { 0 });
    for v in values.filter(|v| v.is_finite()) {
        lo = lo.min(v);
        hi = hi.max(v);
        sum += v as f64;
        n += 1;
        if quantile.is_some() {
            finite.push(v);
        }
    }
    if n == 0 {
        return NONE;
    }
    let [low, high] = quantile.map_or([f32::NAN; 2], |q| {
        let q = q.clamp(1, 50);
        percentiles(&mut finite, [q, 100 - q])
    });
    [lo, (sum / n as f64) as f32, hi, sum as f32, low, high]
}

/// What is kept of a frame, for each of `columns`: an attribute, or else the coordinate `x`, `y` or `z`.
/// The whole dataset is measured after `cut`, with the pair of quantiles for `quantile` percent if given.
pub fn row(columns: &[String], subject: Subject, positions: &[Vec3], attrs: &[Attribute], cut: &Cut, quantile: Option<u32>) -> Row {
    fn of<'a>(attrs: &'a [Attribute], name: &str) -> (Option<&'a Attribute>, Option<usize>) {
        (attrs.iter().find(|a| a.name == name), crate::session::COORDINATES.iter().position(|c| *c == name))
    }
    match subject {
        Subject::All => {
            let applied = (!cut.does_nothing()).then(|| cut.apply(positions, attrs));
            let (positions, attrs) = applied.as_ref().map_or((positions, attrs), |(p, a)| (&p[..], &a[..]));
            let column = |name: &String| match of(attrs, name) {
                (Some(a), _) => stats(a.values.iter().copied(), quantile),
                (None, Some(k)) => stats(positions.iter().map(|p| p[k]), quantile),
                (None, None) => NONE,
            };
            // Every column is a pass over all the points: share them out.
            let threads = std::thread::available_parallelism().map_or(1, |n| n.get()).min(8);
            let cells = if positions.len() < 20_000 || threads < 2 {
                columns.iter().map(column).collect()
            } else {
                std::thread::scope(|scope| {
                    let column = &column;
                    let workers: Vec<_> = columns
                        .chunks(columns.len().div_ceil(threads).max(1))
                        .map(|part| scope.spawn(move || part.iter().map(column).collect::<Vec<_>>()))
                        .collect();
                    workers.into_iter().flat_map(|w| w.join().unwrap_or_default()).collect()
                })
            };
            Row { cells, quantile }
        }
        Subject::Particle(index, id) => {
            let found = probe::find(index, id, attrs.iter().find(|a| a.name == "id").map(|a| &a.values[..]), positions.len());
            let cells = columns
                .iter()
                .map(|name| {
                    let value = found.and_then(|i| match of(attrs, name) {
                        (Some(a), _) => a.values.get(i).copied(),
                        (None, Some(k)) => positions.get(i).map(|p| p[k]),
                        (None, None) => None,
                    });
                    value.filter(|v| v.is_finite()).map_or(NONE, |v| [v; 6])
                })
                .collect();
            Row { cells, quantile }
        }
    }
}

/// A round step so that about `wanted` of them cover `span`.
fn nice_step(span: f64, wanted: f64) -> f64 {
    let raw = (span / wanted).max(1e-300);
    let unit = 10f64.powf(raw.log10().floor());
    let r = raw / unit;
    unit * if r <= 1.0 {
        1.0
    } else if r <= 2.0 {
        2.0
    } else if r <= 5.0 {
        5.0
    } else {
        10.0
    }
}

/// The values at which to draw grid lines between `lo` and `hi`.
pub fn ticks(lo: f64, hi: f64, wanted: f64) -> Vec<f64> {
    if !(hi > lo && lo.is_finite() && hi.is_finite()) {
        return vec![];
    }
    let step = nice_step(hi - lo, wanted);
    let first = (lo / step).ceil();
    (0..100).map(|k| (first + k as f64) * step).take_while(|v| *v <= hi + step * 1e-6).collect()
}

/// The lowest and highest value of the curves, opened up a little so that no curve lies on the frame.
pub fn value_range(values: impl Iterator<Item = f32>) -> Option<(f32, f32)> {
    let (lo, hi) = values.filter(|v| v.is_finite()).fold((f32::INFINITY, f32::NEG_INFINITY), |r, v| (r.0.min(v), r.1.max(v)));
    if lo > hi {
        return None;
    }
    let pad = if hi > lo { (hi - lo) * 0.05 } else { (lo.abs() * 0.1).max(1.0) };
    Some((lo - pad, hi + pad))
}

/// How a curve is drawn, so that several of a color can be told apart.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Line {
    Solid,
    Dashed,
    Dotted,
}

/// One curve: its name, color and value in every frame it has (NaN: a gap).
pub struct Curve {
    /// What it shows: "mean", "max", ...
    pub name: String,
    /// Whose it is, when more than one dataset is plotted.
    pub owner: Option<String>,
    pub color: Color32,
    pub line: Line,
    /// The frame numbers, one for each value.
    pub numbers: Vec<i64>,
    pub values: Vec<f32>,
    /// Drawn against a scale of its own on the right (a sum is far larger than what it is the sum of).
    pub right: bool,
}

impl Curve {
    /// What it is called where there is no table around it.
    pub fn label(&self) -> String {
        match &self.owner {
            Some(o) => format!("{o} {}", self.name),
            None => self.name.clone(),
        }
    }

    /// Its value at frame `n`, if it has the frame and a number there.
    pub fn at(&self, n: i64) -> Option<f32> {
        let i = self.numbers.iter().position(|&m| m == n)?;
        self.values.get(i).copied().filter(|v| v.is_finite())
    }
}

/// The curves as a CSV table: the frame number, then a column for each curve, named after `column`, the curve and
/// its dataset. A row for every frame any curve has. Where a curve has no value (a frame not read yet, one it does
/// not have, or no number there) the field is empty.
pub fn csv(column: &str, curves: &[Curve]) -> String {
    let field = |text: String| if text.contains([',', '"', '\n', '\r']) { format!("\"{}\"", text.replace('"', "\"\"")) } else { text };
    let mut out = String::from("frame");
    for c in curves {
        // The one curve of a particle is the attribute itself.
        let name = if c.name == column || c.name == "value" { column.to_string() } else { format!("{column} {}", c.name) };
        let name = match &c.owner {
            Some(o) => format!("{name} ({o})"),
            None => name,
        };
        out.push(',');
        out.push_str(&field(name));
    }
    out.push('\n');
    let mut numbers: Vec<i64> = curves.iter().flat_map(|c| c.numbers.iter().copied()).collect();
    numbers.sort_unstable();
    numbers.dedup();
    for n in numbers {
        out.push_str(&n.to_string());
        for c in curves {
            out.push(',');
            // (All the digits there are: this is for working with, not for reading at a glance.)
            if let Some(v) = c.at(n) {
                out.push_str(&format!("{v:?}"));
            }
        }
        out.push('\n');
    }
    out
}

/// Draw the curves over the frame numbers, with a line at `cursor`. Returns the frame number that was clicked
/// or dragged to.
pub fn draw(ui: &mut egui::Ui, curves: &[Curve], cursor: Option<i64>, notation: Notation) -> Option<i64> {
    let size = ui.available_size().max(vec2(100.0, 60.0));
    let (outer, response) = ui.allocate_exact_size(size, Sense::click_and_drag());
    let painter = ui.painter().with_clip_rect(outer);
    let margin = if curves.iter().any(|c| c.right) { 64.0 } else { 10.0 };
    let area = Rect::from_min_max(outer.min + vec2(64.0, 4.0), outer.max - vec2(margin, 18.0));
    let ink = ui.visuals().weak_text_color();
    let grid = Stroke::new(1.0, ink.gamma_multiply(0.25));
    painter.rect_stroke(area, 0.0, Stroke::new(1.0, ink.gamma_multiply(0.5)), egui::StrokeKind::Inside);
    // Every frame any curve has.
    let mut numbers: Vec<i64> = curves.iter().flat_map(|c| c.numbers.iter().copied()).collect();
    numbers.sort_unstable();
    numbers.dedup();
    let (Some(&first), Some(&last)) = (numbers.first(), numbers.last()) else { return None };
    let (first, last) = if last > first { (first as f64, last as f64) } else { (first as f64 - 1.0, first as f64 + 1.0) };
    let x = |n: f64| area.left() + ((n - first) / (last - first)) as f32 * area.width();
    let font = egui::FontId::proportional(11.0);
    for n in ticks(first, last, (area.width() / 90.0).max(2.0) as f64).into_iter().filter(|n| n.fract() == 0.0) {
        painter.line_segment([pos2(x(n), area.top()), pos2(x(n), area.bottom())], grid);
        painter.text(pos2(x(n), area.bottom() + 3.0), egui::Align2::CENTER_TOP, format!("{n}"), font.clone(), ink);
    }
    // The scale on the left, and the one on the right if a curve asks for it.
    let ranges = [false, true].map(|right| value_range(curves.iter().filter(|c| c.right == right).flat_map(|c| c.values.iter().copied())));
    if ranges == [None, None] {
        painter.text(area.center(), egui::Align2::CENTER_CENTER, "No values yet", font, ink);
        return None;
    }
    let y = |v: f32, right: bool| {
        let (lo, hi) = ranges[usize::from(right)].unwrap_or((0.0, 1.0));
        area.bottom() - (v - lo) / (hi - lo) * area.height()
    };
    for right in [false, true] {
        let Some((lo, hi)) = ranges[usize::from(right)] else { continue };
        // (The right scale is written in the color of its curve if it has one, and only the left one draws grid lines.)
        let mut on_right = curves.iter().filter(|c| c.right);
        let color = match (right, on_right.next(), on_right.next()) {
            (true, Some(c), None) => c.color,
            _ => ink,
        };
        for v in ticks(lo as f64, hi as f64, (area.height() / 35.0).max(2.0) as f64) {
            let at = y(v as f32, right);
            if !right {
                painter.line_segment([pos2(area.left(), at), pos2(area.right(), at)], grid);
            }
            let (x, align) = if right { (area.right() + 4.0, egui::Align2::LEFT_CENTER) } else { (area.left() - 4.0, egui::Align2::RIGHT_CENTER) };
            painter.text(pos2(x, at), align, notation.short(v as f32), font.clone(), color);
        }
    }
    for curve in curves {
        let stroke = Stroke::new(1.5, curve.color);
        let mut run: Vec<Pos2> = vec![];
        let flush = |run: &mut Vec<Pos2>| {
            match run.len() {
                0 => {}
                1 => {
                    painter.circle_filled(run[0], 2.0, curve.color);
                }
                _ => match curve.line {
                    Line::Solid => {
                        painter.add(egui::Shape::line(run.clone(), stroke));
                    }
                    Line::Dashed => {
                        painter.extend(egui::Shape::dashed_line(run, stroke, 7.0, 4.0));
                    }
                    Line::Dotted => {
                        painter.extend(egui::Shape::dashed_line(run, stroke, 1.5, 3.5));
                    }
                },
            }
            run.clear();
        };
        for (&n, &v) in curve.numbers.iter().zip(&curve.values) {
            if v.is_finite() {
                run.push(pos2(x(n as f64), y(v, curve.right)));
            } else {
                flush(&mut run);
            }
        }
        flush(&mut run);
    }
    // The frame shown.
    if let Some(n) = cursor.map(|n| n as f64).filter(|n| (first..=last).contains(n)) {
        let at = x(n);
        painter.line_segment([pos2(at, area.top()), pos2(at, area.bottom())], Stroke::new(1.5, ui.visuals().selection.stroke.color));
        for c in curves {
            if let Some(v) = c.at(n as i64) {
                painter.circle_filled(pos2(at, y(v, c.right)), 3.0, c.color);
            }
        }
    }
    // The frame under the pointer.
    let frame_at = |p: Pos2| {
        let n = first + ((p.x - area.left()) / area.width()).clamp(0.0, 1.0) as f64 * (last - first);
        numbers.iter().copied().min_by(|a, b| (*a as f64 - n).abs().total_cmp(&(*b as f64 - n).abs()))
    };
    if let Some(p) = response.hover_pos().filter(|p| area.contains(*p))
        && let Some(n) = frame_at(p)
    {
        painter.line_segment([pos2(x(n as f64), area.top()), pos2(x(n as f64), area.bottom())], Stroke::new(1.0, ink));
        let lines: Vec<String> = std::iter::once(format!("frame {n}"))
            .chain(curves.iter().filter(|c| c.numbers.contains(&n)).map(|c| format!("{} {}", c.label(), c.at(n).map_or("-".into(), |v| notation.exact(v)))))
            .collect();
        response.clone().on_hover_text_at_pointer(lines.join("\n"));
    }
    let pointer = response.interact_pointer_pos().filter(|_| response.clicked() || response.dragged());
    pointer.and_then(frame_at)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::RunUi;

    fn names(n: &[&str]) -> Vec<String> {
        n.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn curves_become_a_table_with_a_row_per_frame_and_gaps_left_empty() {
        let curve = |name: &str, numbers: Vec<i64>, values: Vec<f32>| Curve {
            name: name.into(),
            owner: None,
            color: Color32::WHITE,
            line: Line::Solid,
            numbers,
            values,
            right: false,
        };
        let table = csv("p", &[curve("min", vec![3, 4, 7], vec![1.5, f32::NAN, 1.0e-9]), curve("sum", vec![3, 4, 7], vec![2.0, f32::INFINITY, -3.0e12])]);
        assert_eq!(table, "frame,p min,p sum\n3,1.5,2.0\n4,,\n7,1e-9,-3000000000000.0\n");
        assert_eq!(csv("a,\"b\"", &[curve("value", vec![1], vec![0.1])]), "frame,\"a,\"\"b\"\"\"\n1,0.1\n", "a name with commas or quotes is quoted");
        // Datasets with frames of their own: a row for every frame there is, named after the dataset.
        let mut a = curve("mean", vec![1, 2], vec![10.0, 20.0]);
        let mut b = curve("mean", vec![2, 3], vec![5.0, 6.0]);
        (a.owner, b.owner) = (Some("sum".into()), Some("cont".into()));
        assert_eq!(csv("v", &[a, b]), "frame,v mean (sum),v mean (cont)\n1,10.0,\n2,20.0,5.0\n3,,6.0\n");
    }

    fn whole(columns: &[String], positions: &[Vec3], attrs: &[Attribute], cut: &Cut, q: Option<u32>) -> Vec<Cell> {
        row(columns, Subject::All, positions, attrs, cut, q).cells
    }

    #[test]
    fn a_frame_keeps_the_spread_of_the_dataset_or_the_values_of_one_particle() {
        let positions = [Vec3::new(1.0, 0.0, 0.0), Vec3::new(3.0, 0.0, 0.0), Vec3::new(8.0, 0.0, 0.0)];
        let attrs = [Attribute::new("p", vec![2.0, f32::NAN, 4.0]), Attribute::new("id", vec![5.0, 6.0, 7.0])];
        let columns = names(&["p", "x", "gone"]);
        let all = whole(&columns, &positions, &attrs, &Cut::default(), None);
        assert_eq!((&all[0][..4], &all[1][..4]), (&[2.0, 3.0, 4.0, 6.0][..], &[1.0, 4.0, 8.0, 12.0][..]), "what is no number does not count");
        assert!(all[1][LOW].is_nan(), "no quantiles unless asked for");
        let all = whole(&columns, &positions, &attrs, &Cut::default(), Some(25));
        assert_eq!((all[1][LOW], all[1][HIGH]), (2.0, 5.5));
        assert!(all[2][MEAN].is_nan());
        let one = row(&columns, Subject::Particle(0, Some(7.0)), &positions, &attrs, &Cut::default(), None).cells;
        assert!(one[0].iter().all(|&v| v == 4.0) && one[1].iter().all(|&v| v == 8.0), "found by its id");
        let gone = row(&columns, Subject::Particle(0, Some(99.0)), &positions, &attrs, &Cut::default(), None).cells;
        assert!(gone[1][MEAN].is_nan());
        assert!(row(&columns, Subject::Particle(1, None), &positions, &attrs, &Cut::default(), None).cells[0][MEAN].is_nan());
        assert!(Subject::Particle(0, Some(7.0)).same(&Subject::Particle(2, Some(7.0))));
        assert!(!Subject::Particle(0, None).same(&Subject::Particle(2, None)));
    }

    #[test]
    fn the_whole_dataset_is_measured_after_what_the_modifiers_do() {
        let positions: Vec<Vec3> = (0..6).map(|i| Vec3::new(i as f32, 0.0, 0.0)).collect();
        let attrs = [Attribute::new("p", (0..6).map(|i| 10.0 * i as f32).collect())];
        let columns = names(&["p", "x"]);
        let spread = |cut: &Cut| {
            let c = whole(&columns, &positions, &attrs, cut, None);
            [c[0][MIN], c[0][MAX], c[1][MIN], c[1][MAX]]
        };
        // Moved by 100: coordinates are read where the points are drawn.
        let model = Mat4::from_translation(Vec3::new(100.0, 0.0, 0.0));
        assert_eq!(spread(&Cut { model, ..Cut::default() }), [0.0, 50.0, 100.0, 105.0]);
        // A clip in the world that keeps x <= 103, and a threshold on p.
        assert_eq!(spread(&Cut { model, planes: vec![[-1.0, 0.0, 0.0, 103.0]], ..Cut::default() }), [0.0, 30.0, 100.0, 103.0]);
        assert_eq!(spread(&Cut { threshold: Some(("p".into(), 15.0, 45.0, false)), ..Cut::default() }), [20.0, 40.0, 2.0, 4.0]);
        assert_eq!(spread(&Cut { threshold: Some(("x".into(), 4.5, 9.0, false)), ..Cut::default() }), [50.0, 50.0, 5.0, 5.0]);
        // Inverted, what lies outside the range is what stays.
        assert_eq!(spread(&Cut { threshold: Some(("p".into(), 15.0, 45.0, true)), ..Cut::default() }), [0.0, 50.0, 0.0, 5.0]);
        assert!(spread(&Cut { threshold: Some(("p".into(), 900.0, 901.0, false)), ..Cut::default() })[0].is_nan(), "nothing left");
        // A mesh clip: a grid whose lower half in x counts as inside, over x from 0 to 6.
        let n = kf_render::CLIP_VOLUME_RES;
        let data: Vec<u8> = (0..n * n * n).map(|i| if i % n < n / 2 { 255 } else { 0 }).collect();
        let from_world = Mat4::from_scale(Vec3::new(1.0 / 6.0, 1.0, 1.0)) * Mat4::from_translation(Vec3::new(0.0, 0.5, 0.5));
        let cut = |inside| Cut { mesh: Some((1, [0; 16], inside)), grid: Some((from_world, Arc::new(data.clone()))), ..Cut::default() };
        assert_eq!(spread(&cut(true))[..2], [0.0, 20.0]);
        assert_eq!(spread(&cut(false))[..2], [30.0, 50.0]);
    }

    #[test]
    fn percentiles_are_those_of_the_sorted_values() {
        // Evenly spread, piled up at one value, with one value far beyond the rest, and hardly any.
        let spread: Vec<f32> = (0..100_000u32).map(|i| (i.wrapping_mul(2_654_435_761) % 1_000_003) as f32 * 0.001 - 300.0).collect();
        let mut piled = vec![0.0f32; 5000];
        piled.extend((0..500).map(|i| i as f32));
        let mut outlier = spread.clone();
        outlier[77] = 1e30;
        for values in [spread, piled, outlier, vec![3.0, 1.0], vec![2.0]] {
            let mut sorted = values.clone();
            sorted.sort_by(f32::total_cmp);
            let want = |p: u32| {
                let (a, b, t) = place(p, sorted.len());
                sorted[a] + (sorted[b] - sorted[a]) * t
            };
            for q in [1u32, 10, 25, 49, 50] {
                let cell = stats(values.iter().copied(), Some(q));
                assert_eq!((cell[LOW], cell[HIGH]), (want(q), want(100 - q)), "{q} % of {} values", values.len());
            }
        }
        // A large cloud is worked through by several threads, with the columns kept in order.
        let positions: Vec<Vec3> = (0..30_000).map(|i| Vec3::new(i as f32, 2.0 * i as f32, 3.0)).collect();
        let r = whole(&names(&["x", "y", "z"]), &positions, &[], &Cut::default(), Some(10));
        assert_eq!((r[0][MAX], r[1][MAX], r[2][LOW]), (29_999.0, 59_998.0, 3.0));
    }

    #[test]
    fn grid_lines_fall_on_round_numbers_and_flat_curves_get_room() {
        assert_eq!(ticks(0.0, 100.0, 5.0), [0.0, 20.0, 40.0, 60.0, 80.0, 100.0]);
        assert_eq!(ticks(-0.3, 0.3, 3.0), [-0.2, 0.0, 0.2]);
        assert!(ticks(1.0, 1.0, 4.0).is_empty());
        assert_eq!(value_range([5.0, 5.0].into_iter()), Some((4.0, 6.0)));
        assert_eq!(value_range([0.0, 10.0, f32::NAN].into_iter()), Some((-0.5, 10.5)));
        assert_eq!(value_range([f32::NAN].into_iter()), None);
    }

    #[test]
    fn a_click_in_the_plot_names_the_nearest_frame() {
        let ctx = egui::Context::default();
        let numbers = [0i64, 10, 20, 30];
        let mut picked = None;
        let mut run = |events: Vec<egui::Event>, t: f64| {
            let input = egui::RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(474.0, 200.0))), time: Some(t), events, ..Default::default() };
            let _ = ctx.run_ui_clean(input, |ui| {
                let curves = [
                    Curve {
                        name: "value".into(),
                        owner: None,
                        color: Color32::WHITE,
                        line: Line::Solid,
                        numbers: numbers.to_vec(),
                        values: vec![1.0, f32::NAN, 3.0, 4.0],
                        right: false,
                    },
                    Curve {
                        name: "sum".into(),
                        owner: None,
                        color: Color32::RED,
                        line: Line::Dashed,
                        numbers: numbers.to_vec(),
                        values: vec![100.0; 4],
                        right: true,
                    },
                ];
                if let Some(n) = draw(ui, &curves, Some(10), Notation::Auto) {
                    picked = Some(n);
                }
            });
        };
        let button = |pos, pressed| egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE };
        run(vec![], 0.1);
        // About two thirds along.
        let at = pos2(300.0, 90.0);
        run(vec![egui::Event::PointerMoved(at)], 0.2);
        run(vec![button(at, true)], 0.3);
        run(vec![button(at, false)], 0.4);
        run(vec![], 0.5);
        assert_eq!(picked, Some(20));
    }
}
