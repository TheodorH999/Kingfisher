//! Dev tool: render files to a PNG without a window.
//! Usage: headless <out.png> <file>... [--flat] [--wire|--edges] [--attr NAME] [--cmap NAME] [--psize N]
use eframe::wgpu;
use kf_render::{Camera, Renderer, Viewport};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let out = &args[0];
    let flat = args.iter().any(|a| a == "--flat");
    let files: Vec<&String> = args[1..]
        .iter()
        .filter(|a| {
            !a.starts_with("--")
                && a.parse::<f32>().is_err()
                && !matches!(
                    args[args.iter().position(|x| x == *a).unwrap().saturating_sub(1)].as_str(),
                    "--attr" | "--cmap" | "--angle" | "--coord" | "--clip"
                )
        })
        .collect();

    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
    let adapter = pollster::block_on(instance.request_adapter(&Default::default())).expect("adapter");
    println!("adapter: {:?}", adapter.get_info().name);
    let (device, queue) = pollster::block_on(adapter.request_device(&Default::default())).expect("device");

    let (w, h) = (1024u32, 768u32);
    let vp = Viewport::new(&device, [w, h]);
    let mut renderer = Renderer::new(&device, &queue);
    for f in files {
        let mut g = kf_io::load(std::path::Path::new(f)).expect("load");
        if let kf_core::Geometry::Mesh(m) = &mut g {
            // Does the winding of this mesh point outward? Compare vertex normals (computed from
            // winding) with the direction away from the torus tube centre (only meaningful for the test torus).
            let out: f32 = m
                .positions
                .iter()
                .zip(&m.normals)
                .map(|(p, n)| {
                    let ring = glam::Vec3::new(p.x, p.y, 0.0).normalize_or_zero() * 2.0;
                    n.dot((*p - ring).normalize_or_zero())
                })
                .sum::<f32>()
                / m.positions.len() as f32;
            println!("mean(normal . outward) = {out:+.3}  (+1 = winding points outward)");
            if args.iter().any(|a| a == "--flip") {
                for t in m.indices.as_chunks_mut::<3>().0 {
                    t.swap(1, 2);
                }
                m.compute_normals();
                println!("flipped winding");
            }
        }
        let t = std::time::Instant::now();
        let id = renderer.add(&device, &g);
        renderer.object_mut(id).unwrap().style.face_orientation = args.iter().any(|a| a == "--orient");
        if let Some(o) = renderer.object_mut(id) {
            o.style.flat_shading = flat;
            if args.iter().any(|a| a == "--wire") {
                o.style.representation = kf_render::Representation::Wireframe;
            }
            if let Some(i) = args.iter().position(|a| a == "--coord") {
                o.style.color_mode = kf_render::ColorMode::Coordinate;
                o.style.axis = kf_render::Axis::ALL.into_iter().find(|a| a.name().eq_ignore_ascii_case(&args[i + 1])).expect("axis x|y|z");
                let (b, a) = (o.bounds, o.style.axis as usize);
                o.style.scalar_range = [b.min[a], b.max[a]];
            }
            // --clip X Y Z D: keep the side of the plane normal.p + D >= 0 (any number of times)
            for (i, a) in args.iter().enumerate() {
                if a == "--clip" {
                    let v: Vec<f32> = args[i + 1..i + 5].iter().map(|x| x.parse().unwrap()).collect();
                    let n = glam::Vec3::new(v[0], v[1], v[2]).normalize();
                    o.clip_planes.push([n.x, n.y, n.z, v[3] / glam::Vec3::new(v[0], v[1], v[2]).length()]);
                }
            }
            if args.iter().any(|a| a == "--feature") {
                o.style.representation = kf_render::Representation::FeatureEdges;
            }
            if args.iter().any(|a| a == "--sfeature") {
                o.style.representation = kf_render::Representation::SurfaceFeatureEdges;
            }
            if args.iter().any(|a| a == "--noboundary") {
                o.style.boundary_edges = false;
            }
            if let Some(i) = args.iter().position(|a| a == "--angle") {
                o.style.feature_angle = args[i + 1].parse().unwrap();
            }
            if args.iter().any(|a| a == "--edges") {
                o.style.representation = kf_render::Representation::SurfaceEdges;
            }
            if let Some(i) = args.iter().position(|a| a == "--cmap") {
                o.style.colormap = kf_render::Colormap::ALL.into_iter().find(|c| c.name().eq_ignore_ascii_case(&args[i + 1])).expect("colormap");
            }
            if let Some(i) = args.iter().position(|a| a == "--psize") {
                o.style.point_size = args[i + 1].parse().unwrap();
            }
        }
        if let Some(i) = args.iter().position(|a| a == "--attr") {
            let a = g.attrs().iter().find(|a| a.name == args[i + 1]).unwrap_or_else(|| panic!("no attribute {}", args[i + 1]));
            assert!(renderer.set_scalar(&queue, id, &a.name, &a.values));
            let o = renderer.object_mut(id).unwrap();
            o.style.color_mode = kf_render::ColorMode::Scalar;
            o.style.scalar_range = [a.range.0, a.range.1];
        }
        println!("{f}: uploaded in {:.2?}", t.elapsed());
    }
    let mut cam = Camera::default();
    cam.fit(&renderer.scene_bounds());

    renderer.render(&device, &queue, &vp, &cam); // warm-up
    device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
    let t = std::time::Instant::now();
    for _ in 0..20 {
        renderer.render(&device, &queue, &vp, &cam);
    }
    device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
    println!("steady-state frame: {:.2?}", t.elapsed() / 20);
    let t = std::time::Instant::now();
    renderer.render(&device, &queue, &vp, &cam);
    // Read back.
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
    let slice = buf.slice(..);
    slice.map_async(wgpu::MapMode::Read, |r| r.unwrap());
    device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
    println!("render+readback: {:.2?}", t.elapsed());
    let data = slice.get_mapped_range().expect("map");
    let mut rgba = Vec::with_capacity((w * h * 4) as usize);
    for row in 0..h as usize {
        rgba.extend_from_slice(&data[row * bpr as usize..row * bpr as usize + (w * 4) as usize]);
    }
    let mut enc = png::Encoder::new(std::io::BufWriter::new(std::fs::File::create(out).unwrap()), w, h);
    enc.set_color(png::ColorType::Rgba);
    enc.set_depth(png::BitDepth::Eight);
    enc.write_header().unwrap().write_image_data(&rgba).unwrap();
    // Simple sanity: count non-background pixels.
    let bg = [(0.10f32 * 255.0).round() as u8, (0.12f32 * 255.0).round() as u8, (0.15f32 * 255.0).round() as u8];
    let lit = rgba
        .chunks(4)
        .filter(|p| (p[0] as i32 - bg[0] as i32).abs() > 3 || (p[1] as i32 - bg[1] as i32).abs() > 3 || (p[2] as i32 - bg[2] as i32).abs() > 3)
        .count();
    println!("non-background pixels: {lit} / {}", w * h);
}
