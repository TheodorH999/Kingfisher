//! More 3D views of the same scene, each with a camera of its own, to see a dataset from two sides at once. They sit
//! in tiles that can be dragged by their tabs to split the area of the view, like the split view of ParaView.
//! A view is the main view's own code run on another set of view state (its camera, picture and
//! gesture in progress), so it has all the overlays and can pick, probe and drag handles. What is shown (the datasets,
//! the selection, the color bar, axes and rulers) is the same in all of them.
use super::layout::{add_pane, fits};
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

impl ExtraView {
    pub(crate) fn number(&self) -> u32 {
        self.number
    }

    /// Where the view looks from (while it is not the one being drawn).
    pub(crate) fn camera(&self) -> &Camera {
        &self.state.camera
    }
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

    /// A view with the number `number`, looking through `camera`.
    fn new_view(rs: &eframe::egui_wgpu::RenderState, number: u32, camera: Camera) -> ExtraView {
        let viewport = Viewport::new(&rs.device, [400, 300]);
        let texture_id = rs.renderer.write().register_native_texture(&rs.device, viewport.color_view(), eframe::wgpu::FilterMode::Linear);
        let state = ViewState { viewport, texture_id, camera, anim: None, turn: None, gizmo_drag: None, view_height: 300.0, bar_rect: None };
        ExtraView { number, state }
    }

    /// Open another view, looking from where the main one does, beside the main one.
    pub(crate) fn add_view(&mut self, rs: &eframe::egui_wgpu::RenderState) {
        self.view_count += 1;
        let number = self.view_count + 1;
        self.extra_views.push(Self::new_view(rs, number, self.camera.clone()));
        add_pane(&mut self.views, number);
    }

    /// Take the layout and the views of the settings, if they are of use (the tiles hold what they should).
    pub(crate) fn restore_layout(&mut self, rs: &eframe::egui_wgpu::RenderState, saved: persist::Layout) {
        let numbers: Vec<u32> = saved.views.iter().map(|v| v.number).collect();
        let Some(tree) = saved.tiles.filter(|t| fits(t, &numbers) && numbers.iter().all(|&n| n >= 2)) else { return };
        for v in &saved.views {
            let Some(c) = persist::camera_from_saved(v.camera) else { continue };
            let camera = Camera { ortho: v.ortho, up_axis: (v.up_axis as usize).min(2), ..c };
            self.extra_views.push(Self::new_view(rs, v.number, camera));
        }
        // (A view whose camera was no use is gone from the list: the tiles are then of no use either.)
        if self.extra_views.len() != saved.views.len() {
            for v in std::mem::take(&mut self.extra_views) {
                rs.renderer.write().free_texture(&v.state.texture_id);
            }
            return;
        }
        self.view_count = numbers.iter().copied().max().unwrap_or(1) - 1;
        self.views = tree;
    }

    /// Let go of a view that was closed.
    pub(crate) fn forget_view(&mut self, rs: &eframe::egui_wgpu::RenderState, number: u32) {
        if self.probe_view == number {
            self.probe_view = 1;
        }
        if let Some(i) = self.extra_views.iter().position(|v| v.number == number) {
            let gone = self.extra_views.remove(i);
            rs.renderer.write().free_texture(&gone.state.texture_id);
        }
    }

    /// One tile: the main view as it is, or an extra one put in its place for the while.
    pub(crate) fn view_in_tile(&mut self, ui: &mut egui::Ui, rs: &eframe::egui_wgpu::RenderState, number: u32) {
        self.current_view = number;
        let Some(i) = self.extra_views.iter().position(|v| v.number == number) else {
            self.view(ui, rs);
            return;
        };
        let mut v = self.extra_views.remove(i);
        self.swap_view(&mut v.state);
        let dt = ui.input(|i| i.stable_dt);
        self.advance_camera(ui.ctx(), dt);
        self.view(ui, rs);
        self.swap_view(&mut v.state);
        self.extra_views.insert(i, v);
    }
}
