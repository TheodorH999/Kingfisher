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
        // Cmd+Shift+O opens a folder, Cmd+O files (the folder one first: the other would match it too).
        if ctx.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND | egui::Modifiers::SHIFT, egui::Key::O)) {
            self.pick_folder(ctx);
        } else if ctx.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, egui::Key::O)) {
            self.pick_files(ctx);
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
            self.settings_open,
            self.range_open,
            self.mod_edit_open,
        ];
        close_last_window(&mut self.window_stack, &mut windows, popup, || {
            (!ctx.text_edit_focused() || searches.iter().any(|s| ctx.memory(|m| m.focused()) == Some(*s)))
                && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape))
        });
        (
            self.bg_open,
            self.shot_open,
            self.modifier_pick.open,
            self.add_pick.open,
            self.welcome,
            self.history_open,
            self.keys_open,
            self.command_pick.open,
            self.settings_open,
            self.range_open,
            self.mod_edit_open,
        ) = (windows[0], windows[1], windows[2], windows[3], windows[4], windows[5], windows[6], windows[7], windows[8], windows[9], windows[10]);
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
            if (self.selected_ruler.is_some() || !self.marked.is_empty()) && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::H)) {
                self.toggle_selection_visible();
            }
            if (self.selected_ruler.is_some() || !self.marked.is_empty())
                && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::X) || i.consume_key(egui::Modifiers::NONE, egui::Key::Delete))
            {
                self.delete_selection();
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
            // With Shift the selection grows or shrinks by a row, from the selected row.
            let (shift_up, shift_down) =
                ctx.input_mut(|i| (i.consume_key(egui::Modifiers::SHIFT, egui::Key::ArrowUp), i.consume_key(egui::Modifiers::SHIFT, egui::Key::ArrowDown)));
            if shift_up || shift_down {
                self.extend_selection(shift_down);
            }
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

    /// Shift with an arrow key: select the rows from the selected one to the row above or below the end of the range
    /// (stopping at the ends of the list). Groups and modifiers are passed over.
    fn extend_selection(&mut self, down: bool) {
        let Some(anchor) = self.primary_row() else {
            // Nothing selected: this is where it starts, as an arrow key does.
            self.step_selection(down);
            return;
        };
        let rows: Vec<ListRow> = self.list_order.iter().copied().filter(|r| matches!(r, ListRow::Dataset(_) | ListRow::Ruler(_))).collect();
        let end = self.range_end.filter(|e| self.marked_for == Some(anchor) && rows.contains(e)).unwrap_or(anchor);
        let Some(at) = rows.iter().position(|r| *r == end) else { return };
        let next = if down { rows.get(at + 1) } else { at.checked_sub(1).and_then(|i| rows.get(i)) };
        let Some(&next) = next else { return };
        let (_, others) = pick_rows(Some(anchor), &[], &rows, next, Pick::Range);
        self.marked = others;
        self.marked_for = Some(anchor);
        self.range_end = Some(next);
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

    /// The row that is selected alone: a ruler or a dataset (not while a group or a modifier is).
    pub(crate) fn primary_row(&self) -> Option<ListRow> {
        if let Some(r) = self.selected_ruler {
            return Some(ListRow::Ruler(r));
        }
        if self.selected_mod.is_some() || self.session.selected_group.is_some() {
            return None;
        }
        self.selected.map(ListRow::Dataset)
    }

    /// Every selected dataset and ruler: the selected row and the others picked with it.
    pub(crate) fn selected_rows(&self) -> Vec<ListRow> {
        self.primary_row().into_iter().chain(self.marked.iter().copied()).collect()
    }

    /// Forget the extra rows when something else was selected since, or when they are gone.
    pub(crate) fn sync_marked(&mut self) {
        if self.marked_for != self.primary_row() {
            self.marked.clear();
        }
        let session = &self.session;
        self.marked.retain(|r| match r {
            ListRow::Dataset(id) => session.datasets.iter().any(|d| d.id == *id),
            ListRow::Ruler(id) => session.rulers.iter().any(|x| x.id == *id),
            _ => false,
        });
    }

    /// Make one dataset or ruler the selected row.
    fn select_row(&mut self, row: Option<ListRow>) {
        self.session.selected_group = None;
        self.selected_mod = None;
        match row {
            Some(ListRow::Ruler(id)) => (self.selected_ruler, self.selected) = (Some(id), None),
            Some(ListRow::Dataset(id)) => (self.selected_ruler, self.selected) = (None, Some(id)),
            _ => (self.selected_ruler, self.selected) = (None, None),
        }
    }

    /// Clicks in the list: a ruler is selected here; with Cmd/Ctrl or Shift held a click adds to the selection
    /// (Cmd/Ctrl: this row, or takes it out again; Shift: all rows from the selected one to this one).
    pub(crate) fn apply_picks(&mut self, act: &mut ListActions) {
        let clicked = act.select.map(ListRow::Dataset).or(act.select_ruler.map(ListRow::Ruler));
        let Some(row) = clicked else { return };
        if act.pick == Pick::Only {
            if let ListRow::Ruler(_) = row {
                self.select_row(Some(row));
            }
            return;
        }
        act.select = None;
        let rows: Vec<ListRow> = self.list_order.iter().copied().filter(|r| matches!(r, ListRow::Dataset(_) | ListRow::Ruler(_))).collect();
        let (new_primary, all) = pick_rows(self.primary_row(), &self.marked, &rows, row, act.pick);
        self.select_row(new_primary);
        self.marked = all.into_iter().filter(|r| Some(*r) != new_primary).collect();
        self.marked_for = new_primary;
        self.range_end = None;
    }

    /// Dragging one of the selected rows drags all of them: onto a group, or next to another row. (The row that was
    /// dragged is moved with the list's other actions; this moves the rest of the selection after it.)
    pub(crate) fn apply_moves(&mut self, act: &ListActions, selected: &[ListRow]) {
        let others = |dragged: ListRow| -> Vec<ListRow> {
            if selected.contains(&dragged) { selected.iter().copied().filter(|r| *r != dragged).collect() } else { vec![] }
        };
        let target = act.move_to.map(|(d, g)| (ListRow::Dataset(d), g)).or(act.move_ruler_to.map(|(r, g)| (ListRow::Ruler(r), g)));
        if let Some((dragged, group)) = target {
            for row in others(dragged) {
                match row {
                    ListRow::Dataset(id) => self.session.assign_group(id, group),
                    ListRow::Ruler(id) => self.session.assign_ruler_group(id, group),
                    _ => {}
                }
            }
        }
        if let Some((row, _, _)) = act.place {
            // The others follow it, in the order of the list, each below the one before.
            let mut previous = row;
            let rest: Vec<ListRow> = self.list_order.iter().copied().filter(|r| others(row).contains(r)).collect();
            for r in rest {
                place_row(&mut self.session, r, previous, true);
                previous = r;
            }
        }
    }

    /// Select every row of `rows` (datasets and rulers).
    pub(crate) fn select_all(&mut self, rows: &[ListRow]) {
        let Some(&first) = rows.first() else { return };
        self.select_row(Some(first));
        self.marked = rows[1..].to_vec();
        self.marked_for = Some(first);
        self.range_end = None;
    }

    /// H: hide all that is selected (datasets and rulers); when all of it is hidden already, show it.
    pub(crate) fn toggle_selection_visible(&mut self) {
        let rows = self.selected_rows();
        let session = &mut self.session;
        let is_shown = |session: &Session, row: &ListRow| match row {
            ListRow::Dataset(id) => {
                session.datasets.iter().find(|d| d.id == *id).and_then(|d| d.object).and_then(|o| session.renderer.object(o)).is_some_and(|o| o.style.visible)
            }
            ListRow::Ruler(id) => session.rulers.iter().any(|r| r.id == *id && r.visible),
            _ => false,
        };
        let show = !rows.iter().any(|r| is_shown(session, r));
        for row in rows {
            match row {
                ListRow::Dataset(id) => {
                    if let Some(o) = session.datasets.iter().find(|d| d.id == id).and_then(|d| d.object).and_then(|o| session.renderer.object_mut(o)) {
                        o.style.visible = show;
                    }
                }
                ListRow::Ruler(id) => {
                    if let Some(r) = session.rulers.iter_mut().find(|r| r.id == id) {
                        r.visible = show;
                    }
                }
                _ => {}
            }
        }
        session.status = format!("{} the selection", if show { "Showed" } else { "Hid" });
    }

    /// Remove all that is selected: datasets and rulers.
    pub(crate) fn delete_selection(&mut self) {
        for row in self.selected_rows() {
            match row {
                ListRow::Dataset(id) => self.session.remove(id),
                ListRow::Ruler(id) => self.session.remove_ruler(id),
                _ => {}
            }
        }
        self.marked.clear();
        self.marked_for = None;
        self.selected_ruler = None;
        self.selected = self.session.datasets.last().map(|d| d.id);
    }
}

/// The selected row and the others selected with it after a click on `row` with Cmd/Ctrl (adds the row, or takes it
/// out again) or Shift (everything from the selected row to this one). `rows` are the rows that can be selected, in
/// the order of the list.
pub(crate) fn pick_rows(primary: Option<ListRow>, marked: &[ListRow], rows: &[ListRow], row: ListRow, pick: Pick) -> (Option<ListRow>, Vec<ListRow>) {
    let mut all: Vec<ListRow> = primary.into_iter().chain(marked.iter().copied()).collect();
    let new_primary = match pick {
        Pick::Only => {
            all = vec![row];
            Some(row)
        }
        Pick::Toggle => {
            if let Some(i) = all.iter().position(|r| *r == row) {
                all.remove(i);
                if primary == Some(row) { all.last().copied() } else { primary }
            } else {
                all.push(row);
                Some(row)
            }
        }
        Pick::Range => {
            let anchor = primary.unwrap_or(row);
            match (rows.iter().position(|r| *r == anchor), rows.iter().position(|r| *r == row)) {
                (Some(a), Some(b)) => all = rows[a.min(b)..=a.max(b)].to_vec(),
                _ => all = vec![anchor, row],
            }
            Some(anchor)
        }
    };
    (new_primary, all.into_iter().filter(|r| Some(*r) != new_primary).collect())
}

#[cfg(test)]
mod pick_tests {
    use super::*;
    use ListRow::{Dataset as D, Ruler as R};

    #[test]
    fn cmd_click_adds_and_removes_and_shift_click_takes_the_rows_between() {
        let rows = [D(1), D(2), R(1), D(3), R(2)];
        // Cmd on a second row: it becomes the selected one, the first is kept.
        assert_eq!(pick_rows(Some(D(1)), &[], &rows, D(3), Pick::Toggle), (Some(D(3)), vec![D(1)]));
        // Cmd on one that is picked takes it out; on the selected one, the last other becomes the selected.
        assert_eq!(pick_rows(Some(D(3)), &[D(1), R(1)], &rows, D(1), Pick::Toggle), (Some(D(3)), vec![R(1)]));
        assert_eq!(pick_rows(Some(D(3)), &[D(1), R(1)], &rows, D(3), Pick::Toggle), (Some(R(1)), vec![D(1)]));
        assert_eq!(pick_rows(Some(D(1)), &[], &rows, D(1), Pick::Toggle), (None, vec![]));
        // Shift: from the selected row (which stays the selected one) to the one clicked, either way.
        assert_eq!(pick_rows(Some(D(2)), &[], &rows, D(3), Pick::Range), (Some(D(2)), vec![R(1), D(3)]));
        assert_eq!(pick_rows(Some(R(1)), &[], &rows, D(1), Pick::Range), (Some(R(1)), vec![D(1), D(2)]));
        // With nothing selected, a Shift-click selects just the row.
        assert_eq!(pick_rows(None, &[], &rows, D(2), Pick::Range), (Some(D(2)), vec![]));
    }
}
