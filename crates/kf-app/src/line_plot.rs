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

impl Curve {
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
}

impl LinePlot {
    pub fn new(ruler: u64, spec: Spec) -> Self {
        Self { ruler, spec, reference: None, y_range: None, samples: Samples::default(), key: None, locators: HashMap::new(), problem: None }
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
pub fn auto_range(s: &Samples, reference: Option<&Reference>) -> Option<(f32, f32)> {
    let ref_y = reference.map(|r| r.curve().1).unwrap_or_default();
    value_range(s.curves.iter().flat_map(|c| c.values.iter().copied()).chain(ref_y))
}

/// Draw the curves over the distance along the line, and the reference, if there is one.
pub fn draw(ui: &mut egui::Ui, s: &Samples, datasets: usize, reference: Option<&Reference>, y_range: Option<(f32, f32)>, notation: Notation) {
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
    let Some((lo_y, hi_y)) = y_range.filter(|r| r.1 > r.0).or_else(|| auto_range(s, reference)) else {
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
    for (i, c) in s.curves.iter().enumerate() {
        draw_line(&s.distance, &c.values, COLORS[i % COLORS.len()], Line::Solid);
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
