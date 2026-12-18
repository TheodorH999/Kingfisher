//! Opening data, saving and restoring sessions, undo and redo.
use super::*;

impl App {
    /// Take back the last edit.
    pub(crate) fn undo(&mut self) {
        let cur = self.edit_state();
        if let Some(target) = self.history.undo(cur.clone()) {
            let what = self.describe_edit(&target, &cur);
            self.apply_history_step(&target, format!("Undone: {what}"));
        }
    }

    /// Redo what was taken back.
    pub(crate) fn redo(&mut self) {
        let cur = self.edit_state();
        if let Some(target) = self.history.redo(cur.clone()) {
            let what = self.describe_edit(&cur, &target);
            self.apply_history_step(&target, format!("Redone: {what}"));
        }
    }

    /// Go straight to the state at `index` of the history's list.
    pub(crate) fn go_to_step(&mut self, index: usize) {
        let cur = self.edit_state();
        if let Some(target) = self.history.go_to(cur, index) {
            let name = self.step_names().get(index).cloned().unwrap_or_default();
            self.apply_history_step(&target, format!("Went to: {name}"));
        }
    }

    /// A name for every state of the history: the edit that led to it.
    pub(crate) fn step_names(&self) -> Vec<String> {
        let (states, _) = self.history.states();
        std::iter::once("Start".to_string()).chain(states.windows(2).map(|w| self.describe_edit(w[0], w[1]))).collect()
    }

    /// The state that undo and redo work on.
    pub(crate) fn edit_state(&self) -> AppEdit {
        // (A plot whose line is gone is gone with it: removing the line is one step, and undo brings both back.)
        let mut plots: Vec<u32> = self.line_plots.iter().filter(|p| self.session.line_of(p.1.ruler).is_some()).map(|p| p.0).collect();
        plots.sort_unstable();
        AppEdit { session: self.session.edit_state(), plots }
    }

    /// A short name for the edit that turned `before` into `after`.
    pub(crate) fn describe_edit(&self, before: &AppEdit, after: &AppEdit) -> String {
        if before.session != after.session || before.plots == after.plots {
            return self.session.describe_step(&before.session, &after.session);
        }
        let name_of = |n: u32| {
            let plot = self.line_plots.iter().chain(&self.line_graveyard).find(|p| p.0 == n).map(|p| p.1.ruler);
            plot.and_then(|r| self.session.rulers.iter().find(|x| x.id == r)).map_or("a line".to_string(), |r| r.name.clone())
        };
        if let Some(n) = before.plots.iter().find(|n| !after.plots.contains(n)) {
            return format!("Closed the plot over {}", name_of(*n));
        }
        let n = after.plots.iter().find(|n| !before.plots.contains(n)).copied().unwrap_or(0);
        format!("Opened a plot over {}", name_of(n))
    }

    /// Take a plot over a line out of use, keeping it as it is for undo.
    pub(crate) fn bury_line_plot(&mut self, number: u32, plot: crate::line_plot::LinePlot) {
        self.line_graveyard.retain(|g| g.0 != number);
        self.line_graveyard.push((number, plot));
        // (Only the latest few are kept.)
        if self.line_graveyard.len() > 20 {
            self.line_graveyard.remove(0);
        }
    }

    pub(crate) fn apply_history_step(&mut self, target: &AppEdit, status: String) {
        let before: Vec<u64> = self.session.datasets.iter().map(|d| d.id).collect();
        self.session.apply_edit_state(&target.session);
        // The plots over a line: closed again, or brought back as they were when they were closed.
        for n in self.line_plots.iter().map(|p| p.0).filter(|n| !target.plots.contains(n)).collect::<Vec<_>>() {
            if let Some(i) = self.line_plots.iter().position(|p| p.0 == n) {
                let (_, plot) = self.line_plots.remove(i);
                self.bury_line_plot(n, plot);
            }
        }
        for n in &target.plots {
            if !self.line_plots.iter().any(|p| p.0 == *n)
                && let Some(i) = self.line_graveyard.iter().position(|g| g.0 == *n)
            {
                let (_, mut plot) = self.line_graveyard.remove(i);
                // (Sampled again from what is there now.)
                plot.key = None;
                self.line_plots.push((*n, plot));
                self.line_focus = Some(*n);
            }
        }
        // What was put back is the new baseline, not an edit of its own (nor are datasets that were opened again).
        self.session.removed.clear();
        self.history_shape = self.session.shape_key();
        self.history.rebase(self.edit_state());
        if let Some(back) = self.session.datasets.iter().map(|d| d.id).find(|id| !before.contains(id)) {
            self.selected = Some(back);
        }
        if self.selected.is_some_and(|s| !self.session.datasets.iter().any(|d| d.id == s)) {
            self.selected = self.session.datasets.last().map(|d| d.id);
        }
        // Nor may the selected rulers.
        let rulers = &self.session.rulers;
        if self.selected_ruler.is_some_and(|r| !rulers.iter().any(|x| x.id == r)) {
            self.selected_ruler = None;
        }
        // A selected modifier or group may not exist in that state.
        if let Some((owner, m)) = self.selected_mod
            && !self.session.modifiers_of(owner).is_some_and(|ms| ms.iter().any(|x| x.id == m))
        {
            self.selected_mod = None;
        }
        if self.session.selected_group.is_some_and(|g| !self.session.groups.iter().any(|x| x.id == g)) {
            self.session.selected_group = None;
        }
        self.session.status = status;
    }

    /// Open files or folders and remember them in the recent list.
    pub(crate) fn open_paths(&mut self, ctx: &egui::Context, paths: Vec<PathBuf>) {
        recent::push(&mut self.recent, &paths);
        if let Some(p) = recent::path() {
            recent::save(&p, &self.recent).ok();
        }
        // What was just opened is what one wants to look at and set up next.
        if let Some(id) = self.session.open(ctx, paths) {
            self.session.selected_group = None;
            self.selected_ruler = None;
            self.selected = Some(id);
            self.selected_mod = None;
        }
    }

    /// "Open recent" menu: the files and folders opened before.
    pub(crate) fn recent_menu(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let mut open = None;
        let mut clear = false;
        ui.add_enabled_ui(!self.recent.is_empty(), |ui| {
            ui.menu_button("Open recent", |ui| {
                for p in &self.recent {
                    let exists = p.exists();
                    if ui
                        .add_enabled(exists, egui::Button::new(recent::label(p)))
                        .on_hover_text(p.display().to_string())
                        .on_disabled_hover_text("Not found")
                        .clicked()
                    {
                        open = Some(p.clone());
                        ui.close();
                    }
                }
                ui.separator();
                if ui.button("Clear list").clicked() {
                    clear = true;
                    ui.close();
                }
            });
        });
        if clear {
            self.recent.clear();
            if let Some(p) = recent::path() {
                recent::save(&p, &self.recent).ok();
            }
        }
        if let Some(p) = open {
            self.open_paths(ctx, vec![p]);
        }
    }

    /// The whole state worth keeping: what the session holds plus the camera and viewport switches.
    pub(crate) fn snapshot(&self) -> persist::SavedSession {
        let mut s = self.session.capture();
        s.camera = Some(persist::camera_to_saved(&self.camera));
        s.ortho = self.camera.ortho;
        s.up_axis = Some(self.camera.up_axis as u8);
        s.show_axes = self.show_axes;
        s.layout = Some(self.saved_layout());
        s.line_plots = self.line_plots.iter().filter_map(|(n, p)| Some(p.saved(*n, self.session.rulers.iter().position(|r| r.id == p.ruler)?))).collect();
        s.overlay = Some(self.shot.text.clone());
        if let Some(v) = &mut s.view {
            v.stats = self.show_stats;
            v.ruler = self.show_ruler;
            v.outline = self.show_outline;
            v.colorbar = [self.colorbar_at.x, self.colorbar_at.y];
            v.colorbar_size = Some([self.colorbar_size.x, self.colorbar_size.y]);
        }
        s
    }

    /// Write the session file if something changed since the last write. Nothing is written while
    /// nothing is open, so starting the app and quitting never wipes the last real session.
    pub(crate) fn save_session(&mut self) {
        self.last_save = std::time::Instant::now();
        let Some(path) = persist::session_path() else { return };
        let snap = self.snapshot();
        if snap.datasets.is_empty() || self.last_saved.as_ref() == Some(&snap) {
            return;
        }
        match persist::save(&path, &snap) {
            Ok(()) => self.last_saved = Some(snap),
            Err(e) => self.session.status = format!("Could not save the session: {e}"),
        }
    }

    /// Reopen what the last session had open, looking the same.
    pub(crate) fn restore_session(&mut self, ctx: &egui::Context) {
        let Some(path) = persist::session_path() else { return };
        self.restore_from(ctx, &path);
    }

    /// Replace what is open by the session stored in `path`.
    pub(crate) fn restore_from(&mut self, ctx: &egui::Context, path: &std::path::Path) {
        match persist::load(path) {
            Ok(saved) => {
                self.session.restore(ctx, &saved);
                let up_axis = saved.up_axis.map_or(2, |a| a.min(2) as usize);
                self.camera.up_axis = up_axis;
                self.restore_camera = saved.camera.and_then(persist::camera_from_saved).filter(|_| !self.session.datasets.is_empty()).map(|c| Camera {
                    ortho: saved.ortho,
                    up_axis,
                    ..c
                });
                self.show_axes = saved.show_axes;
                self.pending_layout = saved.layout.clone();
                self.line_graveyard.clear();
                self.line_plots = std::mem::take(&mut self.session.restored_line_plots);
                self.line_count = self.line_plots.iter().map(|p| p.0).max().unwrap_or(0).max(self.line_count);
                self.shot.text = saved.overlay.clone().unwrap_or_default();
                self.show_stats = saved.view.as_ref().is_some_and(|v| v.stats);
                self.show_ruler = saved.view.as_ref().is_none_or(|v| v.ruler);
                self.show_outline = saved.view.as_ref().is_none_or(|v| v.outline);
                self.colorbar_at = saved
                    .view
                    .as_ref()
                    .map_or(egui::vec2(0.5, 1.0), |v| egui::vec2(v.colorbar[0], v.colorbar[1]).clamp(egui::Vec2::ZERO, egui::Vec2::splat(1.0)));
                self.colorbar_size = saved.view.as_ref().and_then(|v| v.colorbar_size).map_or(COLORBAR_SIZE, |v| colorbar_size_limit(egui::vec2(v[0], v[1])));
                self.anim = None;
                self.turn = None;
                self.selected = self.session.datasets.last().map(|d| d.id);
                self.selected_mod = None;
                // The restored state is what is on disk now.
                self.last_saved = None;
            }
            Err(e) => self.session.status = format!("Could not restore the session: {e}"),
        }
    }

    /// Write the session to a file of the user's choosing (asking where, unless `again` and one is known).
    pub(crate) fn save_session_as(&mut self, again: bool) {
        let path = match (&self.session_file, again) {
            (Some(p), true) => Some(p.clone()),
            _ => rfd::FileDialog::new().add_filter("Kingfisher session", &["json"]).set_file_name("session.json").save_file(),
        };
        let Some(path) = path else { return };
        match persist::save(&path, &self.snapshot()) {
            Ok(()) => {
                self.session.status = format!("Saved the session to {}", path.display());
                self.session_file = Some(path);
            }
            Err(e) => self.session.status = format!("Could not save the session: {e}"),
        }
    }

    /// Pick a saved session file and open it.
    pub(crate) fn open_session_file(&mut self, ctx: &egui::Context) {
        if let Some(path) = rfd::FileDialog::new().add_filter("Kingfisher session", &["json"]).pick_file() {
            self.restore_from(ctx, &path);
            self.session_file = Some(path);
        }
    }

    /// The Session menu: save and open sessions by name, or go back to the last automatic one.
    /// Choose files to open.
    pub(crate) fn pick_files(&mut self, ctx: &egui::Context) {
        if let Some(paths) = rfd::FileDialog::new().add_filter("Geometry", GEOMETRY_FILES).pick_files() {
            self.open_paths(ctx, paths);
        }
    }

    /// Choose a folder to open.
    pub(crate) fn pick_folder(&mut self, ctx: &egui::Context) {
        if let Some(dir) = rfd::FileDialog::new().pick_folder() {
            self.open_paths(ctx, vec![dir]);
        }
    }

    /// The button at the left of the toolbar: "Open" opens files, and the arrow beside it has the menu of the rest:
    /// folders, the recent ones, and the sessions.
    pub(crate) fn open_split_button(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let radius = ui.visuals().widgets.inactive.corner_radius;
        let spacing = ui.spacing().item_spacing.x;
        ui.spacing_mut().item_spacing.x = 0.0;
        let left = egui::CornerRadius { ne: 0, se: 0, ..radius };
        let right = egui::CornerRadius { nw: 0, sw: 0, ..radius };
        let main = ui.add(egui::Button::new("Open").corner_radius(left)).on_hover_text("Open files");
        if main.clicked() {
            self.pick_files(ctx);
        }
        let arrow_button = egui::Button::new("").corner_radius(right).min_size(egui::vec2(22.0, ui.spacing().interact_size.y));
        let arrow = ui.add(arrow_button).on_hover_text("Open a folder or a recent one, save and open sessions");
        // The menu hangs from the whole button, Open and arrow, with its left edge at the button's.
        {
            use egui::containers::menu::MenuConfig;
            let config = MenuConfig::find(ui);
            let anchor = main.rect.union(arrow.rect);
            egui::Popup::menu(&arrow)
                .anchor(anchor)
                .align(egui::RectAlign::BOTTOM_START)
                .close_behavior(config.close_behavior)
                .style(config.style.clone())
                .info(egui::UiStackInfo::new(egui::UiKind::Menu).with_tag_value(MenuConfig::MENU_CONFIG_TAG, config))
                .show(|ui| self.open_menu_items(ui, ctx));
        }
        paint_chevron(ui.painter(), arrow.rect, ui.style().interact(&arrow).fg_stroke.color, false);
        // A thin divider between the two halves.
        let x = main.rect.right();
        ui.painter().line_segment(
            [egui::pos2(x, main.rect.top() + 5.0), egui::pos2(x, main.rect.bottom() - 5.0)],
            egui::Stroke::new(1.0, ui.visuals().widgets.noninteractive.bg_stroke.color),
        );
        ui.spacing_mut().item_spacing.x = spacing;
    }

    /// What the arrow of the Open button offers, with the shortcuts.
    fn open_menu_items(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        use egui::{Key, KeyboardShortcut, Modifiers};
        let item = |ui: &mut egui::Ui, text: &str, shortcut: Option<KeyboardShortcut>| {
            let mut button = egui::Button::new(text);
            if let Some(s) = shortcut {
                button = button.shortcut_text(ui.ctx().format_shortcut(&s));
            }
            ui.add(button)
        };
        if item(ui, "Open file…", Some(KeyboardShortcut::new(Modifiers::COMMAND, Key::O))).clicked() {
            self.pick_files(ctx);
            ui.close();
        }
        if item(ui, "Open folder…", Some(KeyboardShortcut::new(Modifiers::COMMAND | Modifiers::SHIFT, Key::O))).clicked() {
            self.pick_folder(ctx);
            ui.close();
        }
        self.recent_menu(ui, ctx);
        ui.separator();
        if item(ui, "Save session", Some(KeyboardShortcut::new(Modifiers::COMMAND, Key::S))).on_hover_text("Saves again to the same file").clicked() {
            self.save_session_as(true);
            ui.close();
        }
        if item(ui, "Save session as…", None).clicked() {
            self.save_session_as(false);
            ui.close();
        }
        if item(ui, "Open session…", None).on_hover_text("Replaces what is open (you can also drop a session file on the window)").clicked() {
            self.open_session_file(ctx);
            ui.close();
        }
        let saved = persist::session_path().filter(|p| p.exists());
        let restore = ui.add_enabled(saved.is_some(), egui::Button::new("Restore last session"));
        if restore
            .on_hover_text("Reopen what was open when the app last saved by itself (every 30 s and on quit)")
            .on_disabled_hover_text("No saved session yet")
            .clicked()
        {
            self.restore_session(ctx);
            ui.close();
        }
    }
}
