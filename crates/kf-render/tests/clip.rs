//! Clip planes remove everything on their negative side, for surfaces, edges and points alike.
use eframe::wgpu;
use glam::Vec3;
use kf_core::{Geometry, PointCloud, TriMesh};
use kf_render::{Camera, MAX_CLIP_PLANES, Renderer, Representation, Viewport, clip_plane_equation};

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

    fn set_planes(&mut self, planes: Vec<[f32; 4]>) {
        self.renderer.object_mut(self.id).unwrap().clip_planes = planes;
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
const CENTER: Vec3 = Vec3::new(0.0, 0.5, 0.0);

fn keep_x_at_least(x: f32) -> [f32; 4] {
    clip_plane_equation(Vec3::new(x, 0.0, 0.0), Vec3::X, false).unwrap()
}

#[test]
fn plane_equation_keeps_the_side_the_normal_points_to() {
    let p = clip_plane_equation(Vec3::new(2.0, 0.0, 0.0), Vec3::new(3.0, 0.0, 0.0), false).unwrap();
    assert_eq!(p, [1.0, 0.0, 0.0, -2.0], "normal is normalized, d = -n.origin");
    let side = |p: [f32; 4], x: f32| p[0] * x + p[3];
    assert!(side(p, 3.0) > 0.0 && side(p, 1.0) < 0.0);
    let flipped = clip_plane_equation(Vec3::new(2.0, 0.0, 0.0), Vec3::X, true).unwrap();
    assert!(side(flipped, 3.0) < 0.0 && side(flipped, 1.0) > 0.0, "invert keeps the other side");
    assert_eq!(clip_plane_equation(Vec3::ZERO, Vec3::ZERO, false), None, "no direction, no plane");
    assert_eq!(clip_plane_equation(Vec3::ZERO, Vec3::splat(f32::NAN), false), None);
}

#[test]
fn clipping_cuts_a_surface_along_the_plane() {
    let Some(mut sc) = Scene::new(Geometry::Mesh(grid_mesh())) else { return };
    let img = sc.shot();
    assert!(sc.lit_near(&img, LEFT) && sc.lit_near(&img, RIGHT), "unclipped surface covers both sides");

    sc.set_planes(vec![keep_x_at_least(0.0)]);
    let img = sc.shot();
    assert!(!sc.lit_near(&img, LEFT), "left of the plane is cut away");
    assert!(sc.lit_near(&img, RIGHT), "right of the plane stays");

    sc.set_planes(vec![clip_plane_equation(Vec3::ZERO, Vec3::X, true).unwrap()]);
    let img = sc.shot();
    assert!(sc.lit_near(&img, LEFT) && !sc.lit_near(&img, RIGHT), "inverted plane keeps the other side");

    sc.set_planes(vec![]);
    let img = sc.shot();
    assert!(sc.lit_near(&img, LEFT) && sc.lit_near(&img, RIGHT), "removing the plane restores everything");
}

#[test]
fn clipping_also_cuts_wireframe_and_feature_edges() {
    let Some(mut sc) = Scene::new(Geometry::Mesh(grid_mesh())) else { return };
    // Probes sit on the vertical grid lines x = -1 and x = +1.
    for repr in [Representation::Wireframe, Representation::SurfaceEdges] {
        sc.renderer.object_mut(sc.id).unwrap().style.representation = repr;
        sc.set_planes(vec![]);
        let img = sc.shot();
        assert!(sc.lit_near(&img, LEFT) && sc.lit_near(&img, RIGHT), "{repr:?} unclipped");
        sc.set_planes(vec![keep_x_at_least(0.0)]);
        let img = sc.shot();
        if repr == Representation::Wireframe {
            assert!(!sc.lit_near(&img, LEFT), "{repr:?}: edges on the cut side are gone");
            assert!(sc.lit_near(&img, RIGHT), "{repr:?}: edges on the kept side stay");
        } else {
            assert!(!sc.lit_near(&img, LEFT) && sc.lit_near(&img, RIGHT), "{repr:?}: surface and edge overlay are both cut");
        }
    }
}

#[test]
fn clipping_removes_points_on_the_negative_side() {
    let mut positions = vec![];
    for j in -8..=8 {
        for i in -8..=8 {
            positions.push(Vec3::new(i as f32 * 0.25, j as f32 * 0.25, 0.0));
        }
    }
    let Some(mut sc) = Scene::new(Geometry::Points(PointCloud { positions, ..Default::default() })) else { return };
    let style = &mut sc.renderer.object_mut(sc.id).unwrap().style;
    style.point_size = 8.0;
    // Plain white: the default Z colormap has a nearly background-dark end at z = 0.
    (style.color_mode, style.color) = (kf_render::ColorMode::Solid, [1.0, 1.0, 1.0, 1.0]);
    let img = sc.shot();
    assert!(sc.lit_near(&img, LEFT) && sc.lit_near(&img, RIGHT));
    sc.set_planes(vec![keep_x_at_least(0.0)]);
    let img = sc.shot();
    assert!(!sc.lit_near(&img, LEFT), "points left of the plane are gone");
    assert!(sc.lit_near(&img, RIGHT), "points right of it stay");
}

#[test]
fn several_planes_combine_into_a_slab_and_extra_planes_are_ignored() {
    let Some(mut sc) = Scene::new(Geometry::Mesh(grid_mesh())) else { return };
    // Keep -0.5 <= x <= 0.5: x >= -0.5 and x <= 0.5.
    let lo = clip_plane_equation(Vec3::new(-0.5, 0.0, 0.0), Vec3::X, false).unwrap();
    let hi = clip_plane_equation(Vec3::new(0.5, 0.0, 0.0), Vec3::X, true).unwrap();
    sc.set_planes(vec![lo, hi]);
    let img = sc.shot();
    assert!(sc.lit_near(&img, CENTER), "inside the slab");
    assert!(!sc.lit_near(&img, LEFT) && !sc.lit_near(&img, RIGHT), "outside the slab on both sides");

    // More planes than the shader supports: the surplus is dropped instead of breaking anything.
    let harmless = clip_plane_equation(Vec3::new(-100.0, 0.0, 0.0), Vec3::X, false).unwrap(); // keeps everything
    let mut many = vec![harmless; MAX_CLIP_PLANES];
    many.push(keep_x_at_least(100.0)); // would remove everything, but is plane number MAX + 1
    sc.set_planes(many);
    let img = sc.shot();
    assert!(sc.lit_near(&img, LEFT) && sc.lit_near(&img, RIGHT), "planes beyond the limit are ignored");
}

#[test]
fn clipping_by_a_mesh_keeps_what_is_inside_it_or_outside_it() {
    let Some(mut sc) = Scene::new(Geometry::Mesh(grid_mesh())) else { return };
    // A box from x = -1.5 to 0.5 (and wider in y, z than the sheet) as the clip mesh.
    let (lo, hi) = (Vec3::new(-1.5, -1.5, -1.0), Vec3::new(0.5, 1.5, 1.0));
    let corners: Vec<Vec3> =
        (0..8).map(|i| Vec3::new(if i & 1 == 0 { lo.x } else { hi.x }, if i & 2 == 0 { lo.y } else { hi.y }, if i & 4 == 0 { lo.z } else { hi.z })).collect();
    let quads = [[0u32, 1, 3, 2], [4, 6, 7, 5], [0, 2, 6, 4], [1, 5, 7, 3], [0, 4, 5, 1], [2, 3, 7, 6]];
    let tris: Vec<u32> = quads.iter().flat_map(|q| [q[0], q[1], q[2], q[0], q[2], q[3]]).collect();
    let n = kf_render::CLIP_VOLUME_RES;
    let grid = kf_core::inside_grid(&corners, &tris, [n, n, n]).unwrap();
    assert!(sc.renderer.set_clip_volume(&sc.queue, 1, &grid.data), "slot 1 takes the grid");
    assert!(!sc.renderer.set_clip_volume(&sc.queue, kf_render::CLIP_VOLUME_SLOTS, &grid.data), "there is no slot beyond the last");
    let from_world = glam::Mat4::from_scale(Vec3::ONE / (grid.max - grid.min)) * glam::Mat4::from_translation(-grid.min);
    let set = |sc: &mut Scene, keep_inside: bool| {
        sc.renderer.object_mut(sc.id).unwrap().clip_volume = Some(kf_render::ClipVolume { slot: 1, from_world, keep_inside })
    };

    set(&mut sc, true);
    let img = sc.shot();
    assert!(sc.lit_near(&img, LEFT) && sc.lit_near(&img, CENTER - Vec3::X * 0.5), "inside the mesh stays");
    assert!(!sc.lit_near(&img, RIGHT) && !sc.lit_near(&img, Vec3::new(1.8, 0.5, 0.0)), "outside the mesh is cut away");

    set(&mut sc, false);
    let img = sc.shot();
    assert!(!sc.lit_near(&img, LEFT) && sc.lit_near(&img, RIGHT), "flipped: the inside goes");

    // Together with a plane: both have to keep the spot.
    set(&mut sc, true);
    sc.set_planes(vec![keep_x_at_least(-0.5)]);
    let img = sc.shot();
    assert!(!sc.lit_near(&img, LEFT) && sc.lit_near(&img, Vec3::new(0.0, 0.5, 0.0)) && !sc.lit_near(&img, RIGHT));

    sc.renderer.object_mut(sc.id).unwrap().clip_volume = None;
    sc.set_planes(vec![]);
    let img = sc.shot();
    assert!(sc.lit_near(&img, LEFT) && sc.lit_near(&img, RIGHT), "without it everything is back");
}

#[test]
fn without_overlays_the_grid_and_axes_are_left_out() {
    let Some(mut sc) = Scene::new(Geometry::Mesh(grid_mesh())) else { return };
    sc.renderer.object_mut(sc.id).unwrap().style.visible = false; // only the background and the overlays are left
    let plain = sc.shot();
    sc.renderer.grid.show = true;
    sc.renderer.axes = [true, true, true];
    let with = sc.shot();
    assert_ne!(plain, with, "the grid and the axes are drawn");
    sc.renderer.overlays = false;
    let without = sc.shot();
    assert_eq!(plain, without, "overlays off: as if neither was on");
}
