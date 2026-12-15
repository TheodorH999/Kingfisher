//! How the window is laid out: the 3D views and the panels (datasets, plot over time, timeline) are tiles of one area,
//! which the user arranges by dragging the tabs: to an edge of a tile to split it there, onto a tile to stack with it,
//! and by the gaps to resize. The arrangement is kept in the settings.
use super::*;
use egui_tiles::{Container, Tile, TileId, Tiles, Tree};

/// A tile of the area: a view (number 1 is the main one) or one of the panels.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub(crate) enum Pane {
    View(u32),
    Datasets,
    Plot,
    Timeline,
}

impl Pane {
    fn title(self) -> String {
        match self {
            Pane::View(n) => format!("View {n}"),
            Pane::Datasets => "Datasets".into(),
            Pane::Plot => "Plot over time".into(),
            Pane::Timeline => "Timeline".into(),
        }
    }

    /// The place of a panel in the list of those the Layout menu can hide.
    pub(crate) fn hide_index(self) -> Option<usize> {
        match self {
            Pane::Datasets => Some(0),
            Pane::Plot => Some(1),
            Pane::Timeline => Some(2),
            Pane::View(_) => None,
        }
    }
}

fn tree_id() -> egui::Id {
    egui::Id::NULL.with("tiles")
}

/// The datasets down the left, the main view in the rest, with the plot and the timeline under it.
pub(crate) fn default_tree() -> Tree<Pane> {
    let mut tiles = Tiles::default();
    let (datasets, view, plot, timeline) =
        (tiles.insert_pane(Pane::Datasets), tiles.insert_pane(Pane::View(1)), tiles.insert_pane(Pane::Plot), tiles.insert_pane(Pane::Timeline));
    let column = tiles.insert_vertical_tile(vec![view, plot, timeline]);
    let root = tiles.insert_horizontal_tile(vec![datasets, column]);
    let share = |tiles: &mut Tiles<Pane>, parent: TileId, shares: &[(TileId, f32)]| {
        if let Some(Tile::Container(Container::Linear(l))) = tiles.get_mut(parent) {
            for &(id, s) in shares {
                l.shares.set_share(id, s);
            }
        }
    };
    share(&mut tiles, root, &[(datasets, 0.2), (column, 0.8)]);
    // (The plot and the timeline get their sizes when they first show, see `fit_share`.)
    share(&mut tiles, column, &[(view, 1.0)]);
    Tree::new(tree_id(), root, tiles)
}

/// Give the panels that show for the first time the heights in `wanted` (points), if they sit in a column and nothing
/// has sized them yet. All of a column are sized together, so that each gets its own height whatever the others take.
/// Returns whether it is done or of no use (not whether a size changed).
fn fit_share(tree: &mut Tree<Pane>, wanted: &[(Pane, f32)]) -> bool {
    // The tile that holds each pane that is to be sized, with its column.
    let mut pending: Vec<(TileId, TileId, f32)> = Vec::new();
    let mut done = true;
    for &(pane, px) in wanted {
        let Some(tile) = tree.tiles.find_pane(&pane) else { continue };
        let held = match tree.tiles.parent_of(tile) {
            Some(p) if matches!(tree.tiles.get(p), Some(Tile::Container(Container::Tabs(_)))) => p,
            _ => tile,
        };
        let Some(parent) = tree.tiles.parent_of(held) else { continue };
        let Some(Tile::Container(Container::Linear(l))) = tree.tiles.get(parent) else { continue };
        if l.dir != egui_tiles::LinearDir::Vertical || l.shares.iter().any(|(id, _)| *id == held) {
            continue;
        }
        pending.push((held, parent, px));
    }
    let columns: Vec<TileId> = pending.iter().map(|p| p.1).fold(Vec::new(), |mut v, c| {
        if !v.contains(&c) {
            v.push(c);
        }
        v
    });
    for column in columns {
        // (Not known yet where the column is on the screen: later.)
        let Some(rect) = tree.tiles.rect(column) else {
            done = false;
            continue;
        };
        let mine: Vec<(TileId, f32)> = pending.iter().filter(|p| p.1 == column).map(|p| (p.0, p.2)).collect();
        let Some(Tile::Container(Container::Linear(l))) = tree.tiles.get(column) else { continue };
        let others: f32 = l.children.iter().filter(|&&c| !mine.iter().any(|m| m.0 == c) && tree.tiles.is_visible_in_layout(c)).map(|&c| l.shares[c]).sum();
        // The panels take `fixed` points, the rest (with the shares `others`) is shared by the other tiles.
        let fixed: f32 = mine.iter().map(|m| m.1).sum();
        let free = (rect.height() - fixed).max(rect.height() * 0.3).max(1.0);
        let shares: Vec<(TileId, f32)> = mine.iter().map(|&(id, px)| (id, px / free * others.max(0.01))).collect();
        if let Some(Tile::Container(Container::Linear(l))) = tree.tiles.get_mut(column) {
            for (id, share) in shares {
                l.shares.set_share(id, share);
            }
        }
    }
    done
}

/// Put the view `number` beside the main view: the main view's tile (with its tab) becomes a row of it and the new one.
pub(crate) fn add_pane(tree: &mut Tree<Pane>, number: u32) {
    let pane = tree.tiles.insert_pane(Pane::View(number));
    let Some(main) = tree.tiles.find_pane(&Pane::View(1)) else {
        // (Cannot be, the main view stays; the new one is not lost for it.)
        match tree.root() {
            Some(root) => tree.root = Some(tree.tiles.insert_horizontal_tile(vec![root, pane])),
            None => tree.root = Some(pane),
        }
        return;
    };
    // The tile that holds the main view: its tab stack, if it has one.
    let held = match tree.tiles.parent_of(main) {
        Some(p) if matches!(tree.tiles.get(p), Some(Tile::Container(Container::Tabs(_)))) => p,
        _ => main,
    };
    let parent = tree.tiles.parent_of(held);
    let row = tree.tiles.insert_horizontal_tile(vec![held, pane]);
    match parent {
        Some(p) => {
            if let Some(Tile::Container(c)) = tree.tiles.get_mut(p) {
                if let Container::Linear(l) = c {
                    l.shares.replace_with(held, row);
                }
                let _ = c.replace_child(held, row);
            }
        }
        None => tree.root = Some(row),
    }
}

/// Whether `tree` holds the panels and the views `numbers` (and the main one), each once, and nothing else: only then
/// is a saved layout of use.
pub(crate) fn fits(tree: &Tree<Pane>, numbers: &[u32]) -> bool {
    let mut found: Vec<Pane> = tree.tiles.iter().filter_map(|(_, t)| if let Tile::Pane(p) = t { Some(*p) } else { None }).collect();
    let mut want = vec![Pane::Datasets, Pane::Plot, Pane::Timeline, Pane::View(1)];
    want.extend(numbers.iter().map(|&n| Pane::View(n)));
    let key = |p: &Pane| format!("{p:?}");
    found.sort_by_key(key);
    want.sort_by_key(key);
    found == want && tree.root().is_some()
}

/// What `egui_tiles` asks of the program: how to draw a tile, and what closing one means.
struct Tiled<'a> {
    app: &'a mut App,
    /// Whether the tab bars show: when editing the layout, or for a tile that holds several tiles one at a time.
    tabs: bool,
    rs: &'a eframe::egui_wgpu::RenderState,
}

impl egui_tiles::Behavior<Pane> for Tiled<'_> {
    fn pane_ui(&mut self, ui: &mut egui::Ui, _tile: TileId, pane: &mut Pane) -> egui_tiles::UiResponse {
        match *pane {
            Pane::View(n) => self.app.view_in_tile(ui, self.rs, n),
            Pane::Datasets => self.app.side_panel(ui, self.rs),
            Pane::Plot => plot_panel(ui, &mut self.app.session),
            Pane::Timeline => self.app.timeline_panel(ui),
        }
        egui_tiles::UiResponse::None
    }

    fn tab_title_for_pane(&mut self, pane: &Pane) -> egui::WidgetText {
        // (Without the tab bar there is no room for the title, which would be drawn over the tile.)
        if self.tabs { pane.title().into() } else { String::new().into() }
    }

    fn is_tab_closable(&self, tiles: &Tiles<Pane>, tile: TileId) -> bool {
        // (Only an extra view closes; the panels are hidden from the Layout menu, the main view stays.)
        matches!(tiles.get(tile), Some(Tile::Pane(Pane::View(n))) if *n != 1)
    }

    fn on_tab_close(&mut self, tiles: &mut Tiles<Pane>, tile: TileId) -> bool {
        if let Some(Tile::Pane(Pane::View(n))) = tiles.get(tile) {
            self.app.forget_view(self.rs, *n);
        }
        true
    }

    fn tab_bar_height(&self, _style: &egui::Style) -> f32 {
        if self.tabs { 24.0 } else { 0.0 }
    }

    fn simplification_options(&self) -> egui_tiles::SimplificationOptions {
        // Each tile has a tab bar to take it by.
        egui_tiles::SimplificationOptions { all_panes_must_have_tabs: true, ..Default::default() }
    }
}

impl App {
    /// The area in the middle of the window: the tiles.
    pub(crate) fn tiles_ui(&mut self, ui: &mut egui::Ui, rs: &eframe::egui_wgpu::RenderState) {
        let mut tree = std::mem::replace(&mut self.views, Tree::empty(tree_id()));
        // The plot is there when there is one to show, the timeline when there is a sequence; the user may hide the
        // datasets, the plot and the timeline. (A tile that is out keeps its place for when it is back.)
        let there = [true, self.session.plot.is_some(), self.session.timeline.times.len() > 1];
        let panels: Vec<(TileId, Pane)> = tree.tiles.iter().filter_map(|(id, t)| if let Tile::Pane(p) = t { Some((*id, *p)) } else { None }).collect();
        for (id, pane) in panels {
            if let Some(i) = pane.hide_index() {
                tree.tiles.set_visible(id, there[i] && !self.layout.hidden[i]);
            }
        }
        let wanted: Vec<(Pane, f32)> = [(1, Pane::Plot, 230.0), (2, Pane::Timeline, 68.0)]
            .into_iter()
            .filter(|&(i, ..)| there[i] && !self.layout.hidden[i])
            .map(|(_, p, px)| (p, px))
            .collect();
        fit_share(&mut tree, &wanted);
        let stacked = tree.tiles.iter().any(|(_, t)| matches!(t, Tile::Container(Container::Tabs(tabs)) if tabs.children.len() > 1));
        let tabs = self.edit_layout || stacked;
        tree.ui(&mut Tiled { app: self, tabs, rs }, ui);
        self.views = tree;
    }

    /// Back to the layout the program starts with (the views that are open go beside the main one).
    pub(crate) fn reset_layout(&mut self) {
        let mut tree = default_tree();
        for v in &self.extra_views {
            add_pane(&mut tree, v.number());
        }
        self.views = tree;
        self.layout.hidden = [false; 3];
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn panes(tree: &Tree<Pane>) -> Vec<Pane> {
        let mut found: Vec<Pane> = tree.tiles.iter().filter_map(|(_, t)| if let Tile::Pane(p) = t { Some(*p) } else { None }).collect();
        found.sort_by_key(|p| format!("{p:?}"));
        found
    }

    /// Whether the tile `id` is reached from the root.
    fn reached(tree: &Tree<Pane>, id: TileId) -> bool {
        fn walk(tree: &Tree<Pane>, at: TileId, id: TileId) -> bool {
            at == id
                || match tree.tiles.get(at) {
                    Some(Tile::Container(c)) => c.children().any(|&child| walk(tree, child, id)),
                    _ => false,
                }
        }
        tree.root().is_some_and(|r| walk(tree, r, id))
    }

    #[test]
    fn a_new_view_goes_beside_the_main_view_however_the_tiles_are_arranged() {
        for mut tree in [default_tree(), Tree::new_tabs(tree_id(), vec![Pane::View(1)]), Tree::new_horizontal(tree_id(), vec![Pane::View(1)])] {
            add_pane(&mut tree, 2);
            add_pane(&mut tree, 3);
            assert!(panes(&tree).contains(&Pane::View(2)) && panes(&tree).contains(&Pane::View(3)));
            assert!(tree.tiles.iter().filter(|(_, t)| matches!(t, Tile::Pane(_))).all(|(id, _)| reached(&tree, *id)), "every tile is in the layout");
        }
        // The panels stay where they were in the default one.
        let mut tree = default_tree();
        add_pane(&mut tree, 2);
        assert_eq!(panes(&tree).len(), 5);
    }

    #[test]
    fn the_default_layout_has_every_panel_and_the_main_view_and_a_saved_one_must_fit() {
        let tree = default_tree();
        assert!(fits(&tree, &[]) && !fits(&tree, &[2]));
        let mut two = default_tree();
        add_pane(&mut two, 2);
        assert!(fits(&two, &[2]) && !fits(&two, &[]) && !fits(&two, &[3]));
        assert!(!fits(&Tree::new_tabs(tree_id(), vec![Pane::View(1)]), &[]));
    }

    #[test]
    fn the_arrangement_survives_the_settings_file_and_an_unreadable_one_costs_nothing_else() {
        let mut layout = persist::Layout::default();
        let mut tree = default_tree();
        add_pane(&mut tree, 2);
        layout.tiles = Some(tree);
        layout.hidden[2] = true;
        layout.views = vec![persist::SavedExtraView { number: 2, camera: [1.0, 2.0, 3.0, 4.0, 0.5, 0.25], ortho: true, up_axis: 1 }];
        let json = serde_json::to_string(&persist::Settings { hidden_colormaps: vec!["x".into()], layout }).unwrap();
        let back: persist::Settings = serde_json::from_str(&json).unwrap();
        assert!(back.layout.tiles.as_ref().is_some_and(|t| fits(t, &[2])));
        assert_eq!((back.layout.hidden, back.layout.views[0].up_axis, back.hidden_colormaps.len()), ([false, false, true], 1, 1));
        // From before there were tiles (the old layout of sides), or with tiles that are of no use: the rest is kept.
        let old: persist::Settings = serde_json::from_str(r#"{"hidden_colormaps":["x"],"layout":{"datasets":"Left","plot":"Right"}}"#).unwrap();
        assert!(old.layout.tiles.is_none() && old.hidden_colormaps == ["x"]);
        let broken: persist::Settings = serde_json::from_str(r#"{"hidden_colormaps":["x"],"layout":{"tiles":{"nonsense":1}}}"#).unwrap();
        assert!(broken.layout.tiles.is_none() && broken.hidden_colormaps == ["x"]);
    }

    #[test]
    fn a_session_keeps_its_layout_and_an_older_or_unreadable_one_leaves_the_layout_alone() {
        let mut tree = default_tree();
        add_pane(&mut tree, 2);
        let layout = persist::Layout {
            hidden: [false, true, false],
            tiles: Some(tree),
            views: vec![persist::SavedExtraView { number: 2, camera: [1.0, 2.0, 3.0, 4.0, 0.5, 0.25], ortho: false, up_axis: 2 }],
        };
        let session = persist::SavedSession { version: 1, layout: Some(layout), ..Default::default() };
        let back: persist::SavedSession = serde_json::from_str(&serde_json::to_string(&session).unwrap()).unwrap();
        let back = back.layout.unwrap();
        assert!(back.tiles.as_ref().is_some_and(|t| fits(t, &[2])));
        assert_eq!((back.hidden, back.views.len()), ([false, true, false], 1));
        let mut value = serde_json::to_value(persist::SavedSession::default()).unwrap();
        value.as_object_mut().unwrap().remove("layout");
        assert!(serde_json::from_value::<persist::SavedSession>(value.clone()).unwrap().layout.is_none());
        value["layout"] = serde_json::json!({"tiles": 5, "hidden": "x"});
        assert!(serde_json::from_value::<persist::SavedSession>(value).unwrap().layout.is_none());
    }

    struct Dummy;

    impl egui_tiles::Behavior<Pane> for Dummy {
        fn pane_ui(&mut self, _ui: &mut egui::Ui, _tile: TileId, _pane: &mut Pane) -> egui_tiles::UiResponse {
            egui_tiles::UiResponse::None
        }

        fn tab_title_for_pane(&mut self, pane: &Pane) -> egui::WidgetText {
            pane.title().into()
        }

        fn simplification_options(&self) -> egui_tiles::SimplificationOptions {
            egui_tiles::SimplificationOptions { all_panes_must_have_tabs: true, ..Default::default() }
        }
    }

    #[test]
    fn the_timeline_gets_its_own_height_when_it_first_shows_not_a_share_of_a_tall_window() {
        use crate::tests::RunUi;
        let ctx = egui::Context::default();
        for height in [700.0, 1400.0] {
            let mut tree = default_tree();
            let plot = tree.tiles.find_pane(&Pane::Plot).unwrap();
            tree.tiles.set_visible(plot, false);
            let frame = |tree: &mut Tree<Pane>| {
                let input = egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1200.0, height))), ..Default::default() };
                ctx.run_ui_clean(input, |ui| tree.ui(&mut Dummy, ui));
            };
            frame(&mut tree);
            frame(&mut tree);
            assert!(fit_share(&mut tree, &[(Pane::Timeline, 68.0)]));
            frame(&mut tree);
            let timeline = tree.tiles.find_pane(&Pane::Timeline).unwrap();
            let held = tree.tiles.parent_of(timeline).unwrap();
            let h = tree.tiles.rect(held).unwrap().height();
            assert!((55.0..90.0).contains(&h), "{h} points high in a window {height} high");
        }
    }
}
