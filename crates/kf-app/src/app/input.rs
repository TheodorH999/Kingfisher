//! Dropped files and the keyboard.
use super::*;

impl App {
    /// Files dropped on the window: sessions are restored, the rest is opened.
    pub(super) fn take_dropped_files(&mut self, ctx: &egui::Context) {
        let dropped: Vec<PathBuf> = ctx.input(|i| i.raw.dropped_files.iter().map(|f| f.path().to_path_buf()).collect());
        // A dropped session file replaces what is open; anything else is data to open.
        let (sessions, dropped): (Vec<PathBuf>, Vec<PathBuf>) = dropped.into_iter().partition(|p| persist::is_session_file(p));
        if let Some(p) = sessions.last() {
            self.restore_from(ctx, p);
            self.session_file = Some(p.clone());
        }
        if !dropped.is_empty() {
            self.open_paths(ctx, dropped);
        }
    }

    /// The keyboard shortcuts.
    pub(super) fn keyboard(&mut self, ctx: &egui::Context, rs: &eframe::egui_wgpu::RenderState) {
        if !ctx.text_edit_focused() {
            let cmd_shift = egui::Modifiers::COMMAND | egui::Modifiers::SHIFT;
            if ctx.input_mut(|i| i.consume_key(cmd_shift, egui::Key::Z) || i.consume_key(egui::Modifiers::COMMAND, egui::Key::Y)) {
                self.redo();
            } else if ctx.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, egui::Key::Z)) {
                self.undo();
            }
        }
        // Cmd+Shift+P: the command palette, in the upper middle of the window (also while typing somewhere).
        if ctx.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND | egui::Modifiers::SHIFT, egui::Key::P)) {
            self.command_pick.toggle(ctx);
            if self.command_pick.open {
                let screen = ctx.content_rect();
                self.command_pick.opened_at = Some(egui::pos2(screen.center().x - 170.0, screen.top() + 90.0));
            }
        }
        if ctx.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, egui::Key::S)) {
            self.save_session_as(true);
        }
        if !ctx.text_edit_focused() {
            self.copy_paste_modifier(ctx);
        }
        // Esc undoes what was opened last: a window, or a menu (which closes itself).
        let popup = egui::Popup::is_any_open(ctx);
        let searches = [self.modifier_pick.search, self.add_pick.search, self.command_pick.search];
        let mut windows = [
            self.bg_open,
            self.shot_open,
            self.modifier_pick.open,
            self.add_pick.open,
            self.welcome,
            self.history_open,
            self.keys_open,
            self.command_pick.open,
        ];
        close_last_window(&mut self.window_stack, &mut windows, popup, || {
            (!ctx.text_edit_focused() || searches.iter().any(|s| ctx.memory(|m| m.focused()) == Some(*s)))
                && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape))
        });
        (self.bg_open, self.shot_open, self.modifier_pick.open, self.add_pick.open, self.welcome, self.history_open, self.keys_open, self.command_pick.open) =
            (windows[0], windows[1], windows[2], windows[3], windows[4], windows[5], windows[6], windows[7]);
        // With no window or menu left to close, Esc lets go of the probed particle.
        if self.session.probe.is_some() && !popup && !ctx.text_edit_focused() && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)) {
            self.session.probe = None;
        }
        // M: add a modifier to what is selected. A: add data, a plot over time, a 3D view, a ruler or a protractor.
        // (Only typing in a text field blocks the letter shortcuts: a button or a list row that was clicked keeps the focus.)
        if !ctx.text_edit_focused() {
            if ctx.input(|i| i.key_pressed(egui::Key::M) && !i.modifiers.any()) {
                self.modifier_pick.toggle(ctx);
            }
            if ctx.input(|i| i.key_pressed(egui::Key::A) && !i.modifiers.any()) {
                self.add_pick.toggle(ctx);
            }
            // X or Delete removes the selected ruler (what a dataset or modifier is removed by is handled in the list).
            if let Some(id) = self.selected_ruler
                && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::H))
                && let Some(r) = self.session.rulers.iter_mut().find(|r| r.id == id)
            {
                r.visible = !r.visible;
            }
            if let Some(id) = self.selected_ruler
                && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::X) || i.consume_key(egui::Modifiers::NONE, egui::Key::Delete))
            {
                self.session.remove_ruler(id);
                self.selected_ruler = None;
            }
        }
        if !ctx.egui_wants_keyboard_input() && self.session.timeline.times.len() > 1 {
            let tl = &mut self.session.timeline;
            if ctx.input(|i| i.key_pressed(egui::Key::Space)) {
                tl.playing = !tl.playing;
            }
            // An arrow steps one frame; with Shift it goes to the end of the sequence.
            if ctx.input(|i| i.key_pressed(egui::Key::ArrowRight)) {
                if ctx.input(|i| i.modifiers.shift) {
                    tl.go_last();
                } else {
                    tl.step(1);
                }
            }
            if ctx.input(|i| i.key_pressed(egui::Key::ArrowLeft)) {
                if ctx.input(|i| i.modifiers.shift) {
                    tl.go_first();
                } else {
                    tl.step(-1);
                }
            }
        }
        if !ctx.text_edit_focused() && ctx.input(|i| i.key_pressed(egui::Key::Num5)) {
            self.camera.set_ortho(!self.camera.ortho);
        }
        // R: bring everything up to date with the disk.
        if !ctx.text_edit_focused() && !popup && ctx.input(|i| i.key_pressed(egui::Key::R) && !i.modifiers.any()) {
            self.session.reload_all(ctx);
        }
        // 1, 2, 3: look along Z, Y or X; pressed again, from the other side (as the navigation ball does).
        if !ctx.text_edit_focused() {
            for (key, axis) in [(egui::Key::Num1, Vec3::Z), (egui::Key::Num2, Vec3::Y), (egui::Key::Num3, Vec3::X)] {
                if ctx.input(|i| i.key_pressed(key) && !i.modifiers.any()) {
                    self.look_from(axis);
                }
            }
        }
        // ".": glide to what is picked or selected, which the view then turns around.
        if !ctx.text_edit_focused() && ctx.input(|i| i.key_pressed(egui::Key::Period) && !i.modifiers.any()) {
            self.focus_selection(rs);
        }
        // Up and down walk through the list. (Not while a menu or a window that is steered by keys is open.)
        if !ctx.text_edit_focused() && !popup && !self.modifier_pick.open && !self.add_pick.open && !self.command_pick.open {
            let (up, down) =
                ctx.input_mut(|i| (i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowUp), i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowDown)));
            if up || down {
                // Otherwise the interface would also move its keyboard focus from button to button.
                ctx.memory_mut(|m| {
                    if let Some(id) = m.focused() {
                        m.surrender_focus(id);
                    }
                });
                self.step_selection(down);
            }
        }
        // "?" or F1: the overview of the shortcuts.
        if !ctx.text_edit_focused() && ctx.input(|i| i.key_pressed(egui::Key::Questionmark) || i.key_pressed(egui::Key::F1)) {
            self.keys_open = !self.keys_open;
        }
    }

    /// Select the row of the list below the selected one, or the one above.
    fn step_selection(&mut self, down: bool) {
        let current = self
            .selected_ruler
            .map(ListRow::Ruler)
            .or(self.session.selected_group.map(ListRow::Group))
            .or(self.selected_mod.map(|(owner, m)| ListRow::Modifier(owner, m)))
            .or(self.selected.map(ListRow::Dataset));
        let Some(row) = next_row(&self.list_order, current, down) else { return };
        let mut act = ListActions::default();
        self.selected_ruler = None;
        match row {
            ListRow::Dataset(id) => act.select = Some(id),
            ListRow::Group(id) => act.select_group = Some(id),
            ListRow::Modifier(owner, m) => act.select_modifier = Some((owner, m)),
            ListRow::Ruler(id) => {
                self.session.selected_group = None;
                (self.selected_ruler, self.selected, self.selected_mod) = (Some(id), None, None);
            }
        }
        apply_list_actions(&mut self.session, &mut self.selected, &mut self.selected_mod, &act);
    }

    /// Look at the particle or cell picked in the selected dataset, or else at all of what is selected.
    pub(crate) fn focus_selection(&mut self, rs: &eframe::egui_wgpu::RenderState) {
        let picked_here = self
            .session
            .probe
            .as_ref()
            .is_some_and(|p| self.selected.is_none_or(|s| s == p.ds) && self.session.selected_group.is_none() && self.selected_ruler.is_none());
        let picked = if picked_here { self.session.probe_focus(&rs.device, &rs.queue) } else { None };
        if let Some(b) = picked.or_else(|| self.session.selection_bounds(self.selected, self.selected_mod, self.selected_ruler)) {
            self.focus_camera(&b);
        }
    }

    /// Copy and paste of the selected modifier. (The system hands these over as events of their own, not as keys.)
    fn copy_paste_modifier(&mut self, ctx: &egui::Context) {
        let (copy, paste) =
            ctx.input(|i| (i.events.iter().any(|e| matches!(e, egui::Event::Copy)), i.events.iter().any(|e| matches!(e, egui::Event::Paste(_)))));
        if copy
            && let Some((owner, m)) = self.selected_mod
            && self.session.selected_group.is_none_or(|g| owner == ModOwner::Group(g))
            && self.session.copy_modifier(owner, m)
        {
            // A paste is only reported while the system clipboard holds some text.
            ctx.copy_text(format!("Kingfisher modifier: {}", self.session.copied_modifier.as_ref().map_or("", |c| c.name())));
        }
        if paste && self.session.copied_modifier.is_some() {
            // On the selected group, else on whose modifier is selected, else on the selected dataset.
            let target = self.session.selected_group.map(ModOwner::Group).or(self.selected_mod.map(|m| m.0)).or(self.selected.map(ModOwner::Dataset));
            if let Some(owner) = target
                && let Some(m) = self.session.paste_modifier(owner)
            {
                self.session.selected_group = None;
                if let ModOwner::Dataset(ds) = owner {
                    self.selected = Some(ds);
                }
                self.selected_mod = Some((owner, m));
            }
        }
    }
}
