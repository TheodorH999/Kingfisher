//! GPU memory accounting: `SceneObject::gpu_bytes` must add up the buffers actually allocated.
use eframe::wgpu;
use glam::Vec3;
use kf_core::{Bounds, FrameData, Geometry, PointCloud, TriMesh};
use kf_render::Renderer;

fn device() -> Option<(wgpu::Device, wgpu::Queue)> {
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
    let adapter = pollster::block_on(instance.request_adapter(&Default::default())).ok()?;
    pollster::block_on(adapter.request_device(&Default::default())).ok()
}

fn frame(n: usize) -> FrameData {
    let positions: Vec<Vec3> = (0..n).map(|i| Vec3::new(i as f32, 0.0, 0.0)).collect();
    let bounds = Bounds::from_points(&positions);
    FrameData { positions, normals: None, attrs: vec![], bounds, mesh: None }
}

#[test]
fn a_mesh_counts_vertices_indices_edges_and_the_scalar_buffer() {
    let Some((device, queue)) = device() else { return };
    let mut mesh = TriMesh { positions: vec![Vec3::ZERO, Vec3::X, Vec3::Y], indices: vec![0, 1, 2], ..Default::default() };
    mesh.compute_normals();
    let mut renderer = Renderer::new(&device, &queue);
    let id = renderer.add(&device, &Geometry::Mesh(mesh));
    // vertices 3 * (3+3) floats = 72, indices 3 * 4 = 12, edges 3 * 16 = 48, scalar and filter 2 * 3 * 4 = 24
    assert_eq!(renderer.object(id).unwrap().gpu_bytes(), 72 + 12 + 48 + 24);
}

#[test]
fn a_point_cloud_counts_positions_colors_and_scalars_and_keeps_its_capacity_when_it_shrinks() {
    let Some((device, queue)) = device() else { return };
    let mut renderer = Renderer::new(&device, &queue);
    let positions: Vec<Vec3> = (0..1000).map(|i| Vec3::new(i as f32, 0.0, 0.0)).collect();
    let id = renderer.add(&device, &Geometry::Points(PointCloud { positions, ..Default::default() }));
    let per_point = 12 + 4 + 4 + 4; // position, rgba color, scalar, filter
    assert_eq!(renderer.object(id).unwrap().gpu_bytes(), 1000 * per_point);

    // A frame with more points makes the buffers grow to fit.
    assert!(renderer.update_frame(&device, &queue, id, &frame(5000)));
    assert_eq!(renderer.object(id).unwrap().gpu_bytes(), 5000 * per_point);

    // A smaller frame draws fewer points but the buffers keep their allocated size.
    assert!(renderer.update_frame(&device, &queue, id, &frame(100)));
    assert_eq!(renderer.object(id).unwrap().gpu_bytes(), 5000 * per_point, "capacity is what is held in GPU memory");
}
