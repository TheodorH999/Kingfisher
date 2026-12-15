//! The 3D view in the middle of the window.
use super::*;

impl App {
    /// The 3D view: the mouse in it, the picture, and what is drawn over that.
    pub(super) fn view(&mut self, ui: &mut egui::Ui, rs: &eframe::egui_wgpu::RenderState) {
        let size = ui.available_size();
        let (rect, resp) = ui.allocate_exact_size(size, egui::Sense::click_and_drag());
        let ppp = ui.pixels_per_point();

        let (widget, gizmo_hover, gizmo_busy) = self.drag_transform_handles(ui, rect, &resp);
        self.navigate(ui, &resp, size, gizmo_busy);
        self.render_view(rs, size, ppp);
        if !gizmo_busy {
            self.pick_clicked(rs, &resp, rect, ppp);
        }
        ui.painter().image(self.texture_id, rect, egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), egui::Color32::WHITE);
        self.draw_found(ui, rs, rect, ppp);
        self.draw_readouts(ui, rect);
        self.drag_clip_handles(ui, rect);
        self.draw_rulers(ui, rect, rs, ppp);
        if let Some((_, _, t)) = &widget {
            transform_gizmo::draw(ui, &self.camera, rect, t, gizmo_hover, self.gizmo_drag.map(|d| d.2));
        }
        self.view_controls(ui, rect, size);
    }

    /// The handles of the selected transform take the pointer before the view does. Returns the transform they
    /// belong to, the handle under the pointer and whether the pointer is theirs.
    fn drag_transform_handles(
        &mut self,
        ui: &mut egui::Ui,
        rect: egui::Rect,
        resp: &egui::Response,
    ) -> (Option<(ModOwner, u64, Transform)>, Option<transform_gizmo::Handle>, bool) {
        let gizmo_was_busy = self.gizmo_drag.is_some();
        let mut gizmo_hover = None;
        let widget = self.selected_mod.and_then(|(owner, m)| self.session.transform_widget(owner, m).map(|t| (owner, m, t)));
        match (&widget, self.gizmo_drag) {
            (Some((owner, m, _)), Some((o, id, handle, prev))) if (*owner, *m) == (o, id) => {
                let (down, now) = ui.input(|i| (i.pointer.primary_down(), i.pointer.latest_pos()));
                match now {
                    Some(now) if down => {
                        self.anim = None;
                        self.turn = None;
                        self.session.edit_transform(o, id, |t| transform_gizmo::drag(handle, t, &self.camera, rect, prev, now));
                        self.gizmo_drag = Some((o, id, handle, now));
                    }
                    _ => self.gizmo_drag = None,
                }
            }
            (Some((owner, m, t)), _) => {
                self.gizmo_drag = None;
                if resp.hovered()
                    && let Some(pos) = ui.input(|i| i.pointer.latest_pos())
                {
                    gizmo_hover = transform_gizmo::hit(&self.camera, rect, t, pos);
                    if let Some(h) = gizmo_hover {
                        ui.ctx().set_cursor_icon(egui::CursorIcon::Grab);
                        if ui.input(|i| i.pointer.primary_pressed()) {
                            self.gizmo_drag = Some((*owner, *m, h, pos));
                        }
                    }
                }
            }
            (None, _) => self.gizmo_drag = None,
        }
        let gizmo_busy = gizmo_was_busy || self.gizmo_drag.is_some();
        (widget, gizmo_hover, gizmo_busy)
    }

    /// Orbit, pan, zoom and fit with the mouse.
    fn navigate(&mut self, ui: &egui::Ui, resp: &egui::Response, size: egui::Vec2, gizmo_busy: bool) {
        let shift = ui.input(|i| i.modifiers.shift);
        let d = resp.drag_delta();
        if d != egui::Vec2::ZERO {
            self.anim = None;
            self.turn = None;
        } // grabbing the view takes over from a running glide
        if gizmo_busy {
            // the handles are being dragged
        } else if resp.dragged_by(egui::PointerButton::Primary) && !shift {
            self.camera.orbit(d.x, d.y);
        } else if resp.dragged_by(egui::PointerButton::Secondary)
            || resp.dragged_by(egui::PointerButton::Middle)
            || (resp.dragged_by(egui::PointerButton::Primary) && shift)
        {
            self.camera.pan(d.x, d.y, size.y);
        }
        if resp.hovered() {
            let (scroll, pinch) = ui.input(|i| (if shift { raw_scroll(i) } else { i.smooth_scroll_delta }, i.zoom_delta()));
            let (zoom, pan) = scroll_action(scroll, shift);
            if zoom != 0.0 || pan != egui::Vec2::ZERO || pinch != 1.0 {
                self.anim = None;
                self.turn = None;
            }
            self.camera.zoom((-zoom * 0.003).exp() / pinch);
            if pan != egui::Vec2::ZERO {
                self.camera.pan(pan.x, pan.y, size.y);
            }
        }
        if resp.double_clicked() {
            let b = self.session.renderer.scene_bounds();
            self.fit_camera(&b);
        }
    }

    /// Draw the scene into the picture of the view.
    fn render_view(&mut self, rs: &eframe::egui_wgpu::RenderState, size: egui::Vec2, ppp: f32) {
        if self.viewport.resize(&rs.device, [(size.x * ppp) as u32, (size.y * ppp) as u32]) {
            rs.renderer.write().update_egui_texture_from_wgpu_texture(
                &rs.device,
                self.viewport.color_view(),
                eframe::wgpu::FilterMode::Linear,
                self.texture_id,
            );
        }
        self.session.renderer.axes = self.show_axes;
        // The selected dataset is outlined, so one can see what is selected among many objects.
        self.session.renderer.outline = self.selected.filter(|_| self.show_outline).map(|id| self.session.outline_objects(id)).unwrap_or_default();
        self.session.renderer.render(&rs.device, &rs.queue, &self.viewport, &self.camera);
    }

    /// A click on an object in the view selects its dataset; a click on nothing clears the selection. A click on
    /// the dataset that is selected already also picks the particle, cell or triangle there.
    fn pick_clicked(&mut self, rs: &eframe::egui_wgpu::RenderState, resp: &egui::Response, rect: egui::Rect, ppp: f32) {
        if resp.clicked_by(egui::PointerButton::Primary)
            && let Some(p) = resp.interact_pointer_pos()
            && let Some(px) = viewport_pixel(p, rect, ppp, self.viewport.size())
        {
            let hit = self.session.renderer.pick(&rs.device, &rs.queue, self.viewport.size(), &self.camera, px, PICK_RADIUS);
            let hit = hit.and_then(|o| self.session.dataset_of_object(o));
            // The first click on a dataset only selects it; what was picked before is let go.
            match hit.filter(|&id| picks_inside(self.selected, id)) {
                Some(id) => {
                    self.probe_view = self.current_view;
                    self.session.probe_at(
                        &rs.device,
                        &rs.queue,
                        id,
                        &self.camera,
                        self.viewport.size(),
                        [(p.x - rect.min.x) * ppp, (p.y - rect.min.y) * ppp],
                        PROBE_SLACK * ppp,
                    );
                }
                None => self.session.probe = None,
            }
            match hit {
                Some(id) => {
                    self.session.selected_group = None;
                    self.selected_ruler = None;
                    self.selected = Some(id);
                    self.selected_mod = None;
                    self.session.reveal_dataset(id);
                }
                None => {
                    self.selected_ruler = None;
                    self.selected = None;
                    self.selected_mod = None;
                }
            }
        }
    }

    /// Mark the outliers and what was picked, with the window about it.
    fn draw_found(&mut self, ui: &mut egui::Ui, rs: &eframe::egui_wgpu::RenderState, rect: egui::Rect, ppp: f32) {
        for info in self.session.outlier_info(None).iter().filter(|i| i.shown) {
            mark_outliers(ui, &self.camera, rect, info);
        }
        if let Some(info) = self.session.probe_info(&rs.device, &rs.queue).filter(|i| i.shown) {
            match (&info.cell, &info.values) {
                (Some(c), Some(v)) => mark_cell(ui, &self.camera, rect, c, v.world),
                (None, Some(v)) => mark_particle(ui, &self.camera, rect, v, ppp),
                _ => {}
            }
            // (The window is in the view where it was picked; the marks are in all.)
            if self.current_view == self.probe_view {
                let (open, plot) = probe_window(ui.ctx(), rect, &info);
                if plot {
                    self.session.open_plot(info.ds, true);
                }
                if !open {
                    self.session.probe = None;
                }
            }
        }
    }

    /// The statistics and the color bar.
    fn draw_readouts(&mut self, ui: &mut egui::Ui, rect: egui::Rect) {
        self.view_height = rect.height();
        draw_axes(ui, rect, &crate::axes::drawing(&self.camera, [rect.width(), rect.height()], &self.session.axes_widgets(), 1.0));
        if self.show_stats {
            let objects = self.session.renderer.objects().iter().filter(|o| o.is_visible());
            let (gpu, count) = objects.fold((0u64, 0usize), |(b, n), o| (b + o.gpu_bytes(), n + 1));
            let shown: usize = self.session.datasets.iter().filter(|d| d.object.is_some()).map(|d| d.shown_count).sum();
            draw_stats(
                ui,
                rect,
                &stats_text(
                    self.frame_ms,
                    gpu,
                    count,
                    shown,
                    self.memory.rss(),
                    self.memory.guard.total,
                    self.session.memory_pressure,
                    &format!("{}{}", self.session.load_stats.lines(self.session.loading_count()), self.session.modifier_stats()),
                ),
                self.session.memory_pressure,
            );
        }
        if self.shot_open {
            draw_overlay(ui, rect, &self.shot.text, &self.shot.text.lines(self.session.timeline.current_time()));
        }
        self.bar_rect = None;
        if let Some(cb) = self.selected.and_then(|id| self.session.colorbar(id)) {
            // While renders are being set up its text is as large as it will be in them.
            let scale = if self.shot_open && self.shot.text.colorbar { self.shot.text.bar_scale(rect.height()) } else { 1.0 };
            draw_colorbar(ui, rect, &cb, &mut self.colorbar_at, &mut self.colorbar_size, scale);
            // (With its resize corner, which sticks out a little.)
            self.bar_rect = Some(colorbar_layout(rect, self.colorbar_at, self.colorbar_size, scale).0.expand(8.0));
        }
    }

    /// The handles of the selected clip or slice, and its plane or box.
    fn drag_clip_handles(&mut self, ui: &mut egui::Ui, rect: egui::Rect) {
        if let Some((owner, mid)) = self.selected_mod
            && let Some((plane, bounds)) = self.session.clip_widget(owner, mid)
        {
            // The arrow tip is a handle: dragging it sweeps the plane along its normal.
            let mut grabbed = false;
            if let ClipShape::Box { center, size } = plane.shape {
                // A box: a dot on each face, dragged to move that face.
                for (axis, positive) in (0..3).flat_map(|k| [(k, true), (k, false)]) {
                    let Some((o, tip, len)) = box_face_handle(&self.camera, rect, center, size, axis, positive) else { continue };
                    let grab = ui.interact(
                        egui::Rect::from_center_size(tip, egui::vec2(20.0, 20.0)),
                        ui.scope_id().with(("box-handle", mid, axis, positive)),
                        egui::Sense::drag(),
                    );
                    grabbed |= grab.hovered() || grab.dragged();
                    if grab.hovered() || grab.dragged() {
                        ui.ctx().set_cursor_icon(egui::CursorIcon::Grab);
                    }
                    if grab.dragged() {
                        self.session.resize_clip_box(owner, mid, axis, positive, sweep_distance(o, tip, len, grab.drag_delta()));
                    }
                }
                if let Some((plane, _)) = self.session.clip_widget(owner, mid) {
                    draw_clip_box(ui, rect, &self.camera, &plane, grabbed);
                }
            } else if matches!(plane.shape, ClipShape::Mesh { .. }) {
                // Nothing to drag: the mesh itself is the clip.
            } else if let Some((o, tip, len)) = clip_handle(&self.camera, rect, &plane, &bounds) {
                let grab =
                    ui.interact(egui::Rect::from_center_size(tip, egui::vec2(24.0, 24.0)), ui.scope_id().with(("clip-handle", mid)), egui::Sense::drag());
                grabbed = grab.hovered() || grab.dragged();
                if grabbed {
                    ui.ctx().set_cursor_icon(egui::CursorIcon::Grab);
                }
                if grab.dragged() {
                    let t = sweep_distance(o, tip, len, grab.drag_delta());
                    let n = plane.normal.try_normalize().unwrap_or(Vec3::X) * if plane.invert { -1.0 } else { 1.0 };
                    self.session.move_clip_plane(owner, mid, n * t);
                }
            }
            if matches!(plane.shape, ClipShape::Plane)
                && let Some((plane, bounds)) = self.session.clip_widget(owner, mid)
            {
                draw_clip_widget(ui, rect, &self.camera, &plane, &bounds, grabbed);
            }
        }
    }

    /// Rulers and protractors: their points can be dragged; the length or angle is written beside them.
    fn draw_rulers(&mut self, ui: &mut egui::Ui, rect: egui::Rect, rs: &eframe::egui_wgpu::RenderState, ppp: f32) {
        let selected_ruler = self.selected_ruler;
        // Ctrl (or Cmd) while an end is dragged: it snaps to the vertex, particle or ruler end nearest to the pointer.
        let snapping = ui.input(|i| (i.modifiers.ctrl || i.modifiers.command) && i.pointer.primary_down());
        let mut snap = None;
        if snapping {
            if let Some(px) = ui.input(|i| i.pointer.latest_pos()).and_then(|p| viewport_pixel(p, rect, ppp, self.viewport.size())) {
                let size = self.viewport.size();
                snap = self.session.snap_point(&rs.device, &rs.queue, &self.camera, size, [px[0] as f32, px[1] as f32], SNAP_RADIUS * ppp, selected_ruler);
            }
        } else {
            self.session.end_snapping();
        }
        let mut grabbed_ruler = None;
        let shown: Vec<bool> = self.session.rulers.iter().map(|r| self.session.ruler_shown(r)).collect();
        for r in self.session.rulers.iter_mut().zip(shown).filter(|(_, s)| *s).map(|(r, _)| r) {
            let label = reading(r);
            if ruler::show(ui, &self.camera, rect, r, selected_ruler == Some(r.id), &label, snapping, snap) {
                grabbed_ruler = Some(r.id);
            }
        }
        if let Some(id) = grabbed_ruler {
            self.session.selected_group = None;
            self.selected_ruler = Some(id);
            self.selected = None;
            self.selected_mod = None;
        }
    }

    /// The bar of view settings, the ruler of orthographic views and the navigation ball.
    fn view_controls(&mut self, ui: &mut egui::Ui, rect: egui::Rect, size: egui::Vec2) {
        let mut open_background = false;
        gizmo::view_bar(
            ui,
            rect,
            gizmo::ViewBar {
                mode: &mut self.session.renderer.view_mode,
                grid: &mut self.session.renderer.grid,
                axes: &mut self.show_axes,
                stats: &mut self.show_stats,
                ruler: &mut self.show_ruler,
                background: &mut open_background,
                cavity: &mut self.session.renderer.cavity,
                object_colors: &mut self.session.renderer.object_colors,
                highlights: &mut self.session.renderer.highlights,
                outline: &mut self.show_outline,
            },
        );
        if open_background {
            self.bg_open = !self.bg_open;
            self.bg_gradient = self.session.renderer.background[0] != self.session.renderer.background[1];
        }
        if self.show_ruler && self.camera.ortho {
            gizmo::ruler(ui, rect, &self.camera);
        }
        let nav = gizmo::navball(ui, rect, &self.camera);
        if nav.orbit != egui::Vec2::ZERO {
            self.anim = None;
            self.turn = None;
            self.camera.orbit(nav.orbit.x, nav.orbit.y);
        }
        if let Some(dir) = nav.look_from {
            self.look_from(dir);
        }
        if nav.pan != egui::Vec2::ZERO {
            self.anim = None;
            self.turn = None;
            self.camera.pan(nav.pan.x, nav.pan.y, size.y);
        }
        if nav.zoom != 0.0 {
            self.anim = None;
            self.turn = None;
            self.camera.zoom((nav.zoom * 0.01).exp());
        }
        if nav.toggle_ortho {
            self.camera.set_ortho(!self.camera.ortho);
        }
        if nav.home {
            self.go_home();
        }
    }
}

/// How near to a vertex the pointer must be for a ruler end to snap to it, in points.
const SNAP_RADIUS: f32 = 16.0;

/// Whether a click on dataset `hit` looks into it, rather than only selecting it.
pub(crate) fn picks_inside(selected: Option<u64>, hit: u64) -> bool {
    selected == Some(hit)
}
