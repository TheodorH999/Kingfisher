//! Small widgets and the way numbers and sizes are written.
use super::*;

/// The head of a modifier's panel: its name with a small question mark whose hover text explains the modifier,
/// and under it the "Enabled" checkbox.
pub(crate) fn enabled_row(ui: &mut egui::Ui, title: &str, enabled: &mut bool, help: &str) {
    ui.horizontal(|ui| {
        ui.heading(title);
        let (rect, response) = ui.allocate_exact_size(egui::vec2(18.0, 18.0), egui::Sense::hover());
        let colour = if response.hovered() { ui.visuals().strong_text_color() } else { ui.visuals().weak_text_color() };
        ui.painter().circle_stroke(rect.center(), 7.5, egui::Stroke::new(1.2, colour));
        ui.painter().text(rect.center(), egui::Align2::CENTER_CENTER, "?", egui::FontId::proportional(11.0), colour);
        response.on_hover_ui(|ui| {
            ui.set_max_width(320.0);
            ui.label(help);
        });
    });
    ui.checkbox(enabled, "Enabled");
}

pub(crate) const GB: u64 = 1024 * 1024 * 1024;

/// What the cache holds against its budget, both in GB: "1.52 / 2.0 GB".
/// Above 99 % of the budget it reads as full: the cache never gets quite to the limit, so "1.99 / 2.0" means "full".
pub(crate) fn cache_text(used: u64, budget_gb: f32) -> String {
    let budget = budget_gb as f64 * GB as f64;
    let used_gb = if budget > 0.0 && used as f64 > 0.99 * budget { budget_gb as f64 } else { used as f64 / GB as f64 };
    format!("{} / {budget_gb:.1} GB", if used_gb < 10.0 { format!("{used_gb:.2}") } else { format!("{used_gb:.1}") })
}

/// Human-readable size with binary units: `1536` -> "1.5 KB".
pub(crate) fn fmt_bytes(bytes: u64) -> String {
    const K: f64 = 1024.0;
    let b = bytes as f64;
    if b < K {
        format!("{bytes} B")
    } else if b < K * K {
        format!("{:.1} KB", b / K)
    } else if b < K * K * K {
        format!("{:.1} MB", b / (K * K))
    } else {
        format!("{:.2} GB", b / (K * K * K))
    }
}

/// Compact number formatting for axis labels.
/// The unit that lengths in the data are in: one unit of the coordinates is a metre.
pub(crate) const UNIT: &str = "m";

pub(crate) fn length_text(v: f32) -> String {
    format!("{} {UNIT}", fmt_value(v))
}

pub(crate) fn area_text(v: f32) -> String {
    format!("{} {UNIT}²", fmt_value(v))
}

pub(crate) fn volume_text(v: f32) -> String {
    format!("{} {UNIT}³", fmt_value(v))
}

pub(crate) fn fmt_value(v: f32) -> String {
    if v == 0.0 {
        return "0".into();
    }
    if v.abs() >= 1e5 || v.abs() < 1e-3 {
        return format!("{v:.3e}");
    }
    format!("{v:.4}").trim_end_matches('0').trim_end_matches('.').to_string()
}

/// An icon in the item of a menu: the symbol, then the name.
pub(crate) fn menu_item(ui: &mut egui::Ui, kind: Icon, label: &str) -> egui::Response {
    // As wide as the widest item of the menu (remembered from the frame before), so the highlight spans the row.
    let wanted = ui.painter().layout_no_wrap(label.to_string(), egui::TextStyle::Button.resolve(ui.style()), egui::Color32::WHITE).size().x + ICON + 16.0;
    let memory = ui.scope_id().with("menu_items");
    let widest = ui.ctx().data(|d| d.get_temp::<f32>(memory)).unwrap_or(0.0);
    ui.ctx().data_mut(|d| d.insert_temp(memory, widest.max(wanted)));
    let width = wanted.max(widest);
    let (rect, response) = ui.allocate_exact_size(egui::vec2(width, 24.0), egui::Sense::click());
    // The pointer over the text counts too: the label must not take the hover (nor show a text cursor).
    let hovered = response.hovered() || response.contains_pointer();
    if hovered {
        ui.painter().rect_filled(rect, 4.0, ui.visuals().selection.bg_fill);
    }
    let text = if hovered { ui.visuals().strong_text_color() } else { ui.visuals().text_color() };
    let mut line = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(rect.shrink2(egui::vec2(2.0, 0.0)))
            .layout(egui::Layout::left_to_right(egui::Align::Center))
            .sense(egui::Sense::hover()),
    );
    icon(&mut line, kind);
    line.add(egui::Label::new(egui::RichText::new(label).color(text)).selectable(false).sense(egui::Sense::hover()));
    if hovered {
        ui.ctx().set_cursor_icon(egui::CursorIcon::Default);
    }
    response
}

/// The attributes that belong together, as they are offered: the coordinates, then every vector. Each group has
/// its name and its parts as (what the second drop-down calls it, attribute), the one picked first in front.
pub(crate) fn attribute_groups(names: &[String]) -> Vec<(String, Vec<(&'static str, String)>)> {
    let mut groups = vec![];
    if session::COORDINATES.iter().all(|c| names.iter().any(|n| n == c)) {
        groups.push(("Coordinate".to_string(), ["X", "Y", "Z"].into_iter().zip(session::COORDINATES.map(String::from)).collect()));
    }
    for (g, idx) in kf_core::vector_groups(names) {
        // (A vector made by calculators has no magnitude.)
        let magnitude = kf_core::magnitude_name(&g);
        let mut parts: Vec<(&'static str, String)> = names.contains(&magnitude).then_some(("Magnitude", magnitude)).into_iter().collect();
        parts.extend(["X", "Y", "Z"].into_iter().zip(idx.map(|i| names[i].clone())));
        groups.push((g, parts));
    }
    groups
}

/// Pick an attribute like "color by" does: a vector is one entry under its group name and a second drop-down
/// picks its magnitude or a component. Returns whether the choice changed.
pub(crate) fn attribute_picker(ui: &mut egui::Ui, salt: &str, names: &[String], current: &mut Option<String>) -> bool {
    let groups = attribute_groups(names);
    let in_group = |n: &String| groups.iter().any(|(_, p)| p.iter().any(|x| x.1 == *n));
    let group_now = current.as_ref().and_then(|c| groups.iter().position(|(_, p)| p.iter().any(|x| x.1 == *c)));
    let before = current.clone();
    let label = match (&*current, group_now) {
        (_, Some(g)) => groups[g].0.clone(),
        (Some(c), None) => c.clone(),
        (None, None) => "(choose)".to_string(),
    };
    egui::ComboBox::from_id_salt(salt).selected_text(label).show_ui(ui, |ui| {
        for (gi, (name, parts)) in groups.iter().enumerate() {
            if ui.selectable_label(group_now == Some(gi), name).clicked() && group_now != Some(gi) {
                *current = Some(parts[0].1.clone());
            }
        }
        for n in names.iter().filter(|n| !in_group(n)) {
            ui.selectable_value(current, Some(n.clone()), n);
        }
    });
    if let Some(g) = group_now {
        let parts = &groups[g].1;
        let shown = parts.iter().find(|p| Some(&p.1) == current.as_ref()).map_or(parts[0].0, |p| p.0);
        egui::ComboBox::from_id_salt((salt, "part")).width(90.0).selected_text(shown).show_ui(ui, |ui| {
            for (label, name) in parts {
                ui.selectable_value(current, Some(name.clone()), *label);
            }
        });
    }
    *current != before
}

/// A number that can be dragged or typed. Dragging changes it at once; typing changes it only when the field is
/// left (Enter, Tab or a click elsewhere), so half-typed numbers never reach what depends on them.
/// Returns whether the value changed for good.
pub(crate) fn committed_drag(ui: &mut egui::Ui, value: &mut f32, speed: f32, prefix: &str) -> bool {
    committed_number(ui, value, speed, prefix, Notation::Auto)
}

/// [`committed_drag`] writing the number the way `notation` says.
pub(crate) fn committed_number(ui: &mut egui::Ui, value: &mut f32, speed: f32, prefix: &str, notation: Notation) -> bool {
    ui.add(number_field(value, notation).speed(speed).prefix(prefix).update_while_editing(false)).changed()
}

pub(crate) fn number_field(value: &mut f32, notation: Notation) -> egui::DragValue<'_> {
    let field = egui::DragValue::new(value);
    match notation {
        Notation::Auto => field,
        _ => field.custom_formatter(move |v, _| notation.exact(v as f32)),
    }
}

/// One choice in a [`PickWindow`].
pub(crate) struct PickItem {
    pub(crate) icon: Icon,
    pub(crate) label: String,
    pub(crate) hint: String,
}

/// The choices that what was typed leaves, best first. The names are looked at before the descriptions: when the words
/// are all in some names, those are what is left (the ones that start with what was typed first, then the shorter names); only when no name
/// has them do the descriptions count too. Typed nothing, all are left, in their order.
pub(crate) fn pick_order(query: &str, items: &[PickItem]) -> Vec<usize> {
    let words: Vec<String> = query.split_whitespace().map(str::to_lowercase).collect();
    if words.is_empty() {
        return (0..items.len()).collect();
    }
    let by_name: Vec<usize> = (0..items.len())
        .filter(|&i| {
            let name = items[i].label.to_lowercase();
            words.iter().all(|w| name.contains(w.as_str()))
        })
        .collect();
    if by_name.is_empty() {
        return (0..items.len()).filter(|&i| pick_matches(query, &items[i].label, &items[i].hint)).collect();
    }
    // 0: the name starts with it, 1: a word of the name does, 2: it is somewhere inside.
    let rank = |i: usize| {
        let name = items[i].label.to_lowercase();
        if name.starts_with(&words[0]) {
            0
        } else if name.split(|c: char| !c.is_alphanumeric()).any(|part| part.starts_with(words[0].as_str())) {
            1
        } else {
            2
        }
    };
    let mut ordered = by_name;
    // (Of the same rank, the shorter name first: it is the closer match.)
    ordered.sort_by_key(|&i| (rank(i), items[i].label.len()));
    ordered
}

/// Whether what was typed narrows down to a choice: every word of it is in the name or the description.
pub(crate) fn pick_matches(query: &str, label: &str, hint: &str) -> bool {
    let text = format!("{label} {hint}").to_lowercase();
    query.split_whitespace().all(|w| text.contains(&w.to_lowercase()))
}

/// A small window of choices that opens at the mouse, with a search field that has the focus at once: what
/// is typed narrows the list down, Enter takes the first choice that is left, Esc closes it.
pub(crate) struct PickWindow {
    pub(crate) open: bool,
    pub(crate) title: &'static str,
    /// Where the mouse was when the window opened (it opens there), what is typed into the search field, and its id.
    pub(crate) opened_at: Option<egui::Pos2>,
    pub(crate) query: String,
    pub(crate) search: egui::Id,
    /// Put the cursor into the search field again at the next frame.
    pub(crate) refocus: bool,
    /// The row the arrow keys (or the mouse) are on, counted among the rows that are shown.
    pub(crate) cursor: usize,
}

impl PickWindow {
    pub(crate) fn new(title: &'static str) -> Self {
        Self { open: false, title, opened_at: None, query: String::new(), search: egui::Id::unique("pick-search"), refocus: false, cursor: 0 }
    }

    /// Open it at the mouse, or close it.
    pub(crate) fn toggle(&mut self, ctx: &egui::Context) {
        self.open = !self.open;
        if self.open {
            self.opened_at = Some(
                ctx.input(|i| i.pointer.latest_pos()).map_or_else(|| ctx.content_rect().center() - egui::vec2(100.0, 100.0), |p| p - egui::vec2(24.0, 12.0)),
            );
            self.query.clear();
            self.cursor = 0;
        }
    }

    /// Show the window; returns the index of the choice made. `blocked` replaces the choices by a message.
    pub(crate) fn show(&mut self, ctx: &egui::Context, header: &str, blocked: Option<(&str, &str)>, items: &[PickItem]) -> Option<usize> {
        let first_frame = self.opened_at.is_some() || std::mem::take(&mut self.refocus);
        let mut open = true;
        let mut pick = None;
        let mut window = egui::Window::new(self.title).open(&mut open).collapsible(false).resizable(false);
        if let Some(pos) = self.opened_at.take() {
            window = window.current_pos(pos);
        }
        let (query, search_id, cursor) = (&mut self.query, self.search, &mut self.cursor);
        let shown = window.show(ctx, |ui| {
            if let Some((line, hint)) = blocked {
                ui.label(line);
                ui.weak(hint);
                return;
            }
            if !header.is_empty() {
                ui.weak(header);
            }
            let search = ui.add(egui::TextEdit::singleline(query).id(search_id).hint_text("Type to search").desired_width(f32::INFINITY));
            if first_frame {
                search.request_focus();
            }
            if search.changed() {
                *cursor = 0;
            }
            let matches: Vec<usize> = pick_order(query, items);
            // Arrow keys move the highlighted row (wrapping round), Enter takes it.
            let (down, up) =
                ui.input_mut(|i| (i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowDown), i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowUp)));
            let n = matches.len();
            if n > 0 {
                if down {
                    *cursor = (*cursor + 1) % n;
                }
                if up {
                    *cursor = (*cursor + n - 1) % n;
                }
                *cursor = (*cursor).min(n - 1);
            }
            let moved = down || up;
            // Long lists scroll within what is left of the screen.
            let max_height = (ctx.content_rect().bottom() - ui.cursor().top() - 40.0).clamp(120.0, 600.0);
            egui::ScrollArea::vertical().max_height(max_height).auto_shrink([false, true]).show(ui, |ui| {
                for (row, &i) in matches.iter().enumerate() {
                    let (rect, resp) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 24.0), egui::Sense::click());
                    if resp.hovered() && ui.input(|i| i.pointer.delta() != egui::Vec2::ZERO) {
                        *cursor = row;
                    }
                    if row == *cursor {
                        ui.painter().rect_filled(rect, 4.0, ui.visuals().selection.bg_fill);
                        if moved {
                            resp.scroll_to_me(None);
                        }
                    }
                    let mut line = ui.new_child(
                        egui::UiBuilder::new().max_rect(rect.shrink2(egui::vec2(2.0, 0.0))).layout(egui::Layout::left_to_right(egui::Align::Center)),
                    );
                    icon(&mut line, items[i].icon);
                    // (The text must not take the click from the row, as a selectable label would.)
                    line.add(
                        egui::Label::new(egui::RichText::new(&items[i].label).color(if row == *cursor {
                            ui.visuals().strong_text_color()
                        } else {
                            ui.visuals().text_color()
                        }))
                        .selectable(false)
                        .sense(egui::Sense::hover()),
                    );
                    if resp.on_hover_text(&items[i].hint).clicked() {
                        pick = Some(i);
                    }
                }
            });
            if matches.is_empty() {
                ui.weak("Nothing matches.");
            }
            if search.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                pick = matches.get(*cursor).copied();
            }
        });
        if let Some(w) = shown {
            crate::app::note_window(ctx, self.title, w.response.rect);
        }
        self.open = open;
        pick
    }
}

/// The name to show for a dataset: its own, or the file name while the name field is empty.
pub(crate) fn shown_name(d: &Dataset) -> &str {
    if d.name.trim().is_empty() { &d.default_name } else { &d.name }
}
