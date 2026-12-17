//! Tests of the session, with the helpers they share.
use super::*;
use std::time::{Duration, Instant};

mod analysis;
mod arrows;
mod cutting;
mod groups;
mod perf;
mod probing;
mod saved;
mod sequences;
mod volumes;

/// Needs a GPU adapter and `KF_TESTDATA` pointing at the output of
/// `cargo run --release -p kf-io --example gen_testdata -- <dir>`.
fn setup() -> Option<(PathBuf, wgpu::Device, wgpu::Queue)> {
    let dir = PathBuf::from(std::env::var_os("KF_TESTDATA")?);
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
    let adapter = pollster::block_on(instance.request_adapter(&Default::default())).ok()?;
    let (device, queue) = pollster::block_on(adapter.request_device(&Default::default())).ok()?;
    Some((dir, device, queue))
}

fn pump(s: &mut Session, ctx: &egui::Context, dev: &wgpu::Device, q: &wgpu::Queue, dt: f32, done: impl Fn(&Session) -> bool) {
    let start = Instant::now();
    while !done(s) {
        assert!(start.elapsed() < Duration::from_secs(60), "timed out; status: {}", s.status);
        s.update(ctx, dev, q, dt);
        std::thread::sleep(Duration::from_millis(2));
    }
}

/// A GPU device without needing the generated test data.
fn gpu() -> Option<(wgpu::Device, wgpu::Queue)> {
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
    let adapter = pollster::block_on(instance.request_adapter(&Default::default())).ok()?;
    pollster::block_on(adapter.request_device(&Default::default())).ok()
}

/// A calculator modifier on `owner`, set up with `name` and `expr`.
fn add_calculator(s: &mut Session, owner: impl Into<ModOwner>, name: &str, expr: &str) -> u64 {
    let owner = owner.into();
    let m = s.add_modifier(owner, None, NewModifier::Calculator).expect("a calculator can be added");
    let kind = &mut s.modifiers_of_mut(owner).unwrap().iter_mut().find(|x| x.id == m).unwrap().kind;
    *kind = ModifierKind::Calculator(Calculator { name: name.into(), expr: expr.into() });
    m
}

/// Four tiny point clouds with a speed attribute and a vector, in a temp folder.
fn four_clouds(tag: &str) -> (PathBuf, Vec<PathBuf>) {
    let dir = std::env::temp_dir().join(format!("kf-{tag}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let files = (0..4)
        .map(|i| {
            // Different names, not numbered ones: numbered files would be read as one sequence.
            let path = dir.join(format!("{}.ply", ["alpha", "bravo", "charlie", "delta"][i]));
            std::fs::write(&path, format!("ply\nformat ascii 1.0\nelement vertex 2\nproperty float x\nproperty float y\nproperty float z\nproperty float speed\nproperty float vx\nproperty float vy\nproperty float vz\nend_header\n{i} 0 0 1 1 0 0\n{i} 1 0 3 0 1 0\n")).unwrap();
            path
        })
        .collect();
    (dir, files)
}

fn save_png(dev: &wgpu::Device, q: &wgpu::Queue, vp: &kf_render::Viewport, path: &std::path::Path) {
    let [w, h] = vp.size();
    let bpr = (w * 4).next_multiple_of(256);
    let buf = dev.create_buffer(&wgpu::BufferDescriptor {
        label: None,
        size: (bpr * h) as u64,
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let mut enc = dev.create_command_encoder(&Default::default());
    enc.copy_texture_to_buffer(
        wgpu::TexelCopyTextureInfo { texture: vp.color_texture(), mip_level: 0, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },
        wgpu::TexelCopyBufferInfo { buffer: &buf, layout: wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(bpr), rows_per_image: Some(h) } },
        wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
    );
    q.submit([enc.finish()]);
    buf.slice(..).map_async(wgpu::MapMode::Read, |r| r.unwrap());
    dev.poll(wgpu::PollType::wait_indefinitely()).unwrap();
    let data = buf.slice(..).get_mapped_range().unwrap();
    let mut rgba = vec![];
    for row in 0..h as usize {
        rgba.extend_from_slice(&data[row * bpr as usize..][..(w * 4) as usize]);
    }
    let mut enc = png::Encoder::new(std::io::BufWriter::new(std::fs::File::create(path).unwrap()), w, h);
    enc.set_color(png::ColorType::Rgba);
    enc.set_depth(png::BitDepth::Eight);
    enc.write_header().unwrap().write_image_data(&rgba).unwrap();
}
