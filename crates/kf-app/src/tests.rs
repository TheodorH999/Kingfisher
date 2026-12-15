//! Tests of the interface, with the harness they share.
use super::*;
use egui::{Event, Modifiers, PointerButton, Pos2, RawInput, Rect, vec2};

mod list;
mod modifiers;
mod viewport;
mod widgets;
mod windows;

/// `Context::run_ui` for a test: the texture changes of the frame, which no renderer is there to take, are dropped
/// (egui panics when a frame's output is dropped with them).
pub(crate) trait RunUi {
    fn run_ui_clean(&self, input: RawInput, f: impl FnMut(&mut egui::Ui)) -> egui::FullOutput;
}

impl RunUi for egui::Context {
    fn run_ui_clean(&self, input: RawInput, f: impl FnMut(&mut egui::Ui)) -> egui::FullOutput {
        let mut out = self.run_ui(input, f);
        out.textures_delta.clear();
        out
    }
}

fn gpu() -> Option<(eframe::wgpu::Device, eframe::wgpu::Queue)> {
    let instance = eframe::wgpu::Instance::new(eframe::wgpu::InstanceDescriptor::new_without_display_handle());
    let adapter = pollster::block_on(instance.request_adapter(&Default::default())).ok()?;
    pollster::block_on(adapter.request_device(&Default::default())).ok()
}

/// Drives the dataset list with simulated mouse input, one egui frame at a time.
struct Harness {
    ctx: egui::Context,
    device: eframe::wgpu::Device,
    queue: eframe::wgpu::Queue,
    session: Session,
    selected: Option<u64>,
    selected_mod: Option<(ModOwner, u64)>,
    time: f64,
    last: ListActions,
    /// What the last frame drew, tessellated (for the picture test).
    prims: Vec<egui::ClippedPrimitive>,
}

impl Harness {
    /// Two datasets (a, b; files don't need to exist) and two groups (g1, g2).
    fn new() -> Option<(Self, [u64; 2], [u64; 2])> {
        let (device, queue) = gpu()?;
        let ctx = egui::Context::default();
        let mut session = Session::new(&device, &queue);
        session.open(&ctx, vec!["/nonexistent/a.ply".into(), "/nonexistent/b.ply".into()]);
        let ds = [session.datasets[0].id, session.datasets[1].id];
        let gs = [session.new_group(), session.new_group()];
        let mut h = Self { ctx, device, queue, session, selected: None, selected_mod: None, time: 0.0, last: ListActions::default(), prims: vec![] };
        // The files do not exist: wait for the loader to report that, because the row's layout changes
        // when it does (spinner -> warning mark), and tests aim at positions read from the last frame.
        let start = std::time::Instant::now();
        while !h.session.datasets.iter().all(|d| d.load_error.is_some()) {
            assert!(start.elapsed().as_secs() < 10, "the loader never reported the missing files");
            h.frame(vec![]);
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        h.frame(vec![]);
        h.frame(vec![]);
        Some((h, ds, gs))
    }

    /// Real files, loaded; plus `groups` empty groups.
    fn with_files(files: Vec<PathBuf>, groups: usize) -> Option<(Self, Vec<u64>, Vec<u64>)> {
        let (device, queue) = gpu()?;
        let ctx = egui::Context::default();
        let mut session = Session::new(&device, &queue);
        session.open(&ctx, files);
        let mut h = Self { ctx, device, queue, session, selected: None, selected_mod: None, time: 0.0, last: ListActions::default(), prims: vec![] };
        let start = std::time::Instant::now();
        while !h.session.datasets.iter().all(|d| d.object.is_some()) {
            assert!(start.elapsed().as_secs() < 60, "loading timed out");
            h.frame(vec![]);
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        let ds = h.session.datasets.iter().map(|d| d.id).collect();
        let gs = (0..groups).map(|_| h.session.new_group()).collect();
        h.frame(vec![]);
        Some((h, ds, gs))
    }

    fn frame(&mut self, events: Vec<Event>) {
        self.time += 0.016;
        let input = RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(320.0, 600.0))), time: Some(self.time), events, ..Default::default() };
        let mut act = ListActions::default();
        let (session, selected, selected_mod) = (&mut self.session, self.selected, self.selected_mod);
        session.update(&self.ctx, &self.device, &self.queue, 0.0);
        let out = self.ctx.run_ui_clean(input, |ui| dataset_list(ui, session, selected, selected_mod, &mut act));
        self.prims = self.ctx.tessellate(out.shapes, out.pixels_per_point);
        apply_list_actions(&mut self.session, &mut self.selected, &mut self.selected_mod, &act);
        self.last = act;
    }

    fn button(pos: Pos2, pressed: bool) -> Event {
        Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE }
    }

    /// Centre of a dataset's name, the part you grab to drag it.
    fn name(&self, ds: u64) -> Pos2 {
        self.last.name_rects.iter().find(|r| r.0 == ds).expect("name").1.center()
    }

    /// Press at `from`, move to where `to` says (re-evaluated every frame, since the list
    /// reflows while an item is held), release there.
    fn drag(&mut self, from: Pos2, to: impl Fn(&ListActions) -> Pos2) {
        self.frame(vec![Event::PointerMoved(from)]);
        self.frame(vec![Self::button(from, true)]);
        let mut pos = from;
        for step in 1..=6 {
            let goal = to(&self.last);
            pos = from.lerp(goal, step as f32 / 6.0);
            self.frame(vec![Event::PointerMoved(pos)]);
        }
        let goal = to(&self.last);
        self.frame(vec![Event::PointerMoved(goal)]);
        self.frame(vec![Self::button(goal, false)]);
        let _ = pos;
        self.frame(vec![]);
    }

    fn group_of(&self, ds: u64) -> Option<u64> {
        self.session.datasets.iter().find(|d| d.id == ds).unwrap().group
    }
}

/// A spot on a group's header line (not on its checkbox or buttons).
fn header_of(a: &ListActions, g: u64) -> Pos2 {
    let r = a.group_rects.iter().find(|r| r.0 == g).expect("group").1;
    Pos2::new(r.right() - 6.0, r.top() + 4.0)
}

// ---- layout and icons ---------------------------------------------------------------------

/// Fill the triangles of tessellated shapes into an RGBA image, `scale` times enlarged.
/// Glyph triangles (their vertices have differing atlas coordinates) are skipped, so text is
/// left out; only widgets, lines and icons show.
fn rasterize(prims: &[egui::ClippedPrimitive], (w, h): (usize, usize), scale: f32) -> Vec<u8> {
    let mut px = vec![[0.11f32, 0.11, 0.12, 1.0]; w * h];
    for cp in prims {
        let egui::epaint::Primitive::Mesh(mesh) = &cp.primitive else { continue };
        for t in mesh.indices.as_chunks::<3>().0 {
            let v = t.map(|i| mesh.vertices[i as usize]);
            if v[0].uv != v[1].uv || v[1].uv != v[2].uv {
                continue;
            }
            let p = v.map(|v| v.pos * scale);
            let (min, max) = (p[0].min(p[1]).min(p[2]), p[0].max(p[1]).max(p[2]));
            let area = (p[1] - p[0]).x * (p[2] - p[0]).y - (p[2] - p[0]).x * (p[1] - p[0]).y;
            if area.abs() < 1e-6 {
                continue;
            }
            for y in (min.y.floor().max(0.0) as usize)..=(max.y.ceil().min(h as f32 - 1.0) as usize) {
                for x in (min.x.floor().max(0.0) as usize)..=(max.x.ceil().min(w as f32 - 1.0) as usize) {
                    let q = Pos2::new(x as f32 + 0.5, y as f32 + 0.5);
                    let cross = |a: Pos2, b: Pos2| (b.x - a.x) * (q.y - a.y) - (q.x - a.x) * (b.y - a.y);
                    let w1 = cross(p[0], p[2]) / -area;
                    let w2 = cross(p[0], p[1]) / area;
                    let w0 = 1.0 - w1 - w2;
                    if w0 < -1e-4 || w1 < -1e-4 || w2 < -1e-4 {
                        continue;
                    }
                    if !(cp.clip_rect * scale).contains(q) {
                        continue;
                    }
                    let c = |i: usize| v[i].color.to_array().map(|b| b as f32 / 255.0);
                    let src: Vec<f32> = (0..4).map(|k| w0 * c(0)[k] + w1 * c(1)[k] + w2 * c(2)[k]).collect();
                    let dst = &mut px[y * w + x];
                    for k in 0..3 {
                        dst[k] = src[k] + dst[k] * (1.0 - src[3]);
                    }
                }
            }
        }
    }
    px.iter().flat_map(|p| [0, 1, 2].map(|k| (p[k].clamp(0.0, 1.0) * 255.0) as u8).into_iter().chain([255])).collect()
}

fn files(names: &[&str]) -> Option<Vec<PathBuf>> {
    let dir = PathBuf::from(std::env::var_os("KF_TESTDATA")?);
    Some(names.iter().map(|n| dir.join(n)).collect())
}

impl Harness {
    fn click(&mut self, at: Pos2) {
        self.frame(vec![Event::PointerMoved(at)]);
        self.frame(vec![Harness::button(at, true)]);
        self.frame(vec![Harness::button(at, false)]);
        self.frame(vec![]);
    }

    /// The eye of the row at the same height as `y`.
    fn eye_at(&self, y: f32) -> Pos2 {
        self.last.check_rects.iter().find(|r| (r.center().y - y).abs() < 1.0).expect("eye on that row").center()
    }
    fn dataset_eye(&self, ds: u64) -> Pos2 {
        self.eye_at(self.last.name_rects.iter().find(|n| n.0 == ds).unwrap().1.center().y)
    }
    fn group_eye(&self, g: u64) -> Pos2 {
        self.eye_at(self.last.tree_buttons.iter().find(|t| t.0 == g).unwrap().1.center().y)
    }
    fn object(&self, ds: u64) -> &kf_render::SceneObject {
        self.session.renderer.object(self.session.datasets.iter().find(|d| d.id == ds).unwrap().object.unwrap()).unwrap()
    }
}

fn key(key: egui::Key, pressed: bool) -> Event {
    Event::Key { key, physical_key: None, pressed, repeat: false, modifiers: Modifiers::NONE }
}

fn dataset_name(h: &Harness, ds: u64) -> String {
    h.session.datasets.iter().find(|d| d.id == ds).unwrap().name.clone()
}

// ---- modifiers ----------------------------------------------------------------------------

impl Harness {
    fn plane_count(&self, ds: u64) -> usize {
        self.object(ds).clip_planes.len()
    }

    /// Click "+" on a dataset's row and then "Clip" in the menu.
    fn add_clip_plane(&mut self, ds: u64) {
        let plus = self.last.add_buttons.iter().find(|b| b.0 == ds).expect("+ button").1.center();
        self.click(plus);
        let item = self.last.clip_item.expect("the menu lists Clip").center();
        self.click(item);
        self.frame(vec![]);
    }

    fn modifiers(&self, ds: u64) -> Vec<Modifier> {
        self.session.datasets.iter().find(|d| d.id == ds).unwrap().modifiers.clone()
    }
}
