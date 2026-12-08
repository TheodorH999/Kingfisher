//! What is drawn over the 3D view: stats, the color bar and the handles of clips; and the mouse wheel.
use super::*;
use crate::overlay;

/// Which pixel of the viewport image the screen position `p` is, or `None` outside it.
pub(crate) fn viewport_pixel(p: egui::Pos2, rect: egui::Rect, pixels_per_point: f32, size: [u32; 2]) -> Option<[u32; 2]> {
    if !rect.contains(p) {
        return None;
    }
    let (x, y) = ((p.x - rect.min.x) * pixels_per_point, (p.y - rect.min.y) * pixels_per_point);
    Some([(x.max(0.0) as u32).min(size[0].saturating_sub(1)), (y.max(0.0) as u32).min(size[1].saturating_sub(1))])
}

/// The corner readout: CPU frame time, GPU memory of what is drawn, and how much that is.
#[allow(clippy::too_many_arguments)]
pub(crate) fn stats_text(frame_ms: f32, gpu_bytes: u64, objects: usize, vertices: usize, rss: u64, total: u64, held: bool, loading: &str) -> String {
    let count = if vertices >= 1_000_000 {
        format!("{:.1}M", vertices as f64 / 1e6)
    } else if vertices >= 10_000 {
        format!("{:.0}k", vertices as f64 / 1e3)
    } else {
        vertices.to_string()
    };
    let mut s = format!(
        "{frame_ms:.1} ms/frame\nGPU {}\nRAM {} of {}\n{objects} object(s), {count} verts/points",
        fmt_bytes(gpu_bytes),
        fmt_bytes(rss),
        fmt_bytes(total)
    );
    s += loading;
    if held {
        s += "\nLOW MEMORY: loading paused";
    }
    s
}

/// Where the stats box of size `size` goes: the bottom right corner of the viewport, inside a margin.
pub(crate) fn stats_position(viewport: egui::Rect, size: egui::Vec2) -> egui::Pos2 {
    let margin = egui::vec2(12.0, 12.0);
    let min = viewport.right_bottom() - margin - size;
    // A viewport smaller than the box keeps the box's top-left corner on screen.
    egui::pos2(min.x.max(viewport.left()), min.y.max(viewport.top()))
}

pub(crate) fn draw_stats(ui: &egui::Ui, rect: egui::Rect, text: &str, warn: bool) {
    let colour = if warn { egui::Color32::from_rgb(255, 140, 120) } else { egui::Color32::from_gray(210) };
    let galley = ui.painter().layout_no_wrap(text.to_owned(), egui::FontId::monospace(11.0), colour);
    // At least as wide as 38 characters, so that numbers gaining a digit do not make the box jump about.
    let min_width = ui.painter().layout_no_wrap("0".repeat(38), egui::FontId::monospace(11.0), colour).size().x;
    let size = egui::vec2(galley.size().x.max(min_width), galley.size().y);
    let pos = stats_position(rect, size);
    ui.painter().rect_filled(egui::Rect::from_min_size(pos, size).expand(4.0), 3.0, egui::Color32::from_black_alpha(110));
    ui.painter().galley(pos, galley, egui::Color32::WHITE);
}

/// Vertical colorbar with tick labels in the right part of the viewport.
/// The value at fraction `t` (0 = bottom, 1 = top) along the colour bar.
pub(crate) fn colorbar_value(cb: &Colorbar, t: f32) -> f32 {
    if cb.log && cb.lo > 0.0 { cb.lo * (cb.hi / cb.lo).powf(t) } else { cb.lo + t * (cb.hi - cb.lo) }
}

/// The size of a color bar that was never resized: its length as a share of the picture's width, and its
/// thickness as a share of the height.
pub(crate) const COLORBAR_SIZE: egui::Vec2 = egui::vec2(0.35, 0.02);

/// A size a color bar may have.
pub(crate) fn colorbar_size_limit(size: egui::Vec2) -> egui::Vec2 {
    if !size.x.is_finite() || !size.y.is_finite() {
        return COLORBAR_SIZE;
    }
    egui::vec2(size.x.clamp(0.08, 0.95), size.y.clamp(0.005, 0.2))
}

/// Where a color bar goes in `area`: the block with its title and numbers, and the bar of colors in it.
/// `at` is the place of the block's middle as a fraction of the area (it is kept inside, with a small margin),
/// `size` that of the bar (see [`COLORBAR_SIZE`]) and `s` how large the text is, 1 being 12 points. The size
/// of the text makes room around the bar but does not change the bar.
pub(crate) fn colorbar_layout(area: egui::Rect, at: egui::Vec2, size: egui::Vec2, s: f32) -> (egui::Rect, egui::Rect) {
    let size = colorbar_size_limit(size);
    let bar = egui::vec2((size.x * area.width()).min(area.width() - 20.0 - 24.0 * s).max(20.0), (size.y * area.height()).max(4.0));
    let outer = egui::vec2(bar.x + 24.0 * s, bar.y + 42.0 * s);
    let room = area.shrink(10.0);
    let c = area.min + at * area.size();
    let min = egui::pos2(
        (c.x - outer.x / 2.0).clamp(room.left(), (room.right() - outer.x).max(room.left())),
        (c.y - outer.y / 2.0).clamp(room.top(), (room.bottom() - outer.y).max(room.top())),
    );
    (egui::Rect::from_min_size(min, outer), egui::Rect::from_min_size(min + egui::vec2(12.0, 16.0) * s, bar))
}

/// The color bar along the bottom of the viewport (or wherever it was dragged to), with no background:
/// the text has a dark edge instead so that it reads on any picture. Dragging it moves it (`at`); dragging
/// the corner of the bar changes its length and thickness (`size`), and double-clicking there resets them.
pub(crate) fn draw_colorbar(ui: &mut egui::Ui, area: egui::Rect, cb: &Colorbar, at: &mut egui::Vec2, size: &mut egui::Vec2, s: f32) {
    use egui::{Align2, Color32, FontId, Pos2, Stroke, pos2, vec2};
    let (block, bar) = colorbar_layout(area, *at, *size, s);
    let grab = ui.interact(block, ui.scope_id().with("colorbar"), egui::Sense::drag());
    // (After the block, so that the corner wins over it.)
    let corner = egui::Rect::from_center_size(bar.right_bottom(), vec2(14.0, 14.0));
    let resize = ui.interact(corner, ui.scope_id().with("colorbar-size"), egui::Sense::click_and_drag());
    let resizing = resize.hovered() || resize.dragged();
    if resizing {
        ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeNwSe);
    } else if grab.hovered() || grab.dragged() {
        ui.ctx().set_cursor_icon(if grab.dragged() { egui::CursorIcon::Grabbing } else { egui::CursorIcon::Grab });
    }
    let painter = ui.painter_at(area);
    let text = |pos: Pos2, align: Align2, words: String, points: f32| {
        let font = FontId::proportional(points * s);
        for d in [vec2(-1.0, 0.0), vec2(1.0, 0.0), vec2(0.0, -1.0), vec2(0.0, 1.0)] {
            painter.text(pos + d, align, &words, font.clone(), Color32::from_black_alpha(200));
        }
        painter.text(pos, align, words, font, Color32::WHITE);
    };
    text(pos2(block.center().x, block.top() + 6.0 * s), Align2::CENTER_CENTER, cb.title.clone(), 12.0);

    // Gradient: high values to the right.
    const N: usize = 64;
    let mut mesh = egui::Mesh::default();
    for k in 0..=N {
        let t = k as f32 / N as f32;
        let [r, g, b] = kf_render::sample_ramp(&cb.ramp, t);
        let c = Color32::from_rgb(r, g, b);
        let x = bar.left() + bar.width() * t;
        mesh.colored_vertex(pos2(x, bar.top()), c);
        mesh.colored_vertex(pos2(x, bar.bottom()), c);
        if k > 0 {
            let i = (2 * k) as u32;
            mesh.add_triangle(i - 2, i - 1, i);
            mesh.add_triangle(i - 1, i + 1, i);
        }
    }
    painter.add(egui::Shape::mesh(mesh));
    painter.rect_stroke(bar, 0.0, Stroke::new(1.0, Color32::from_gray(200)), egui::StrokeKind::Outside);
    for k in 0..=4 {
        let t = k as f32 / 4.0;
        let x = bar.left() + t * bar.width();
        painter.line_segment([pos2(x, bar.bottom()), pos2(x, bar.bottom() + 4.0 * s)], Stroke::new(1.0, Color32::from_gray(200)));
        let align = match k {
            0 => Align2::LEFT_CENTER,
            4 => Align2::RIGHT_CENTER,
            _ => Align2::CENTER_CENTER,
        };
        let x = match k {
            0 => x - 6.0 * s,
            4 => x + 6.0 * s,
            _ => x,
        };
        text(pos2(x, bar.bottom() + 12.0 * s), align, cb.notation.short(colorbar_value(cb, t)), 11.0);
    }
    // The handle shows while the pointer is on the bar.
    if resizing || grab.hovered() {
        painter.rect(
            egui::Rect::from_center_size(bar.right_bottom(), vec2(8.0, 8.0)),
            1.0,
            Color32::WHITE,
            Stroke::new(1.0, Color32::BLACK),
            egui::StrokeKind::Middle,
        );
    }

    // Both go from where the bar is drawn, not from a place outside the view it was pushed back from.
    let to_at = |center: Pos2| ((center - area.min) / area.size().max(vec2(1.0, 1.0))).clamp(egui::Vec2::ZERO, egui::Vec2::splat(1.0));
    if resize.double_clicked() {
        *size = COLORBAR_SIZE;
    } else if resize.dragged() {
        // The corner follows the pointer; the opposite one stays where it is.
        let new = colorbar_size_limit((bar.size() + resize.drag_delta()) / area.size().max(vec2(1.0, 1.0)));
        let grown = new * area.size() - bar.size();
        *size = new;
        *at = to_at(block.center() + grown * 0.5);
    } else if grab.dragged() {
        *at = to_at(block.center() + grab.drag_delta());
    }
}

/// Draw the color bar into a rendered picture, at the same place and size relative to it as in the view.
pub(crate) fn burn_bar(rgba: &mut [u8], size: [u32; 2], text: &overlay::Overlay, cb: &Colorbar, at: egui::Vec2, bar_size: egui::Vec2) {
    let scale = text.bar_scale(size[1] as f32);
    let area = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(size[0] as f32, size[1] as f32));
    let (block, bar) = colorbar_layout(area, at, bar_size, scale);
    let values = [0, 1, 2, 3, 4].map(|k| cb.notation.short(colorbar_value(cb, k as f32 / 4.0)));
    let rect = |r: egui::Rect| [r.left(), r.top(), r.width(), r.height()];
    overlay::burn_colorbar(rgba, size, rect(block), rect(bar), scale, &cb.title, |t| kf_render::sample_ramp(&cb.ramp, t), &values);
}

/// The axes and scale bar over the view.
pub(crate) fn draw_axes(ui: &egui::Ui, area: egui::Rect, drawing: &crate::axes::Drawing) {
    let painter = ui.painter_at(area);
    let at = |p: glam::Vec2| area.min + egui::vec2(p.x, p.y);
    let colour = |c: [u8; 3]| egui::Color32::from_rgb(c[0], c[1], c[2]);
    for l in &drawing.lines {
        painter.line_segment([at(l.a), at(l.b)], egui::Stroke::new(l.width, colour(l.color)));
    }
    for t in &drawing.texts {
        let font = egui::FontId::proportional(t.size);
        for d in [egui::vec2(-1.0, 0.0), egui::vec2(1.0, 0.0), egui::vec2(0.0, -1.0), egui::vec2(0.0, 1.0)] {
            painter.text(at(t.at) + d, egui::Align2::CENTER_CENTER, &t.text, font.clone(), egui::Color32::from_black_alpha(200));
        }
        painter.text(at(t.at), egui::Align2::CENTER_CENTER, &t.text, font, colour(t.color));
    }
}

/// The text of renders over the view, laid out as it will be in the picture.
pub(crate) fn draw_overlay(ui: &egui::Ui, area: egui::Rect, text: &overlay::Overlay, lines: &[(overlay::Place, String)]) {
    let letters = text.letters(area.height());
    let painter = ui.painter_at(area);
    let font = egui::FontId::proportional(letters);
    let [r, g, b] = text.color;
    let widths: Vec<f32> = lines.iter().map(|l| painter.layout_no_wrap(l.1.clone(), font.clone(), egui::Color32::WHITE).size().x).collect();
    for (line, at) in lines.iter().zip(overlay::positions(lines, &widths, [area.width(), area.height()], letters)) {
        let at = area.min + egui::vec2(at[0], at[1]);
        for d in [egui::vec2(-1.0, 0.0), egui::vec2(1.0, 0.0), egui::vec2(0.0, -1.0), egui::vec2(0.0, 1.0)] {
            painter.text(at + d, egui::Align2::LEFT_TOP, &line.1, font.clone(), egui::Color32::from_black_alpha(200));
        }
        painter.text(at, egui::Align2::LEFT_TOP, &line.1, font.clone(), egui::Color32::from_rgb(r, g, b));
    }
}

/// The corners of a square of half-width `half` lying in the plane through `origin` with the given
/// normal, in order around the square. `None` if the normal has no direction.
pub(crate) fn clip_plane_quad(origin: Vec3, normal: Vec3, half: f32) -> Option<[Vec3; 4]> {
    let n = normal.try_normalize()?;
    let helper = if n.z.abs() < 0.9 { Vec3::Z } else { Vec3::X };
    let u = n.cross(helper).normalize();
    let v = n.cross(u);
    Some([origin - u * half - v * half, origin + u * half - v * half, origin + u * half + v * half, origin - u * half + v * half])
}

/// Screen position of a world point inside the viewport rect `area`.
pub(crate) fn to_screen(camera: &Camera, area: egui::Rect, p: Vec3) -> Option<egui::Pos2> {
    let aspect = area.width() / area.height().max(1.0);
    camera.project(p, aspect).map(|n| egui::pos2(area.left() + (n.x * 0.5 + 0.5) * area.width(), area.top() + (0.5 - n.y * 0.5) * area.height()))
}

/// The plane's drag handle: where the arrow starts and ends on screen, and its world length.
pub(crate) fn clip_handle(camera: &Camera, area: egui::Rect, plane: &ClipPlane, bounds: &Bounds) -> Option<(egui::Pos2, egui::Pos2, f32)> {
    let half = if bounds.radius() > 1e-9 { bounds.radius() * 0.75 } else { 1.0 };
    let n = plane.normal.try_normalize()? * if plane.invert { -1.0 } else { 1.0 };
    let len = half * 0.35;
    Some((to_screen(camera, area, plane.origin)?, to_screen(camera, area, plane.origin + n * len)?, len))
}

/// How far to move the plane along its arrow for a mouse drag of `drag` pixels. `origin`/`tip` are the
/// arrow's screen ends and `len` its world length.
pub(crate) fn sweep_distance(origin: egui::Pos2, tip: egui::Pos2, len: f32, drag: egui::Vec2) -> f32 {
    let axis = tip - origin;
    let l2 = axis.length_sq();
    if l2 < 1.0 {
        return 0.0;
    } // arrow seen end-on: no usable direction on screen
    drag.dot(axis) / l2 * len
}

/// A face of a clip box: where the line from the box's middle to the face's middle starts and ends on screen,
/// and the world length of that line. Dragging along it moves the face.
pub(crate) fn box_face_handle(
    camera: &Camera,
    area: egui::Rect,
    center: Vec3,
    size: Vec3,
    axis: usize,
    positive: bool,
) -> Option<(egui::Pos2, egui::Pos2, f32)> {
    let half = size.abs()[axis] * 0.5;
    let mut face = center;
    face[axis] += if positive { half } else { -half };
    // The line from the middle outwards is the way "outwards" is measured, so a short one is stretched to a usable length.
    Some((to_screen(camera, area, center)?, to_screen(camera, area, face)?, half.max(1e-9)))
}

/// Draw a clip box over the viewport: its edges, and a dot on every face.
pub(crate) fn draw_clip_box(ui: &egui::Ui, area: egui::Rect, camera: &Camera, plane: &ClipPlane, grabbed: bool) {
    use egui::{Color32, Stroke};
    let ClipShape::Box { center, size } = plane.shape else { return };
    let (lo, hi) = (center - size.abs() * 0.5, center + size.abs() * 0.5);
    let corner = |i: usize| Vec3::new(if i & 1 == 0 { lo.x } else { hi.x }, if i & 2 == 0 { lo.y } else { hi.y }, if i & 4 == 0 { lo.z } else { hi.z });
    let painter = ui.painter_at(area);
    let line = Color32::from_rgb(110, 195, 255);
    for i in 0..8usize {
        for bit in [1usize, 2, 4] {
            if i & bit == 0
                && let (Some(a), Some(b)) = (to_screen(camera, area, corner(i)), to_screen(camera, area, corner(i | bit)))
            {
                painter.line_segment([a, b], Stroke::new(1.5, line));
            }
        }
    }
    for (axis, positive) in (0..3).flat_map(|k| [(k, true), (k, false)]) {
        if let Some((_, tip, _)) = box_face_handle(camera, area, center, size, axis, positive) {
            dot(&painter, tip, if grabbed { 6.0 } else { 4.5 }, line);
        }
    }
}

/// Draw a clip plane over the viewport: a translucent square and an arrow along the kept side.
pub(crate) fn draw_clip_widget(ui: &egui::Ui, area: egui::Rect, camera: &Camera, plane: &ClipPlane, bounds: &Bounds, grabbed: bool) {
    use egui::{Color32, Shape, Stroke};
    // A bit smaller than the data's bounding sphere, so the whole square fits in the view when the data does.
    let half = if bounds.radius() > 1e-9 { bounds.radius() * 0.75 } else { 1.0 };
    let Some(quad) = clip_plane_quad(plane.origin, plane.normal, half) else { return };
    let to_screen = |p: Vec3| to_screen(camera, area, p);
    let painter = ui.painter_at(area);
    let (fill, line) = (Color32::from_rgba_unmultiplied(90, 170, 255, 36), Color32::from_rgb(110, 195, 255));
    if let Some(corners) = quad.iter().map(|p| to_screen(*p)).collect::<Option<Vec<_>>>() {
        painter.add(Shape::convex_polygon(corners, fill, Stroke::new(1.5, line)));
    }
    // The arrow points to the side that is kept.
    let n = plane.normal.try_normalize().unwrap_or(Vec3::X) * if plane.invert { -1.0 } else { 1.0 };
    if let (Some(a), Some(b)) = (to_screen(plane.origin), to_screen(plane.origin + n * half * 0.35)) {
        painter.line_segment([a, b], Stroke::new(2.0, line));
        dot(&painter, b, if grabbed { 7.0 } else { 5.0 }, line);
    }
}

/// The scrolling of this frame as it came from the device, both directions. egui folds it all into the horizontal
/// direction while Shift is down (that is how it scrolls text sideways), which would leave a trackpad only able to
/// move the view left and right.
pub(crate) fn raw_scroll(i: &egui::InputState) -> egui::Vec2 {
    i.events.iter().fold(egui::Vec2::ZERO, |sum, e| match e {
        egui::Event::MouseWheel { unit, delta, .. } => {
            sum + match unit {
                egui::MouseWheelUnit::Point => *delta,
                egui::MouseWheelUnit::Line => *delta * 40.0, // egui's own size of a line
                egui::MouseWheelUnit::Page => *delta * i.content_rect().height(),
            }
        }
        _ => sum,
    })
}

/// What a scroll (the wheel, or two fingers on a trackpad) does to the view: (pixels to zoom by, pixels to move
/// the view by). Plain scrolling zooms; with Shift it moves the view sideways and up or down, following the fingers
/// like a drag does (a mouse wheel only has the one direction, which a Mac turns sideways under Shift).
pub(crate) fn scroll_action(scroll: egui::Vec2, shift: bool) -> (f32, egui::Vec2) {
    if shift { (0.0, scroll) } else { (scroll.y, egui::Vec2::ZERO) }
}
