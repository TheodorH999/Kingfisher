//! The box with ticks around data, and the scale bar: worked out here as lines and texts on a picture of a
//! given size, which the view and the renders then draw the same way.
use crate::plot;
use crate::session::Axes;
use glam::{Vec2, Vec3};
use kf_core::Bounds;
use kf_render::Camera;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Line {
    pub a: Vec2,
    pub b: Vec2,
    pub width: f32,
    pub color: [u8; 3],
}

#[derive(Clone, Debug, PartialEq)]
pub struct Text {
    /// The middle of the text.
    pub at: Vec2,
    pub text: String,
    /// Height of the letters.
    pub size: f32,
    pub color: [u8; 3],
}

#[derive(Default, Debug)]
pub struct Drawing {
    pub lines: Vec<Line>,
    pub texts: Vec<Text>,
}

const NAMES: [&str; 3] = ["X", "Y", "Z"];

/// A tick's value with as many decimals as the step between ticks needs.
pub fn tick_text(value: f64, step: f64) -> String {
    let value = if value.abs() < step.abs() * 1e-6 { 0.0 } else { value };
    if value.abs() >= 1e6 || (step.abs() < 1e-4 && value != 0.0) {
        return format!("{value:.2e}");
    }
    let decimals = (0..8)
        .find(|&d| {
            let s = step * 10f64.powi(d);
            (s - s.round()).abs() < 1e-3 * s.abs().max(1.0) && s.round() != 0.0
        })
        .unwrap_or(4) as usize;
    format!("{value:.decimals$}")
}

/// The largest of 1, 2 or 5 times a power of ten that is no more than `x`.
pub fn round_length(x: f64) -> f64 {
    let unit = 10f64.powf(x.log10().floor());
    unit * [5.0, 2.0, 1.0].into_iter().find(|m| m * unit <= x * (1.0 + 1e-9)).unwrap_or(1.0)
}

/// Where world points land on a `size` picture.
struct View<'a> {
    camera: &'a Camera,
    size: Vec2,
}

impl View<'_> {
    fn at(&self, p: Vec3) -> Option<Vec2> {
        let n = self.camera.project(p, self.size.x / self.size.y.max(1.0))?;
        Some(Vec2::new((n.x * 0.5 + 0.5) * self.size.x, (0.5 - n.y * 0.5) * self.size.y))
    }

    /// Whether the face through `center` that looks along `normal` is seen from its front.
    fn sees(&self, center: Vec3, normal: Vec3) -> bool {
        let to_eye = if self.camera.ortho { self.camera.eye() - self.camera.target } else { self.camera.eye() - center };
        to_eye.normalize_or_zero().dot(normal) > 1e-4
    }
}

/// Add the box and ticks of `b` to `out`. `s` is the size of things: 1 for the view as it is on screen.
pub fn bounds_box(out: &mut Drawing, camera: &Camera, size: [f32; 2], b: &Bounds, axes: &Axes, s: f32) {
    let view = View { camera, size: Vec2::from(size) };
    if b.is_empty() || !(b.min.is_finite() && b.max.is_finite()) {
        return;
    }
    let s = s * axes.size;
    let corner = |at: [bool; 3]| Vec3::new(if at[0] { b.max.x } else { b.min.x }, if at[1] { b.max.y } else { b.min.y }, if at[2] { b.max.z } else { b.min.z });
    // Whether the face at the low or high side of an axis is turned to the viewer.
    let front = |axis: usize, high: bool| {
        let mut center = b.center();
        center[axis] = if high { b.max[axis] } else { b.min[axis] };
        let mut normal = Vec3::ZERO;
        normal[axis] = if high { 1.0 } else { -1.0 };
        view.sees(center, normal)
    };
    let center = view.at(b.center());
    for k in 0..3 {
        let (u, v) = ((k + 1) % 3, (k + 2) % 3);
        // The edge along axis `k` to label: on the outline of the box, the lowest one on screen (the
        // leftmost for the upright axis).
        let mut best: Option<(f32, Vec2, Vec2, Vec3)> = None;
        for (high_u, high_v) in [(false, false), (false, true), (true, false), (true, true)] {
            let mut ends = [[false; 3]; 2];
            for (i, end) in ends.iter_mut().enumerate() {
                (end[k], end[u], end[v]) = (i == 1, high_u, high_v);
            }
            let (Some(p0), Some(p1)) = (view.at(corner(ends[0])), view.at(corner(ends[1]))) else { continue };
            let seen = [front(u, high_u), front(v, high_v)];
            // An edge between two faces turned away lies behind the data: it is left out.
            if axes.box_lines && (seen[0] || seen[1]) {
                out.lines.push(Line { a: p0, b: p1, width: s, color: axes.color });
            }
            if seen[0] == seen[1] {
                continue;
            }
            let middle = (p0 + p1) * 0.5;
            let rank = if k == 2 { -middle.x + middle.y * 1e-3 } else { middle.y - middle.x * 1e-3 };
            if best.is_none_or(|b| rank > b.0) {
                best = Some((rank, p0, p1, corner(ends[0])));
            }
        }
        let (Some((_, p0, p1, low_end)), Some(center), true) = (best, center, axes.ticks) else { continue };
        let length = p0.distance(p1);
        // Seen end on there is nothing to put numbers along.
        if length < 40.0 * s {
            continue;
        }
        let along = (p1 - p0) / length;
        let mut away = Vec2::new(-along.y, along.x);
        if away.dot((p0 + p1) * 0.5 - center) < 0.0 {
            away = -away;
        }
        let (lo, hi) = (b.min[k] as f64, b.max[k] as f64);
        // About one number every so many points of the edge, and never fewer than two on it.
        let mut wanted = (length / (40.0 * s)).clamp(3.0, 10.0) as f64;
        let mut values = plot::ticks(lo, hi, wanted);
        while values.len() < 2 && hi > lo && wanted < 40.0 {
            wanted *= 2.0;
            values = plot::ticks(lo, hi, wanted);
        }
        let step = values.windows(2).next().map_or(hi - lo, |w| w[1] - w[0]);
        let mut reach: f32 = 0.0;
        for value in values {
            // Placed in space and then projected, so that perspective is right.
            let mut on_edge = low_end;
            on_edge[k] = value as f32;
            let Some(q) = view.at(on_edge) else { continue };
            out.lines.push(Line { a: q, b: q + away * 5.0 * s, width: s, color: axes.color });
            let text = tick_text(value, step);
            let half = Vec2::new(text.chars().count() as f32 * 3.0 * s, 6.0 * s);
            let off = 8.0 * s + away.x.abs() * half.x + away.y.abs() * half.y;
            reach = reach.max(off + away.x.abs() * half.x + away.y.abs() * half.y);
            out.texts.push(Text { at: q + away * off, text, size: 11.0 * s, color: [255; 3] });
        }
        let name = if axes.unit.is_empty() { NAMES[k].to_string() } else { format!("{} [{}]", NAMES[k], axes.unit) };
        let wide = name.chars().count() as f32 * 3.5 * s;
        out.texts.push(Text { at: (p0 + p1) * 0.5 + away * (reach + 8.0 * s + away.x.abs() * wide), text: name, size: 13.0 * s, color: [255; 3] });
    }
}

/// Add the scale bar in the lower left corner: a round length as it appears at the distance of `center`.
pub fn scale_bar(out: &mut Drawing, camera: &Camera, size: [f32; 2], center: Vec3, axes: &Axes, s: f32) {
    let view = View { camera, size: Vec2::from(size) };
    let s = s * axes.size;
    let probe = (camera.distance * 0.05).max(1e-9);
    let (Some(a), Some(b)) = (view.at(center), view.at(center + camera.right() * probe)) else { return };
    let per_unit = (a.distance(b) / probe) as f64;
    if !(per_unit.is_finite() && per_unit > 0.0) {
        return;
    }
    let world = round_length((size[0] * 0.2) as f64 / per_unit);
    let long = (world * per_unit) as f32;
    let from = Vec2::new(20.0 * s, size[1] - 20.0 * s);
    let to = from + Vec2::new(long, 0.0);
    out.lines.push(Line { a: from, b: to, width: 3.0 * s, color: axes.color });
    for end in [from, to] {
        out.lines.push(Line { a: end + Vec2::new(0.0, -6.0 * s), b: end + Vec2::new(0.0, 6.0 * s), width: 2.0 * s, color: axes.color });
    }
    let unit = if axes.unit.is_empty() { String::new() } else { format!(" {}", axes.unit) };
    out.texts.push(Text {
        at: (from + to) * 0.5 + Vec2::new(0.0, -13.0 * s),
        text: format!("{}{unit}", tick_text(world, world)),
        size: 13.0 * s,
        color: [255; 3],
    });
}

/// Everything the active axes modifiers draw. (Only one scale bar: they would lie on each other.)
pub fn drawing(camera: &Camera, size: [f32; 2], widgets: &[(Axes, Bounds)], s: f32) -> Drawing {
    let mut out = Drawing::default();
    for (axes, bounds) in widgets {
        bounds_box(&mut out, camera, size, bounds, axes, s);
    }
    if let Some((axes, bounds)) = widgets.iter().find(|w| w.0.scale_bar && !w.1.is_empty()) {
        scale_bar(&mut out, camera, size, bounds.center(), axes, s);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cube() -> Bounds {
        Bounds { min: Vec3::ZERO, max: Vec3::splat(1.0) }
    }

    fn camera() -> Camera {
        let mut c = Camera::default();
        c.fit_aspect(&cube(), 1.5);
        c
    }

    fn texts(d: &Drawing) -> Vec<&str> {
        d.texts.iter().map(|t| t.text.as_str()).collect()
    }

    #[test]
    fn a_box_seen_at_an_angle_shows_nine_edges_and_numbers_on_all_three_axes() {
        let axes = Axes { scale_bar: false, ..Axes::default() };
        let d = drawing(&camera(), [900.0, 600.0], &[(axes.clone(), cube())], 1.0);
        let edges = d.lines.iter().filter(|l| l.a.distance(l.b) > 20.0).count();
        assert_eq!(edges, 9, "the three behind are left out");
        for name in ["X [m]", "Y [m]", "Z [m]"] {
            assert!(texts(&d).contains(&name), "{:?}", texts(&d));
        }
        assert_eq!(texts(&d).iter().filter(|t| **t == "0.0" || **t == "0").count(), 3, "each axis starts at 0: {:?}", texts(&d));
        // The numbers lie outside the box as it appears.
        let middle = View { camera: &camera(), size: Vec2::new(900.0, 600.0) }.at(cube().center()).unwrap();
        assert!(d.texts.iter().all(|t| t.at.distance(middle) > 60.0));
        // Without ticks only the box is left, without the box only the numbers.
        let d = drawing(&camera(), [900.0, 600.0], &[(Axes { ticks: false, ..axes.clone() }, cube())], 1.0);
        assert!(d.texts.is_empty() && d.lines.len() == 9);
        let d = drawing(&camera(), [900.0, 600.0], &[(Axes { box_lines: false, ..axes }, cube())], 1.0);
        assert!(d.lines.iter().all(|l| l.a.distance(l.b) < 20.0) && !d.texts.is_empty());
    }

    #[test]
    fn seen_straight_on_the_axis_one_looks_along_gets_no_numbers() {
        let mut c = camera();
        c.ortho = true;
        c.set_direction(Vec3::Z);
        let d = drawing(&c, [900.0, 600.0], &[(Axes { scale_bar: false, unit: "m".into(), ..Axes::default() }, cube())], 1.0);
        let t = texts(&d);
        assert!(t.contains(&"X [m]") && t.contains(&"Y [m]") && !t.contains(&"Z [m]"), "{t:?}");
        // Nothing to draw around no data.
        assert!(drawing(&c, [900.0, 600.0], &[(Axes::default(), Bounds::EMPTY)], 1.0).lines.is_empty());
    }

    #[test]
    fn the_scale_bar_has_a_round_length_that_is_true_to_the_view() {
        assert_eq!([round_length(0.7), round_length(3.0), round_length(100.0), round_length(0.024)], [0.5, 2.0, 100.0, 0.02]);
        let mut c = camera();
        c.ortho = true;
        c.set_direction(Vec3::Z);
        let axes = Axes { box_lines: false, ticks: false, unit: "mm".into(), ..Axes::default() };
        let d = drawing(&c, [900.0, 600.0], &[(axes.clone(), cube())], 1.0);
        let bar = d.lines[0];
        let said: f32 = d.texts[0].text.trim_end_matches(" mm").parse().unwrap();
        // One unit of x in this view:
        let view = View { camera: &c, size: Vec2::new(900.0, 600.0) };
        let unit = view.at(Vec3::new(1.0, 0.5, 0.5)).unwrap().distance(view.at(Vec3::new(0.0, 0.5, 0.5)).unwrap());
        assert!((bar.a.distance(bar.b) - said * unit).abs() < 1.0, "{said} is {} long", bar.a.distance(bar.b));
        // A picture twice as large with things twice as large shows the same.
        let twice = drawing(&c, [1800.0, 1200.0], &[(axes, cube())], 2.0);
        assert_eq!(twice.texts[0].text, d.texts[0].text);
        assert!((twice.lines[0].a - d.lines[0].a * 2.0).length() < 1.0 && (twice.lines[0].b - d.lines[0].b * 2.0).length() < 1.0);
    }

    #[test]
    fn every_labelled_axis_has_at_least_two_numbers_however_short_it_looks() {
        let flat = Bounds { min: Vec3::new(-0.5, 0.0, 0.0), max: Vec3::new(1.61, 0.6, 0.11) };
        let mut c = Camera::default();
        c.fit_aspect(&flat, 1.5);
        let d = drawing(&c, [900.0, 600.0], &[(Axes { box_lines: false, scale_bar: false, ..Axes::default() }, flat)], 1.0);
        // (Each tick is a short line with its number; each axis adds a name.)
        let names = d.texts.iter().filter(|t| ["X [m]", "Y [m]", "Z [m]"].contains(&t.text.as_str())).count();
        assert!(names >= 2 && d.lines.len() >= 2 * names && d.texts.len() == d.lines.len() + names, "{:?}", d.texts);
    }

    #[test]
    fn tick_numbers_have_the_decimals_their_step_needs() {
        assert_eq!([tick_text(0.5, 0.25), tick_text(2.0, 1.0), tick_text(-1e-9, 0.1), tick_text(3e7, 1e7)], ["0.50", "2", "0.0", "3.00e7"]);
    }
}
