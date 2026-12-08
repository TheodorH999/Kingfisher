//! Feature edges are decided on the GPU from the current geometry. A V-shaped two-flap mesh has one
//! 90-degree crease, coplanar diagonals inside each flap and open boundary edges all around.
use eframe::wgpu;
use glam::Vec3;
use kf_core::{Geometry, TriMesh};
use kf_render::{Camera, ObjectStyle, Renderer, Representation, Viewport};

const SIZE: u32 = 256;

fn device() -> Option<(wgpu::Device, wgpu::Queue)> {
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
    let adapter = pollster::block_on(instance.request_adapter(&Default::default())).ok()?;
    pollster::block_on(adapter.request_device(&Default::default())).ok()
}

fn read_rgba(device: &wgpu::Device, queue: &wgpu::Queue, vp: &Viewport) -> Vec<u8> {
    let [w, h] = vp.size();
    let bpr = (w * 4).next_multiple_of(256);
    let buf = device.create_buffer(&wgpu::BufferDescriptor {
        label: None,
        size: (bpr * h) as u64,
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let mut enc = device.create_command_encoder(&Default::default());
    enc.copy_texture_to_buffer(
        wgpu::TexelCopyTextureInfo { texture: vp.color_texture(), mip_level: 0, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },
        wgpu::TexelCopyBufferInfo { buffer: &buf, layout: wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(bpr), rows_per_image: Some(h) } },
        wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
    );
    queue.submit([enc.finish()]);
    buf.slice(..).map_async(wgpu::MapMode::Read, |r| r.unwrap());
    device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
    let data = buf.slice(..).get_mapped_range().unwrap();
    let mut out = vec![];
    for row in 0..h as usize {
        out.extend_from_slice(&data[row * bpr as usize..][..(w * 4) as usize]);
    }
    out
}

/// Two quads meeting at x = 0, both rising to z = 1 at the outer border (a V seen from +Z).
fn v_mesh() -> TriMesh {
    let p = |x: f32, y: f32| Vec3::new(x, y, x.abs());
    let mut m = TriMesh {
        positions: vec![p(-1., -1.), p(0., -1.), p(0., 1.), p(-1., 1.), p(1., -1.), p(1., 1.)],
        normals: vec![],
        // left quad (0,1,2,3), right quad (1,4,5,2); both counter-clockwise seen from +Z
        indices: vec![0, 1, 2, 0, 2, 3, 1, 4, 5, 1, 5, 2],
        attrs: vec![],
        edges: vec![],
        volume: None,
    };
    m.compute_normals();
    m
}

struct Scene {
    device: wgpu::Device,
    queue: wgpu::Queue,
    vp: Viewport,
    renderer: Renderer,
    id: u64,
    cam: Camera,
}

impl Scene {
    fn new() -> Option<Self> {
        let (device, queue) = device()?;
        let vp = Viewport::new(&device, [SIZE, SIZE]);
        let mut renderer = Renderer::new(&device, &queue);
        renderer.grid.show = false; // the floor is on by default
        let id = renderer.add(&device, &Geometry::Mesh(v_mesh()));
        assert!(renderer.object(id).unwrap().has_edges);
        let mut cam = Camera::default();
        cam.fit(&renderer.scene_bounds());
        cam.yaw = -std::f32::consts::FRAC_PI_2; // screen right = +X, up = +Y
        cam.pitch = 1.5;
        Some(Self { device, queue, vp, renderer, id, cam })
    }

    fn style(&mut self) -> &mut ObjectStyle {
        &mut self.renderer.object_mut(self.id).unwrap().style
    }

    /// Is anything but background drawn within 3 px of the projection of `world`?
    fn lit_near(&self, rgba: &[u8], world: Vec3) -> bool {
        let clip = self.cam.view_proj(1.0) * world.extend(1.0);
        let (x, y) = (clip.x / clip.w * 0.5 + 0.5, 1.0 - (clip.y / clip.w * 0.5 + 0.5));
        let (cx, cy) = ((x * SIZE as f32) as i32, (y * SIZE as f32) as i32);
        let bg = [26i32, 31, 38];
        (-3..=3).any(|dy| {
            (-3..=3).any(|dx| {
                let (px, py) = ((cx + dx).clamp(0, SIZE as i32 - 1) as usize, (cy + dy).clamp(0, SIZE as i32 - 1) as usize);
                let o = (py * SIZE as usize + px) * 4;
                (0..3).any(|c| (rgba[o + c] as i32 - bg[c]).abs() > 12)
            })
        })
    }

    fn shot(&mut self, repr: Representation) -> Vec<u8> {
        self.style().representation = repr;
        self.renderer.render(&self.device, &self.queue, &self.vp, &self.cam);
        read_rgba(&self.device, &self.queue, &self.vp)
    }
}

// Probe points: the crease, a coplanar diagonal inside the left flap, and the middle of an open border edge.
const CREASE: Vec3 = Vec3::new(0.0, 0.0, 0.0);
const DIAGONAL: Vec3 = Vec3::new(-0.5, 0.0, 0.5);
const BORDER: Vec3 = Vec3::new(-1.0, 0.0, 1.0);

#[test]
fn wireframe_shows_every_edge_feature_mode_only_the_sharp_ones() {
    let Some(mut sc) = Scene::new() else { return };

    let wire = sc.shot(Representation::Wireframe);
    assert!(sc.lit_near(&wire, CREASE), "wireframe: crease");
    assert!(sc.lit_near(&wire, DIAGONAL), "wireframe: diagonal");
    assert!(sc.lit_near(&wire, BORDER), "wireframe: border");

    let feat = sc.shot(Representation::FeatureEdges);
    assert!(sc.lit_near(&feat, CREASE), "feature: the 90 degree crease is a feature");
    assert!(!sc.lit_near(&feat, DIAGONAL), "feature: coplanar diagonal must be hidden");
    assert!(sc.lit_near(&feat, BORDER), "feature: boundary edges shown by default");

    sc.style().boundary_edges = false;
    let feat = sc.shot(Representation::FeatureEdges);
    assert!(sc.lit_near(&feat, CREASE));
    assert!(!sc.lit_near(&feat, BORDER), "feature: boundary edges can be hidden");
}

#[test]
fn threshold_is_adjustable_without_reloading() {
    let Some(mut sc) = Scene::new() else { return };
    sc.style().boundary_edges = false;
    sc.style().feature_angle = 30.0;
    let img = sc.shot(Representation::FeatureEdges);
    assert!(sc.lit_near(&img, CREASE), "90 degrees > 30");
    sc.style().feature_angle = 80.0;
    let img = sc.shot(Representation::FeatureEdges);
    assert!(sc.lit_near(&img, CREASE), "90 degrees > 80");
    sc.style().feature_angle = 100.0;
    let img = sc.shot(Representation::FeatureEdges);
    assert!(!sc.lit_near(&img, CREASE), "90 degrees < 100");
    sc.style().feature_angle = 0.0;
    let all = sc.shot(Representation::FeatureEdges);
    assert!(!sc.lit_near(&all, DIAGONAL), "coplanar edges (0 degrees) never exceed even a 0 degree threshold");
}

#[test]
fn surface_with_feature_edges_draws_surface_and_overlay() {
    let Some(mut sc) = Scene::new() else { return };
    sc.style().boundary_edges = false;
    let plain = sc.shot(Representation::Surface);
    let over = sc.shot(Representation::SurfaceFeatureEdges);
    // Surface is there in both ...
    assert!(sc.lit_near(&plain, DIAGONAL) && sc.lit_near(&over, DIAGONAL));
    // ... and only the overlay darkens the crease line.
    let at = |img: &[u8], sc: &Scene| {
        let clip = sc.cam.view_proj(1.0) * CREASE.extend(1.0);
        let (x, y) = ((clip.x / clip.w * 0.5 + 0.5) * SIZE as f32, (1.0 - (clip.y / clip.w * 0.5 + 0.5)) * SIZE as f32);
        // darkest pixel in a small window
        (-2..=2)
            .flat_map(|dy| (-2..=2).map(move |dx| (dx, dy)))
            .map(|(dx, dy)| {
                let o = (((y as i32 + dy) as usize) * SIZE as usize + (x as i32 + dx) as usize) * 4;
                img[o] as u32 + img[o + 1] as u32 + img[o + 2] as u32
            })
            .min()
            .unwrap()
    };
    assert!(at(&over, &sc) + 60 < at(&plain, &sc), "dark overlay line expected at the crease: {} vs {}", at(&over, &sc), at(&plain, &sc));
}

#[test]
fn overlay_edges_take_the_chosen_color() {
    let Some(mut sc) = Scene::new() else { return };
    sc.style().boundary_edges = false;
    let redness = |sc: &mut Scene| {
        let img = sc.shot(Representation::SurfaceFeatureEdges);
        let clip = sc.cam.view_proj(1.0) * CREASE.extend(1.0);
        let (x, y) = ((clip.x / clip.w * 0.5 + 0.5) * SIZE as f32, (1.0 - (clip.y / clip.w * 0.5 + 0.5)) * SIZE as f32);
        (-2..=2)
            .flat_map(|dy| (-2..=2).map(move |dx| (dx, dy)))
            .map(|(dx, dy)| {
                let o = (((y as i32 + dy) as usize) * SIZE as usize + (x as i32 + dx) as usize) * 4;
                img[o] as i32 - img[o + 2] as i32
            })
            .max()
            .unwrap()
    };
    let dark = redness(&mut sc);
    sc.style().edge_color = [1.0, 0.0, 0.0];
    let red = redness(&mut sc);
    assert!(red > dark + 30, "a red edge line is expected at the crease: {red} vs {dark}");
}

#[test]
fn suppressed_objects_are_neither_drawn_nor_counted_for_fitting() {
    let Some(mut sc) = Scene::new() else { return };
    let shown = sc.shot(Representation::Surface);
    assert!(sc.lit_near(&shown, DIAGONAL));
    assert!(!sc.renderer.scene_bounds().is_empty());

    sc.renderer.object_mut(sc.id).unwrap().suppressed = true;
    let hidden = sc.shot(Representation::Surface);
    assert!(!sc.lit_near(&hidden, DIAGONAL), "suppressed object must not be drawn");
    assert!(sc.renderer.scene_bounds().is_empty(), "and must not count toward the scene bounds");
    assert!(!sc.renderer.object(sc.id).unwrap().is_visible());

    // The object's own visibility flag is independent of suppression.
    let o = sc.renderer.object_mut(sc.id).unwrap();
    o.suppressed = false;
    assert!(o.style.visible && o.is_visible());
}

/// The cross-section outline is a mesh of explicit edge records with no real triangles.
#[test]
fn a_mesh_of_only_line_records_draws_those_lines() {
    let Some(mut sc) = Scene::new() else { return };
    let line = TriMesh {
        positions: vec![Vec3::new(-0.8, 0.5, 0.5), Vec3::new(0.8, 0.5, 0.5)],
        normals: vec![Vec3::Z; 2],
        indices: vec![0, 0, 0],
        attrs: vec![],
        edges: vec![[0, 1, kf_core::EDGE_BOUNDARY, kf_core::EDGE_BOUNDARY]],
        volume: None,
    };
    let id = sc.renderer.add(&sc.device, &Geometry::Mesh(line));
    sc.renderer.object_mut(sc.id).unwrap().style.visible = false;
    {
        let o = sc.renderer.object_mut(id).unwrap();
        o.style.representation = Representation::Wireframe;
        o.style.color_mode = kf_render::ColorMode::Solid;
        o.style.color = [1.0, 0.85, 0.1, 1.0];
    }
    sc.renderer.render(&sc.device, &sc.queue, &sc.vp, &sc.cam);
    let rgba = read_rgba(&sc.device, &sc.queue, &sc.vp);
    assert!(sc.lit_near(&rgba, Vec3::new(0.0, 0.5, 0.5)), "the middle of the line");
    assert!(!sc.lit_near(&rgba, Vec3::new(0.0, -0.5, 0.5)), "and nothing elsewhere");
}

/// The pixel (r, g, b) where `world` lands.
fn pixel(sc: &Scene, rgba: &[u8], world: Vec3) -> [i32; 3] {
    let clip = sc.cam.view_proj(1.0) * world.extend(1.0);
    let (x, y) = (clip.x / clip.w * 0.5 + 0.5, 1.0 - (clip.y / clip.w * 0.5 + 0.5));
    let o = (((y * SIZE as f32) as usize).min(SIZE as usize - 1) * SIZE as usize + ((x * SIZE as f32) as usize).min(SIZE as usize - 1)) * 4;
    [rgba[o] as i32, rgba[o + 1] as i32, rgba[o + 2] as i32]
}

#[test]
fn the_wireframe_view_mode_overrides_every_meshs_own_look_and_the_translucent_one_lets_the_background_through() {
    use kf_render::ViewMode;
    let Some(mut sc) = Scene::new() else { return };
    // Inside the left flap, away from its edges.
    let inside = Vec3::new(-0.75, 0.5, 0.75);
    let bg = [26i32, 31, 38];
    let dist = |p: [i32; 3]| (0..3).map(|c| (p[c] - bg[c]).abs()).sum::<i32>();

    let normal = sc.shot(Representation::Surface);
    assert!(sc.lit_near(&normal, inside));
    let solid = dist(pixel(&sc, &normal, inside));

    sc.renderer.view_mode = ViewMode::Wireframe;
    let wire = sc.shot(Representation::Surface);
    assert!(!sc.lit_near(&wire, inside), "the surface is gone");
    assert!(sc.lit_near(&wire, CREASE) && sc.lit_near(&wire, DIAGONAL), "its edges are drawn");
    assert_eq!(sc.style().representation, Representation::Surface, "the object's own setting is untouched");

    sc.renderer.view_mode = ViewMode::Translucent;
    let glass = sc.shot(Representation::Surface);
    let faint = dist(pixel(&sc, &glass, inside));
    assert!(faint > 0 && faint < solid * 3 / 4, "seen through: {faint} against {solid}");

    sc.renderer.view_mode = ViewMode::Normal;
    let again = sc.shot(Representation::Surface);
    assert_eq!(dist(pixel(&sc, &again, inside)), solid, "back to normal");
}

#[test]
fn the_floor_grid_draws_lines_in_the_xy_plane_and_hides_behind_objects() {
    let Some(mut sc) = Scene::new() else { return };
    sc.style().visible = false;
    sc.renderer.grid = kf_render::GridSettings { show: true, scale: 0.5, subdivisions: 1 };
    sc.renderer.render(&sc.device, &sc.queue, &sc.vp, &sc.cam);
    let rgba = read_rgba(&sc.device, &sc.queue, &sc.vp);
    // On a line (x = 0.5) and in the middle of a cell.
    assert!(sc.lit_near(&rgba, Vec3::new(0.5, 0.25, 0.0)), "a grid line");
    assert!(!sc.lit_near(&rgba, Vec3::new(0.25, 0.25, 0.0)), "the middle of a cell stays empty");
    sc.renderer.grid.show = false;
    sc.renderer.render(&sc.device, &sc.queue, &sc.vp, &sc.cam);
    let rgba = read_rgba(&sc.device, &sc.queue, &sc.vp);
    assert!(!sc.lit_near(&rgba, Vec3::new(0.5, 0.25, 0.0)), "off");
    // The mesh stands in front of the floor where they overlap: the line behind it does not show.
    sc.style().visible = true;
    sc.renderer.grid.show = true;
    sc.renderer.render(&sc.device, &sc.queue, &sc.vp, &sc.cam);
    let with = read_rgba(&sc.device, &sc.queue, &sc.vp);
    sc.renderer.grid.show = false;
    sc.renderer.render(&sc.device, &sc.queue, &sc.vp, &sc.cam);
    let without = read_rgba(&sc.device, &sc.queue, &sc.vp);
    let top = Vec3::new(-0.75, 0.5, 0.75); // on the flap, well above the floor
    assert_eq!(pixel(&sc, &with, top), pixel(&sc, &without, top));
}

#[test]
fn an_orthographic_view_along_an_axis_gets_a_grid_behind_everything() {
    let Some(mut sc) = Scene::new() else { return };
    sc.style().visible = false;
    let bg = [26i32, 31, 38];
    let lit = |rgba: &[u8]| rgba.as_chunks::<4>().0.iter().filter(|p| (0..3).any(|c| (p[c] as i32 - bg[c]).abs() > 12)).count();
    let shot = |sc: &mut Scene| {
        sc.renderer.render(&sc.device, &sc.queue, &sc.vp, &sc.cam);
        read_rgba(&sc.device, &sc.queue, &sc.vp)
    };
    // Perspective, or not along an axis: nothing.
    assert_eq!(lit(&shot(&mut sc)), 0);
    sc.cam.view_axis(Vec3::Z);
    sc.cam.ortho = false;
    assert_eq!(lit(&shot(&mut sc)), 0, "perspective has no view grid");
    sc.cam.ortho = true;
    let with = lit(&shot(&mut sc));
    assert!(with > 500, "lines across the view: {with}");
    sc.cam.yaw += 0.3;
    sc.cam.pitch = 0.9;
    assert_eq!(lit(&shot(&mut sc)), 0, "tilted away from the axis");
    // Zooming in keeps a readable number of lines: the cells follow the zoom.
    sc.cam.view_axis(Vec3::Z);
    let near = lit(&shot(&mut sc));
    sc.cam.zoom(0.001);
    let far_in = lit(&shot(&mut sc));
    assert!(far_in > near / 3 && far_in < near * 3, "similar amount of lines at any zoom: {near} vs {far_in}");
}

#[test]
fn an_objects_model_matrix_moves_its_surface_edges_and_bounds() {
    let Some(mut sc) = Scene::new() else { return };
    let inside = Vec3::new(-0.75, 0.5, 0.75);
    let shot = |sc: &mut Scene, repr| sc.shot(repr);
    let before = shot(&mut sc, Representation::Surface);
    assert!(sc.lit_near(&before, inside));
    // Moved sideways by 0.5: where the mesh was at x = 0.75 (the right flap) is now lit by the left flap's far end.
    let b0 = sc.renderer.scene_bounds();
    sc.renderer.object_mut(sc.id).unwrap().model = glam::Mat4::from_translation(Vec3::new(0.5, 0.0, 0.0)) * glam::Mat4::from_scale(Vec3::splat(2.0));
    let b1 = sc.renderer.scene_bounds();
    assert!((b1.min.x - (b0.min.x * 2.0 + 0.5)).abs() < 1e-5 && (b1.max.x - (b0.max.x * 2.0 + 0.5)).abs() < 1e-5, "bounds follow: {b0:?} -> {b1:?}");
    let moved = Vec3::new(inside.x * 2.0 + 0.5, inside.y * 2.0, inside.z * 2.0);
    let after = shot(&mut sc, Representation::Surface);
    assert!(sc.lit_near(&after, moved), "the surface is where the matrix puts it");
    // Edges move too (the crease at x = 0 is at x = 0.5 now).
    let wire = shot(&mut sc, Representation::Wireframe);
    assert!(sc.lit_near(&wire, Vec3::new(0.5, 0.0, 0.0)), "the crease moved");
}

#[test]
fn cavity_darkens_creases_and_lightens_edges_only_where_asked() {
    use kf_render::Cavity;
    let Some(mut sc) = Scene::new() else { return };
    // Seen from above (the Scene's camera) the V of the mesh has its crease along x = 0 at the lowest point,
    // and the border edges rise to the viewer: a valley in the middle, ridges at the rim.
    let off = sc.shot(Representation::Surface);
    let crease = pixel(&sc, &off, Vec3::new(0.0, 0.0, 0.0));
    let flat = pixel(&sc, &off, Vec3::new(-0.5, 0.5, 0.5));
    sc.renderer.cavity = Cavity { on: true, ridge: 1.0, valley: 1.0 };
    let on = sc.shot(Representation::Surface);
    let crease_on = pixel(&sc, &on, Vec3::new(0.0, 0.0, 0.0));
    let flat_on = pixel(&sc, &on, Vec3::new(-0.5, 0.5, 0.5));
    assert!(crease_on.iter().sum::<i32>() < crease.iter().sum::<i32>() - 6, "the crease is darker: {crease:?} -> {crease_on:?}");
    assert!((0..3).all(|c| (flat_on[c] - flat[c]).abs() <= 3), "a flat surface stays as it was: {flat:?} -> {flat_on:?}");
    // Off again: back to the plain picture.
    sc.renderer.cavity.on = false;
    let again = sc.shot(Representation::Surface);
    assert_eq!(pixel(&sc, &again, Vec3::new(0.0, 0.0, 0.0)), crease);
}

#[test]
fn random_object_colours_differ_between_objects_stay_put_and_are_neither_dark_nor_light() {
    use kf_render::{ObjectColors, random_color};
    let Some(mut sc) = Scene::new() else { return };
    let inside = Vec3::new(-0.75, 0.5, 0.75);
    let own = {
        let img = sc.shot(Representation::Surface);
        pixel(&sc, &img, inside)
    };
    sc.renderer.object_colors = ObjectColors::Random;
    let random = {
        let img = sc.shot(Representation::Surface);
        pixel(&sc, &img, inside)
    };
    assert_ne!(own, random, "the object has another colour now");
    assert_eq!(
        random,
        {
            let img = sc.shot(Representation::Surface);
            pixel(&sc, &img, inside)
        },
        "and keeps it"
    );
    // The colours for many objects: different from each other, and in the middle of the brightness range.
    let colours: Vec<[f32; 3]> = (1..40).map(random_color).collect();
    for c in &colours {
        let (hi, lo) = (c.iter().cloned().fold(0.0, f32::max), c.iter().cloned().fold(1.0, f32::min));
        assert!((0.77..=0.93).contains(&hi), "bright enough, not white: {c:?}");
        assert!(lo >= 0.25 && hi - lo >= 0.2, "coloured, not grey: {c:?}");
    }
    for (i, a) in colours.iter().enumerate() {
        for b in &colours[i + 1..] {
            assert!((0..3).map(|k| (a[k] - b[k]).abs()).sum::<f32>() > 0.02, "{a:?} {b:?}");
        }
    }
    sc.renderer.object_colors = ObjectColors::Own;
    assert_eq!(
        {
            let img = sc.shot(Representation::Surface);
            pixel(&sc, &img, inside)
        },
        own
    );
}

#[test]
fn axes_through_a_mesh_leave_no_marks_in_the_cavity_pass() {
    use kf_render::Cavity;
    let Some(mut sc) = Scene::new() else { return };
    // A flat sheet through the origin with the Z axis standing on it, seen at a slant.
    sc.style().visible = false;
    let quad = TriMesh {
        positions: vec![Vec3::new(-2.0, -2.0, 0.0), Vec3::new(2.0, -2.0, 0.0), Vec3::new(2.0, 2.0, 0.0), Vec3::new(-2.0, 2.0, 0.0)],
        normals: vec![Vec3::Z; 4],
        indices: vec![0, 1, 2, 0, 2, 3],
        attrs: vec![],
        edges: vec![],
        volume: None,
    };
    sc.renderer.add(&sc.device, &Geometry::Mesh(quad));
    sc.renderer.axes = [false, false, true];
    sc.cam.pitch = 0.5;
    sc.cam.yaw = 0.4;
    let plain = sc.shot(Representation::Surface);
    sc.renderer.cavity = Cavity { on: true, ridge: 1.0, valley: 1.0 };
    let with = sc.shot(Representation::Surface);
    // Beside the line, on the sheet and above it (the sheet is flat, so the cavity has nothing to do there).
    for z in [0.0f32, 0.3, 0.6] {
        for dx in [-3i32, 3] {
            let clip = sc.cam.view_proj(1.0) * Vec3::new(0.0, 0.0, z).extend(1.0);
            let (x, y) = (clip.x / clip.w * 0.5 + 0.5, 1.0 - (clip.y / clip.w * 0.5 + 0.5));
            let o = ((((y * SIZE as f32) as i32) as usize) * SIZE as usize + (((x * SIZE as f32) as i32 + dx) as usize)) * 4;
            for c in 0..3 {
                assert!((plain[o + c] as i32 - with[o + c] as i32).abs() <= 4, "z {z}, {dx} px aside: {:?} against {:?}", &plain[o..o + 3], &with[o..o + 3]);
            }
        }
    }
}
