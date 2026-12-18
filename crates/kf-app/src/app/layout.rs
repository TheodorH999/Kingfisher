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
    /// A plot over a line (by number); there can be several.
    LinePlot(u32),
}

impl Pane {
    fn title(self) -> String {
        match self {
            Pane::View(n) => format!("View {n}"),
            Pane::Datasets => "Datasets".into(),
            Pane::Plot => "Plot over time".into(),
            Pane::Timeline => "Timeline".into(),
            Pane::LinePlot(n) => format!("Plot over line {n}"),
        }
    }

    /// The place of a panel in the list of those the Layout menu can hide.
    pub(crate) fn hide_index(self) -> Option<usize> {
        match self {
            Pane::Datasets => Some(0),
            Pane::Plot => Some(1),
            Pane::Timeline => Some(2),
            Pane::View(_) | Pane::LinePlot(_) => None,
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

/// The heights of the tiles and which of them were shown, as of the last frame.
#[derive(Default)]
struct Sizes {
    height: std::collections::HashMap<TileId, f32>,
    shown: std::collections::HashMap<TileId, bool>,
}

impl Sizes {
    fn of(tree: &Tree<Pane>) -> Self {
        let ids: Vec<TileId> = tree.tiles.iter().map(|(id, _)| *id).collect();
        Sizes {
            height: ids.iter().filter_map(|&id| tree.tiles.rect(id).map(|r| (id, r.height()))).collect(),
            shown: ids.iter().map(|&id| (id, tree.tiles.is_visible_in_layout(id))).collect(),
        }
    }
}

/// How high the plot and the timeline are to be when nothing has sized them yet (points).
const PANEL_HEIGHTS: [(Pane, f32); 2] = [(Pane::Plot, 230.0), (Pane::Timeline, 68.0)];

/// Keep the plot and the timeline at their heights when the other shows or hides: a panel that shows for the first time
/// gets its own height, and the others of its column keep theirs, the rest going to (or coming from) what is not a panel,
/// the views. `before` is how things were before the panels were shown or hidden. Returns whether it is done or of no use.
fn fit_share(tree: &mut Tree<Pane>, before: &Sizes) -> bool {
    // The tile that holds each panel, with its column.
    let mut panels: Vec<(TileId, TileId, f32)> = Vec::new();
    for (pane, px) in PANEL_HEIGHTS {
        let Some(tile) = tree.tiles.find_pane(&pane) else { continue };
        let held = match tree.tiles.parent_of(tile) {
            Some(p) if matches!(tree.tiles.get(p), Some(Tile::Container(Container::Tabs(_)))) => p,
            _ => tile,
        };
        let Some(parent) = tree.tiles.parent_of(held) else { continue };
        if matches!(tree.tiles.get(parent), Some(Tile::Container(Container::Linear(l))) if l.dir == egui_tiles::LinearDir::Vertical) {
            panels.push((held, parent, px));
        }
    }
    let mut columns: Vec<TileId> = Vec::new();
    for p in &panels {
        if !columns.contains(&p.1) {
            columns.push(p.1);
        }
    }
    let mut done = true;
    for column in columns {
        let mine: Vec<(TileId, f32)> = panels.iter().filter(|p| p.1 == column).map(|p| (p.0, p.2)).collect();
        let Some(Tile::Container(Container::Linear(l))) = tree.tiles.get(column) else { continue };
        let shown = |id: TileId| tree.tiles.is_visible_in_layout(id);
        // Something to do when a panel is shown that has no size yet, or one was shown or hidden since the last frame.
        let work = mine.iter().any(|&(id, _)| {
            let unset = !l.shares.iter().any(|(c, _)| *c == id);
            shown(id) != before.shown.get(&id).copied().unwrap_or(false) || (unset && shown(id))
        });
        if !work {
            continue;
        }
        // (Not known yet where the column is on the screen: later.)
        let Some(rect) = tree.tiles.rect(column) else {
            done = false;
            continue;
        };
        let whole = rect.height().max(1.0);
        let visible: Vec<TileId> = l.children.iter().copied().filter(|&c| shown(c)).collect();
        let is_panel = |id: TileId| mine.iter().find(|m| m.0 == id).map(|m| m.1);
        // A panel that was there keeps its height, one that comes gets its own.
        let height = |id: TileId, own: f32| {
            let set = l.shares.iter().any(|(c, _)| *c == id);
            if set && before.shown.get(&id).copied().unwrap_or(false) { before.height.get(&id).copied().unwrap_or(own) } else { own }
        };
        let fixed: f32 = visible.iter().filter_map(|&c| is_panel(c).map(|own| height(c, own))).sum();
        let rest = (whole - fixed).max(whole * 0.3);
        let flexible: f32 = visible.iter().filter(|&&c| is_panel(c).is_none()).map(|&c| l.shares[c]).sum();
        let count = visible.iter().filter(|&&c| is_panel(c).is_none()).count().max(1) as f32;
        let shares: Vec<(TileId, f32)> = visible
            .iter()
            .map(|&c| match is_panel(c) {
                Some(own) => (c, height(c, own)),
                None if flexible > 0.0 => (c, l.shares[c] / flexible * rest),
                None => (c, rest / count),
            })
            .collect();
        if let Some(Tile::Container(Container::Linear(l))) = tree.tiles.get_mut(column) {
            for (id, share) in shares {
                l.shares.set_share(id, share);
            }
        }
    }
    done
}

/// Before the tile of a plot over a line goes: its share of the column goes back to the main view. (The plot took it
/// from there when it came, its row having joined the column; left out, the panels under it would grow to fill it.)
pub(crate) fn give_back_height(tree: &mut Tree<Pane>, plot: TileId) {
    let up = |tree: &Tree<Pane>, id: TileId| match tree.tiles.parent_of(id) {
        Some(p) if matches!(tree.tiles.get(p), Some(Tile::Container(Container::Tabs(_)))) => p,
        _ => id,
    };
    let held = up(tree, plot);
    let Some(column) = tree.tiles.parent_of(held) else { return };
    let Some(main) = tree.tiles.find_pane(&Pane::View(1)) else { return };
    let main = up(tree, main);
    if main == held || tree.tiles.parent_of(main) != Some(column) {
        return;
    }
    if let Some(Tile::Container(Container::Linear(l))) = tree.tiles.get_mut(column) {
        let freed = l.shares[held];
        let now = l.shares[main];
        l.shares.set_share(main, now + freed);
    }
}

/// Put the view `number` beside the main view: the main view's tile (with its tab) becomes a row of it and the new one.
pub(crate) fn add_pane(tree: &mut Tree<Pane>, number: u32) {
    add_beside_main(tree, Pane::View(number), egui_tiles::LinearDir::Horizontal);
}

/// Put a plot over a line under the main view.
pub(crate) fn add_line_plot(tree: &mut Tree<Pane>, number: u32) {
    add_beside_main(tree, Pane::LinePlot(number), egui_tiles::LinearDir::Vertical);
}

fn add_beside_main(tree: &mut Tree<Pane>, new: Pane, dir: egui_tiles::LinearDir) {
    let pane = tree.tiles.insert_pane(new);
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
    let row = match dir {
        egui_tiles::LinearDir::Horizontal => tree.tiles.insert_horizontal_tile(vec![held, pane]),
        egui_tiles::LinearDir::Vertical => tree.tiles.insert_vertical_tile(vec![held, pane]),
    };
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
    // (The plots over a line are not kept with a layout: they are not there when it is back.)
    let mut found: Vec<Pane> =
        tree.tiles.iter().filter_map(|(_, t)| if let Tile::Pane(p) = t { Some(*p) } else { None }).filter(|p| !matches!(p, Pane::LinePlot(_))).collect();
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
            Pane::LinePlot(n) => self.app.line_plot_tile(ui, self.rs, n),
        }
        egui_tiles::UiResponse::None
    }

    fn tab_title_for_pane(&mut self, pane: &Pane) -> egui::WidgetText {
        // (Without the tab bar there is no room for the title, which would be drawn over the tile.)
        if !self.tabs {
            return String::new().into();
        }
        match *pane {
            Pane::LinePlot(n) => self
                .app
                .line_plots
                .iter()
                .find(|p| p.0 == n)
                .and_then(|p| self.app.session.rulers.iter().find(|r| r.id == p.1.ruler))
                .map_or(pane.title(), |r| format!("Plot over {}", r.name))
                .into(),
            _ => pane.title().into(),
        }
    }

    fn is_tab_closable(&self, tiles: &Tiles<Pane>, tile: TileId) -> bool {
        // (Only an extra view or a plot over a line closes; the panels are hidden from the Layout menu, the main view stays.)
        matches!(tiles.get(tile), Some(Tile::Pane(Pane::View(n))) if *n != 1) || matches!(tiles.get(tile), Some(Tile::Pane(Pane::LinePlot(_))))
    }

    fn on_tab_close(&mut self, tiles: &mut Tiles<Pane>, tile: TileId) -> bool {
        match tiles.get(tile) {
            Some(Tile::Pane(Pane::View(n))) => self.app.forget_view(self.rs, *n),
            Some(Tile::Pane(Pane::LinePlot(n))) => self.app.line_close.push(*n),
            _ => {}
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
        self.reconcile_line_plots(&mut tree);
        let before = Sizes::of(&tree);
        for (id, pane) in panels {
            if let Some(i) = pane.hide_index() {
                tree.tiles.set_visible(id, there[i] && !self.layout.hidden[i]);
            }
        }
        fit_share(&mut tree, &before);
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
    fn a_plot_over_a_line_gets_a_tile_in_any_arrangement_and_is_not_part_of_what_a_saved_layout_must_hold() {
        for mut tree in [default_tree(), Tree::new_tabs(tree_id(), vec![Pane::View(1)]), Tree::new_horizontal(tree_id(), vec![Pane::View(1)])] {
            let had_all = fits(&tree, &[]);
            add_line_plot(&mut tree, 1);
            add_line_plot(&mut tree, 2);
            assert!(panes(&tree).contains(&Pane::LinePlot(1)) && panes(&tree).contains(&Pane::LinePlot(2)));
            assert!(tree.tiles.iter().filter(|(_, t)| matches!(t, Tile::Pane(_))).all(|(id, _)| reached(&tree, *id)), "every tile is in the layout");
            assert_eq!(fits(&tree, &[]), had_all, "plots do not change whether a layout fits");
        }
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
        let json = serde_json::to_string(&persist::Settings { hidden_colormaps: vec!["x".into()], layout, ..Default::default() }).unwrap();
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
            let before = Sizes::of(&tree);
            assert!(fit_share(&mut tree, &before));
            frame(&mut tree);
            let timeline = tree.tiles.find_pane(&Pane::Timeline).unwrap();
            let held = tree.tiles.parent_of(timeline).unwrap();
            let h = tree.tiles.rect(held).unwrap().height();
            assert!((55.0..90.0).contains(&h), "{h} points high in a window {height} high");
            // The plot shows and hides again: the timeline stays as high as it was, the view takes the difference.
            let plot = tree.tiles.find_pane(&Pane::Plot).unwrap();
            for show in [true, false] {
                let before = Sizes::of(&tree);
                tree.tiles.set_visible(plot, show);
                fit_share(&mut tree, &before);
                frame(&mut tree);
                frame(&mut tree);
                let now = tree.tiles.rect(held).unwrap().height();
                assert!(
                    (now - h).abs() < 3.0,
                    "{now} points high after the plot was {} (was {h}) in a window {height} high",
                    if show { "shown" } else { "hidden" }
                );
            }
        }
    }

    #[test]
    fn closing_a_plot_over_a_line_leaves_the_timeline_as_high_as_it_was() {
        use crate::tests::RunUi;
        let ctx = egui::Context::default();
        let mut tree = default_tree();
        let plot = tree.tiles.find_pane(&Pane::Plot).unwrap();
        tree.tiles.set_visible(plot, false);
        let frame = |tree: &mut Tree<Pane>| {
            let input = egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1200.0, 900.0))), ..Default::default() };
            ctx.run_ui_clean(input, |ui| tree.ui(&mut Dummy, ui));
        };
        frame(&mut tree);
        frame(&mut tree);
        let before = Sizes::of(&tree);
        fit_share(&mut tree, &before);
        frame(&mut tree);
        let height = |tree: &Tree<Pane>| {
            let timeline = tree.tiles.find_pane(&Pane::Timeline).unwrap();
            tree.tiles.rect(tree.tiles.parent_of(timeline).unwrap()).unwrap().height()
        };
        let h = height(&tree);
        for _ in 0..3 {
            add_line_plot(&mut tree, 1);
            frame(&mut tree);
            frame(&mut tree);
            let id = tree.tiles.find_pane(&Pane::LinePlot(1)).unwrap();
            give_back_height(&mut tree, id);
            tree.remove_recursively(id);
            frame(&mut tree);
            frame(&mut tree);
            let now = height(&tree);
            assert!((now - h).abs() < 3.0, "{now} points high after a plot was closed (was {h})");
        }
    }
}
