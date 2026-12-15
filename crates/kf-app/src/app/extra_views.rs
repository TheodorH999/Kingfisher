//! More 3D views of the same scene, each in a window of its own with a camera of its own: to see a dataset from two
//! sides at once. They navigate (orbit, pan, zoom) but do not pick, and carry none of the main view's overlays.
use super::*;

pub(crate) struct ExtraView {
    number: u32,
    camera: Camera,
    viewport: Viewport,
    texture: egui::TextureId,
}

impl App {
    /// Open another view, looking from where the main one does.
    pub(crate) fn add_view(&mut self, rs: &eframe::egui_wgpu::RenderState) {
        let viewport = Viewport::new(&rs.device, [400, 300]);
        let texture = rs.renderer.write().register_native_texture(&rs.device, viewport.color_view(), eframe::wgpu::FilterMode::Linear);
        self.view_count += 1;
        self.extra_views.push(ExtraView { number: self.view_count + 1, camera: self.camera.clone(), viewport, texture });
    }

    /// Show the extra views, and draw the scene into each.
    pub(crate) fn extra_view_windows(&mut self, ctx: &egui::Context, rs: &eframe::egui_wgpu::RenderState) {
        let mut views = std::mem::take(&mut self.extra_views);
        let ppp = ctx.pixels_per_point();
        let mut closed = vec![];
        for (i, v) in views.iter_mut().enumerate() {
            let mut open = true;
            egui::Window::new(format!("View {}", v.number)).open(&mut open).default_size([420.0, 340.0]).resizable(true).show(ctx, |ui| {
                ui.horizontal(|ui| {
                    if ui.button("Like the main view").on_hover_text("Look from where the main view looks").clicked() {
                        v.camera = self.camera.clone();
                    }
                    if ui.button("Fit").on_hover_text("Show everything (or double-click the view)").clicked() {
                        v.camera.fit(&self.session.renderer.scene_bounds());
                    }
                    let mut ortho = v.camera.ortho;
                    if ui.checkbox(&mut ortho, "Orthographic").changed() {
                        v.camera.set_ortho(ortho);
                    }
                });
                let size = ui.available_size().max(egui::vec2(80.0, 60.0));
                let (rect, resp) = ui.allocate_exact_size(size, egui::Sense::click_and_drag());
                let shift = ui.input(|i| i.modifiers.shift);
                let d = resp.drag_delta();
                if resp.dragged_by(egui::PointerButton::Primary) && !shift {
                    v.camera.orbit(d.x, d.y);
                } else if resp.dragged_by(egui::PointerButton::Secondary)
                    || resp.dragged_by(egui::PointerButton::Middle)
                    || (resp.dragged_by(egui::PointerButton::Primary) && shift)
                {
                    v.camera.pan(d.x, d.y, size.y);
                }
                if resp.hovered() {
                    let (scroll, pinch) = ui.input(|i| (if shift { raw_scroll(i) } else { i.smooth_scroll_delta }, i.zoom_delta()));
                    let (zoom, pan) = scroll_action(scroll, shift);
                    v.camera.zoom((-zoom * 0.003).exp() / pinch);
                    if pan != egui::Vec2::ZERO {
                        v.camera.pan(pan.x, pan.y, size.y);
                    }
                }
                if resp.double_clicked() {
                    v.camera.fit(&self.session.renderer.scene_bounds());
                }
                if v.viewport.resize(&rs.device, [(size.x * ppp) as u32, (size.y * ppp) as u32]) {
                    rs.renderer.write().update_egui_texture_from_wgpu_texture(&rs.device, v.viewport.color_view(), eframe::wgpu::FilterMode::Linear, v.texture);
                }
                self.session.renderer.render(&rs.device, &rs.queue, &v.viewport, &v.camera);
                ui.painter().image(v.texture, rect, egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), egui::Color32::WHITE);
            });
            if !open {
                closed.push(i);
            }
        }
        for i in closed.into_iter().rev() {
            let gone = views.remove(i);
            rs.renderer.write().free_texture(&gone.texture);
        }
        self.extra_views = views;
    }
}
