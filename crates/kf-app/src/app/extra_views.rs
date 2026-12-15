//! More 3D views of the same scene, each with a camera of its own, to see a dataset from two sides at once. They sit
//! in tiles that can be dragged by their tabs to split the area of the view, like the split view of ParaView.
//! A view is the main view's own code run on another set of view state (its camera, picture and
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

/// A tile of the area of the views: the view with this number (1 is the main one).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct ViewPane(pub u32);

/// Put the view `number` beside the others: in the row of the views, or, if what holds them is a stack of tabs, in a
/// row with that.
fn add_pane(tree: &mut egui_tiles::Tree<ViewPane>, number: u32) {
    let pane = tree.tiles.insert_pane(ViewPane(number));
    match tree.root() {
        Some(root) => {
            if let Some(egui_tiles::Tile::Container(egui_tiles::Container::Linear(l))) = tree.tiles.get_mut(root) {
                l.add_child(pane);
            } else {
                tree.root = Some(tree.tiles.insert_horizontal_tile(vec![root, pane]));
            }
        }
        None => tree.root = Some(pane),
    }
}

/// What `egui_tiles` asks of the program: how to draw a view, and what closing one means.
struct Views<'a> {
    app: &'a mut App,
    rs: &'a eframe::egui_wgpu::RenderState,
}

impl egui_tiles::Behavior<ViewPane> for Views<'_> {
    fn pane_ui(&mut self, ui: &mut egui::Ui, _tile: egui_tiles::TileId, pane: &mut ViewPane) -> egui_tiles::UiResponse {
        self.app.view_in_tile(ui, self.rs, pane.0);
        egui_tiles::UiResponse::None
    }

    fn tab_title_for_pane(&mut self, pane: &ViewPane) -> egui::WidgetText {
        format!("View {}", pane.0).into()
    }

    fn is_tab_closable(&self, tiles: &egui_tiles::Tiles<ViewPane>, tile: egui_tiles::TileId) -> bool {
        // (The main view stays.)
        matches!(tiles.get(tile), Some(egui_tiles::Tile::Pane(p)) if p.0 != 1)
    }

    fn on_tab_close(&mut self, tiles: &mut egui_tiles::Tiles<ViewPane>, tile: egui_tiles::TileId) -> bool {
        if let Some(egui_tiles::Tile::Pane(p)) = tiles.get(tile) {
            self.app.forget_view(self.rs, p.0);
        }
        true
    }

    fn simplification_options(&self) -> egui_tiles::SimplificationOptions {
        // A lone view has no tab bar; with more, each has one to take it by.
        egui_tiles::SimplificationOptions { all_panes_must_have_tabs: !self.app.extra_views.is_empty(), ..Default::default() }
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

    /// Open another view, looking from where the main one does, beside the others.
    pub(crate) fn add_view(&mut self, rs: &eframe::egui_wgpu::RenderState) {
        let viewport = Viewport::new(&rs.device, [400, 300]);
        let texture_id = rs.renderer.write().register_native_texture(&rs.device, viewport.color_view(), eframe::wgpu::FilterMode::Linear);
        self.view_count += 1;
        let number = self.view_count + 1;
        let state =
            ViewState { viewport, texture_id, camera: self.camera.clone(), anim: None, turn: None, gizmo_drag: None, view_height: 300.0, bar_rect: None };
        self.extra_views.push(ExtraView { number, state });
        add_pane(&mut self.views, number);
    }

    /// Let go of a view that was closed.
    fn forget_view(&mut self, rs: &eframe::egui_wgpu::RenderState, number: u32) {
        if let Some(i) = self.extra_views.iter().position(|v| v.number == number) {
            let gone = self.extra_views.remove(i);
            rs.renderer.write().free_texture(&gone.state.texture_id);
        }
    }

    /// The area of the views: the tiles, in the middle of the window.
    pub(crate) fn views_ui(&mut self, ui: &mut egui::Ui, rs: &eframe::egui_wgpu::RenderState) {
        let mut tree = std::mem::replace(&mut self.views, egui_tiles::Tree::empty(egui::Id::NULL.with("views")));
        tree.ui(&mut Views { app: self, rs }, ui);
        self.views = tree;
    }

    /// One tile: the main view as it is, or an extra one put in its place for the while.
    fn view_in_tile(&mut self, ui: &mut egui::Ui, rs: &eframe::egui_wgpu::RenderState, number: u32) {
        let Some(i) = self.extra_views.iter().position(|v| v.number == number) else {
            self.view(ui, rs);
            return;
        };
        let mut v = self.extra_views.remove(i);
        self.swap_view(&mut v.state);
        let dt = ui.input(|i| i.stable_dt);
        self.advance_camera(ui.ctx(), dt);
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
        self.swap_view(&mut v.state);
        self.extra_views.insert(i, v);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn panes(tree: &egui_tiles::Tree<ViewPane>) -> Vec<u32> {
        let mut found: Vec<u32> = tree.tiles.iter().filter_map(|(_, t)| if let egui_tiles::Tile::Pane(p) = t { Some(p.0) } else { None }).collect();
        found.sort();
        found
    }

    /// Whether the tile `id` is reached from the root.
    fn reached(tree: &egui_tiles::Tree<ViewPane>, id: egui_tiles::TileId) -> bool {
        fn walk(tree: &egui_tiles::Tree<ViewPane>, at: egui_tiles::TileId, id: egui_tiles::TileId) -> bool {
            at == id
                || match tree.tiles.get(at) {
                    Some(egui_tiles::Tile::Container(c)) => c.children().any(|&child| walk(tree, child, id)),
                    _ => false,
                }
        }
        tree.root().is_some_and(|r| walk(tree, r, id))
    }

    #[test]
    fn a_new_view_goes_beside_the_others_whatever_holds_them() {
        for mut tree in [
            egui_tiles::Tree::new_horizontal(egui::Id::NULL.with("t"), vec![ViewPane(1)]),
            egui_tiles::Tree::new_tabs(egui::Id::NULL.with("t"), vec![ViewPane(1)]),
        ] {
            add_pane(&mut tree, 2);
            add_pane(&mut tree, 3);
            assert_eq!(panes(&tree), vec![1, 2, 3]);
            assert!(
                tree.tiles.iter().filter(|(_, t)| matches!(t, egui_tiles::Tile::Pane(_))).all(|(id, _)| reached(&tree, *id)),
                "every view is in the layout"
            );
        }
    }
}
