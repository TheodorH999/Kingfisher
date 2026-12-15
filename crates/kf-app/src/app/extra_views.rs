//! More 3D views of the same scene, each in a window of its own with a camera of its own: to see a dataset from two
//! sides at once. A view is the main view's own code run on another set of view state (its camera, picture and
//! gesture in progress), so it has all the overlays and can pick, probe and drag handles. What is shown (the datasets,
//! the selection, the color bar, axes and rulers) is the same in all of them.
use super::*;

/// What belongs to one view, as against the scene it shows.
pub(crate) struct ViewState {
    viewport: Viewport,
    texture_id: egui::TextureId,
    camera: Camera,
    anim: Option<CameraAnimation>,
    turn: Option<ViewTurn>,
    gizmo_drag: Option<(ModOwner, u64, transform_gizmo::Handle, egui::Pos2)>,
    view_height: f32,
    bar_rect: Option<egui::Rect>,
}

pub(crate) struct ExtraView {
    number: u32,
    state: ViewState,
}

impl App {
    /// Put the state of a view in the place the view code works on, and the state that was there in `state`. Done twice,
    /// it is undone.
    fn swap_view(&mut self, state: &mut ViewState) {
        std::mem::swap(&mut self.viewport, &mut state.viewport);
        std::mem::swap(&mut self.texture_id, &mut state.texture_id);
        std::mem::swap(&mut self.camera, &mut state.camera);
        std::mem::swap(&mut self.anim, &mut state.anim);
        std::mem::swap(&mut self.turn, &mut state.turn);
        std::mem::swap(&mut self.gizmo_drag, &mut state.gizmo_drag);
        std::mem::swap(&mut self.view_height, &mut state.view_height);
        std::mem::swap(&mut self.bar_rect, &mut state.bar_rect);
    }

    /// Open another view, looking from where the main one does.
    pub(crate) fn add_view(&mut self, rs: &eframe::egui_wgpu::RenderState) {
        let viewport = Viewport::new(&rs.device, [400, 300]);
        let texture_id = rs.renderer.write().register_native_texture(&rs.device, viewport.color_view(), eframe::wgpu::FilterMode::Linear);
        self.view_count += 1;
        let state =
            ViewState { viewport, texture_id, camera: self.camera.clone(), anim: None, turn: None, gizmo_drag: None, view_height: 300.0, bar_rect: None };
        self.extra_views.push(ExtraView { number: self.view_count + 1, state });
    }

    /// Show the extra views, each drawn by the code of the main view.
    pub(crate) fn extra_view_windows(&mut self, ctx: &egui::Context, rs: &eframe::egui_wgpu::RenderState) {
        let mut views = std::mem::take(&mut self.extra_views);
        let dt = ctx.input(|i| i.stable_dt);
        let mut closed = vec![];
        for (i, v) in views.iter_mut().enumerate() {
            let mut open = true;
            self.swap_view(&mut v.state);
            self.advance_camera(ctx, dt);
            egui::Window::new(format!("View {}", v.number)).open(&mut open).default_size([480.0, 380.0]).resizable(true).show(ctx, |ui| {
                ui.horizontal(|ui| {
                    // (The main view's state is in `v.state` while this one is swapped in.)
                    if ui.button("Like the main view").on_hover_text("Look from where the main view looks").clicked() {
                        self.camera = v.state.camera.clone();
                        self.anim = None;
                        self.turn = None;
                    }
                    if ui.button("Fit").on_hover_text("Show everything (or double-click the view)").clicked() {
                        let b = self.session.renderer.scene_bounds();
                        self.fit_camera(&b);
                    }
                });
                self.view(ui, rs);
            });
            self.swap_view(&mut v.state);
            if !open {
                closed.push(i);
            }
        }
        for i in closed.into_iter().rev() {
            let gone = views.remove(i);
            rs.renderer.write().free_texture(&gone.state.texture_id);
        }
        self.extra_views = views;
    }
}
