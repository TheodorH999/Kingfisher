//! Rulers in the viewport: a line between two points that can be dragged, and its length. Protractors: two
//! such lines from a corner, and the angle between them.
use crate::session::Ruler;
use crate::transform_gizmo::world_per_point;
use eframe::egui::{self, Color32, FontId, Pos2, Rect, Stroke, Vec2, vec2};
use glam::{Quat, Vec3};
use kf_render::Camera;

/// Radius of an end point's handle in points.
const HANDLE: f32 = 6.5;

/// Where `p` is moved to when the pointer drags it by `delta` points: it stays in the plane across the
/// view through its place, so it follows the pointer.
pub fn dragged(camera: &Camera, area: Rect, p: Vec3, delta: Vec2) -> Vec3 {
    let Some(per_point) = world_per_point(camera, area, p) else { return p };
    let forward = (camera.target - camera.eye()).normalize_or_zero();
    let right = camera.right();
    let up = right.cross(forward);
    p + (right * delta.x - up * delta.y) * per_point
}

/// The screen places of the ends, and of the corner of a protractor. `None` if one of them cannot be seen.
fn places(camera: &Camera, area: Rect, r: &Ruler) -> Option<Vec<Pos2>> {
    [Some(r.a), Some(r.b), r.corner].into_iter().flatten().map(|p| crate::to_screen(camera, area, p)).collect()
}

/// The arc that marks the angle: points from the one arm to the other, a third of the shorter arm out from the
/// corner. Empty while an arm has no length.
fn arc(corner: Vec3, a: Vec3, b: Vec3) -> Vec<Vec3> {
    let (Some(u), Some(v)) = ((a - corner).try_normalize(), (b - corner).try_normalize()) else { return vec![] };
    let radius = (a - corner).length().min((b - corner).length()) / 3.0;
    let turn = Quat::from_rotation_arc(u, v);
    (0..=32).map(|k| corner + Quat::IDENTITY.slerp(turn, k as f32 / 32.0) * u * radius).collect()
}

/// Draw a ruler or protractor and let its points be dragged. Returns true when it was grabbed (pressed or
/// dragged), so that it can be selected.
/// With `snapping` (Ctrl held) the end that is dragged goes to `snap`, the vertex nearest to the pointer, when there is
/// one, and a ring marks it.
#[allow(clippy::too_many_arguments)]
pub fn show(ui: &egui::Ui, camera: &Camera, area: Rect, r: &mut Ruler, selected: bool, text: &str, snapping: bool, snap: Option<Vec3>) -> bool {
    let Some(at) = places(camera, area, r) else { return false };
    let mut grabbed = false;
    let mut hot = [false; 3];
    for (i, &p) in at.iter().enumerate() {
        let id = ui.scope_id().with(("ruler-end", r.id, i));
        let handle = ui.interact(Rect::from_center_size(p, Vec2::splat(HANDLE * 3.0)), id, egui::Sense::click_and_drag());
        hot[i] = handle.hovered() || handle.dragged();
        if hot[i] {
            ui.ctx().set_cursor_icon(egui::CursorIcon::Grab);
        }
        if handle.dragged() && handle.drag_delta() != Vec2::ZERO {
            let point = match i {
                0 => Some(&mut r.a),
                1 => Some(&mut r.b),
                _ => r.corner.as_mut(),
            };
            if let Some(point) = point {
                *point = match snap.filter(|_| snapping) {
                    Some(to) => to,
                    None => dragged(camera, area, *point, handle.drag_delta()),
                };
            }
        }
        grabbed |= handle.is_pointer_button_down_on() || handle.clicked() || handle.dragged();
    }
    // Drawn from the places this frame ended up with.
    let Some(at) = places(camera, area, r) else { return grabbed };
    let painter = ui.painter_at(area);
    let colour = Color32::from_rgb(r.color[0], r.color[1], r.color[2]);
    let ring = if selected { Color32::from_rgb(255, 176, 64) } else { Color32::from_black_alpha(190) };
    let (pa, pb) = (at[0], at[1]);
    let lines: Vec<[Pos2; 2]> = match at.get(2) {
        Some(&c) => vec![[c, pa], [c, pb]],
        None => vec![[pa, pb]],
    };
    let curve: Vec<Pos2> = r.corner.map(|c| arc(c, r.a, r.b)).unwrap_or_default().into_iter().filter_map(|p| crate::to_screen(camera, area, p)).collect();
    for (width, stroke) in [(if selected { 4.5 } else { 3.5 }, if selected { Color32::WHITE } else { Color32::from_black_alpha(160) }), (1.6, colour)] {
        for line in &lines {
            painter.line_segment(*line, Stroke::new(width, stroke));
        }
        if curve.len() > 1 {
            painter.add(egui::Shape::line(curve.clone(), Stroke::new(width, stroke)));
        }
    }
    if snapping && let Some(to) = snap.and_then(|s| crate::to_screen(camera, area, s)) {
        let hot = hot.iter().any(|h| *h);
        if hot {
            painter.circle_stroke(to, HANDLE + 5.0, Stroke::new(2.0, Color32::from_rgb(255, 176, 64)));
        }
    }
    for (i, &p) in at.iter().enumerate() {
        crate::dot(&painter, p, HANDLE, if hot[i] { Color32::WHITE } else { colour });
        painter.circle_stroke(p, HANDLE, Stroke::new(if selected { 2.0 } else { 1.5 }, ring));
    }
    // (A line shows no reading.)
    if text.is_empty() {
        return grabbed;
    }
    let galley = painter.layout_no_wrap(text.to_owned(), FontId::monospace(12.0), Color32::WHITE);
    let centre = match at.get(2) {
        // The angle, just outside the middle of its arc.
        Some(&c) => curve.get(curve.len() / 2).map_or(c + vec2(0.0, -20.0), |&m| m + (m - c).normalized() * (galley.size().x * 0.5 + 8.0)),
        // The length, at the middle, off to one side of the line.
        None => {
            let along = (pb - pa).normalized();
            let side = if along.x.is_finite() { vec2(-along.y, along.x) } else { vec2(0.0, -1.0) };
            let side = if side.y > 0.0 { -side } else { side };
            pa.lerp(pb, 0.5) + side * (galley.size().y * 0.5 + 8.0)
        }
    };
    let text_rect = Rect::from_center_size(centre, galley.size());
    painter.rect_filled(text_rect.expand2(vec2(5.0, 2.0)), 4.0, Color32::from_black_alpha(170));
    painter.galley(text_rect.min, galley, Color32::WHITE);
    grabbed
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::{pos2, vec2};

    #[test]
    fn dragging_an_end_by_some_points_moves_it_by_as_many_on_screen() {
        for (ortho, distance) in [(false, 6.0), (true, 6.0), (false, 400.0)] {
            let cam = Camera { distance, yaw: 0.6, pitch: 0.4, ortho, ..Default::default() };
            let area = Rect::from_min_size(pos2(0.0, 0.0), vec2(800.0, 600.0));
            let p = Vec3::new(0.3, -0.2, 0.5);
            let before = crate::to_screen(&cam, area, p).unwrap();
            let q = dragged(&cam, area, p, vec2(40.0, -25.0));
            let after = crate::to_screen(&cam, area, q).unwrap();
            let moved = after - before;
            assert!((moved - vec2(40.0, -25.0)).length() < 1.0, "ortho {ortho}, distance {distance}: moved {moved:?}");
        }
    }

    #[test]
    fn the_length_is_the_distance_between_the_ends() {
        let r = Ruler {
            id: 1,
            name: "r".into(),
            a: Vec3::new(1.0, 2.0, 3.0),
            b: Vec3::new(4.0, 6.0, 3.0),
            corner: None,
            line: false,
            visible: true,
            color: [255; 3],
            group: None,
            place: crate::session::Place::End,
        };
        assert_eq!(r.length(), 5.0);
    }

    #[test]
    fn a_protractor_has_the_angle_between_its_arms_and_an_arc_from_one_to_the_other() {
        let corner = Vec3::new(1.0, 1.0, 1.0);
        let with = |a: Vec3, b: Vec3| Ruler {
            id: 1,
            name: "p".into(),
            a: corner + a,
            b: corner + b,
            corner: Some(corner),
            line: false,
            visible: true,
            color: [255; 3],
            group: None,
            place: crate::session::Place::End,
        };
        for (b, degrees) in [(Vec3::Y, 90.0), (Vec3::new(1.0, 1.0, 0.0), 45.0), (Vec3::X * 5.0, 0.0), (-Vec3::X, 180.0)] {
            let r = with(Vec3::X * 3.0, b);
            assert!((r.angle().unwrap() - degrees).abs() < 1e-3, "{degrees}: {:?}", r.angle());
            let points = arc(corner, r.a, r.b);
            let radius = b.length().min(3.0) / 3.0;
            assert!(points.iter().all(|p| (p.distance(corner) - radius).abs() < 1e-4));
            assert!(points[0].distance(corner + Vec3::X * radius) < 1e-4 && points[32].distance(corner + b.normalize() * radius) < 1e-3, "{degrees}");
        }
        // An arm of no length has no angle.
        assert_eq!(with(Vec3::ZERO, Vec3::Y).angle(), None);
        assert!(arc(corner, corner, corner + Vec3::Y).is_empty());
    }

    #[test]
    fn rulers_get_colors_that_differ_from_each_other() {
        let colors: Vec<[u8; 3]> = (1..=8).map(crate::session::ruler_color).collect();
        for (i, a) in colors.iter().enumerate() {
            for b in &colors[i + 1..] {
                let d: i32 = a.iter().zip(b).map(|(x, y)| (*x as i32 - *y as i32).abs()).sum();
                assert!(d > 40, "{a:?} and {b:?} are too close");
            }
        }
    }
}
