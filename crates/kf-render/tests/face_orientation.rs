//! A triangle with counter-clockwise winding (seen from +Z) must be green from +Z and red from -Z
//! when the face-orientation overlay is on, and keep its normal color when it is off.
use eframe::wgpu;
use glam::Vec3;
use kf_core::{Geometry, TriMesh};
use kf_render::{Camera, Renderer, Viewport};

fn center_pixel(device: &wgpu::Device, queue: &wgpu::Queue, vp: &Viewport) -> [u8; 3] {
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
    let o = (h / 2 * bpr + w / 2 * 4) as usize;
    [data[o], data[o + 1], data[o + 2]]
}

#[test]
fn front_is_green_back_is_red() {
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
    let Ok(adapter) = pollster::block_on(instance.request_adapter(&Default::default())) else { return };
    let Ok((device, queue)) = pollster::block_on(adapter.request_device(&Default::default())) else { return };

    let mut mesh = TriMesh {
        positions: vec![Vec3::new(-1.0, -1.0, 0.0), Vec3::new(1.0, -1.0, 0.0), Vec3::new(0.0, 1.0, 0.0)],
        normals: vec![],
        indices: vec![0, 1, 2], // counter-clockwise seen from +Z
        attrs: vec![],
        edges: vec![],
        volume: None,
    };
    mesh.compute_normals();
    assert!((mesh.normals[0] - Vec3::Z).length() < 1e-5);

    let vp = Viewport::new(&device, [128, 128]);
    let mut renderer = Renderer::new(&device, &queue);
    renderer.grid.show = false; // the floor is on by default
    let id = renderer.add(&device, &Geometry::Mesh(mesh));
    renderer.object_mut(id).unwrap().style.color = [0.2, 0.3, 0.9, 1.0]; // blue, to tell "overlay off" apart
    let bounds = renderer.scene_bounds();

    let shot = |renderer: &Renderer, dir: Vec3| {
        let mut cam = Camera::default();
        cam.fit(&bounds);
        cam.set_direction(dir);
        renderer.render(&device, &queue, &vp, &cam);
        let px = center_pixel(&device, &queue, &vp);
        let [r, g, b] = px.map(i32::from);
        match (r > g + 40, g > r + 40, b > r + 40 && b > g + 40) {
            (true, _, _) => "red",
            (_, true, _) => "green",
            (_, _, true) => "blue",
            _ => "other",
        }
    };

    renderer.object_mut(id).unwrap().style.face_orientation = false;
    assert_eq!(shot(&renderer, Vec3::Z), "blue", "overlay off keeps the object color");
    assert_eq!(shot(&renderer, -Vec3::Z), "blue");
    renderer.object_mut(id).unwrap().style.face_orientation = true;
    assert_eq!(shot(&renderer, Vec3::Z), "green", "front side");
    assert_eq!(shot(&renderer, -Vec3::Z), "red", "seen from behind");
    // Oblique views too, not just the degenerate straight-on ones.
    assert_eq!(shot(&renderer, Vec3::new(0.3, 0.2, 1.0)), "green");
    assert_eq!(shot(&renderer, Vec3::new(1.0, 0.2, -0.5)), "red");
}
