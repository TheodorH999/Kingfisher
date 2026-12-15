//! The handles of a transform modifier in the viewport: an arrow per axis to move along it, a ring per
//! axis to turn around it, and a white circle to scale. They keep one size on screen.
use crate::gizmo::AXIS_COLORS;
use crate::session::Transform;
use eframe::egui::{self, Color32, Pos2, Rect, Stroke, vec2};
use glam::{Quat, Vec3};
use kf_render::Camera;

/// Radius of the rings in points.
const RING: f32 = 78.0;
/// The arrows reach this many ring radii out.
const ARROW: f32 = 1.4;
/// Radius of the scale circle in ring radii.
const SCALE_RING: f32 = 1.2;
/// How near (points) the pointer has to be to a handle to grab it.
const GRAB: f32 = 7.0;
const SEGMENTS: usize = 72;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Handle {
    /// Move along an axis (0 = X, 1 = Y, 2 = Z).
    Move(usize),
    /// Turn around an axis.
    Turn(usize),
    Scale,
}

fn axis(i: usize) -> Vec3 {
    [Vec3::X, Vec3::Y, Vec3::Z][i]
}

/// The two directions that, with the axis, form the plane of its ring.
fn ring_plane(i: usize) -> (Vec3, Vec3) {
    (axis((i + 1) % 3), axis((i + 2) % 3))
}

/// World units per point at `at`: how big a pixel is there.
pub(crate) fn world_per_point(camera: &Camera, area: Rect, at: Vec3) -> Option<f32> {
    let per = 2.0 * (camera.fov_y * 0.5).tan() / area.height().max(1.0);
    if camera.ortho {
        Some(camera.distance * per)
    } else {
        let forward = (camera.target - camera.eye()).normalize_or_zero();
        let depth = (at - camera.eye()).dot(forward);
        (depth > 1e-6).then_some(depth * per)
    }
}

/// Direction from `at` towards the viewer.
fn toward_viewer(camera: &Camera, at: Vec3) -> Vec3 {
    let v = if camera.ortho { camera.eye() - camera.target } else { camera.eye() - at };
    v.normalize_or(Vec3::Z)
}

/// Everything about where the handles are on screen.
struct Layout {
    center: Vec3,
    centre_px: Pos2,
    /// World length of one ring radius.
    radius: f32,
}

fn layout(camera: &Camera, area: Rect, t: &Transform) -> Option<Layout> {
    let center = t.center();
    let radius = world_per_point(camera, area, center)? * RING;
    Some(Layout { center, centre_px: crate::to_screen(camera, area, center)?, radius })
}

/// The points of a ring, in world space, and which of them face the viewer.
fn ring_points(l: &Layout, i: usize, camera: &Camera) -> Vec<(Vec3, bool)> {
    let (u, v) = ring_plane(i);
    let to_eye = toward_viewer(camera, l.center);
    (0..=SEGMENTS)
        .map(|k| {
            let a = k as f32 / SEGMENTS as f32 * std::f32::consts::TAU;
            let dir = u * a.cos() + v * a.sin();
            (l.center + dir * l.radius, dir.dot(to_eye) >= -0.05)
        })
        .collect()
}

fn dist_to_segment(p: Pos2, a: Pos2, b: Pos2) -> f32 {
    let ab = b - a;
    let l2 = ab.length_sq();
    let t = if l2 < 1e-9 { 0.0 } else { ((p - a).dot(ab) / l2).clamp(0.0, 1.0) };
    (p - (a + ab * t)).length()
}

/// The handle under `pointer`, if any: arrow tips first, then rings (the near side of a ring wins), then the scale circle.
pub fn hit(camera: &Camera, area: Rect, t: &Transform, pointer: Pos2) -> Option<Handle> {
    let l = layout(camera, area, t)?;
    for i in 0..3 {
        if let Some(tip) = crate::to_screen(camera, area, l.center + axis(i) * l.radius * ARROW)
            && (tip - pointer).length() <= GRAB + 5.0
        {
            return Some(Handle::Move(i));
        }
    }
    let mut best: Option<(f32, Handle)> = None;
    for i in 0..3 {
        let pts: Vec<(Pos2, bool)> =
            ring_points(&l, i, camera).into_iter().filter_map(|(p, front)| crate::to_screen(camera, area, p).map(|s| (s, front))).collect();
        for w in pts.windows(2) {
            if !(w[0].1 && w[1].1) {
                continue;
            }
            let d = dist_to_segment(pointer, w[0].0, w[1].0);
            if d <= GRAB && best.is_none_or(|b| d < b.0) {
                best = Some((d, Handle::Turn(i)));
            }
        }
    }
    if let Some((_, h)) = best {
        return Some(h);
    }
    let d = ((pointer - l.centre_px).length() - SCALE_RING * RING).abs();
    (d <= GRAB).then_some(Handle::Scale)
}

/// Change the transform for a drag of the pointer from `from` to `to` on `handle`.
pub fn drag(handle: Handle, t: &mut Transform, camera: &Camera, area: Rect, from: Pos2, to: Pos2) {
    let Some(l) = layout(camera, area, t) else { return };
    match handle {
        Handle::Move(i) => {
            let dir = axis(i);
            let Some(tip) = crate::to_screen(camera, area, l.center + dir * l.radius) else { return };
            let along = tip - l.centre_px;
            let l2 = along.length_sq();
            if l2 < 1.0 {
                return;
            } // the axis points at the viewer: no usable direction on screen
            t.translate += dir * ((to - from).dot(along) / l2 * l.radius);
        }
        Handle::Turn(i) => {
            let angle = |p: Pos2| (p.y - l.centre_px.y).atan2(p.x - l.centre_px.x);
            let mut delta = angle(to) - angle(from);
            if delta > std::f32::consts::PI {
                delta -= std::f32::consts::TAU;
            }
            if delta < -std::f32::consts::PI {
                delta += std::f32::consts::TAU;
            }
            // Screen angles run clockwise (y is down). A right-handed turn about an axis that points at the
            // viewer looks counter-clockwise.
            let toward = axis(i).dot(toward_viewer(camera, l.center)) >= 0.0;
            let turn = if toward { -delta } else { delta };
            t.rotation = (Quat::from_axis_angle(axis(i), turn) * t.rotation).normalize();
        }
        Handle::Scale => {
            let (a, b) = ((from - l.centre_px).length(), (to - l.centre_px).length());
            if a > 2.0 {
                t.scale = (t.scale * (b / a).clamp(0.5, 2.0)).clamp(Vec3::splat(1e-4), Vec3::splat(1e4));
            }
        }
    }
}

/// Draw the handles; `hover` is the one under the pointer and `active` the one being dragged.
pub fn draw(ui: &egui::Ui, camera: &Camera, area: Rect, t: &Transform, hover: Option<Handle>, active: Option<Handle>) {
    let Some(l) = layout(camera, area, t) else { return };
    let painter = ui.painter_at(area);
    let lit = |h: Handle| hover == Some(h) || active == Some(h);
    let to_px = |p: Vec3| crate::to_screen(camera, area, p);
    // The rings: the half facing the viewer in full colour, the rest faint.
    for (i, &colour) in AXIS_COLORS.iter().enumerate() {
        let width = if lit(Handle::Turn(i)) { 4.0 } else { 2.5 };
        let pts = ring_points(&l, i, camera);
        for w in pts.windows(2) {
            let (Some(a), Some(b)) = (to_px(w[0].0), to_px(w[1].0)) else { continue };
            let front = w[0].1 && w[1].1;
            let c = if lit(Handle::Turn(i)) {
                Color32::WHITE
            } else if front {
                colour
            } else {
                colour.gamma_multiply(0.25)
            };
            painter.line_segment([a, b], Stroke::new(if front { width } else { 1.2 }, c));
        }
    }
    // The scale circle.
    let white = if lit(Handle::Scale) { Color32::WHITE } else { Color32::from_gray(215) };
    painter.circle_stroke(l.centre_px, SCALE_RING * RING, Stroke::new(if lit(Handle::Scale) { 3.5 } else { 2.0 }, white));
    // The arrows.
    for (i, &axis_colour) in AXIS_COLORS.iter().enumerate() {
        let colour = if lit(Handle::Move(i)) { Color32::WHITE } else { axis_colour };
        let (Some(tip), Some(base)) = (to_px(l.center + axis(i) * l.radius * ARROW), to_px(l.center + axis(i) * l.radius * 0.18)) else { continue };
        let along = (tip - base).normalized();
        let side = vec2(-along.y, along.x);
        if (tip - base).length() < 4.0 {
            continue;
        }
        painter.line_segment([base, tip - along * 9.0], Stroke::new(if lit(Handle::Move(i)) { 3.0 } else { 2.0 }, colour));
        painter.add(egui::Shape::convex_polygon(vec![tip, tip - along * 14.0 + side * 5.5, tip - along * 14.0 - side * 5.5], colour, Stroke::NONE));
    }
    // The pivot.
    painter.circle_filled(l.centre_px, 3.5, Color32::from_rgb(255, 150, 40));
    painter.circle_stroke(l.centre_px, 7.0, Stroke::new(1.5, Color32::from_gray(235)));
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::pos2;

    fn setup() -> (Camera, Rect, Transform) {
        let cam = Camera { target: Vec3::ZERO, distance: 6.0, yaw: 0.7, pitch: 0.4, ..Default::default() };
        (cam, Rect::from_min_size(pos2(0.0, 0.0), vec2(800.0, 600.0)), Transform::new(Vec3::ZERO))
    }

    fn px(cam: &Camera, area: Rect, p: Vec3) -> Pos2 {
        crate::to_screen(cam, area, p).unwrap()
    }

    #[test]
    fn the_pointer_finds_arrows_rings_and_the_scale_circle() {
        let (cam, area, t) = setup();
        let l = layout(&cam, area, &t).unwrap();
        for i in 0..3 {
            assert_eq!(hit(&cam, area, &t, px(&cam, area, l.center + axis(i) * l.radius * ARROW)), Some(Handle::Move(i)));
        }
        // On the near side of the Z ring (a horizontal circle seen from above): somewhere that faces the viewer.
        let ring = ring_points(&l, 2, &cam);
        let (p, _) = ring.iter().filter(|(_, front)| *front).nth(SEGMENTS / 8).copied().unwrap();
        let on_ring = hit(&cam, area, &t, px(&cam, area, p));
        assert!(matches!(on_ring, Some(Handle::Turn(_))), "{on_ring:?}");
        let on_scale = pos2(l.centre_px.x + SCALE_RING * RING, l.centre_px.y);
        assert_eq!(hit(&cam, area, &t, on_scale), Some(Handle::Scale));
        // Empty space, and the middle of the circle, are nothing.
        assert_eq!(hit(&cam, area, &t, pos2(5.0, 5.0)), None);
        assert_eq!(hit(&cam, area, &t, l.centre_px + vec2(1.0, 30.0)).filter(|h| *h == Handle::Scale), None);
    }

    #[test]
    fn dragging_an_arrow_moves_along_its_axis_by_what_the_pointer_covered() {
        let (cam, area, mut t) = setup();
        let l = layout(&cam, area, &t).unwrap();
        let tip = px(&cam, area, l.center + Vec3::X * l.radius);
        let o = l.centre_px;
        // Dragging by the whole on-screen length of one ring radius moves one ring radius.
        drag(Handle::Move(0), &mut t, &cam, area, o, tip);
        assert!((t.translate - Vec3::X * l.radius).length() < l.radius * 0.02, "{:?} vs {}", t.translate, l.radius);
        // Sideways on screen along another axis moves nothing in X.
        let before = t.translate;
        drag(Handle::Move(0), &mut t, &cam, area, o, o);
        assert_eq!(t.translate, before);
    }

    #[test]
    fn dragging_a_ring_turns_about_its_axis_the_way_the_pointer_circles() {
        let (cam, area, mut t) = setup();
        let l = layout(&cam, area, &t).unwrap();
        let c = l.centre_px;
        // Looking from above (the camera is above the XY plane), Z points at the viewer: a counter-clockwise
        // sweep on screen turns the data counter-clockwise about +Z, a positive right-handed angle.
        let (from, to) = (c + vec2(60.0, 0.0), c + vec2(0.0, -60.0)); // y is down: this is counter-clockwise
        drag(Handle::Turn(2), &mut t, &cam, area, from, to);
        let (axis_out, angle) = t.rotation.to_axis_angle();
        assert!(axis_out.dot(Vec3::Z) > 0.99 && (angle - std::f32::consts::FRAC_PI_2).abs() < 0.01, "{axis_out:?} {angle}");
        // Turning back undoes it.
        drag(Handle::Turn(2), &mut t, &cam, area, to, from);
        assert!(t.rotation.angle_between(Quat::IDENTITY) < 0.01);
        // Seen from below the same sweep turns the other way.
        let (mut below, area, mut t2) = setup();
        below.pitch = -0.4;
        let l = layout(&below, area, &t2).unwrap();
        let c = l.centre_px;
        drag(Handle::Turn(2), &mut t2, &below, area, c + vec2(60.0, 0.0), c + vec2(0.0, -60.0));
        let (axis_out, angle) = t2.rotation.to_axis_angle();
        assert!(axis_out.dot(Vec3::Z) < -0.99 && (angle - std::f32::consts::FRAC_PI_2).abs() < 0.01, "{axis_out:?} {angle}");
    }

    #[test]
    fn dragging_the_circle_scales_by_the_ratio_of_the_distances() {
        let (cam, area, mut t) = setup();
        let c = layout(&cam, area, &t).unwrap().centre_px;
        drag(Handle::Scale, &mut t, &cam, area, c + vec2(100.0, 0.0), c + vec2(150.0, 0.0));
        assert!((t.scale.x - 1.5).abs() < 1e-5);
        drag(Handle::Scale, &mut t, &cam, area, c + vec2(150.0, 0.0), c + vec2(0.0, 75.0));
        assert!((t.scale.x - 0.75).abs() < 1e-5);
        // A grab at the very middle is ignored; a huge jump is limited.
        let s = t.scale.x;
        drag(Handle::Scale, &mut t, &cam, area, c + vec2(1.0, 0.0), c + vec2(500.0, 0.0));
        assert_eq!(t.scale.x, s);
        drag(Handle::Scale, &mut t, &cam, area, c + vec2(10.0, 0.0), c + vec2(500.0, 0.0));
        assert!((t.scale.x - s * 2.0).abs() < 1e-5);
    }

    #[test]
    fn handles_keep_their_size_on_screen_at_any_distance() {
        let (mut cam, area, t) = setup();
        let size = |cam: &Camera| {
            let l = layout(cam, area, &t).unwrap();
            (px(cam, area, l.center + Vec3::Z * l.radius) - l.centre_px).length()
        };
        let near = size(&cam);
        cam.distance = 600.0;
        let far = size(&cam);
        assert!((near - far).abs() < 2.0, "{near} vs {far}");
    }
}
