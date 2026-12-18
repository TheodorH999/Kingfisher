//! A small histogram with draggable range handles, used to pick colour and threshold ranges.
use eframe::egui::{self, Color32, Pos2, Rect, Sense, Stroke, pos2, vec2};

/// Number of bins drawn.
pub const BINS: usize = 64;

/// Position of `v` along `axis` as 0..1 (logarithmic spacing if `log` and the axis is positive).
pub fn frac(v: f32, axis: [f32; 2], log: bool) -> f32 {
    let t = if log && axis[0] > 0.0 {
        (v.max(1e-38).ln() - axis[0].ln()) / (axis[1].ln() - axis[0].ln()).max(1e-30)
    } else {
        (v - axis[0]) / (axis[1] - axis[0]).max(1e-30)
    };
    t.clamp(0.0, 1.0)
}

/// The value at 0..1 along `axis`; the inverse of [`frac`].
pub fn value_at(t: f32, axis: [f32; 2], log: bool) -> f32 {
    let t = t.clamp(0.0, 1.0);
    if log && axis[0] > 0.0 { axis[0] * (axis[1] / axis[0]).powf(t) } else { axis[0] + t * (axis[1] - axis[0]) }
}

/// Count how many values fall in each of `bins` equal (or, if `log`, equal-ratio) steps of `axis`.
/// Values outside the axis, and non-finite ones, are not counted.
pub fn bin_values(values: &[f32], axis: [f32; 2], log: bool, bins: usize) -> Vec<u32> {
    let mut out = vec![0u32; bins];
    if bins == 0 || axis[0].is_nan() || axis[1].is_nan() || axis[1] <= axis[0] {
        return out;
    }
    let log = log && axis[0] > 0.0;
    for &v in values {
        if !v.is_finite() || v < axis[0] || v > axis[1] || (log && v <= 0.0) {
            continue;
        }
        let i = (frac(v, axis, log) * bins as f32) as usize;
        out[i.min(bins - 1)] += 1;
    }
    out
}

/// The smallest value above zero, and how many are at or below zero (a log axis has no place for them).
pub fn positive_part(values: &[f32]) -> (Option<f32>, usize) {
    let mut smallest = f32::INFINITY;
    let mut below = 0;
    for &v in values {
        if v > 0.0 {
            smallest = smallest.min(v);
        } else if v <= 0.0 {
            below += 1;
        }
    }
    (Some(smallest).filter(|s| s.is_finite()), below)
}

/// Draw the histogram of `counts` over `axis` with the chosen `range` highlighted and two handles to
/// drag. Returns true when the range changed.
pub fn show(ui: &mut egui::Ui, salt: &str, counts: &[u32], axis: [f32; 2], range: &mut [f32; 2], log: bool) -> bool {
    let width = ui.available_width().clamp(120.0, 400.0);
    let (rect, _) = ui.allocate_exact_size(vec2(width, 54.0), Sense::hover());
    let painter = ui.painter_at(rect.expand(6.0));
    painter.rect_filled(rect, 2.0, Color32::from_black_alpha(90));
    let log = log && axis[0] > 0.0;
    let x_of = |v: f32| rect.left() + frac(v, axis, log) * rect.width();
    let (x0, x1) = (x_of(range[0]), x_of(range[1]));
    let peak = counts.iter().copied().max().unwrap_or(0).max(1) as f32;
    let n = counts.len().max(1);
    for (i, &c) in counts.iter().enumerate() {
        let (l, r) = (rect.left() + rect.width() * i as f32 / n as f32, rect.left() + rect.width() * (i + 1) as f32 / n as f32);
        // Counts span orders of magnitude; the square root keeps small groups visible.
        let h = (c as f32 / peak).sqrt() * (rect.height() - 4.0);
        let inside = r >= x0 && l <= x1;
        let colour = if inside { Color32::from_rgb(120, 170, 230) } else { Color32::from_gray(90) };
        painter.rect_filled(Rect::from_min_max(pos2(l, rect.bottom() - h), pos2((r - 0.5).max(l + 0.5), rect.bottom())), 0.0, colour);
    }
    let mut changed = false;
    for (k, x) in [(0usize, x0), (1usize, x1)] {
        let grab = Rect::from_center_size(pos2(x, rect.center().y), vec2(12.0, rect.height()));
        let resp = ui.interact(grab, ui.make_persistent_id((salt, k)), Sense::drag());
        if resp.hovered() || resp.dragged() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
        }
        if resp.dragged()
            && let Some(p) = resp.interact_pointer_pos()
        {
            let v = value_at((p.x - rect.left()) / rect.width().max(1.0), axis, log);
            // The handles may meet but not cross.
            range[k] = if k == 0 { v.min(range[1]) } else { v.max(range[0]) };
            changed = true;
        }
        let colour = if resp.hovered() || resp.dragged() { Color32::WHITE } else { Color32::from_rgb(240, 200, 90) };
        painter.line_segment([Pos2::new(x, rect.top()), Pos2::new(x, rect.bottom())], Stroke::new(2.0, colour));
    }
    changed
}

/// A histogram of `counts` over `axis` with a marker for each of `levels`, in its own color, to drag. Returns true when
/// a level changed.
pub fn show_levels(ui: &mut egui::Ui, salt: &str, counts: &[u32], axis: [f32; 2], levels: &mut [f32], colors: &[Color32], log: bool) -> bool {
    let width = ui.available_width().clamp(120.0, 400.0);
    let (rect, _) = ui.allocate_exact_size(vec2(width, 60.0), Sense::hover());
    ui.add_space(0.0);
    let painter = ui.painter_at(rect.expand(8.0));
    painter.rect_filled(rect, 2.0, Color32::from_black_alpha(90));
    let log = log && axis[0] > 0.0;
    let peak = counts.iter().copied().max().unwrap_or(0).max(1) as f32;
    let n = counts.len().max(1);
    for (i, &c) in counts.iter().enumerate() {
        let (l, r) = (rect.left() + rect.width() * i as f32 / n as f32, rect.left() + rect.width() * (i + 1) as f32 / n as f32);
        let h = (c as f32 / peak).sqrt() * (rect.height() - 8.0);
        painter.rect_filled(Rect::from_min_max(pos2(l, rect.bottom() - h), pos2((r - 0.5).max(l + 0.5), rect.bottom())), 0.0, Color32::from_gray(90));
    }
    let mut changed = false;
    for (k, level) in levels.iter_mut().enumerate() {
        let x = rect.left() + frac(*level, axis, log) * rect.width();
        let grab = Rect::from_center_size(pos2(x, rect.center().y), vec2(14.0, rect.height() + 12.0));
        let resp = ui.interact(grab, ui.make_persistent_id((salt, k)), Sense::drag());
        if resp.hovered() || resp.dragged() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
        }
        if resp.dragged()
            && let Some(p) = resp.interact_pointer_pos()
        {
            *level = value_at((p.x - rect.left()) / rect.width().max(1.0), axis, log);
            changed = true;
        }
        let color = colors[k % colors.len().max(1)];
        painter.line_segment([pos2(x, rect.top()), pos2(x, rect.bottom())], Stroke::new(2.0, color));
        painter.circle_filled(pos2(x, rect.top()), if resp.hovered() || resp.dragged() { 5.5 } else { 4.5 }, color);
    }
    changed
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frac_and_value_at_are_inverse_for_linear_and_log_axes() {
        for (axis, log) in [([2.0, 10.0], false), ([1.0, 1000.0], true), ([-5.0, 5.0], false)] {
            for t in [0.0, 0.25, 0.5, 1.0] {
                let v = value_at(t, axis, log);
                assert!((frac(v, axis, log) - t).abs() < 1e-5, "axis {axis:?} log {log} t {t}");
            }
        }
        assert!((value_at(0.5, [1.0, 100.0], true) - 10.0).abs() < 1e-3);
        // A log axis that is not positive falls back to linear.
        assert_eq!(value_at(0.5, [-1.0, 1.0], true), 0.0);
        assert_eq!(frac(7.0, [0.0, 1.0], false), 1.0, "clamped");
    }

    #[test]
    fn a_log_axis_starts_at_the_smallest_value_above_zero() {
        assert_eq!(positive_part(&[3.0, 0.0, -2.0, 0.5, f32::NAN, f32::INFINITY]), (Some(0.5), 2));
        assert_eq!(positive_part(&[-1.0, 0.0]), (None, 2));
    }

    #[test]
    fn bins_count_each_finite_value_in_range_once() {
        let v = [0.0, 0.1, 0.5, 0.99, 1.0, 1.5, -1.0, f32::NAN, f32::INFINITY];
        let h = bin_values(&v, [0.0, 1.0], false, 4);
        assert_eq!(h, vec![2, 0, 1, 2], "0.0 and 0.1 | 0.5 | 0.99 and 1.0 (top edge in the last bin)");
        // Log bins: 1, 10, 100 over [1, 100] with two bins land in [1,10) and [10,100].
        assert_eq!(bin_values(&[1.0, 3.0, 10.0, 100.0, -4.0, 0.0], [1.0, 100.0], true, 2), vec![2, 2]);
        assert_eq!(bin_values(&[1.0], [1.0, 1.0], false, 4), vec![0; 4], "empty axis");
    }
}
