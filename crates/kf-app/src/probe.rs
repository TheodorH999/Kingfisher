//! Probing single particles and cells: which one a click means, finding a particle again in another frame, and
//! writing out the values.
use glam::{Mat4, Vec3};
use kf_core::Volume;
use kf_core::volume::{nodes_of, tets_of};
use kf_render::Camera;

/// How the particles of a cloud look through the camera, to tell which one a click means.
pub struct View<'a> {
    pub camera: &'a Camera,
    /// Size of the viewport image in pixels.
    pub size: [u32; 2],
    /// Moves the particles into the world.
    pub model: Mat4,
    /// Diameter of a particle: in the data's own units, or in pixels.
    pub diameter: f32,
    pub world_units: bool,
}

/// The particle at pixel `at`: of those drawn under it the one in front, else the nearest within `slack`
/// pixels. Only particles that `shown` accepts (given their index and place in the world) count.
pub fn pick(view: &View, positions: &[Vec3], at: [f32; 2], slack: f32, shown: impl Fn(usize, Vec3) -> bool) -> Option<usize> {
    let [w, h] = view.size.map(|s| s.max(1) as f32);
    let clip = view.camera.view_proj(w / h);
    let eye = view.camera.eye();
    let forward = (view.camera.target - eye).normalize_or_zero();
    let right = view.camera.right();
    let scale = crate::session::mean_scale(&view.model);
    let to_screen = |p: Vec3| {
        let c = clip * p.extend(1.0);
        (c.w > 1e-6).then(|| [(c.x / c.w + 1.0) * 0.5 * w, (1.0 - c.y / c.w) * 0.5 * h])
    };
    // (depth, index) of the front one under the pointer, (distance, index) of the closest beside it.
    let mut under: Option<(f32, usize)> = None;
    let mut beside: Option<(f32, usize)> = None;
    for (i, p) in positions.iter().enumerate() {
        let p = view.model.transform_point3(*p);
        let Some(s) = to_screen(p) else { continue };
        let distance = (s[0] - at[0]).hypot(s[1] - at[1]);
        // (Particles far from the pointer are not worth the work of measuring their size.)
        if distance.is_nan() || distance > 256.0 {
            continue;
        }
        let radius = if view.world_units {
            to_screen(p + right * (0.5 * view.diameter * scale)).map_or(0.0, |r| (r[0] - s[0]).hypot(r[1] - s[1]))
        } else {
            0.5 * view.diameter
        }
        .max(0.75);
        if distance <= radius {
            let depth = (p - eye).dot(forward);
            if under.is_none_or(|u| depth < u.0) && shown(i, p) {
                under = Some((depth, i));
            }
        } else if distance <= radius + slack && beside.is_none_or(|b| distance - radius < b.0) && shown(i, p) {
            beside = Some((distance - radius, i));
        }
    }
    under.or(beside).map(|f| f.1)
}

/// The point of `positions` (in object space; `model` takes them to the world) that is nearest to pixel `at` on
/// screen and no further than `radius` pixels away: its distance and place in the world.
pub fn nearest_point(camera: &Camera, size: [u32; 2], model: &glam::Mat4, positions: &[Vec3], at: [f32; 2], radius: f32) -> Option<(f32, Vec3)> {
    let [w, h] = size.map(|s| s.max(1) as f32);
    let clip = camera.view_proj(w / h) * *model;
    let mut best: Option<(f32, Vec3)> = None;
    for p in positions {
        let c = clip * p.extend(1.0);
        if c.w <= 1e-6 {
            continue;
        }
        let (x, y) = ((c.x / c.w + 1.0) * 0.5 * w, (1.0 - c.y / c.w) * 0.5 * h);
        let d = (x - at[0]).hypot(y - at[1]);
        if d <= radius && best.is_none_or(|b| d < b.0) {
            best = Some((d, *p));
        }
    }
    best.map(|(d, p)| (d, model.transform_point3(p)))
}

/// The line of sight through pixel `at`: where it starts (level with the eye) and where it goes.
pub fn ray(camera: &Camera, size: [u32; 2], at: [f32; 2]) -> (Vec3, Vec3) {
    let [w, h] = size.map(|s| s.max(1) as f32);
    let back = camera.view_proj(w / h).inverse();
    let (x, y) = (at[0] / w * 2.0 - 1.0, 1.0 - at[1] / h * 2.0);
    let eye = camera.eye();
    let forward = (camera.target - eye).normalize_or_zero();
    // Two depths well inside the range, whichever way the depth runs.
    let (a, b) = (back.project_point3(Vec3::new(x, y, 0.25)), back.project_point3(Vec3::new(x, y, 0.75)));
    let mut dir = (b - a).normalize_or_zero();
    if dir.dot(forward) < 0.0 {
        dir = -dir;
    }
    let along = dir.dot(forward).max(1e-6);
    (a - dir * ((a - eye).dot(forward) / along), dir)
}

/// The part of `lo..=hi` along `origin + t * dir` where `n . p + d >= 0`.
fn clip_span(span: (f32, f32), origin: Vec3, dir: Vec3, n: Vec3, d: f32) -> (f32, f32) {
    let (a, b) = (n.dot(origin) + d, n.dot(dir));
    if b > 0.0 {
        (span.0.max(-a / b), span.1)
    } else if b < 0.0 {
        (span.0, span.1.min(-a / b))
    } else if a < 0.0 {
        (1.0, 0.0)
    } else {
        span
    }
}

/// The planes of a tetrahedron's faces, the inside on their positive side; `None` if it is flat.
fn tet_planes(p: [Vec3; 4]) -> Option<[(Vec3, f32); 4]> {
    let mut out = [(Vec3::ZERO, 0.0); 4];
    for (k, face) in [[1, 2, 3], [0, 2, 3], [0, 1, 3], [0, 1, 2]].into_iter().enumerate() {
        let [a, b, c] = face.map(|i| p[i]);
        let n = (b - a).cross(c - a).normalize_or_zero();
        let side = n.dot(p[k] - a);
        if side == 0.0 || !side.is_finite() {
            return None;
        }
        let n = if side > 0.0 { n } else { -n };
        out[k] = (n, -n.dot(a));
    }
    Some(out)
}

/// Every cell with its type and points.
fn cells(v: &Volume) -> impl Iterator<Item = (usize, u8, kf_core::volume::Nodes<'_>)> {
    let mut at = 0;
    v.types.iter().enumerate().filter_map(move |(i, &ty)| {
        let n = nodes_of(ty)?;
        let nodes = v.nodes(at, n)?;
        at += n;
        Some((i, ty, nodes))
    })
}

/// The first cell the line `origin + t * dir` (`t >= 0`) runs into, and where: of the cells that `keep` lets
/// through, the part on the kept side of all `planes` counts. `seen` can still refuse the place.
pub fn pick_cell(v: &Volume, origin: Vec3, dir: Vec3, keep: Option<&[bool]>, planes: &[[f32; 4]], seen: impl Fn(Vec3) -> bool) -> Option<(usize, Vec3)> {
    let mut best: Option<(f32, usize)> = None;
    for (i, ty, nodes) in cells(v) {
        if keep.is_some_and(|k| k.get(i) == Some(&false)) {
            continue;
        }
        // The box around the cell first: most cells are nowhere near the line.
        let (mut lo, mut hi) = (Vec3::splat(f32::INFINITY), Vec3::splat(f32::NEG_INFINITY));
        for &n in nodes.iter() {
            let p = v.positions[n as usize];
            lo = lo.min(p);
            hi = hi.max(p);
        }
        let mut around = (0.0, f32::INFINITY);
        for k in 0..3 {
            let mut axis = Vec3::ZERO;
            axis[k] = 1.0;
            around = clip_span(around, origin, dir, axis, -lo[k]);
            around = clip_span(around, origin, dir, -axis, hi[k]);
        }
        if around.0 > around.1 || best.is_some_and(|b| around.0 >= b.0) {
            continue;
        }
        for tet in tets_of(ty) {
            let Some(faces) = tet_planes(tet.map(|k| v.positions[nodes[k] as usize])) else { continue };
            let mut span = (0.0, f32::INFINITY);
            for (n, d) in faces {
                span = clip_span(span, origin, dir, n, d);
            }
            for c in planes {
                span = clip_span(span, origin, dir, Vec3::new(c[0], c[1], c[2]), c[3]);
            }
            if span.0 <= span.1 && best.is_none_or(|b| span.0 < b.0) && seen(origin + dir * span.0) {
                best = Some((span.0, i));
            }
        }
    }
    best.map(|(t, i)| (i, origin + dir * t))
}

/// Where the line `origin + t * dir` (`t >= 0`) goes through the triangle: `t` and the weights of its corners
/// there.
pub fn triangle_hit(origin: Vec3, dir: Vec3, [a, b, c]: [Vec3; 3]) -> Option<(f32, [f32; 3])> {
    let (u, v) = (b - a, c - a);
    let p = dir.cross(v);
    let det = u.dot(p);
    // Seen exactly edge-on, or without area.
    if det == 0.0 || !det.is_finite() {
        return None;
    }
    let s = origin - a;
    let x = s.dot(p) / det;
    let q = s.cross(u);
    let y = dir.dot(q) / det;
    let t = v.dot(q) / det;
    // (A little room, so a click on a shared edge does not fall between the two.)
    const ROOM: f32 = 1e-5;
    (t >= 0.0 && x >= -ROOM && y >= -ROOM && x + y <= 1.0 + ROOM).then_some((t, [1.0 - x - y, x, y]))
}

/// The cell that holds `p`.
pub fn cell_at(v: &Volume, p: Vec3, keep: Option<&[bool]>) -> Option<usize> {
    let slack = |size: f32| size * 1e-4;
    cells(v)
        .find(|(i, ty, nodes)| {
            if keep.is_some_and(|k| k.get(*i) == Some(&false)) {
                return false;
            }
            tets_of(*ty).iter().any(|tet| {
                let corners = tet.map(|k| v.positions[nodes[k] as usize]);
                let size = corners[0].distance(corners[1]);
                tet_planes(corners).is_some_and(|faces| faces.iter().all(|(n, d)| n.dot(p) + d >= -slack(size)))
            })
        })
        .map(|c| c.0)
}

/// Where the particle that was at `index` is now: the one with its `id` if there are ids, else the same place
/// in the file. `None` if it is not in this frame.
pub fn find(index: usize, id: Option<f32>, ids: Option<&[f32]>, count: usize) -> Option<usize> {
    match (id, ids) {
        (Some(id), Some(ids)) if ids.get(index) == Some(&id) => Some(index),
        (Some(id), Some(ids)) => ids.iter().position(|v| *v == id),
        _ => (index < count).then_some(index),
    }
}

/// A value with the digits one wants when looking at a single particle.
pub fn exact(v: f32) -> String {
    if !v.is_finite() {
        return v.to_string();
    }
    let a = v.abs();
    if v.fract() == 0.0 && a < 1e9 {
        return format!("{v:.0}");
    }
    if (1e-3..1e6).contains(&a) {
        let digits = (5 - a.log10().floor() as i32).clamp(0, 9) as usize;
        format!("{v:.digits$}")
    } else {
        format!("{v:.5e}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn view(camera: &Camera) -> View<'_> {
        View { camera, size: [400, 400], model: Mat4::IDENTITY, diameter: 0.2, world_units: true }
    }

    fn pixel(camera: &Camera, p: Vec3) -> [f32; 2] {
        let n = camera.project(p, 1.0).unwrap();
        [(n.x + 1.0) * 200.0, (1.0 - n.y) * 200.0]
    }

    #[test]
    fn snapping_finds_the_vertex_nearest_to_the_pointer_within_the_radius() {
        let camera = Camera { distance: 10.0, ..Camera::default() };
        let points = [Vec3::new(0.0, 0.0, 0.0), Vec3::new(1.0, 0.0, 0.0), Vec3::new(0.0, 2.0, 0.0)];
        let model = Mat4::from_translation(Vec3::new(0.0, 0.0, 0.5));
        let at = pixel(&camera, Vec3::new(1.0, 0.0, 0.5));
        // Near the second point (a few pixels off): its place in the world, with the model applied.
        let (d, world) = nearest_point(&camera, [400, 400], &model, &points, [at[0] + 3.0, at[1] - 2.0], 16.0).unwrap();
        assert!(d < 4.0 && (world - Vec3::new(1.0, 0.0, 0.5)).length() < 1e-4, "{d} {world:?}");
        // Too far from all of them: nothing.
        assert!(nearest_point(&camera, [400, 400], &model, &points, [390.0, 390.0], 16.0).is_none());
    }

    #[test]
    fn a_click_means_the_front_particle_under_it_or_the_nearest_beside_it() {
        let camera = Camera { distance: 10.0, ..Camera::default() };
        let towards = (camera.eye() - camera.target).normalize();
        let side = camera.right();
        // Two particles behind each other and one off to the side.
        let positions = [camera.target, camera.target + towards, camera.target + side * 2.0];
        let v = view(&camera);
        let middle = pixel(&camera, camera.target);
        assert_eq!(pick(&v, &positions, middle, 6.0, |_, _| true), Some(1), "the one in front");
        assert_eq!(pick(&v, &positions, middle, 6.0, |i, _| i != 1), Some(0), "one that is cut away is passed over");
        let near = pixel(&camera, positions[2]);
        assert_eq!(pick(&v, &positions, [near[0] + 8.0, near[1]], 12.0, |_, _| true), Some(2), "a near miss still counts");
        assert_eq!(pick(&v, &positions, [near[0], near[1] + 100.0], 6.0, |_, _| true), None);
        // The model moves the particles.
        let moved = View { model: Mat4::from_translation(side * -2.0), ..view(&camera) };
        assert_eq!(pick(&moved, &positions, middle, 6.0, |_, _| true), Some(2));
    }

    /// Two unit cubes along x.
    fn cubes() -> Volume {
        let positions = (0..3).flat_map(|x| [(0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0)].map(|(y, z)| Vec3::new(x as f32, y, z))).collect::<Vec<_>>();
        Volume {
            positions: positions.into(),
            types: vec![12, 12].into(),
            conn: vec![0, 1, 2, 3, 4, 5, 6, 7, 4, 5, 6, 7, 8, 9, 10, 11].into(),
            ..Default::default()
        }
    }

    #[test]
    fn a_click_on_a_volume_means_the_first_cell_that_is_still_there() {
        let v = cubes();
        let (origin, dir) = (Vec3::new(-5.0, 0.5, 0.5), Vec3::X);
        let hit = |keep: Option<&[bool]>, planes: &[[f32; 4]]| pick_cell(&v, origin, dir, keep, planes, |_| true);
        assert_eq!(hit(None, &[]), Some((0, Vec3::new(0.0, 0.5, 0.5))));
        assert_eq!(hit(Some(&[false, true]), &[]), Some((1, Vec3::new(1.0, 0.5, 0.5))), "a cell that is not shown");
        // Cut away below x = 1.5: the click lands on the cut face, in the second cube.
        assert_eq!(hit(None, &[[1.0, 0.0, 0.0, -1.5]]), Some((1, Vec3::new(1.5, 0.5, 0.5))));
        assert_eq!(hit(None, &[[1.0, 0.0, 0.0, -3.0]]), None);
        assert_eq!(pick_cell(&v, origin, -dir, None, &[], |_| true), None, "nothing behind");
        assert_eq!(cell_at(&v, Vec3::new(1.7, 0.2, 0.9), None), Some(1));
        assert_eq!(cell_at(&v, Vec3::new(2.7, 0.2, 0.9), None), None);
    }

    #[test]
    fn the_line_of_sight_goes_through_what_is_under_the_pixel() {
        for ortho in [false, true] {
            let mut camera = Camera { distance: 10.0, ..Camera::default() };
            camera.set_ortho(ortho);
            let p = camera.target + camera.right() * 1.5 + camera.up();
            let (origin, dir) = ray(&camera, [400, 400], pixel(&camera, p));
            let miss = (p - origin).reject_from_normalized(dir).length();
            assert!(miss < 1e-2 && (p - origin).dot(dir) > 0.0, "ortho {ortho}: {miss}");
        }
    }

    #[test]
    fn a_particle_is_found_again_by_its_id_else_by_its_place() {
        let ids = [7.0, 3.0, 9.0];
        assert_eq!(find(1, Some(3.0), Some(&ids), 3), Some(1));
        assert_eq!(find(1, Some(9.0), Some(&ids), 3), Some(2), "the file's order changed");
        assert_eq!(find(1, Some(4.0), Some(&ids), 3), None, "it left the simulation");
        assert_eq!(find(1, None, None, 3), Some(1));
        assert_eq!(find(5, None, None, 3), None);
    }

    #[test]
    fn single_values_are_written_with_enough_digits() {
        assert_eq!(exact(0.0), "0");
        assert_eq!(exact(646167.0), "646167");
        assert_eq!(exact(1000.25), "1000.25");
        assert_eq!(exact(0.012345678), "0.0123457");
        assert_eq!(exact(1.5e-7), "1.50000e-7");
        assert_eq!(exact(f32::NAN), "NaN");
        assert_eq!(exact(f32::NEG_INFINITY), "-inf");
    }
}
