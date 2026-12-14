use glam::{Mat4, Vec3};
use kf_core::Bounds;

/// Time a focus animation takes, in seconds.
pub const FOCUS_SECONDS: f32 = 0.5;

/// A timed move of the camera's target point and distance (orientation is left alone), eased at
/// both ends. The distance changes exponentially, so a zoom feels even from start to finish.
#[derive(Clone, Debug)]
pub struct CameraAnimation {
    from_target: Vec3,
    from_distance: f32,
    to_target: Vec3,
    to_distance: f32,
    elapsed: f32,
}

impl CameraAnimation {
    pub fn new(from: &Camera, to_target: Vec3, to_distance: f32) -> Self {
        Self { from_target: from.target, from_distance: from.distance.max(1e-6), to_target, to_distance: to_distance.max(1e-6), elapsed: 0.0 }
    }

    /// Move `cam` forward by `dt` seconds. Returns true once it has arrived (exactly at the goal).
    pub fn advance(&mut self, dt: f32, cam: &mut Camera) -> bool {
        self.elapsed += dt.max(0.0);
        let t = (self.elapsed / FOCUS_SECONDS).min(1.0);
        if t >= 1.0 {
            cam.target = self.to_target;
            cam.distance = self.to_distance;
            return true;
        }
        let e = t * t * (3.0 - 2.0 * t); // smoothstep: zero speed at both ends
        cam.target = self.from_target.lerp(self.to_target, e);
        cam.distance = self.from_distance * (self.to_distance / self.from_distance).powf(e);
        false
    }
}

/// A quick turn of the camera to look along a world axis, eased at both ends. Yaw takes the short way round;
/// the turn to the opposite side (a half turn) goes round the vertical axis, or over the pole.
#[derive(Clone, Debug)]
pub struct ViewTurn {
    from: (f32, f32),
    to: (f32, f32),
    dir: Vec3,
    elapsed: f32,
}

/// How long a turn to an axis view takes.
pub const TURN_SECONDS: f32 = 0.25;

impl ViewTurn {
    /// The turn from where `cam` looks now to the view from the `dir` side of the target.
    pub fn new(cam: &Camera, dir: Vec3) -> Self {
        let mut goal = cam.clone();
        goal.set_direction(dir);
        // The yaw only matters when looking along the horizon; from straight above or below it is kept.
        let mut dyaw = (goal.yaw - cam.yaw) % std::f32::consts::TAU;
        if dyaw > std::f32::consts::PI {
            dyaw -= std::f32::consts::TAU;
        }
        if dyaw < -std::f32::consts::PI {
            dyaw += std::f32::consts::TAU;
        }
        Self { from: (cam.yaw, cam.pitch), to: (cam.yaw + dyaw, goal.pitch), dir, elapsed: 0.0 }
    }

    /// The world direction the turn ends up looking from.
    pub fn direction(&self) -> Vec3 {
        self.dir
    }

    /// Move `cam` forward by `dt` seconds. Returns true once it has arrived (exactly at the goal).
    pub fn advance(&mut self, dt: f32, cam: &mut Camera) -> bool {
        self.elapsed += dt.max(0.0);
        let t = (self.elapsed / TURN_SECONDS).min(1.0);
        if t >= 1.0 {
            cam.set_direction(self.dir);
            return true;
        }
        let e = t * t * (3.0 - 2.0 * t);
        cam.yaw = self.from.0 + (self.to.0 - self.from.0) * e;
        cam.pitch = self.from.1 + (self.to.1 - self.from.1) * e;
        false
    }
}

/// Turn a direction as the camera works it out (with Z up) into the world's, whose up axis is `up_axis` (0 X, 1 Y,
/// 2 Z). The turn is a rotation, so right-handed stays right-handed: Y up has X to the right and Z towards the viewer
/// in the front view.
fn to_world(up_axis: usize, v: Vec3) -> Vec3 {
    match up_axis {
        0 => Vec3::new(v.z, v.x, v.y),
        1 => Vec3::new(v.x, v.z, -v.y),
        _ => v,
    }
}

/// The other way round: a world direction as the camera works with it.
fn to_local(up_axis: usize, v: Vec3) -> Vec3 {
    match up_axis {
        0 => Vec3::new(v.y, v.z, v.x),
        1 => Vec3::new(v.x, -v.z, v.y),
        _ => v,
    }
}

/// Orbit camera. Which world axis is up is `up_axis` (Z unless told otherwise): the camera turns around it.
#[derive(Clone, Debug)]
pub struct Camera {
    pub target: Vec3,
    pub distance: f32,
    pub yaw: f32,
    pub pitch: f32,
    pub fov_y: f32,
    /// Orthographic projection: no perspective foreshortening; `distance` then sets the zoom.
    pub ortho: bool,
    /// Orthographic only because an axis view switched it on; rotating the view undoes that.
    pub auto_ortho: bool,
    /// The world axis that is up (0 X, 1 Y, 2 Z).
    pub up_axis: usize,
}

impl Default for Camera {
    fn default() -> Self {
        Self { target: Vec3::ZERO, distance: 5.0, yaw: -0.8, pitch: 0.5, fov_y: 45f32.to_radians(), ortho: false, auto_ortho: false, up_axis: 2 }
    }
}

impl Camera {
    pub fn eye(&self) -> Vec3 {
        let (sp, cp) = self.pitch.sin_cos();
        let (sy, cy) = self.yaw.sin_cos();
        self.target + self.distance * to_world(self.up_axis, Vec3::new(cp * cy, cp * sy, sp))
    }

    /// The direction that is up on screen. It is the up axis, except straight above or below, where Z is no help: there the
    /// yaw says which way is up (looking down from the top with the default yaw of an axis view, Y points up).
    pub fn up(&self) -> Vec3 {
        let (sp, cp) = self.pitch.sin_cos();
        if cp.abs() < 1e-3 {
            let (sy, cy) = self.yaw.sin_cos();
            to_world(self.up_axis, Vec3::new(-sp.signum() * cy, -sp.signum() * sy, 0.0))
        } else {
            to_world(self.up_axis, Vec3::Z)
        }
    }

    /// The direction that is to the right on screen.
    pub fn right(&self) -> Vec3 {
        (self.target - self.eye()).normalize_or_zero().cross(self.up()).normalize_or_zero()
    }

    pub fn view(&self) -> Mat4 {
        glam::camera::rh::view::look_at_mat4(self.eye(), self.target, self.up())
    }

    /// Reversed-Z projection (pairs with depth compare `Greater`): perspective with an infinite far
    /// plane, or orthographic over a depth range of 50 view distances to either side of the eye.
    pub fn view_proj(&self, aspect: f32) -> Mat4 {
        if self.ortho {
            // The view is as tall as the perspective view is at the target, so switching keeps the framing.
            let half_h = self.distance * (self.fov_y * 0.5).tan();
            let half_w = half_h * aspect.max(1e-3);
            let far = self.distance * 50.0;
            let k = 1.0 / (2.0 * far);
            let proj = Mat4::from_cols_array(&[1.0 / half_w, 0.0, 0.0, 0.0, 0.0, 1.0 / half_h, 0.0, 0.0, 0.0, 0.0, k, 0.0, 0.0, 0.0, far * k, 1.0]);
            return proj * self.view();
        }
        let near = (self.distance * 0.001).max(1e-6);
        glam::camera::rh::proj::directx::perspective_infinite_reverse(self.fov_y, aspect.max(1e-3), near) * self.view()
    }

    /// Where a world point lands on screen, in normalized device coordinates (x right, y up,
    /// both in -1..1 when visible), or `None` if it is behind the camera.
    pub fn project(&self, p: Vec3, aspect: f32) -> Option<glam::Vec2> {
        let c = self.view_proj(aspect) * p.extend(1.0);
        (c.w > 1e-6).then(|| glam::Vec2::new(c.x / c.w, c.y / c.w))
    }

    /// Switch between perspective and orthographic by hand; the choice then stays until changed again.
    pub fn set_ortho(&mut self, on: bool) {
        self.ortho = on;
        self.auto_ortho = false;
    }

    /// Look straight along a world axis (see [`Camera::set_direction`]), in orthographic projection so
    /// the view is true to scale. The next rotation goes back to perspective, unless orthographic
    /// was switched on by hand before.
    pub fn view_axis(&mut self, dir: Vec3) {
        self.set_direction(dir);
        if !self.ortho {
            self.ortho = true;
            self.auto_ortho = true;
        }
    }

    pub fn orbit(&mut self, dx_px: f32, dy_px: f32) {
        if self.auto_ortho && (dx_px != 0.0 || dy_px != 0.0) {
            self.ortho = false;
            self.auto_ortho = false;
        }
        self.yaw -= dx_px * 0.01;
        self.pitch = (self.pitch + dy_px * 0.01).clamp(-1.55, 1.55);
    }

    pub fn pan(&mut self, dx_px: f32, dy_px: f32, viewport_h_px: f32) {
        let fwd = (self.target - self.eye()).normalize();
        let right = self.right();
        let up = right.cross(fwd);
        let per_px = 2.0 * self.distance * (self.fov_y * 0.5).tan() / viewport_h_px.max(1.0);
        self.target += (-right * dx_px + up * dy_px) * per_px;
    }

    pub fn zoom(&mut self, factor: f32) {
        self.distance = (self.distance * factor).max(1e-6);
    }

    /// Center on `b` and back off until its bounding sphere fits a square viewport.
    pub fn fit(&mut self, b: &Bounds) {
        self.fit_aspect(b, 1.0);
    }

    /// Center on `b` and back off until its bounding sphere, and therefore the whole box from any
    /// viewing direction, is visible in a viewport of width/height ratio `aspect`.
    pub fn fit_aspect(&mut self, b: &Bounds, aspect: f32) {
        if b.is_empty() {
            return;
        }
        let half_v = self.fov_y * 0.5;
        // The narrower of the vertical and horizontal half angles limits what fits.
        let half = half_v.min((aspect.max(1e-3) * half_v.tan()).atan());
        // A single point (or an empty extent) has no size: show a unit neighbourhood around it.
        let radius = if b.radius() > 1e-9 { b.radius() } else { 1.0 };
        self.target = b.center();
        self.distance = radius / half.sin() * 1.1;
    }

    /// Look along a world axis direction (camera sits on `dir` side of target).
    pub fn set_direction(&mut self, dir: Vec3) {
        let dir = to_local(self.up_axis, dir);
        // Straight above or below is exactly that, turned so that X is to the right and Y up (Blender's top view).
        self.pitch = dir.z.clamp(-1.0, 1.0).asin();
        if dir.x.abs() + dir.y.abs() > 1e-6 {
            self.yaw = dir.y.atan2(dir.x);
        } else {
            self.yaw = -std::f32::consts::FRAC_PI_2;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn looking_down_an_axis_is_exact_and_square_to_the_screen() {
        let screen = |cam: &Camera, v: Vec3| cam.view().transform_vector3(v); // x right, y up, -z forward
        // Whatever the camera did before, the top view has X to the right and Y up, looking straight down.
        for yaw in [-0.8, 0.3, 2.5] {
            let mut cam = Camera { yaw, pitch: 0.4, ..Camera::default() };
            cam.view_axis(Vec3::Z);
            let (x, y, z) = (screen(&cam, Vec3::X), screen(&cam, Vec3::Y), screen(&cam, Vec3::Z));
            assert!(x.distance(Vec3::X) < 1e-4 && y.distance(Vec3::Y) < 1e-4 && z.distance(Vec3::Z) < 1e-4, "{x:?} {y:?} {z:?}");
            // Moving sideways in the view moves along X.
            let before = cam.target;
            cam.pan(10.0, 0.0, 600.0);
            let moved = cam.target - before;
            assert!(moved.x < 0.0 && moved.y.abs() < 1e-5 && moved.z.abs() < 1e-5, "{moved:?}");
        }
        // From below: X still right, Y down.
        let mut cam = Camera::default();
        cam.view_axis(Vec3::NEG_Z);
        let (x, y) = (screen(&cam, Vec3::X), screen(&cam, Vec3::Y));
        assert!(x.distance(Vec3::X) < 1e-4 && y.distance(Vec3::NEG_Y) < 1e-4, "{x:?} {y:?}");
        // The side views keep Z up.
        cam.view_axis(Vec3::X);
        assert!(screen(&cam, Vec3::Z).distance(Vec3::Y) < 1e-4);
    }

    #[test]
    fn a_turn_to_an_axis_view_glides_there_by_the_short_way_and_ends_exactly() {
        let mut cam = Camera { yaw: 3.0, pitch: 0.2, ..Camera::default() };
        let mut turn = ViewTurn::new(&cam, Vec3::new(-1.0, 0.0, 0.0)); // yaw 3.0 -> pi: a small step
        assert!(!turn.advance(TURN_SECONDS * 0.5, &mut cam));
        assert!(cam.yaw > 3.0 && cam.yaw < std::f32::consts::PI + 0.01, "yaw {}", cam.yaw);
        assert!(turn.advance(TURN_SECONDS, &mut cam));
        assert!((cam.eye() - cam.target).normalize().distance(Vec3::NEG_X) < 1e-4);
        // Across the seam of the angle: from yaw 3.5 to the +X side (yaw 0) is short through 2 pi, not back through pi.
        let mut cam = Camera { yaw: 3.5, pitch: 0.0, ..Camera::default() };
        let mut turn = ViewTurn::new(&cam, Vec3::X);
        turn.advance(TURN_SECONDS * 0.5, &mut cam);
        assert!(cam.yaw > 3.5, "{}", cam.yaw);
        // Top to bottom goes over the horizon.
        let mut cam = Camera::default();
        cam.set_direction(Vec3::Z);
        let mut turn = ViewTurn::new(&cam, Vec3::NEG_Z);
        turn.advance(TURN_SECONDS * 0.5, &mut cam);
        assert!(cam.pitch.abs() < 0.1, "halfway it looks along the horizon: {}", cam.pitch);
        assert!(turn.advance(TURN_SECONDS, &mut cam) && cam.pitch < -1.5);
    }

    fn corners(b: &Bounds) -> Vec<Vec3> {
        (0..8)
            .map(|i| {
                Vec3::new(if i & 1 == 0 { b.min.x } else { b.max.x }, if i & 2 == 0 { b.min.y } else { b.max.y }, if i & 4 == 0 { b.min.z } else { b.max.z })
            })
            .collect()
    }

    #[test]
    fn fit_shows_the_whole_box_for_any_window_shape_and_view_direction() {
        let boxes = [
            Bounds { min: Vec3::splat(-1.0), max: Vec3::splat(1.0) },
            Bounds { min: Vec3::new(100.0, -5.0, 20.0), max: Vec3::new(130.0, 5.0, 22.0) }, // long, thin, far from origin
            Bounds { min: Vec3::new(-0.001, -0.002, 0.0), max: Vec3::new(0.001, 0.002, 0.003) }, // tiny
        ];
        for b in &boxes {
            for aspect in [0.4, 1.0, 1.78, 3.0] {
                for (yaw, pitch) in [(0.3, 0.2), (-0.8, 0.5), (2.0, -1.0), (0.0, 1.5)] {
                    let mut cam = Camera { yaw, pitch, ..Camera::default() };
                    cam.fit_aspect(b, aspect);
                    let vp = cam.view_proj(aspect);
                    let mut widest = 0.0f32;
                    for c in corners(b) {
                        let clip = vp * c.extend(1.0);
                        assert!(clip.w > 0.0, "corner behind the camera");
                        let (x, y) = (clip.x / clip.w, clip.y / clip.w);
                        assert!(x.abs() <= 1.0 && y.abs() <= 1.0, "corner outside view: ({x}, {y}) aspect {aspect} dir {yaw}/{pitch}");
                        widest = widest.max(x.abs()).max(y.abs());
                    }
                    let center = vp * b.center().extend(1.0);
                    assert!((center.x / center.w).abs() < 1e-3 && (center.y / center.w).abs() < 1e-3, "box not centered");
                    assert!(widest > 0.3, "box is tiny in the view ({widest}); fit backed off too far");
                }
            }
        }
    }

    #[test]
    fn fitting_a_single_point_or_empty_bounds_is_safe() {
        let mut cam = Camera::default();
        let p = Vec3::new(3.0, 4.0, 5.0);
        cam.fit_aspect(&Bounds { min: p, max: p }, 1.5);
        assert_eq!(cam.target, p);
        assert!(cam.distance.is_finite() && cam.distance > 0.1);
        let before = (cam.target, cam.distance);
        cam.fit_aspect(&Bounds::EMPTY, 1.0);
        assert_eq!((cam.target, cam.distance), before, "empty bounds must not move the camera");
    }

    #[test]
    fn focus_animation_eases_to_the_exact_goal_in_half_a_second() {
        let mut cam = Camera { yaw: 0.7, pitch: 0.3, target: Vec3::new(1.0, 2.0, 3.0), distance: 10.0, ..Camera::default() };
        let (goal_target, goal_dist) = (Vec3::new(-4.0, 0.5, 8.0), 2.5);
        let mut anim = CameraAnimation::new(&cam, goal_target, goal_dist);

        // Nothing has moved before any time passes.
        let (t0, d0) = (cam.target, cam.distance);
        assert!(!anim.advance(0.0, &mut cam));
        assert_eq!((cam.target, cam.distance), (t0, d0));

        // Run at 60 fps: it must take about half a second, move monotonically, never overshoot.
        let (mut prev_dist, mut prev_step, mut frames) = (d0, 0.0f32, 0);
        let mut steps = vec![];
        loop {
            let before = cam.target;
            let done = anim.advance(1.0 / 60.0, &mut cam);
            frames += 1;
            assert!(cam.distance <= prev_dist + 1e-5 && cam.distance >= goal_dist - 1e-5, "distance overshoots");
            prev_dist = cam.distance;
            steps.push((cam.target - before).length());
            prev_step = prev_step.max(*steps.last().unwrap());
            if done {
                break;
            }
            assert!(frames < 120, "never finishes");
        }
        assert!((29..=31).contains(&frames), "0.5 s at 60 fps is ~30 frames, took {frames}");
        assert_eq!((cam.target, cam.distance), (goal_target, goal_dist), "lands exactly on the goal");
        assert_eq!((cam.yaw, cam.pitch), (0.7, 0.3), "orientation untouched");

        // Eased: slow at the start and at the end, fastest around the middle.
        let mid = steps[steps.len() / 2];
        assert!(steps[0] < mid * 0.2 && steps[steps.len() - 2] < mid * 0.2, "start {} mid {} end {}", steps[0], mid, steps[steps.len() - 2]);
    }

    #[test]
    fn focus_animation_survives_long_frames_and_zero_distance() {
        let mut cam = Camera::default();
        let mut anim = CameraAnimation::new(&cam, Vec3::ONE, 3.0);
        assert!(anim.advance(5.0, &mut cam), "a hitch longer than the animation just arrives");
        assert_eq!((cam.target, cam.distance), (Vec3::ONE, 3.0));
        // Degenerate distances never produce NaN.
        let mut cam = Camera { distance: 0.0, ..Camera::default() };
        let mut anim = CameraAnimation::new(&cam, Vec3::ZERO, 0.0);
        anim.advance(0.25, &mut cam);
        assert!(cam.distance.is_finite() && cam.distance > 0.0);
    }

    #[test]
    fn orthographic_view_has_no_foreshortening_and_keeps_the_framing() {
        let mut cam = Camera { target: Vec3::new(1.0, 2.0, 3.0), distance: 4.0, yaw: 0.4, pitch: 0.3, ..Camera::default() };
        let fwd = (cam.target - cam.eye()).normalize();
        let right = fwd.cross(Vec3::Z).normalize();
        let persp = cam.project(cam.target + right, 1.0).unwrap().x;
        cam.ortho = true;
        let near = cam.project(cam.target + right + fwd * 2.0, 1.0).unwrap().x;
        let far = cam.project(cam.target + right - fwd * 3.0, 1.0).unwrap().x;
        assert!((near - far).abs() < 1e-5, "same size at any depth: {near} vs {far}");
        assert!((near - persp).abs() < 1e-4, "same size at the target plane as perspective: {near} vs {persp}");
        // Depth is monotonic and inside 0..1 on both sides of the target, nearer = larger (reversed Z).
        let z = |p: Vec3| {
            let c = cam.view_proj(1.0) * p.extend(1.0);
            c.z / c.w
        };
        assert!(z(cam.target + fwd * -1.0) > z(cam.target) && z(cam.target) > z(cam.target + fwd));
        assert!(z(cam.target - fwd * 100.0) < 1.0 && z(cam.target + fwd * 100.0) > 0.0);
    }

    #[test]
    fn axis_views_go_orthographic_and_rotating_goes_back_to_perspective() {
        let mut cam = Camera::default();
        cam.view_axis(Vec3::X);
        assert!(cam.ortho && cam.auto_ortho);
        assert!((cam.eye() - cam.target).normalize().dot(Vec3::X) > 0.999, "looks along the axis");
        // Panning and zooming keep the view; a press without movement does not count as rotating.
        cam.pan(5.0, 5.0, 600.0);
        cam.zoom(0.5);
        cam.orbit(0.0, 0.0);
        assert!(cam.ortho);
        // Moving to another axis stays orthographic.
        cam.view_axis(Vec3::Z);
        assert!(cam.ortho && cam.auto_ortho);
        cam.orbit(3.0, 0.0);
        assert!(!cam.ortho && !cam.auto_ortho, "rotating returns to perspective");
        // Orthographic chosen by hand is kept through axis views and rotations.
        cam.set_ortho(true);
        cam.view_axis(Vec3::Y);
        assert!(cam.ortho && !cam.auto_ortho);
        cam.orbit(10.0, 10.0);
        assert!(cam.ortho);
        // Switching by hand cancels an automatic switch, so a later rotation leaves it alone.
        let mut cam = Camera::default();
        cam.view_axis(Vec3::X);
        cam.set_ortho(true);
        cam.orbit(4.0, 0.0);
        assert!(cam.ortho);
    }

    #[test]
    fn project_puts_the_target_in_the_middle_and_rejects_points_behind() {
        let cam = Camera { target: Vec3::new(1.0, 2.0, 3.0), distance: 5.0, yaw: 0.4, pitch: 0.3, ..Camera::default() };
        let c = cam.project(cam.target, 1.5).unwrap();
        assert!(c.length() < 1e-4, "the orbit target is the screen centre: {c:?}");
        // Behind the camera: further from the target than the eye, on the far side.
        let behind = cam.eye() + (cam.eye() - cam.target);
        assert_eq!(cam.project(behind, 1.0), None);
        // A point to the right of the target (along the camera's right vector) projects to x > 0.
        let fwd = (cam.target - cam.eye()).normalize();
        let right = fwd.cross(Vec3::Z).normalize();
        assert!(cam.project(cam.target + right, 1.0).unwrap().x > 0.1);
    }

    #[test]
    fn any_axis_can_be_up_and_the_camera_turns_around_it() {
        for up in 0..3 {
            let axis = [Vec3::X, Vec3::Y, Vec3::Z][up];
            let mut cam = Camera { up_axis: up, ..Camera::default() };
            // Up on screen is the axis, however the view is orbited, and the eye is above the floor for a positive pitch.
            for (yaw, pitch) in [(0.3, 0.4), (2.0, -0.7), (-1.0, 1.0)] {
                (cam.yaw, cam.pitch) = (yaw, pitch);
                assert!(cam.up().distance(axis) < 1e-5, "up {up}: {:?}", cam.up());
                assert!(((cam.eye() - cam.target).normalize().dot(axis) - pitch.sin()).abs() < 1e-5);
                // A proper view: right x up points at the viewer.
                let back = (cam.eye() - cam.target).normalize();
                assert!(cam.right().cross(cam.up()).dot(back) > 0.5 && cam.right().dot(back).abs() < 1e-5);
            }
            // Looking down the up axis, and from the side the front view has, round trip through the directions.
            cam.set_direction(axis);
            assert!((cam.eye() - cam.target).normalize().distance(axis) < 1e-5);
            assert!(cam.up().dot(axis).abs() < 1e-5, "straight above, up is across the axis");
            let side = [Vec3::Y, Vec3::Z, Vec3::X][up];
            cam.set_direction(-side);
            assert!((cam.eye() - cam.target).normalize().distance(-side) < 1e-5);
            assert!(cam.up().distance(axis) < 1e-5);
        }
        // Y up: the front view looks from +Z, with X to the right.
        let mut cam = Camera { up_axis: 1, ..Camera::default() };
        cam.set_direction(Vec3::Z);
        cam.pitch = 0.0;
        assert!(cam.right().distance(Vec3::X) < 1e-4, "{:?}", cam.right());
    }
}
