//! Where the panels sit: against the left, right or bottom edge of the window, or floating above the view. A panel is
//! moved by dragging its grip to an edge, or from the menu on the grip's right click.
use super::*;
pub(crate) use persist::{PanelId, PanelSide};

/// Which part of the window a dragged panel would land in.
fn zone(window: egui::Rect, at: egui::Pos2) -> PanelSide {
    if at.x < window.left() + window.width() * 0.2 {
        PanelSide::Left
    } else if at.x > window.right() - window.width() * 0.2 {
        PanelSide::Right
    } else if at.y > window.bottom() - window.height() * 0.25 {
        PanelSide::Bottom
    } else {
        PanelSide::Floating
    }
}

fn zone_rect(window: egui::Rect, side: PanelSide) -> egui::Rect {
    let (w, h) = (window.width(), window.height());
    match side {
        PanelSide::Left => egui::Rect::from_min_size(window.min, egui::vec2(w * 0.2, h)),
        PanelSide::Right => egui::Rect::from_min_size(window.min + egui::vec2(w * 0.8, 0.0), egui::vec2(w * 0.2, h)),
        PanelSide::Bottom => egui::Rect::from_min_max(window.min + egui::vec2(w * 0.2, h * 0.75), window.max - egui::vec2(w * 0.2, 0.0)),
        PanelSide::Floating => egui::Rect::from_min_max(window.min + egui::vec2(w * 0.2, 0.0), window.max - egui::vec2(w * 0.2, h * 0.25)),
    }
}

impl App {
    /// Show one panel where the layout puts it.
    pub(crate) fn panel(&mut self, ui: &mut egui::Ui, id: PanelId, rs: &eframe::egui_wgpu::RenderState) {
        if self.layout.hidden[id.index()] {
            return;
        }
        let side = self.layout.side(id);
        let key = format!("panel {id:?} {side:?}");
        match side {
            PanelSide::Left => {
                egui::Panel::left(key).default_size(280.0).show(ui, |ui| self.panel_contents(ui, id, rs));
            }
            PanelSide::Right => {
                egui::Panel::right(key).default_size(280.0).show(ui, |ui| self.panel_contents(ui, id, rs));
            }
            PanelSide::Bottom => {
                let mut panel = egui::Panel::bottom(key);
                if id == PanelId::Plot {
                    panel = panel.resizable(true).default_size(230.0).min_size(130.0);
                }
                panel.show(ui, |ui| self.panel_contents(ui, id, rs));
            }
            PanelSide::Floating => {
                let ctx = ui.ctx().clone();
                let (w, h) = match id {
                    PanelId::Datasets => (300.0, 480.0),
                    PanelId::Plot => (520.0, 300.0),
                    PanelId::Timeline => (560.0, 90.0),
                };
                let mut window = egui::Window::new(id.title()).title_bar(false).resizable(true).default_size([w, h]).default_pos([60.0, 80.0]);
                if let Some((dropped, at)) = self.panel_drop
                    && dropped == id
                {
                    window = window.current_pos(at);
                    self.panel_drop = None;
                }
                if let Some(shown) = window.show(&ctx, |ui| self.panel_contents(ui, id, rs)) {
                    // Where it is now, to be kept when the program ends.
                    let at = shown.response.rect.min;
                    self.layout.float_at[id.index()] = Some([at.x, at.y]);
                }
            }
        }
    }

    fn panel_contents(&mut self, ui: &mut egui::Ui, id: PanelId, rs: &eframe::egui_wgpu::RenderState) {
        self.panel_grip(ui, id);
        match id {
            PanelId::Datasets => self.side_panel(ui, rs),
            PanelId::Plot => plot_panel(ui, &mut self.session),
            PanelId::Timeline => self.timeline_panel(ui),
        }
    }

    /// The strip at the top of a panel to take it by.
    fn panel_grip(&mut self, ui: &mut egui::Ui, id: PanelId) {
        ui.horizontal(|ui| {
            let (rect, grip) = ui.allocate_exact_size(egui::vec2(18.0, 14.0), egui::Sense::click_and_drag());
            let color = if grip.hovered() || grip.dragged() { ui.visuals().strong_text_color() } else { ui.visuals().weak_text_color() };
            for row in 0..3 {
                for col in 0..2 {
                    let at = rect.center() + egui::vec2(col as f32 * 5.0 - 2.5, row as f32 * 4.0 - 4.0);
                    ui.painter().circle_filled(at, 1.2, color);
                }
            }
            grip.clone()
                .on_hover_cursor(egui::CursorIcon::Grab)
                .on_hover_text("Drag to an edge of the window to dock the panel there, or to the middle to float it. Right-click for a menu.");
            if grip.drag_started() {
                self.panel_drag = Some(id);
            }
            grip.context_menu(|ui| {
                for (side, name) in [
                    (PanelSide::Left, "Dock left"),
                    (PanelSide::Right, "Dock right"),
                    (PanelSide::Bottom, "Dock at the bottom"),
                    (PanelSide::Floating, "Float"),
                ] {
                    if ui.selectable_label(self.layout.side(id) == side, name).clicked() {
                        self.move_panel(id, side, None);
                        ui.close();
                    }
                }
            });
            ui.weak(id.title());
        });
    }

    pub(crate) fn move_panel(&mut self, id: PanelId, side: PanelSide, at: Option<egui::Pos2>) {
        if self.layout.side(id) == side && at.is_none() {
            return;
        }
        self.layout.set(id, side);
        if side == PanelSide::Floating {
            self.panel_drop = at.map(|p| (id, p));
        }
        self.save_settings();
    }

    /// While a panel is dragged: where it would land, and the drop.
    pub(crate) fn panel_drag_overlay(&mut self, ctx: &egui::Context) {
        let Some(id) = self.panel_drag else { return };
        let (pointer, down, escape) = ctx.input(|i| (i.pointer.interact_pos(), i.pointer.primary_down(), i.key_pressed(egui::Key::Escape)));
        if escape {
            self.panel_drag = None;
            return;
        }
        let Some(at) = pointer else { return };
        let window = ctx.content_rect();
        let side = zone(window, at);
        if down {
            ctx.set_cursor_icon(egui::CursorIcon::Grabbing);
            let painter = ctx.layer_painter(egui::LayerId::new(egui::Order::Tooltip, egui::Id::NULL.with("panel drop")));
            let rect = zone_rect(window, side);
            let accent = ctx.global_style().visuals.selection.bg_fill;
            painter.rect_filled(rect, 4.0, accent.gamma_multiply(0.5));
            painter.rect_stroke(rect, 4.0, egui::Stroke::new(2.0, accent), egui::StrokeKind::Inside);
            let text = match side {
                PanelSide::Left => "Dock left",
                PanelSide::Right => "Dock right",
                PanelSide::Bottom => "Dock at the bottom",
                PanelSide::Floating => "Float here",
            };
            painter.text(rect.center(), egui::Align2::CENTER_CENTER, format!("{}: {text}", id.title()), egui::FontId::proportional(15.0), egui::Color32::WHITE);
            ctx.request_repaint();
        } else {
            self.panel_drag = None;
            self.move_panel(id, side, Some(at - egui::vec2(20.0, 10.0)));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_panel_dropped_near_an_edge_docks_there_and_in_the_middle_floats() {
        let window = egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(1000.0, 800.0));
        assert_eq!(zone(window, egui::pos2(50.0, 400.0)), PanelSide::Left);
        assert_eq!(zone(window, egui::pos2(950.0, 100.0)), PanelSide::Right);
        assert_eq!(zone(window, egui::pos2(500.0, 780.0)), PanelSide::Bottom);
        assert_eq!(zone(window, egui::pos2(500.0, 300.0)), PanelSide::Floating);
        // The corner belongs to the side, and every zone's rectangle holds the points that land in it.
        assert_eq!(zone(window, egui::pos2(20.0, 790.0)), PanelSide::Left);
        for (p, side) in
            [((50.0, 400.0), PanelSide::Left), ((950.0, 100.0), PanelSide::Right), ((500.0, 780.0), PanelSide::Bottom), ((500.0, 300.0), PanelSide::Floating)]
        {
            assert!(zone_rect(window, side).contains(egui::pos2(p.0, p.1)));
        }
    }

    #[test]
    fn the_layout_is_kept_between_runs_and_old_settings_files_get_the_default() {
        let mut layout = persist::Layout::default();
        assert_eq!((layout.datasets, layout.plot, layout.timeline), (PanelSide::Left, PanelSide::Bottom, PanelSide::Bottom));
        layout.set(PanelId::Plot, PanelSide::Right);
        layout.set(PanelId::Datasets, PanelSide::Floating);
        let json = serde_json::to_string(&persist::Settings { hidden_colormaps: vec![], layout }).unwrap();
        let back: persist::Settings = serde_json::from_str(&json).unwrap();
        assert_eq!((back.layout.side(PanelId::Plot), back.layout.side(PanelId::Datasets)), (PanelSide::Right, PanelSide::Floating));
        // A settings file from before there was a layout, or with part of one.
        let old: persist::Settings = serde_json::from_str(r#"{"hidden_colormaps":["x"]}"#).unwrap();
        assert_eq!(old.layout, persist::Layout::default());
        layout.hidden[PanelId::Timeline.index()] = true;
        layout.float_at[PanelId::Datasets.index()] = Some([10.0, 20.0]);
        let back: persist::Settings = serde_json::from_str(&serde_json::to_string(&persist::Settings { hidden_colormaps: vec![], layout }).unwrap()).unwrap();
        assert_eq!((back.layout.hidden, back.layout.float_at[0]), ([false, false, true], Some([10.0, 20.0])));
        let part: persist::Settings = serde_json::from_str(r#"{"layout":{"plot":"Left"}}"#).unwrap();
        assert_eq!((part.layout.plot, part.layout.timeline), (PanelSide::Left, PanelSide::Bottom));
    }
}
