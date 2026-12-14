//! Threshold filtering: parts whose filter value lies outside the range are not drawn.
use eframe::wgpu;
use glam::Vec3;
use kf_core::{Geometry, PointCloud, TriMesh};
use kf_render::{Camera, PointLook, Renderer, Representation, Viewport};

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

/// A 4x4 grid of unit squares from (-2,-2) to (2,2) in the z = 0 plane (32 triangles).
fn grid_mesh() -> TriMesh {
    let mut positions = vec![];
    for j in 0..5 {
        for i in 0..5 {
            positions.push(Vec3::new(i as f32 - 2.0, j as f32 - 2.0, 0.0));
        }
    }
    let mut indices = vec![];
    for j in 0..4u32 {
        for i in 0..4u32 {
            let v = |a: u32, b: u32| (j + b) * 5 + i + a;
            indices.extend([v(0, 0), v(1, 0), v(1, 1), v(0, 0), v(1, 1), v(0, 1)]);
        }
    }
    let mut m = TriMesh { positions, indices, ..Default::default() };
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
    fn new(geometry: Geometry) -> Option<Self> {
        let (device, queue) = device()?;
        let vp = Viewport::new(&device, [SIZE, SIZE]);
        let mut renderer = Renderer::new(&device, &queue);
        renderer.grid.show = false; // the floor is on by default
        let id = renderer.add(&device, &geometry);
        let mut cam = Camera::default();
        cam.fit(&renderer.scene_bounds());
        cam.yaw = -std::f32::consts::FRAC_PI_2; // looking down: screen right = +X, up = +Y
        cam.pitch = 1.5;
        Some(Self { device, queue, vp, renderer, id, cam })
    }

    fn shot(&mut self) -> Vec<u8> {
        self.renderer.render(&self.device, &self.queue, &self.vp, &self.cam);
        read_rgba(&self.device, &self.queue, &self.vp)
    }

    /// Is anything but background drawn within 3 px of where `world` appears?
    fn lit_near(&self, rgba: &[u8], world: Vec3) -> bool {
        let ndc = self.cam.project(world, 1.0).expect("in front of the camera");
        let (cx, cy) = (((ndc.x * 0.5 + 0.5) * SIZE as f32) as i32, ((1.0 - (ndc.y * 0.5 + 0.5)) * SIZE as f32) as i32);
        let bg = [26i32, 31, 38];
        (-3..=3).any(|dy| {
            (-3..=3).any(|dx| {
                let (px, py) = ((cx + dx).clamp(0, SIZE as i32 - 1) as usize, (cy + dy).clamp(0, SIZE as i32 - 1) as usize);
                let o = (py * SIZE as usize + px) * 4;
                (0..3).any(|c| (rgba[o + c] as i32 - bg[c]).abs() > 12)
            })
        })
    }
}

const LEFT: Vec3 = Vec3::new(-1.0, 0.5, 0.0);
const RIGHT: Vec3 = Vec3::new(1.0, 0.5, 0.0);

/// The filter value of a vertex is its x coordinate, so a range is a vertical slab.
fn xs(positions: &[Vec3]) -> Vec<f32> {
    positions.iter().map(|p| p.x).collect()
}

#[test]
fn threshold_hides_surface_where_the_value_is_outside() {
    let mesh = grid_mesh();
    let values = xs(&mesh.positions);
    let Some(mut sc) = Scene::new(Geometry::Mesh(mesh)) else { return };
    let img = sc.shot();
    assert!(sc.lit_near(&img, LEFT) && sc.lit_near(&img, RIGHT));
    let (id, q) = (sc.id, &sc.queue);
    assert!(sc.renderer.set_filter(q, id, "x", &values, [0.0, 10.0]));
    let img = sc.shot();
    assert!(!sc.lit_near(&img, LEFT), "values below the range are cut");
    assert!(sc.lit_near(&img, RIGHT), "values inside stay");
    sc.renderer.set_filter(&sc.queue, id, "x", &values, [-10.0, 0.0]);
    let img = sc.shot();
    assert!(sc.lit_near(&img, LEFT) && !sc.lit_near(&img, RIGHT), "a range is adjustable");
    sc.renderer.clear_filter(id);
    let img = sc.shot();
    assert!(sc.lit_near(&img, LEFT) && sc.lit_near(&img, RIGHT), "clearing restores everything");
}

#[test]
fn threshold_also_hides_edges() {
    let mesh = grid_mesh();
    let values = xs(&mesh.positions);
    let Some(mut sc) = Scene::new(Geometry::Mesh(mesh)) else { return };
    sc.renderer.object_mut(sc.id).unwrap().style.representation = Representation::Wireframe;
    let id = sc.id;
    sc.renderer.set_filter(&sc.queue, id, "x", &values, [0.0, 10.0]);
    let img = sc.shot();
    assert!(!sc.lit_near(&img, LEFT) && sc.lit_near(&img, RIGHT));
}

#[test]
fn threshold_removes_points() {
    let mut positions = vec![];
    for j in -8..=8 {
        for i in -8..=8 {
            positions.push(Vec3::new(i as f32 * 0.25, j as f32 * 0.25, 0.0));
        }
    }
    let values = xs(&positions);
    let Some(mut sc) = Scene::new(Geometry::Points(PointCloud { positions, ..Default::default() })) else { return };
    let style = &mut sc.renderer.object_mut(sc.id).unwrap().style;
    style.point_size = 8.0;
    (style.color_mode, style.color) = (kf_render::ColorMode::Solid, [1.0, 1.0, 1.0, 1.0]);
    let id = sc.id;
    sc.renderer.set_filter(&sc.queue, id, "x", &values, [0.0, 10.0]);
    let img = sc.shot();
    assert!(!sc.lit_near(&img, LEFT) && sc.lit_near(&img, RIGHT));
}

#[test]
fn points_whose_value_is_no_number_are_not_in_any_range() {
    let mut positions = vec![];
    for j in -8..=8 {
        for i in -8..=8 {
            positions.push(Vec3::new(i as f32 * 0.25, j as f32 * 0.25, 0.0));
        }
    }
    // Everything on the right has no value.
    let values: Vec<f32> = positions.iter().map(|p| if p.x > 0.0 { f32::NAN } else { p.x }).collect();
    let Some(mut sc) = Scene::new(Geometry::Points(PointCloud { positions, ..Default::default() })) else { return };
    let style = &mut sc.renderer.object_mut(sc.id).unwrap().style;
    style.point_size = 8.0;
    (style.color_mode, style.color) = (kf_render::ColorMode::Solid, [1.0, 1.0, 1.0, 1.0]);
    let id = sc.id;
    assert!(sc.renderer.set_filter(&sc.queue, id, "x", &values, [f32::MIN, f32::MAX]));
    let img = sc.shot();
    assert!(sc.lit_near(&img, LEFT), "what has a value stays");
    assert!(!sc.lit_near(&img, RIGHT), "what has none is cut");
}

#[test]
fn points_without_a_value_are_drawn_in_the_color_for_missing_ones() {
    let mut positions = vec![];
    for j in -8..=8 {
        for i in -8..=8 {
            positions.push(Vec3::new(i as f32 * 0.25, j as f32 * 0.25, 0.0));
        }
    }
    let values: Vec<f32> = positions.iter().map(|p| if p.x > 0.0 { f32::NAN } else { 1.0 }).collect();
    let Some(mut sc) = Scene::new(Geometry::Points(PointCloud { positions, ..Default::default() })) else { return };
    let id = sc.id;
    let o = sc.renderer.object_mut(id).unwrap();
    o.style.point_size = 8.0;
    o.style.color_mode = kf_render::ColorMode::Scalar;
    o.missing_color = Some([0.0, 1.0, 0.0]);
    assert!(sc.renderer.set_scalar(&sc.queue, id, "x", &values));
    let img = sc.shot();
    let at = |w: Vec3| {
        let ndc = sc.cam.project(w, 1.0).unwrap();
        let (x, y) = (((ndc.x * 0.5 + 0.5) * SIZE as f32) as usize, ((1.0 - (ndc.y * 0.5 + 0.5)) * SIZE as f32) as usize);
        let o = (y * SIZE as usize + x) * 4;
        [img[o], img[o + 1], img[o + 2]]
    };
    let [r, g, b] = at(Vec3::new(1.0, 0.0, 0.0));
    assert!(g > 200 && r < 60 && b < 60, "no value: the chosen color, got {r},{g},{b}");
    let [r, g, b] = at(Vec3::new(-1.0, 0.0, 0.0));
    assert!(!(g > 200 && r < 60 && b < 60), "a value: the colormap, got {r},{g},{b}");
}

#[test]
fn a_mirror_image_shows_what_the_object_shows_on_the_other_side() {
    let mut positions = vec![];
    for j in -8..=8 {
        for i in -8..=8 {
            positions.push(Vec3::new(i as f32 * 0.25, j as f32 * 0.25, 0.0));
        }
    }
    let values = xs(&positions);
    let Some(mut sc) = Scene::new(Geometry::Points(PointCloud { positions, ..Default::default() })) else { return };
    let style = &mut sc.renderer.object_mut(sc.id).unwrap().style;
    style.point_size = 8.0;
    (style.color_mode, style.color) = (kf_render::ColorMode::Solid, [1.0, 1.0, 1.0, 1.0]);
    let id = sc.id;
    // Only the right half is kept.
    assert!(sc.renderer.set_filter(&sc.queue, id, "x", &values, [0.5, 10.0]));
    let img = sc.shot();
    assert!(sc.lit_near(&img, RIGHT) && !sc.lit_near(&img, LEFT));
    // Its image in the plane x = 0 lies on the left, filtered like it.
    sc.renderer.object_mut(id).unwrap().mirror = Some(glam::Mat4::from_scale(Vec3::new(-1.0, 1.0, 1.0)));
    let img = sc.shot();
    assert!(sc.lit_near(&img, RIGHT), "the object stays");
    assert!(sc.lit_near(&img, LEFT), "the image is there");
    assert!(!sc.lit_near(&img, Vec3::new(0.0, 0.5, 0.0)), "and what was cut is cut in the image too");
    assert!(sc.renderer.scene_bounds().min.x < -0.9, "the view fits the image: {:?}", sc.renderer.scene_bounds());
    sc.renderer.object_mut(id).unwrap().mirror = None;
    let img = sc.shot();
    assert!(!sc.lit_near(&img, LEFT));
}

#[test]
fn a_wrong_sized_filter_is_refused() {
    let Some(mut sc) = Scene::new(Geometry::Mesh(grid_mesh())) else { return };
    let id = sc.id;
    assert!(!sc.renderer.set_filter(&sc.queue, id, "x", &[1.0, 2.0], [0.0, 1.0]));
    assert!(sc.renderer.object(id).unwrap().threshold.is_none());
}

#[test]
fn axes_are_depth_tested_and_run_out_to_infinity() {
    let Some(mut sc) = Scene::new(Geometry::Mesh(grid_mesh())) else { return };
    sc.cam.pitch = 0.8;
    sc.cam.yaw = -0.8;
    let off = sc.shot();
    sc.renderer.axes = [false, false, true];
    let on = sc.shot();
    let px = |img: &[u8], w: Vec3| {
        let ndc = sc.cam.project(w, 1.0).unwrap();
        let (x, y) = (((ndc.x * 0.5 + 0.5) * SIZE as f32) as usize, ((1.0 - (ndc.y * 0.5 + 0.5)) * SIZE as f32) as usize);
        (-1i32..=1)
            .flat_map(|dy| (-1i32..=1).map(move |dx| (dx, dy)))
            .map(|(dx, dy)| {
                let o = ((y as i32 + dy) as usize * SIZE as usize + (x as i32 + dx) as usize) * 4;
                [img[o], img[o + 1], img[o + 2]]
            })
            .collect::<Vec<_>>()
    };
    // Above the grid the +Z axis is in plain view; below it, the grid is in front of the axis.
    assert_ne!(px(&off, Vec3::new(0.0, 0.0, 1.0)), px(&on, Vec3::new(0.0, 0.0, 1.0)), "+Z axis is drawn");
    assert_eq!(px(&off, Vec3::new(0.0, 0.0, -0.4)), px(&on, Vec3::new(0.0, 0.0, -0.4)), "geometry hides the axis behind it");
    // It does not stop at the scene: the top row of the image is crossed by the axis too.
    let blue_top = (0..SIZE as usize).any(|x| {
        let o = x * 4;
        on[o] != off[o] || on[o + 1] != off[o + 1] || on[o + 2] != off[o + 2]
    });
    assert!(blue_top, "the +Z axis reaches the top edge of the view");
}

#[test]
fn background_is_a_vertical_gradient_behind_everything() {
    let Some((device, queue)) = device() else { return };
    let vp = Viewport::new(&device, [SIZE, SIZE]);
    let mut renderer = Renderer::new(&device, &queue);
    renderer.grid.show = false; // the floor is on by default
    renderer.background = [[1.0, 0.0, 0.0], [0.0, 0.0, 1.0]];
    renderer.axes = [true, true, true]; // drawn "at infinity", must still be in front of the background
    renderer.render(&device, &queue, &vp, &Camera::default());
    let img = read_rgba(&device, &queue, &vp);
    let px = |x: usize, y: usize| {
        let o = (y * SIZE as usize + x) * 4;
        [img[o] as i32, img[o + 1] as i32, img[o + 2] as i32]
    };
    let (top, bottom, mid) = (px(2, 1), px(2, SIZE as usize - 2), px(2, SIZE as usize / 2));
    assert!(top[0] > 240 && top[2] < 15, "top is red: {top:?}");
    assert!(bottom[2] > 240 && bottom[0] < 15, "bottom is blue: {bottom:?}");
    assert!((mid[0] - 128).abs() < 12 && (mid[2] - 128).abs() < 12, "middle is a mix: {mid:?}");
    // Axes are still drawn over it: green X/Y axis pixels exist somewhere.
    let green = (0..(SIZE * SIZE) as usize).any(|i| img[i * 4 + 1] > 150);
    assert!(green, "axes are visible over the gradient");
}

#[test]
fn orthographic_render_shows_the_scene_and_axes() {
    let Some(mut sc) = Scene::new(Geometry::Mesh(grid_mesh())) else { return };
    sc.cam.ortho = true;
    sc.renderer.axes = [true, true, true];
    let img = sc.shot();
    assert!(sc.lit_near(&img, LEFT) && sc.lit_near(&img, RIGHT), "the grid is drawn");
    // Behind the target plane and in front of it both still render (depth range spans both sides).
    sc.cam.pitch = 0.4;
    let img = sc.shot();
    assert!(sc.lit_near(&img, Vec3::new(0.0, 0.0, 0.0)), "grid centre visible from an oblique angle");
    sc.renderer.axes = [false; 3];
    let flat = sc.shot();
    assert!(flat.iter().step_by(4).any(|&r| r != 26), "something is drawn");
}

#[test]
fn render_to_rgba_makes_any_size_and_a_transparent_background() {
    let Some(mut sc) = Scene::new(Geometry::Mesh(grid_mesh())) else { return };
    let size = [320u32, 200];
    let solid = sc.renderer.render_to_rgba(&sc.device, &sc.queue, &sc.cam, size, false);
    assert_eq!(solid.len(), (320 * 200 * 4) as usize);
    assert_eq!(solid[3], 255, "opaque background");
    let clear = sc.renderer.render_to_rgba(&sc.device, &sc.queue, &sc.cam, size, true);
    assert_eq!(clear[3], 0, "the corner is see-through");
    let centre = (100 * 320 + 160) * 4;
    assert_eq!(clear[centre + 3], 255, "the model is opaque");
    assert_eq!(&clear[centre..centre + 3], &solid[centre..centre + 3], "model colour is the same either way");
    // A gradient background does not leak into a transparent image.
    sc.renderer.background = [[1.0, 0.0, 0.0], [0.0, 0.0, 1.0]];
    let clear2 = sc.renderer.render_to_rgba(&sc.device, &sc.queue, &sc.cam, size, true);
    assert_eq!(clear2[3], 0);
}

#[test]
fn log_scale_and_reverse_change_the_colour_mapping() {
    use kf_render::ColorMode;
    let mesh = grid_mesh();
    // 1 at x = -2 up to 100 at x = 2, exponentially.
    let values: Vec<f32> = mesh.positions.iter().map(|p| 10f32.powf((p.x + 2.0) / 2.0)).collect();
    let Some(mut sc) = Scene::new(Geometry::Mesh(mesh)) else { return };
    let (id, q) = (sc.id, &sc.queue);
    assert!(sc.renderer.set_scalar(q, id, "v", &values));
    {
        let o = sc.renderer.object_mut(id).unwrap();
        o.style.color_mode = ColorMode::Scalar;
        o.style.scalar_range = [1.0, 100.0];
    }
    let at = |sc: &Scene, img: &[u8]| {
        let ndc = sc.cam.project(LEFT, 1.0).unwrap();
        let (x, y) = (((ndc.x * 0.5 + 0.5) * SIZE as f32) as usize, ((1.0 - (ndc.y * 0.5 + 0.5)) * SIZE as f32) as usize);
        let o = (y * SIZE as usize + x) * 4;
        [img[o] as i32, img[o + 1] as i32, img[o + 2] as i32]
    };
    let linear = {
        let img = sc.shot();
        at(&sc, &img)
    };
    sc.renderer.object_mut(id).unwrap().style.log_scale = true;
    let log = {
        let img = sc.shot();
        at(&sc, &img)
    };
    assert_ne!(linear, log, "log mapping colours the same value differently");
    sc.renderer.object_mut(id).unwrap().style.reverse_map = true;
    let log_rev = {
        let img = sc.shot();
        at(&sc, &img)
    };
    assert_ne!(log, log_rev, "reversed colormap");
    // Log is ignored for a range that is not positive: same picture as linear.
    {
        let o = sc.renderer.object_mut(id).unwrap();
        o.style.reverse_map = false;
        o.style.scalar_range = [0.0, 100.0];
        assert!(!o.style.is_log());
    }
    let img = sc.shot();
    let zero_based = at(&sc, &img);
    sc.renderer.object_mut(id).unwrap().style.log_scale = false;
    let img = sc.shot();
    assert_eq!(zero_based, at(&sc, &img), "log needs a positive range");
}

#[test]
fn a_loaded_colormap_colours_the_surface() {
    use kf_render::ColorMode;
    let mesh = grid_mesh();
    let values: Vec<f32> = mesh.positions.iter().map(|p| p.x).collect();
    let Some(mut sc) = Scene::new(Geometry::Mesh(mesh)) else { return };
    let (id, q) = (sc.id, &sc.queue);
    assert!(sc.renderer.set_scalar(q, id, "x", &values));
    // A map that is pure green everywhere cannot be mistaken for the default Turbo.
    let green = vec![[0u8, 255, 0]; kf_render::parse_colormap("0 0 0\n1 1 1\n").unwrap().len()];
    let cm = sc.renderer.add_custom_colormap(&sc.queue, "green", "/maps/green.txt", green.clone()).unwrap();
    assert_eq!(sc.renderer.add_custom_colormap(&sc.queue, "green", "/maps/green.txt", green).unwrap(), cm, "same source reuses its slot");
    assert_eq!(sc.renderer.colormap_name(cm), "green");
    assert_eq!(sc.renderer.colormap_sample(cm, 0.7), [0, 255, 0]);
    {
        let o = sc.renderer.object_mut(id).unwrap();
        o.style.color_mode = ColorMode::Scalar;
        o.style.scalar_range = [-2.0, 2.0];
        o.style.colormap = cm;
    }
    let img = sc.shot();
    let ndc = sc.cam.project(LEFT, 1.0).unwrap();
    let (x, y) = (((ndc.x * 0.5 + 0.5) * SIZE as f32) as usize, ((1.0 - (ndc.y * 0.5 + 0.5)) * SIZE as f32) as usize);
    let o = (y * SIZE as usize + x) * 4;
    assert!(img[o + 1] > 120 && img[o] < 40 && img[o + 2] < 40, "green surface: {:?}", &img[o..o + 3]);
}

#[test]
fn glyph_arrows_are_drawn_clipped_and_positions_read_back() {
    use kf_render::GlyphInstance;
    let mesh = grid_mesh();
    let expected = mesh.positions.clone();
    let expected_normals = mesh.normals.clone();
    let Some(mut sc) = Scene::new(Geometry::Mesh(mesh)) else { return };
    let back = sc.renderer.read_positions(&sc.device, &sc.queue, sc.id).unwrap();
    assert_eq!(back, expected, "mesh positions read back");
    assert_eq!(sc.renderer.read_normals(&sc.device, &sc.queue, sc.id).unwrap(), expected_normals, "and so do its normals");
    let red_near = |sc: &Scene, img: &[u8], w: Vec3| {
        let ndc = sc.cam.project(w, 1.0).unwrap();
        let (cx, cy) = (((ndc.x * 0.5 + 0.5) * SIZE as f32) as i32, ((1.0 - (ndc.y * 0.5 + 0.5)) * SIZE as f32) as i32);
        (-3..=3).any(|dy| {
            (-3..=3).any(|dx| {
                let o = (((cy + dy) as usize) * SIZE as usize + (cx + dx) as usize) * 4;
                img[o] as i32 > img[o + 2] as i32 + 60
            })
        })
    };
    let base = sc.shot();
    assert!(!red_near(&sc, &base, Vec3::new(0.5, 0.0, 0.05)));
    let arrow = GlyphInstance { pos: [0.0, 0.0, 0.05], dir: [1.0, 0.0, 0.0], color: [1.0, 0.0, 0.0], filt: 0.0 };
    let (id, dev, q) = (sc.id, &sc.device, &sc.queue);
    sc.renderer.set_glyphs(dev, q, id, &[arrow]);
    assert!(sc.renderer.has_glyphs(id));
    let img = sc.shot();
    assert!(red_near(&sc, &img, Vec3::new(0.5, 0.0, 0.05)), "the shaft is drawn along +X");
    assert!(!red_near(&sc, &img, Vec3::new(-0.5, 0.0, 0.05)), "and only along +X");
    // Clip planes remove arrows whose root is on the removed side.
    sc.renderer.object_mut(id).unwrap().clip_planes = vec![kf_render::clip_plane_equation(Vec3::new(-1.0, 0.0, 0.0), Vec3::NEG_X, false).unwrap()];
    let img = sc.shot();
    assert!(!red_near(&sc, &img, Vec3::new(0.5, 0.0, 0.05)), "clipped arrow is gone");
    sc.renderer.object_mut(id).unwrap().clip_planes.clear();
    // A threshold judges an arrow by the value it carries: outside the range it is gone, inside it stays.
    sc.renderer.object_mut(id).unwrap().threshold = Some([0.5, 1.0]);
    let img = sc.shot();
    assert!(!red_near(&sc, &img, Vec3::new(0.5, 0.0, 0.05)), "an arrow below the range is gone");
    sc.renderer.set_glyphs(&sc.device, &sc.queue, id, &[GlyphInstance { filt: 0.7, ..arrow }]);
    let img = sc.shot();
    assert!(red_near(&sc, &img, Vec3::new(0.5, 0.0, 0.05)), "one inside the range stays");
    sc.renderer.object_mut(id).unwrap().threshold = None;
    sc.renderer.clear_glyphs(id);
    let img = sc.shot();
    assert!(!red_near(&sc, &img, Vec3::new(0.5, 0.0, 0.05)));
    // Point clouds read back too.
    let pts = vec![Vec3::new(1.0, 2.0, 3.0), Vec3::new(-1.0, 0.0, 5.0)];
    let pid = sc.renderer.add(&sc.device, &Geometry::Points(PointCloud { positions: pts.clone(), ..Default::default() }));
    assert_eq!(sc.renderer.read_positions(&sc.device, &sc.queue, pid).unwrap(), pts);
    assert!(sc.renderer.read_normals(&sc.device, &sc.queue, pid).is_none(), "a point cloud has no normals");
}

#[test]
fn translucent_surfaces_blend_with_what_is_behind_and_each_other() {
    // Two parallel grids: z = 0 (red-ish by colour) and z = 1 in front of it when seen from above.
    let back = grid_mesh();
    let Some(mut sc) = Scene::new(Geometry::Mesh(back)) else { return };
    let mut front = grid_mesh();
    for p in &mut front.positions {
        p.z = 1.0;
    }
    let fid = sc.renderer.add(&sc.device, &Geometry::Mesh(front));
    let bid = sc.id;
    sc.renderer.object_mut(bid).unwrap().style.color = [1.0, 0.0, 0.0, 1.0];
    sc.renderer.object_mut(fid).unwrap().style.color = [0.0, 0.0, 1.0, 1.0];
    sc.cam.fit(&sc.renderer.scene_bounds());
    sc.cam.pitch = 1.5;
    let at = |sc: &mut Scene| {
        let img = sc.shot();
        let ndc = sc.cam.project(Vec3::new(0.5, 0.5, 0.5), 1.0).unwrap();
        let (x, y) = (((ndc.x * 0.5 + 0.5) * SIZE as f32) as usize, ((1.0 - (ndc.y * 0.5 + 0.5)) * SIZE as f32) as usize);
        let o = (y * SIZE as usize + x) * 4;
        [img[o] as i32, img[o + 1] as i32, img[o + 2] as i32]
    };
    // Opaque: only the front (blue) grid is seen.
    let opaque = at(&mut sc);
    assert!(opaque[2] > opaque[0] + 60, "front grid is blue: {opaque:?}");
    // Half see-through: the red grid behind shows through, so there is both red and blue.
    sc.renderer.object_mut(fid).unwrap().style.opacity = 0.5;
    let half = at(&mut sc);
    assert!(half[0] > opaque[0] + 40 && half[2] > 40, "blue over red mixes: {half:?} vs {opaque:?}");
    // Almost opaque looks almost opaque: the surface behind hardly shows.
    sc.renderer.object_mut(fid).unwrap().style.opacity = 0.99;
    let nearly = at(&mut sc);
    assert!((0..3).all(|c| (nearly[c] - opaque[c]).abs() <= 12), "0.99 is close to 1: {nearly:?} vs {opaque:?}");
    sc.renderer.object_mut(fid).unwrap().style.opacity = 0.5;
    // Fully clear: only red remains.
    sc.renderer.object_mut(fid).unwrap().style.opacity = 0.0;
    let clear = at(&mut sc);
    assert!(clear[0] > clear[2] + 60, "invisible front shows the red grid: {clear:?}");
    // Both translucent: both layers contribute, and the picture does not depend on which was added first.
    let both = |front_first: bool, alpha: f32, ortho: bool| -> Option<[i32; 3]> {
        let (a, mut b) = (grid_mesh(), grid_mesh());
        for p in &mut b.positions {
            p.z = 1.0;
        }
        let (first, second) = if front_first { (b, a) } else { (a, b) };
        let mut sc = Scene::new(Geometry::Mesh(first))?;
        let other = sc.renderer.add(&sc.device, &Geometry::Mesh(second));
        let ids = [sc.id, other];
        // Red is the one at z = 0, blue the one at z = 1, whichever was added first.
        let (red, blue) = if front_first { (ids[1], ids[0]) } else { (ids[0], ids[1]) };
        sc.renderer.object_mut(red).unwrap().style.color = [1.0, 0.0, 0.0, 1.0];
        sc.renderer.object_mut(blue).unwrap().style.color = [0.0, 0.0, 1.0, 1.0];
        for id in ids {
            sc.renderer.object_mut(id).unwrap().style.opacity = alpha;
        }
        sc.cam.fit(&sc.renderer.scene_bounds());
        sc.cam.pitch = 1.5;
        sc.cam.ortho = ortho;
        Some(at(&mut sc))
    };
    let (Some(x), Some(y)) = (both(false, 0.5, false), both(true, 0.5, false)) else { return };
    assert!(x[0] > 20 && x[2] > 20, "both layers contribute: {x:?}");
    assert!((0..3).all(|c| (x[c] - y[c]).abs() <= 3), "same picture in either order: {x:?} vs {y:?}");
    // Two nearly opaque layers: the one in front is all that shows (blue is the nearer one).
    let (Some(p), Some(q), Some(r)) = (both(false, 0.99, false), both(true, 0.99, false), both(false, 0.99, true)) else { return };
    for z in [p, q, r] {
        assert!(z[2] > 200 && z[0] < 70 && z[1] < 70, "the back layer hardly shows through 0.99: {z:?}");
    }
}

#[test]
fn picking_finds_the_object_under_a_pixel_respecting_depth_visibility_and_clipping() {
    let Some(mut sc) = Scene::new(Geometry::Mesh(grid_mesh())) else { return };
    let left = sc.id;
    let mut far = grid_mesh();
    for p in &mut far.positions {
        p.x += 10.0;
    }
    let right = sc.renderer.add(&sc.device, &Geometry::Mesh(far));
    let mut above = grid_mesh();
    for p in &mut above.positions {
        p.z = 1.0;
        p.y += 10.0;
    } // a copy in its own corner, higher up
    let top = sc.renderer.add(&sc.device, &Geometry::Mesh(above));
    sc.cam.fit(&sc.renderer.scene_bounds());
    sc.cam.pitch = 1.5;
    let at = |sc: &Scene, w: Vec3| {
        let ndc = sc.cam.project(w, 1.0).unwrap();
        [((ndc.x * 0.5 + 0.5) * SIZE as f32) as u32, ((1.0 - (ndc.y * 0.5 + 0.5)) * SIZE as f32) as u32]
    };
    let pick = |sc: &Scene, w: Vec3, r: u32| sc.renderer.pick(&sc.device, &sc.queue, [SIZE, SIZE], &sc.cam, at(sc, w), r);
    assert_eq!(pick(&sc, Vec3::new(0.5, 0.5, 0.0), 0), Some(left));
    assert_eq!(pick(&sc, Vec3::new(10.5, 0.5, 0.0), 0), Some(right));
    assert_eq!(pick(&sc, Vec3::new(0.5, 10.5, 1.0), 0), Some(top));
    assert_eq!(pick(&sc, Vec3::new(5.0, 5.0, 0.0), 0), None, "nothing between the grids");
    assert_eq!(pick(&sc, Vec3::new(5.0, 5.0, 0.0), 3), None, "and nothing within a few pixels either");
    // A few pixels off the edge still finds the grid when a radius is allowed.
    let edge = [at(&sc, Vec3::new(-2.0, 0.0, 0.0))[0] - 3, at(&sc, Vec3::new(-2.0, 0.0, 0.0))[1]];
    assert_eq!(sc.renderer.pick(&sc.device, &sc.queue, [SIZE, SIZE], &sc.cam, edge, 0), None);
    assert_eq!(sc.renderer.pick(&sc.device, &sc.queue, [SIZE, SIZE], &sc.cam, edge, 5), Some(left));
    // Off-screen positions are simply nothing.
    assert_eq!(sc.renderer.pick(&sc.device, &sc.queue, [SIZE, SIZE], &sc.cam, [SIZE + 5, 3], 2), None);

    // Hidden objects, and the parts cut away by a clip plane, cannot be picked.
    sc.renderer.object_mut(right).unwrap().style.visible = false;
    assert_eq!(pick(&sc, Vec3::new(10.5, 0.5, 0.0), 0), None);
    sc.renderer.object_mut(right).unwrap().style.visible = true;
    sc.renderer.object_mut(left).unwrap().clip_planes = vec![kf_render::clip_plane_equation(Vec3::new(5.0, 0.0, 0.0), Vec3::X, false).unwrap()];
    assert_eq!(pick(&sc, Vec3::new(0.5, 0.5, 0.0), 0), None, "the left grid is cut away entirely");
    assert_eq!(pick(&sc, Vec3::new(10.5, 0.5, 0.0), 0), Some(right));
    // Threshold: values below the range are not drawn, so not pickable.
    sc.renderer.object_mut(left).unwrap().clip_planes.clear();
    let values: Vec<f32> = grid_mesh().positions.iter().map(|p| p.x).collect();
    assert!(sc.renderer.set_filter(&sc.queue, left, "x", &values, [0.0, 10.0]));
    assert_eq!(pick(&sc, Vec3::new(-1.5, 0.5, 0.0), 0), None);
    assert_eq!(pick(&sc, Vec3::new(1.5, 0.5, 0.0), 0), Some(left));
}

#[test]
fn picking_hits_single_points_with_a_little_slack() {
    let Some((device, queue)) = device() else { return };
    let mut renderer = Renderer::new(&device, &queue);
    renderer.grid.show = false; // the floor is on by default
    let cloud = PointCloud { positions: vec![Vec3::ZERO], ..Default::default() };
    let id = renderer.add(&device, &Geometry::Points(cloud));
    let mut cam = Camera::default();
    cam.fit(&renderer.scene_bounds());
    let centre = [SIZE / 2, SIZE / 2];
    assert_eq!(renderer.pick(&device, &queue, [SIZE, SIZE], &cam, centre, 0), Some(id), "the point sits at the view centre");
    assert_eq!(renderer.pick(&device, &queue, [SIZE, SIZE], &cam, [centre[0] + 6, centre[1]], 0), None);
    assert_eq!(renderer.pick(&device, &queue, [SIZE, SIZE], &cam, [centre[0] + 6, centre[1]], 8), Some(id), "a radius reaches it");
}

#[test]
fn the_outlined_object_gets_a_border_that_hidden_parts_do_not() {
    let Some(mut sc) = Scene::new(Geometry::Mesh(grid_mesh())) else { return };
    sc.cam.fit(&sc.renderer.scene_bounds());
    sc.cam.pitch = 1.5;
    let count_orange = |sc: &Scene| {
        let vp = Viewport::new(&sc.device, [SIZE, SIZE]);
        sc.renderer.render(&sc.device, &sc.queue, &vp, &sc.cam);
        read_rgba(&sc.device, &sc.queue, &vp).as_chunks::<4>().0.iter().filter(|p| p[0] > 200 && p[1] > 100 && p[1] < 190 && p[2] < 80).count()
    };
    assert_eq!(count_orange(&sc), 0, "no outline unless asked for");
    sc.renderer.outline = Some(sc.id);
    let outlined = count_orange(&sc);
    assert!(outlined > 100, "the outline surrounds the object ({outlined} px)");
    sc.renderer.object_mut(sc.id).unwrap().style.visible = false;
    assert_eq!(count_orange(&sc), 0, "a hidden object has no outline");
}

#[test]
fn points_can_be_discs_outlined_discs_or_shaded_spheres() {
    let Some((device, queue)) = device() else { return };
    let mut renderer = Renderer::new(&device, &queue);
    renderer.grid.show = false; // the floor is on by default
    let id = renderer.add(&device, &Geometry::Points(PointCloud { positions: vec![Vec3::ZERO], ..Default::default() }));
    let mut cam = Camera::default();
    cam.fit(&renderer.scene_bounds());
    renderer.background = [[0.0; 3]; 2];
    {
        let o = renderer.object_mut(id).unwrap();
        o.style.point_world = false;
        o.style.point_size = 60.0;
        o.style.color = [1.0, 0.5, 0.2, 1.0];
    }
    let mut shot = |look| {
        renderer.object_mut(id).unwrap().style.point_look = look;
        let rgba = renderer.render_to_rgba(&device, &queue, &cam, [SIZE, SIZE], false);
        let px = |x: u32, y: u32| {
            let i = ((y * SIZE + x) * 4) as usize;
            [rgba[i], rgba[i + 1], rgba[i + 2]]
        };
        let c = SIZE / 2;
        let lit: Vec<[u8; 3]> = (0..SIZE).map(|x| px(x, c)).filter(|p| p.iter().any(|&v| v > 0)).collect();
        (lit.len(), px(c, c), px(c - 28, c), px(c - 15, c - 15), px(c + 15, c + 15))
    };
    let (disc_w, disc_mid, disc_edge, _, _) = shot(PointLook::Disc);
    assert!(disc_w > 40, "a disc is drawn ({disc_w} px wide)");
    assert_eq!(disc_mid, disc_edge, "a disc is one flat colour");
    let (_, _, outlined_edge, _, _) = shot(PointLook::Outlined);
    assert!(outlined_edge.iter().all(|&v| v < 40), "the rim is black: {outlined_edge:?}");
    let (_, mid, _, upper_left, lower_right) = shot(PointLook::Sphere);
    assert!(upper_left[0] > lower_right[0] + 20, "the ball is lit from the upper left: {upper_left:?} vs {lower_right:?}");
    assert!(mid[0] > 0);
}

#[test]
fn points_in_world_units_keep_their_size_in_the_world_and_shrink_with_distance() {
    let Some((device, queue)) = device() else { return };
    let mut renderer = Renderer::new(&device, &queue);
    renderer.grid.show = false;
    renderer.background = [[0.0; 3]; 2];
    let id = renderer.add(&device, &Geometry::Points(PointCloud { positions: vec![Vec3::ZERO], ..Default::default() }));
    let mut cam = Camera::default();
    cam.fit(&renderer.scene_bounds());
    renderer.object_mut(id).unwrap().style.color = [1.0, 0.5, 0.2, 1.0];
    let width = |renderer: &Renderer, cam: &Camera| {
        let rgba = renderer.render_to_rgba(&device, &queue, cam, [SIZE, SIZE], false);
        let c = SIZE / 2;
        (0..SIZE)
            .filter(|&x| {
                let i = ((c * SIZE + x) * 4) as usize;
                rgba[i..i + 3].iter().any(|&v| v > 0)
            })
            .count() as f32
    };
    // A new point cloud starts in world units, with about the distance between its points.
    let first = renderer.object(id).unwrap().style.clone();
    assert!(first.point_world && first.point_world_size > 0.0);
    // In pixels: as wide as asked, near or far.
    renderer.object_mut(id).unwrap().style.point_world = false;
    renderer.object_mut(id).unwrap().style.point_size = 40.0;
    let (near_px, far_px) = (width(&renderer, &cam), width(&renderer, &Camera { distance: cam.distance * 2.0, ..cam.clone() }));
    assert!((near_px - 40.0).abs() < 3.0 && (far_px - 40.0).abs() < 3.0, "{near_px} {far_px}");
    // In world units: the diameter is a part of what the camera sees, so twice as far is half as wide.
    {
        let o = renderer.object_mut(id).unwrap();
        o.style.point_world = true;
        o.style.point_world_size = cam.distance * 0.25;
    }
    let (near, far) = (width(&renderer, &cam), width(&renderer, &Camera { distance: cam.distance * 2.0, ..cam.clone() }));
    assert!(near > 60.0, "{near}");
    assert!((far * 2.0 - near).abs() < near * 0.08, "half as wide at twice the distance: {near} then {far}");
    // Twice the world size is twice as wide.
    renderer.object_mut(id).unwrap().style.point_world_size *= 0.5;
    let half = width(&renderer, &cam);
    assert!((half * 2.0 - near).abs() < near * 0.08, "{half} vs {near}");
    // Far away it does not vanish: at least about a pixel and a half.
    renderer.object_mut(id).unwrap().style.point_world_size = cam.distance * 1e-5;
    assert!(width(&renderer, &cam) >= 1.0, "tiny points stay visible");
}

#[test]
fn a_point_cloud_starts_with_a_world_size_near_the_spacing_of_its_points_and_a_mesh_does_not() {
    let Some((device, queue)) = device() else { return };
    let mut renderer = Renderer::new(&device, &queue);
    // 10 x 10 x 10 points one unit apart.
    let positions: Vec<Vec3> = (0..1000).map(|i| Vec3::new((i % 10) as f32, (i / 10 % 10) as f32, (i / 100) as f32)).collect();
    let id = renderer.add(&device, &Geometry::Points(PointCloud { positions, ..Default::default() }));
    let s = &renderer.object(id).unwrap().style;
    assert!(s.point_world && (s.point_world_size - 0.9).abs() < 0.2, "{} (the box is 9 wide, with 1000 points)", s.point_world_size);
    let mut tri = kf_core::TriMesh { positions: vec![Vec3::ZERO, Vec3::X, Vec3::Y], indices: vec![0, 1, 2], ..Default::default() };
    tri.compute_normals();
    let m = renderer.add(&device, &Geometry::Mesh(tri));
    assert!(!renderer.object(m).unwrap().style.point_world);
}

#[test]
fn cavity_leaves_points_alone() {
    let Some((device, queue)) = device() else { return };
    let mut renderer = Renderer::new(&device, &queue);
    renderer.grid.show = false;
    // Overlapping discs at different depths: lots of steps in the depth picture, which would show as creases.
    let positions: Vec<Vec3> = (0..400).map(|i| Vec3::new((i % 20) as f32, (i / 20) as f32, ((i * 7) % 5) as f32 * 0.3)).collect();
    let id = renderer.add(&device, &Geometry::Points(PointCloud { positions, ..Default::default() }));
    {
        let o = renderer.object_mut(id).unwrap();
        o.style.point_world = false;
        o.style.point_size = 26.0;
        o.style.color_mode = kf_render::ColorMode::Solid;
        o.style.color = [0.5, 0.6, 0.8, 1.0];
    }
    let mut cam = Camera::default();
    cam.fit(&renderer.scene_bounds());
    let plain = renderer.render_to_rgba(&device, &queue, &cam, [SIZE, SIZE], false);
    renderer.cavity.on = true;
    renderer.cavity.ridge = 1.5;
    renderer.cavity.valley = 1.5;
    let with = renderer.render_to_rgba(&device, &queue, &cam, [SIZE, SIZE], false);
    let worst = plain.iter().zip(&with).map(|(a, b)| (*a as i32 - *b as i32).abs()).max().unwrap();
    assert!(worst <= 3, "points are drawn the same with cavity on (largest difference {worst})");
}

#[test]
fn highlights_can_be_turned_off_and_leave_a_matt_surface() {
    let Some(mut sc) = Scene::new(Geometry::Mesh(grid_mesh())) else { return };
    let (mid, id) = ((SIZE as usize / 2 * SIZE as usize + SIZE as usize / 2) * 4, sc.id);
    let style = &mut sc.renderer.object_mut(id).unwrap().style;
    (style.color_mode, style.color) = (kf_render::ColorMode::Solid, [0.4, 0.4, 0.4, 1.0]);
    // The surface faces the viewer: that is where the shine is.
    let shiny = sc.shot()[mid];
    sc.renderer.highlights = false;
    let matt = sc.shot()[mid];
    assert!(shiny > matt + 20, "shiny {shiny}, matt {matt}");
}

#[test]
fn the_floor_and_the_light_follow_whichever_axis_is_up() {
    let mut mesh = grid_mesh();
    mesh.compute_normals();
    let Some(mut sc) = Scene::new(Geometry::Mesh(mesh)) else { return };
    sc.renderer.grid.show = true;
    let id = sc.id;
    sc.renderer.object_mut(id).unwrap().style.color = [0.5, 0.5, 0.5, 1.0];
    // Turning the world so that Y (or X) is up, and the data with it, is the same picture as before.
    let shot = |sc: &mut Scene, up: usize| {
        sc.cam = Camera { distance: 9.0, yaw: 0.5, pitch: 0.6, up_axis: up, ..Camera::default() };
        sc.shot()
    };
    let z = shot(&mut sc, 2);
    // The mesh lies in the plane z = 0; to be the floor of the picture for another up axis it is turned the same way.
    for (up, turn) in [
        (1, glam::Mat4::from_rotation_x(-std::f32::consts::FRAC_PI_2)),
        (0, glam::Mat4::from_cols_array_2d(&[[0.0, 1.0, 0.0, 0.0], [0.0, 0.0, 1.0, 0.0], [1.0, 0.0, 0.0, 0.0], [0.0, 0.0, 0.0, 1.0]])),
    ] {
        // (The model matrix turns the Z-up world into the Y-up (or X-up) one: Z goes to the up axis.)
        sc.renderer.object_mut(id).unwrap().model = turn;
        let other = shot(&mut sc, up);
        let diff = z.iter().zip(&other).map(|(a, b)| (*a as i32 - *b as i32).unsigned_abs() as u64).sum::<u64>() as f64 / z.len() as f64;
        assert!(diff < 1.0, "up {up}: the picture differs by {diff} per byte");
    }
}

#[test]
fn values_outside_the_range_can_have_their_own_colors() {
    use kf_render::ColorMode;
    let mesh = grid_mesh();
    let values: Vec<f32> = mesh.positions.iter().map(|p| p.x).collect();
    let Some(mut sc) = Scene::new(Geometry::Mesh(mesh)) else { return };
    let (id, q) = (sc.id, &sc.queue);
    assert!(sc.renderer.set_scalar(q, id, "v", &values));
    {
        let o = sc.renderer.object_mut(id).unwrap();
        o.style.color_mode = ColorMode::Scalar;
        // The left and right quarters are outside.
        o.style.scalar_range = [-1.0, 1.0];
    }
    let at = |sc: &Scene, img: &[u8], x: f32| {
        let ndc = sc.cam.project(Vec3::new(x, 0.0, 0.0), 1.0).unwrap();
        let (px, py) = (((ndc.x * 0.5 + 0.5) * SIZE as f32) as usize, ((1.0 - (ndc.y * 0.5 + 0.5)) * SIZE as f32) as usize);
        let o = (py * SIZE as usize + px) * 4;
        [img[o] as i32, img[o + 1] as i32, img[o + 2] as i32]
    };
    let green = |c: [i32; 3]| c[1] > c[0] + 40 && c[1] > c[2] + 40;
    let img = sc.shot();
    let (plain_low, plain_high) = (at(&sc, &img, -1.8), at(&sc, &img, 1.8));
    assert!(!green(plain_low) && !green(plain_high));
    sc.renderer.object_mut(id).unwrap().style.below = Some([0.0, 1.0, 0.0]);
    let img = sc.shot();
    assert!(green(at(&sc, &img, -1.8)), "below the range: {:?}", at(&sc, &img, -1.8));
    assert_eq!(at(&sc, &img, 1.8), plain_high, "above is still the end of the map");
    sc.renderer.object_mut(id).unwrap().style.above = Some([0.0, 1.0, 0.0]);
    let img = sc.shot();
    assert!(green(at(&sc, &img, 1.8)));
}

#[test]
fn a_deleted_colormap_leaves_the_list_and_its_slot_is_used_again() {
    let Some(mut sc) = Scene::new(Geometry::Mesh(grid_mesh())) else { return };
    let lut = |c: u8| vec![[c, c, c]; kf_render::LUT_WIDTH];
    let a = sc.renderer.add_custom_colormap(&sc.queue, "a", "/maps/a.txt", lut(10)).unwrap();
    let b = sc.renderer.add_custom_colormap(&sc.queue, "b", "/maps/b.txt", lut(20)).unwrap();
    assert!(sc.renderer.remove_custom_colormap(a));
    assert!(!sc.renderer.remove_custom_colormap(a), "only once");
    assert!(!sc.renderer.remove_custom_colormap(kf_render::Colormap::Viridis), "a built-in one is not removed here");
    let left: Vec<_> = sc.renderer.custom_colormaps().into_iter().map(|c| c.0).collect();
    assert_eq!(left, vec![b], "the other keeps its place");
    let c = sc.renderer.add_custom_colormap(&sc.queue, "c", "/maps/c.txt", lut(30)).unwrap();
    assert_eq!(c, a, "the free slot is used");
    assert_eq!(sc.renderer.colormap_sample(b, 0.5), [20; 3]);
}
