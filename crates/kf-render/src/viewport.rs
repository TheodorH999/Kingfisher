use eframe::wgpu;

pub const COLOR_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;
pub const DEPTH_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Depth32Float;
pub const MSAA_SAMPLES: u32 = 4;
/// Accumulation target of weighted blended transparency (premultiplied colour sum, weight sum).
pub const OIT_ACCUM_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba16Float;
/// Revealage target of weighted blended transparency (product of 1 - opacity).
pub const OIT_REVEAL_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::R8Unorm;

/// Nearest translucent surface per sample, as the reciprocal of its distance (the larger, the nearer).
pub const OIT_FRONT_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::R16Float;

/// Extra multisampled targets for translucent surfaces, made the first time they are needed.
pub(crate) struct OitTargets {
    pub accum: wgpu::TextureView,
    pub reveal: wgpu::TextureView,
    pub front: wgpu::TextureView,
}

/// Offscreen MSAA render target. The resolved color texture can be shown by egui
/// (via `register_native_texture`) or read back for headless rendering.
pub struct Viewport {
    size: [u32; 2],
    pub(crate) msaa_view: wgpu::TextureView,
    resolve_tex: wgpu::Texture,
    resolve_view: wgpu::TextureView,
    pub(crate) depth_view: wgpu::TextureView,
    oit: std::cell::OnceCell<OitTargets>,
    points_depth: std::cell::OnceCell<wgpu::TextureView>,
}

struct Targets {
    msaa: wgpu::TextureView,
    resolve_tex: wgpu::Texture,
    resolve: wgpu::TextureView,
    depth: wgpu::TextureView,
}

fn make_targets(device: &wgpu::Device, size: [u32; 2]) -> Targets {
    let extent = wgpu::Extent3d { width: size[0], height: size[1], depth_or_array_layers: 1 };
    let tex = |label, format, samples, usage| {
        device.create_texture(&wgpu::TextureDescriptor {
            label: Some(label),
            size: extent,
            mip_level_count: 1,
            sample_count: samples,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage,
            view_formats: &[],
        })
    };
    let view = |t: &wgpu::Texture| t.create_view(&Default::default());
    let msaa = tex("viewport msaa", COLOR_FORMAT, MSAA_SAMPLES, wgpu::TextureUsages::RENDER_ATTACHMENT);
    let resolve_tex =
        tex("viewport resolve", COLOR_FORMAT, 1, wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_SRC);
    let depth = tex("viewport depth", DEPTH_FORMAT, MSAA_SAMPLES, wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING);
    Targets { msaa: view(&msaa), resolve: view(&resolve_tex), resolve_tex, depth: view(&depth) }
}

impl Viewport {
    pub fn new(device: &wgpu::Device, size: [u32; 2]) -> Self {
        let size = [size[0].max(1), size[1].max(1)];
        let t = make_targets(device, size);
        Self {
            size,
            msaa_view: t.msaa,
            resolve_tex: t.resolve_tex,
            resolve_view: t.resolve,
            depth_view: t.depth,
            oit: std::cell::OnceCell::new(),
            points_depth: std::cell::OnceCell::new(),
        }
    }

    pub fn size(&self) -> [u32; 2] {
        self.size
    }

    /// The transparency targets, created on first use.
    pub(crate) fn oit(&self, device: &wgpu::Device) -> &OitTargets {
        self.oit.get_or_init(|| {
            let extent = wgpu::Extent3d { width: self.size[0], height: self.size[1], depth_or_array_layers: 1 };
            let view = |label, format| {
                device
                    .create_texture(&wgpu::TextureDescriptor {
                        label: Some(label),
                        size: extent,
                        mip_level_count: 1,
                        sample_count: MSAA_SAMPLES,
                        dimension: wgpu::TextureDimension::D2,
                        format,
                        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
                        view_formats: &[],
                    })
                    .create_view(&Default::default())
            };
            OitTargets { accum: view("oit accum", OIT_ACCUM_FORMAT), reveal: view("oit reveal", OIT_REVEAL_FORMAT), front: view("oit front", OIT_FRONT_FORMAT) }
        })
    }
    /// The depth of the points alone, made the first time it is needed: what the cavity pass looks at to leave points alone.
    pub(crate) fn points_depth(&self, device: &wgpu::Device) -> &wgpu::TextureView {
        self.points_depth.get_or_init(|| {
            device
                .create_texture(&wgpu::TextureDescriptor {
                    label: Some("points depth"),
                    size: wgpu::Extent3d { width: self.size[0], height: self.size[1], depth_or_array_layers: 1 },
                    mip_level_count: 1,
                    sample_count: MSAA_SAMPLES,
                    dimension: wgpu::TextureDimension::D2,
                    format: DEPTH_FORMAT,
                    usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
                    view_formats: &[],
                })
                .create_view(&Default::default())
        })
    }

    /// Resolved (single-sample) color view; re-register with egui after `resize` returns true.
    pub fn color_view(&self) -> &wgpu::TextureView {
        &self.resolve_view
    }
    pub fn color_texture(&self) -> &wgpu::Texture {
        &self.resolve_tex
    }

    /// Recreate targets if the size changed. Returns true when they were recreated.
    pub fn resize(&mut self, device: &wgpu::Device, size: [u32; 2]) -> bool {
        let size = [size[0].max(1), size[1].max(1)];
        if size == self.size {
            return false;
        }
        *self = Self::new(device, size);
        true
    }

    /// Read the resolved colour image back to the CPU as RGBA bytes, rows from the top.
    pub fn read_rgba(&self, device: &wgpu::Device, queue: &wgpu::Queue) -> Vec<u8> {
        let [w, h] = self.size;
        let bpr = (w * 4).next_multiple_of(256);
        let buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("readback"),
            size: (bpr * h) as u64,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut enc = device.create_command_encoder(&Default::default());
        enc.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo { texture: &self.resolve_tex, mip_level: 0, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },
            wgpu::TexelCopyBufferInfo { buffer: &buf, layout: wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(bpr), rows_per_image: Some(h) } },
            wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
        );
        queue.submit([enc.finish()]);
        buf.slice(..).map_async(wgpu::MapMode::Read, |r| r.unwrap());
        device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
        let data = buf.slice(..).get_mapped_range().unwrap();
        let mut out = Vec::with_capacity((w * h * 4) as usize);
        for row in 0..h as usize {
            out.extend_from_slice(&data[row * bpr as usize..][..(w * 4) as usize]);
        }
        out
    }
}
