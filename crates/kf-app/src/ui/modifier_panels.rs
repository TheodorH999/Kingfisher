//! The properties of each modifier, and which modifiers there are to add.
use super::*;

#[cfg(test)]
thread_local! {
    /// The palette buttons of the last frame: what each stands for and its rectangle (tests click them).
    pub(crate) static PALETTE: std::cell::RefCell<Vec<(String, egui::Rect)>> = const { std::cell::RefCell::new(vec![]) };
}

/// Put `insert` in `text` in place of the characters `from..to` (character positions, not bytes).
pub(crate) fn splice(text: &str, from: usize, to: usize, insert: &str) -> String {
    let (from, to) = (from.min(to), from.max(to));
    let mut chars = text.chars();
    let before: String = chars.by_ref().take(from).collect();
    let after: String = chars.skip(to - from).collect();
    format!("{before}{insert}{after}")
}

/// How a variable is written in an expression: names with spaces or other odd characters go in backticks.
pub(crate) fn variable_text(name: &str) -> String {
    let plain = name.chars().next().is_some_and(|c| c.is_alphabetic() || c == '_') && name.chars().all(|c| c.is_alphanumeric() || c == '_' || c == '.');
    if plain { name.to_string() } else { format!("`{name}`") }
}

/// What a palette button puts into the expression: the text, and how many characters back from its end
/// the cursor goes (to sit inside the brackets of a function).
pub(crate) struct Insert {
    pub(crate) text: String,
    pub(crate) back: usize,
}

/// A small palette button. Records itself for tests.
pub(crate) fn palette_button(ui: &mut egui::Ui, label: &str, hint: &str) -> bool {
    named_palette_button(ui, label, label, hint)
}

/// A palette button whose label says less than what it stands for (a part of a vector); tests find it by `_name`.
pub(crate) fn named_palette_button(ui: &mut egui::Ui, label: &str, _name: &str, hint: &str) -> bool {
    let r = ui.add(egui::Button::new(egui::RichText::new(label).monospace().size(11.5)).small()).on_hover_text(hint);
    #[cfg(test)]
    PALETTE.with(|p| p.borrow_mut().push((_name.to_string(), r.rect)));
    r.clicked()
}

/// Which part of the palette is shown.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub(crate) enum PaletteTab {
    #[default]
    Variables,
    Functions,
    Constants,
    /// Everything at once (tests look for any button).
    All,
}

/// The variables, functions, constants and operators the calculator offers, as buttons; the one
/// clicked says what to put into the expression. `attrs` are the data's attributes (not this
/// calculator's own).
pub(crate) fn calculator_palette(ui: &mut egui::Ui, attrs: &[String], tab: PaletteTab) -> Option<Insert> {
    #[cfg(test)]
    PALETTE.with(|p| p.borrow_mut().clear());
    let mut pick = None;
    let mut put = |text: String, back: usize| pick = Some(Insert { text, back });
    let show = |t: PaletteTab| tab == t || tab == PaletteTab::All;
    if show(PaletteTab::Variables) {
        // The position of each point can be used too, unless the data has attributes of those names.
        let mut names = attrs.to_vec();
        for c in session::COORDINATES {
            if !names.iter().any(|n| n == c) {
                names.push(c.to_string());
            }
        }
        let hint = |n: &str| match session::COORDINATES.iter().find(|c| **c == n) {
            Some(c) if !attrs.iter().any(|a| a == n) => format!("{c} coordinate of the point"),
            _ => format!("attribute {n}"),
        };
        // First the vectors, a row each: the coordinates, then every vector with its magnitude and components.
        let groups = attribute_groups(&names);
        for (group, parts) in &groups {
            form_row(ui, if group == "Coordinate" { "Point" } else { group }, |ui| {
                ui.horizontal_wrapped(|ui| {
                    for (part, n) in parts {
                        let label = if *part == "Magnitude" { format!("|{group}|") } else { part.to_lowercase() };
                        if named_palette_button(ui, if group == "Coordinate" { &label } else { n }, n, &hint(n)) {
                            put(variable_text(n), 0);
                        }
                    }
                });
            });
        }
        // The tensors, to go inside the functions that take one.
        let tensors = kf_core::tensors(attrs);
        if !tensors.is_empty() {
            form_row(ui, "Tensors", |ui| {
                ui.horizontal_wrapped(|ui| {
                    for (name, full) in &tensors {
                        if named_palette_button(
                            ui,
                            name,
                            name,
                            if *full { "All 9 components: for von_mises() or q_criterion()" } else { "A symmetric tensor: for von_mises()" },
                        ) {
                            put(variable_text(name), 0);
                        }
                    }
                });
            });
        }
        // Then the scalars.
        let scalars: Vec<&String> = names.iter().filter(|n| !groups.iter().any(|(_, parts)| parts.iter().any(|p| p.1 == **n))).collect();
        if !scalars.is_empty() {
            form_row(ui, "Scalars", |ui| {
                ui.horizontal_wrapped(|ui| {
                    for n in scalars {
                        if palette_button(ui, n, &hint(n)) {
                            put(variable_text(n), 0);
                        }
                    }
                });
            });
        }
    }
    if show(PaletteTab::Constants) {
        form_row(ui, "Constants", |ui| {
            ui.horizontal_wrapped(|ui| {
                for (name, _, hint) in kf_core::CONSTANTS {
                    if palette_button(ui, name, hint) {
                        put(name.to_string(), 0);
                    }
                }
            });
        });
        form_row(ui, "Operators", |ui| {
            ui.horizontal_wrapped(|ui| {
                for (op, hint) in kf_core::OPERATORS {
                    if op == "( )" {
                        if palette_button(ui, "(", "open a bracket") {
                            put("(".into(), 0);
                        }
                        if palette_button(ui, ")", "close a bracket") {
                            put(")".into(), 0);
                        }
                        if palette_button(ui, ",", "separates the arguments of a function") {
                            put(", ".into(), 0);
                        }
                    } else if palette_button(ui, op, hint) {
                        // "-" also negates, so it goes in without the spaces.
                        put(if op == "-" { " - ".into() } else { format!(" {op} ") }, 0);
                    }
                }
            });
        });
    }
    if show(PaletteTab::Functions) {
        let all = kf_core::functions();
        let mut groups: Vec<&str> = vec![];
        for f in &all {
            if !groups.contains(&f.group) {
                groups.push(f.group);
            }
        }
        for group in groups {
            form_row(ui, group, |ui| {
                ui.horizontal_wrapped(|ui| {
                    for f in all.iter().filter(|f| f.group == group) {
                        // The brackets come with it, the cursor lands inside them.
                        if palette_button(ui, f.name, f.help) {
                            put(format!("{}()", f.name), 1);
                        }
                    }
                });
            });
        }
    }
    pick
}

/// The names that start with the word being typed at `cursor` (a function or a variable), best first, each as
/// what is shown, what it puts in place of the word, and how far back the cursor goes. Up to `limit`.
pub(crate) fn completions(text: &str, cursor: usize, variables: &[String], limit: usize) -> Vec<(String, String, String, usize)> {
    let before: Vec<char> = text.chars().take(cursor).collect();
    let start = before.iter().rposition(|c| !(c.is_alphanumeric() || *c == '_')).map_or(0, |i| i + 1);
    let word: String = before[start..].iter().collect();
    if word.is_empty() || word.chars().next().is_some_and(|c| c.is_ascii_digit()) {
        return vec![];
    }
    let lower = word.to_lowercase();
    let mut out: Vec<(String, String, String, usize)> = vec![];
    for f in kf_core::functions() {
        if f.name.to_lowercase().starts_with(&lower) && f.name != word {
            out.push((format!("{}(x)", f.name), f.help.to_string(), format!("{}()", f.name), 1));
        }
    }
    for v in variables {
        if v.to_lowercase().starts_with(&lower) && *v != word {
            out.push((v.clone(), "attribute".to_string(), variable_text(v), 0));
        }
    }
    out.truncate(limit);
    out
}

/// The word before `cursor` that a completion replaces, as the range of characters it covers.
pub(crate) fn word_at(text: &str, cursor: usize) -> (usize, usize) {
    let before: Vec<char> = text.chars().take(cursor).collect();
    let start = before.iter().rposition(|c| !(c.is_alphanumeric() || *c == '_')).map_or(0, |i| i + 1);
    (start, before.len())
}

/// A tick in a circle, for what is right.
fn paint_ok(ui: &mut egui::Ui) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(18.0, 18.0), egui::Sense::hover());
    let green = egui::Color32::from_rgb(90, 200, 120);
    let c = rect.center();
    ui.painter().circle_stroke(c, 7.5, egui::Stroke::new(1.3, green));
    ui.painter().add(egui::Shape::line(vec![c + egui::vec2(-3.5, 0.5), c + egui::vec2(-1.0, 3.0), c + egui::vec2(3.5, -2.5)], egui::Stroke::new(1.5, green)));
}

/// Properties of a calculator modifier: a new attribute from an expression of the existing ones.
/// The name and expression are typed into a draft and take effect with "Apply" (or Enter), so the
/// data is not recomputed for every key press. Like ParaView's calculator, buttons list what can be
/// used and put it into the expression.
pub(crate) fn calculator_panel(
    ui: &mut egui::Ui,
    modifier: u64,
    enabled: &mut bool,
    c: &mut Calculator,
    attrs: &[(String, (f32, f32))],
    errors: &[(String, String)],
) {
    enabled_row(ui, "Calculator", enabled, "Adds an attribute computed from the others. Color by it, filter by it or draw it as arrows like any other.");
    // The draft remembers what it was started from, so a change made elsewhere (undo) replaces it.
    let key = ui.make_persistent_id(("calculator-draft", modifier));
    let mut draft: (String, String, String, String) = ui.data(|d| d.get_temp(key)).unwrap_or_default();
    if (draft.0.as_str(), draft.1.as_str()) != (c.name.as_str(), c.expr.as_str()) {
        draft = (c.name.clone(), c.expr.clone(), c.name.clone(), c.expr.clone());
    }
    ui.add_space(4.0);
    let name = form_row(ui, "Name", |ui| {
        ui.add(egui::TextEdit::singleline(&mut draft.2).font(egui::TextStyle::Monospace).desired_width(f32::INFINITY).margin(egui::Margin::symmetric(8, 6)))
    });
    let changed = (draft.2.trim(), draft.3.trim()) != (c.name.as_str(), c.expr.as_str());
    let mut apply_clicked = false;
    ui.horizontal(|ui| {
        ui.label(egui::RichText::new("Expression").color(ui.visuals().weak_text_color()));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            apply_clicked = ui.add_enabled(changed, egui::Button::new("Apply").shortcut_text(command_key("Enter"))).clicked();
        });
    });
    let expr_id = ui.make_persistent_id(("calculator-expression", modifier));
    // What can be used: this data's attributes, without the one this calculator makes itself, and the position.
    let available: Vec<String> = attrs.iter().map(|a| a.0.clone()).filter(|n| *n != c.name).collect();
    let mut names = available.clone();
    for p in session::COORDINATES {
        if !names.iter().any(|n| n == p) {
            names.push(p.to_string());
        }
    }
    // Tab takes the first suggestion (read before the field sees the key).
    let before = egui::TextEdit::load_state(ui.ctx(), expr_id).and_then(|s| s.cursor.char_range()).map(|r| usize::from(r.primary.index));
    let len = draft.3.chars().count();
    let suggestions = if ui.memory(|m| m.has_focus(expr_id)) { completions(&draft.3, before.unwrap_or(len).min(len), &names, 5) } else { vec![] };
    let tab = !suggestions.is_empty() && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Tab));
    let expr = ui.add(
        egui::TextEdit::singleline(&mut draft.3)
            .id(expr_id)
            .font(egui::TextStyle::Monospace)
            .hint_text("e.g. sqrt(vx^2 + vy^2)")
            .desired_width(f32::INFINITY)
            .margin(egui::Margin::symmetric(8, 8)),
    );
    let enter = (name.lost_focus() || expr.lost_focus()) && ui.input(|i| i.key_pressed(egui::Key::Enter));
    let mut insert = None;
    if tab {
        insert = suggestions.first().map(|s| (s.2.clone(), s.3));
    } else if !suggestions.is_empty() {
        // Under the field: a click takes one.
        let width = expr.rect.width();
        egui::Area::new(ui.make_persistent_id(("calculator-suggestions", modifier)))
            .order(egui::Order::Foreground)
            .fixed_pos(expr.rect.left_bottom() + egui::vec2(0.0, 2.0))
            .show(ui.ctx(), |ui| {
                egui::Frame::popup(ui.style()).show(ui, |ui| {
                    ui.set_width(width - 16.0);
                    for (i, (shown, help, text, back)) in suggestions.iter().enumerate() {
                        let r =
                            ui.add(egui::Button::selectable(i == 0, egui::RichText::new(shown).monospace()).min_size(egui::vec2(ui.available_width(), 0.0)));
                        ui.label(egui::RichText::new(help).small().color(ui.visuals().weak_text_color()));
                        if r.clicked() {
                            insert = Some((text.clone(), *back));
                        }
                    }
                });
            });
    }
    if let Some((text, back)) = insert {
        let cursor = before.unwrap_or(len).min(len);
        let (from, to) = word_at(&draft.3, cursor);
        draft.3 = splice(&draft.3, from, to, &text);
        let at = from + text.chars().count() - back;
        let mut state = egui::TextEdit::load_state(ui.ctx(), expr_id).unwrap_or_default();
        state.cursor.set_char_range(Some(egui::text::CCursorRange::one(egui::text::CCursor::new(at))));
        state.store(ui.ctx(), expr_id);
        ui.memory_mut(|m| m.request_focus(expr_id));
    }
    let apply_key = ui.input(|i| i.modifiers.command && i.key_pressed(egui::Key::Enter));

    let parsed = kf_core::Expr::parse(&draft.3);
    match &parsed {
        Err(e) if !draft.3.trim().is_empty() => {
            ui.colored_label(egui::Color32::LIGHT_RED, e);
        }
        Err(_) => {}
        Ok(e) => {
            let unknown: Vec<&String> = e.variables().iter().filter(|v| !available.contains(v) && !["x", "y", "z"].contains(&v.as_str())).collect();
            let tensor_problem = e.tensors().iter().find_map(|t| session::tensor_problem(t, kf_core::tensor_components(&available, &t.name).map(|f| f.1)));
            if let Some(problem) = tensor_problem {
                ui.colored_label(egui::Color32::from_rgb(240, 180, 90), problem);
            } else if unknown.is_empty() {
                let used: Vec<&str> = e.variables().iter().map(String::as_str).chain(e.tensors().iter().map(|t| t.name.as_str())).collect();
                ui.horizontal(|ui| {
                    paint_ok(ui);
                    ui.vertical(|ui| {
                        ui.label(
                            egui::RichText::new(format!("Uses {}", if used.is_empty() { "no variables".to_string() } else { used.join(", ") }))
                                .color(egui::Color32::from_rgb(120, 210, 140)),
                        );
                        if let Some((lo, hi)) = attrs.iter().find(|a| a.0 == c.name && !changed).map(|a| a.1) {
                            ui.label(
                                egui::RichText::new(format!("Range {} \u{2013} {} on this frame", fmt_value(lo), fmt_value(hi)))
                                    .small()
                                    .color(ui.visuals().weak_text_color()),
                            );
                        }
                    });
                });
            } else {
                let list = unknown.iter().map(|u| u.as_str()).collect::<Vec<_>>().join(", ");
                ui.colored_label(egui::Color32::from_rgb(240, 180, 90), format!("not available here: {list}. Pick from the variables below."));
            }
        }
    }

    let mut problem = None;
    if apply_clicked || ((enter || apply_key) && changed) {
        let new_name = draft.2.trim().to_string();
        match parsed {
            _ if new_name.is_empty() => problem = Some("give the new attribute a name".to_string()),
            Err(e) => problem = Some(e),
            Ok(_) => {
                c.name = new_name;
                c.expr = draft.3.trim().to_string();
                draft = (c.name.clone(), c.expr.clone(), c.name.clone(), c.expr.clone());
            }
        }
    }
    if changed || !draft.3.is_empty() {
        ui.horizontal(|ui| {
            if changed && chip(ui, "Revert").clicked() {
                draft = (c.name.clone(), c.expr.clone(), c.name.clone(), c.expr.clone());
            }
            if !draft.3.is_empty() && chip(ui, "Clear").on_hover_text("Empty the expression").clicked() {
                draft.3.clear();
            }
        });
    }
    if let Some(p) = &problem {
        ui.colored_label(egui::Color32::LIGHT_RED, p);
    }
    // What went wrong when computing it, for each dataset it acts on.
    for (dataset, e) in errors {
        ui.colored_label(egui::Color32::LIGHT_RED, format!("{dataset}: {e}"));
    }

    // The palette: a click puts its text into the expression at the cursor (over the selection, if any).
    section(ui, "Insert");
    let tab_key = ui.make_persistent_id(("calculator-tab", modifier));
    let mut tab: PaletteTab = ui.data(|d| d.get_temp(tab_key)).unwrap_or_default();
    let tabs = [PaletteTab::Variables, PaletteTab::Functions, PaletteTab::Constants];
    let now = tabs.iter().position(|t| *t == tab).unwrap_or(0);
    if let Some(i) = segmented(ui, "calculator-tabs", &["Variables", "Functions", "Constants"], now, 340.0) {
        tab = tabs[i];
        ui.data_mut(|d| d.insert_temp(tab_key, tab));
    }
    ui.add_space(4.0);
    // It scrolls by itself, so that the expression stays in view above it.
    let palette = egui::ScrollArea::vertical().id_salt(("calculator-palette", modifier)).auto_shrink([false, false]);
    if let Some(ins) = palette.show(ui, |ui| calculator_palette(ui, &available, tab)).inner {
        let state = egui::TextEdit::load_state(ui.ctx(), expr_id);
        let len = draft.3.chars().count();
        let (from, to) = state
            .as_ref()
            .and_then(|s| s.cursor.char_range())
            .map_or((len, len), |r| (usize::from(r.primary.index).min(len), usize::from(r.secondary.index).min(len)));
        draft.3 = splice(&draft.3, from, to, &ins.text);
        let at = from.min(to) + ins.text.chars().count() - ins.back;
        let mut state = state.unwrap_or_default();
        state.cursor.set_char_range(Some(egui::text::CCursorRange::one(egui::text::CCursor::new(at))));
        state.store(ui.ctx(), expr_id);
        ui.memory_mut(|m| m.request_focus(expr_id));
    }
    ui.label(
        egui::RichText::new("Click to insert at the cursor. Hover a function to see its arguments, e.g. clamp(x, lo, hi).")
            .small()
            .color(ui.visuals().weak_text_color()),
    );
    ui.data_mut(|d| d.insert_temp(key, draft));
}

/// Properties of a face orientation modifier.
/// What a size modifier found: totals and the sizes of single elements, of the data as it is shown (transformed).
/// A panel's request to color the dataset by an attribute it made (kept for the caller, see [`take_color_ask`]).
#[derive(Clone, Default)]
pub(crate) struct ColorAsk(pub String);

/// The attribute the dataset is colored by now (put there for the panels, to mark the chip of it).
#[derive(Clone, Default)]
pub(crate) struct ColorNow(pub Option<String>);

/// What a panel asked to color by, if anything.
pub(crate) fn take_color_ask(ctx: &egui::Context) -> Option<String> {
    ctx.data_mut(|d| d.remove_temp::<ColorAsk>(egui::Id::NULL)).map(|a| a.0)
}

/// Rounded chips that color the dataset by what the modifier made: (the text, the attribute). Only those the data has are
/// offered.
pub(crate) fn color_chips(ui: &mut egui::Ui, chips: &[(String, String)], attrs: &[(String, (f32, f32))]) {
    let chips: Vec<&(String, String)> = chips.iter().filter(|c| attrs.iter().any(|a| a.0 == c.1)).collect();
    if chips.is_empty() {
        return;
    }
    let now = ui.ctx().data(|d| d.get_temp::<ColorNow>(egui::Id::NULL)).unwrap_or_default().0;
    form_row(ui, "Color by", |ui| {
        ui.horizontal_wrapped(|ui| {
            for (text, attribute) in chips {
                let on = now.as_deref() == Some(attribute.as_str());
                let fill = if on { ui.visuals().selection.bg_fill } else { egui::Color32::TRANSPARENT };
                let stroke = egui::Stroke::new(1.0, if on { ui.visuals().selection.bg_fill } else { egui::Color32::from_gray(80) });
                if ui
                    .add(egui::Button::new(text.as_str()).fill(fill).stroke(stroke).corner_radius(14.0))
                    .on_hover_text(format!("Color the dataset by {attribute}"))
                    .clicked()
                {
                    ui.ctx().data_mut(|d| d.insert_temp(egui::Id::NULL, ColorAsk(attribute.clone())));
                }
            }
        });
    });
}

pub(crate) fn size_panel(ui: &mut egui::Ui, enabled: &mut bool, size: Option<std::sync::Arc<kf_core::SizeReport>>, attrs: &[(String, (f32, f32))]) {
    use kf_core::SizeKind;
    enabled_row(
        ui,
        "Size",
        enabled,
        "Measures the data: its bounding box (extent, corners and center), surface area and (for a closed surface or a volume mesh) volume, and the sizes of the single elements. Volume meshes also get the volume and the shortest and longest edge of every cell as data: color by them, or threshold on them. Measured in the units of the coordinates.",
    );
    let Some(r) = size else {
        ui.weak("Nothing measured yet.");
        return;
    };
    let vector = |v: glam::Vec3| format!("{}, {}, {} {UNIT}", fmt_value(v.x), fmt_value(v.y), fmt_value(v.z));
    let extent = format!("{} × {} × {} {UNIT}", fmt_value(r.extent.x), fmt_value(r.extent.y), fmt_value(r.extent.z));
    let mut text = String::new();
    let mut rows: Vec<(&str, String)> = vec![("Extent", extent), ("Min", vector(r.min)), ("Max", vector(r.max)), ("Center", vector((r.min + r.max) * 0.5))];
    if section_copy(ui, "Bounding box") {
        text = rows.iter().map(|(n, v)| format!("{n}\t{v}\n")).collect();
    }
    for (n, v) in &rows {
        value_row(ui, n, v);
    }
    rows.clear();
    match r.kind {
        SizeKind::Points => rows.push(("Points", r.count.to_string())),
        SizeKind::Surface { closed } => {
            rows.push(("Triangles", r.count.to_string()));
            rows.push(("Surface area", area_text(r.area)));
            if let Some(v) = r.volume.filter(|_| closed) {
                rows.push(("Volume", volume_text(v)));
            }
        }
        SizeKind::Cells => {
            rows.push(("Cells", r.count.to_string()));
            rows.push(("Surface area", area_text(r.area)));
            if let Some(v) = r.volume {
                rows.push(("Volume", volume_text(v)));
            }
        }
    }
    section(ui, "Totals");
    for (n, v) in &rows {
        value_row(ui, n, v);
    }
    if matches!(r.kind, SizeKind::Surface { closed: false }) {
        ui.weak("Open surface: it encloses no volume.");
    }
    let mut table: Vec<(String, [f32; 3])> = vec![];
    if let Some(s) = r.cell_volume {
        table.push((format!("Volume ({UNIT}³)"), [s.min, s.mean, s.max]));
    }
    if let Some(s) = r.triangle_area {
        table.push((format!("Area ({UNIT}²)"), [s.min, s.mean, s.max]));
    }
    if let (Some(lo), Some(hi)) = (r.shortest_edge, r.longest_edge) {
        table.push((format!("Edge ({UNIT})"), [lo, (lo + hi) * 0.5, hi]));
    }
    if !table.is_empty() {
        section(ui, if r.kind == SizeKind::Cells { "Per cell" } else { "Per element" });
        let weak = |ui: &mut egui::Ui, t: &str| ui.label(egui::RichText::new(t).small().color(ui.visuals().weak_text_color()));
        egui::Grid::new("size-table").num_columns(4).striped(true).spacing(egui::vec2(14.0, 8.0)).show(ui, |ui| {
            ui.label("");
            for h in ["smallest", "average", "largest"] {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| weak(ui, h));
            }
            ui.end_row();
            for (name, v) in &table {
                ui.label(name);
                for x in v {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| ui.label(fmt_value(*x)));
                }
                ui.end_row();
            }
        });
        if table.iter().any(|t| t.0.starts_with("Edge")) {
            ui.label(egui::RichText::new("Edge: the average is halfway between the shortest and the longest.").small().color(ui.visuals().weak_text_color()));
        }
    }
    if r.kind == SizeKind::Cells {
        ui.add_space(6.0);
        let chips = [kf_core::size::CELL_VOLUME, kf_core::size::CELL_MIN_EDGE, kf_core::size::CELL_MAX_EDGE].map(|n| (n.to_string(), n.to_string()));
        color_chips(ui, &chips, attrs);
        caption(ui, "Also available in Threshold.");
    }
    if !text.is_empty() {
        ui.ctx().copy_text(text);
    }
}

pub(crate) fn quality_panel(ui: &mut egui::Ui, enabled: &mut bool, report: Option<std::sync::Arc<kf_core::QualityReport>>, attrs: &[(String, (f32, f32))]) {
    use kf_core::{EDGE_RATIO, MAX_ANGLE, MIN_ANGLE, SCALED_JACOBIAN};
    enabled_row(
        ui,
        "Element quality",
        enabled,
        "Measures the shape of every element. Volume meshes get the measures of every cell as data (color by them, or threshold on them to find the bad ones); a surface mesh gets, at each vertex, the worst value of the triangles that meet there. Sequences of surface meshes are summed up for the frame shown only.",
    );
    let Some(r) = report else {
        ui.weak("Nothing measured yet.");
        return;
    };
    ui.add_space(4.0);
    if r.inverted > 0 {
        notice(
            ui,
            Tone::Bad,
            &format!("{} of {} elements are flat or turned inside out", group_digits(r.inverted), group_digits(r.count)),
            "Scaled Jacobian of 0 or less",
        );
    } else {
        notice(ui, Tone::Good, &format!("All {} elements are valid", group_digits(r.count)), "None is flat or turned inside out.");
    }
    ui.add_space(6.0);
    let weak = |ui: &mut egui::Ui, text: &str| ui.label(egui::RichText::new(text).small().color(ui.visuals().weak_text_color()));
    egui::Grid::new("quality-table").num_columns(5).striped(true).spacing(egui::vec2(14.0, 8.0)).show(ui, |ui| {
        ui.label("");
        for h in ["smallest", "average", "largest", "ideal"] {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| weak(ui, h));
        }
        ui.end_row();
        type Bad = fn(&kf_core::Stat) -> bool;
        for (name, stat, hint, ideal, bad) in [
            (
                EDGE_RATIO,
                r.edge_ratio,
                "Longest edge over the shortest: 1 is best. Large values are needles and slivers.",
                "1",
                (|s: &kf_core::Stat| s.max > 10.0) as Bad,
            ),
            (
                SCALED_JACOBIAN,
                r.scaled_jacobian,
                "How square the corners are, the worst of them: 1 is best, 0 is flat, below 0 is inverted.",
                "1",
                (|s: &kf_core::Stat| s.min <= 0.0) as Bad,
            ),
            (
                MIN_ANGLE,
                r.min_angle,
                "The smallest angle between two edges of a face, in degrees. Small ones are bad.",
                "90\u{b0}",
                (|s: &kf_core::Stat| s.min < 20.0) as Bad,
            ),
            (
                MAX_ANGLE,
                r.max_angle,
                "The largest angle between two edges of a face, in degrees. Ones near 180 are bad.",
                "90\u{b0}",
                (|s: &kf_core::Stat| s.max > 160.0) as Bad,
            ),
        ] {
            let Some(s) = stat else { continue };
            ui.label(name).on_hover_text(hint);
            let color = if bad(&s) { egui::Color32::from_rgb(235, 180, 70) } else { ui.visuals().text_color() };
            for v in [s.min, s.mean, s.max] {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| ui.label(egui::RichText::new(fmt_value(v)).color(color)));
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| weak(ui, ideal));
            ui.end_row();
        }
    });
    if r.edge_ratio.is_some_and(|s| s.max > 10.0) {
        ui.add_space(4.0);
        ui.label(
            egui::RichText::new("Edge ratio is high: long, thin cells. Fine for layered meshes, but it can hurt accuracy elsewhere.")
                .small()
                .color(ui.visuals().weak_text_color()),
        );
    }
    ui.add_space(6.0);
    let chips = kf_core::QUALITY_NAMES.map(|n| (format!("Color by {n}"), n.to_string()));
    color_chips(ui, &chips, attrs);
}

/// `n` with a comma between the thousands: 43200 -> "43,200".
pub(crate) fn group_digits(n: usize) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

pub(crate) fn axes_panel(ui: &mut egui::Ui, enabled: &mut bool, a: &mut session::Axes, bounds: Option<Bounds>) {
    enabled_row(ui, "Axes", enabled, "A box around the data with numbered ticks. It is part of pictures and videos too.");
    ui.add_space(4.0);
    form_row(ui, "Show", |ui| {
        ui.checkbox(&mut a.box_lines, "Box").on_hover_text("The edges of the box around the data (those behind it are left out)");
        ui.checkbox(&mut a.ticks, "Ticks and labels");
    });
    form_row(ui, "Unit", |ui| {
        ui.add(egui::TextEdit::singleline(&mut a.unit).desired_width(48.0).hint_text("none").margin(egui::Margin::symmetric(8, 6)))
            .on_hover_text("Written after the numbers; the coordinates are not converted. Leave it empty for none.");
    });
    form_row(ui, "Label size", |ui| {
        fill_slider(ui, &mut a.size, 0.5..=4.0, "", 0.0);
    });
    form_row(ui, "Color", |ui| {
        ui.color_edit_button_srgb(&mut a.color).on_hover_text("Color of the lines");
        ui.label(egui::RichText::new(format!("#{:02X}{:02X}{:02X}", a.color[0], a.color[1], a.color[2])).monospace());
    });
    if let Some(b) = bounds {
        let d = b.max - b.min;
        ui.label(
            egui::RichText::new(format!("Extent {} × {} × {}", probe::exact(d.x), probe::exact(d.y), probe::exact(d.z))).color(ui.visuals().weak_text_color()),
        );
    }
}

pub(crate) fn face_orientation_panel(ui: &mut egui::Ui, enabled: &mut bool) {
    enabled_row(
        ui,
        "Face orientation",
        enabled,
        "Triangles seen from the front are green, seen from behind red. Handy for finding flipped faces and wrongly wound meshes.",
    );
}

/// Properties of a glyphs modifier: arrows for a vector attribute (`vx vy vz` and the like).
pub(crate) fn streaklines_panel(ui: &mut egui::Ui, enabled: &mut bool, s: &mut Streaklines, bounds: Option<Bounds>, animated: bool) {
    enabled_row(
        ui,
        "Streaklines",
        enabled,
        "The particles that are inside the box get a line from the moment they were first in it, following them for the frames chosen. New particles take the place of the ones whose lines ran out, so the box keeps releasing lines. A particle is followed by its place in the file, so the files must keep their particles in the same order. Only the first active streaklines modifier of a dataset is drawn.",
    );
    if !animated {
        ui.label("Streaklines follow particles from frame to frame, so they need a sequence.");
    }
    section(ui, "Source box");
    if let ClipShape::Box { center, size } = &mut s.region.shape {
        box_fields(ui, center, size, bounds);
    }
    section(ui, "Lines");
    form_row(ui, "Max lines", |ui| {
        ui.add_sized([80.0, 28.0], egui::DragValue::new(&mut s.count).range(1..=100_000).speed(1.0)).on_hover_text("At most this many lines at a time");
    });
    form_row(ui, "Keep for", |ui| {
        ui.add_sized([80.0, 28.0], egui::DragValue::new(&mut s.length).range(1..=10_000).speed(0.5))
            .on_hover_text("How many frames a line stays, counted from the frame its particle was first in the box");
        ui.label("frames");
    });
    form_row(ui, "Color", |ui| {
        color_row(ui, &mut s.color);
    });
    indented(ui, |ui| {
        ui.checkbox(&mut s.show_particles, "Show the particles").on_hover_text("Off: only the lines are drawn");
    });
    section(ui, "Viewport");
    indented(ui, |ui| {
        check_with_hint(ui, &mut s.region.show_widget, "Show box", "Drag the dots on its faces to resize it");
    });
    ui.add_space(4.0);
    ui.label(egui::RichText::new("A frame with another number of points starts the lines again.").small().color(ui.visuals().weak_text_color()));
}

/// Properties of a streamlines modifier: the vector to follow, and the box the lines start in.
pub(crate) fn streamlines_panel(ui: &mut egui::Ui, enabled: &mut bool, s: &mut Streamlines, bounds: Option<Bounds>, vectors: &[String]) {
    enabled_row(
        ui,
        "Streamlines",
        enabled,
        "Lines that follow a vector field (a velocity, say) through the cells of a volume mesh, started from points spread through a box. They end at the walls of the mesh and where the flow stops. Color them like any data. Only the first active streamlines modifier of a dataset is drawn.",
    );
    ui.horizontal(|ui| {
        ui.label("Vector");
        crate::ui::combo_id("streamlines_vector").selected_text(s.vector.as_deref().unwrap_or("choose…")).show_ui(ui, |ui| {
            for v in vectors {
                ui.selectable_value(&mut s.vector, Some(v.clone()), v);
            }
        });
    });
    ui.label("Seeds in the box");
    if let ClipShape::Box { center, size } = &mut s.region.shape {
        box_panel(ui, &mut s.region.show_widget, center, size, bounds);
    }
    ui.horizontal(|ui| {
        ui.selectable_value(&mut s.jittered, false, "Grid").on_hover_text("A seed in the middle of every cell of a grid through the box");
        ui.selectable_value(&mut s.jittered, true, "Jittered").on_hover_text("Seeds at random places, spread evenly through the box but not in rows");
    });
    if s.jittered {
        ui.horizontal(|ui| {
            ui.add(egui::DragValue::new(&mut s.seeds).range(1..=MAX_STREAM_SEEDS).speed(1.0).prefix("seeds "));
            ui.add(egui::DragValue::new(&mut s.jitter_seed).speed(1.0).prefix("seed number "))
                .on_hover_text("Decides where the seeds are. They stay there while the frames change; another number places them anew.");
            if ui.button("Reshuffle").on_hover_text("Place the seeds anew").clicked() {
                s.jitter_seed = s.jitter_seed.wrapping_add(1);
            }
        });
    } else {
        ui.horizontal(|ui| {
            for (n, axis) in s.grid.iter_mut().zip(["x", "y", "z"]) {
                ui.add(egui::DragValue::new(n).range(1..=MAX_STREAM_GRID).speed(0.1).prefix(format!("{axis} ")))
                    .on_hover_text(format!("Cells along {axis}, with a seed in the middle of each"));
            }
        });
        let total: usize = s.grid.iter().map(|&n| n as usize).product();
        if total > MAX_STREAM_SEEDS as usize {
            ui.weak(format!("{total} cells: only the first {MAX_STREAM_SEEDS} get a seed"));
        } else {
            ui.weak(format!("{total} seeds"));
        }
    }
    ui.horizontal(|ui| {
        let mut cut = s.cutoff.is_some();
        if ui.checkbox(&mut cut, "Cutoff length").on_hover_text("No line runs longer than this from its seed, in each direction").changed() {
            s.cutoff = cut.then(|| bounds.map_or(1.0, |b| (b.max - b.min).max_element() * 0.25).max(1e-6));
        }
        if let Some(c) = &mut s.cutoff {
            let speed = bounds.map_or(0.01, |b| (b.max - b.min).max_element() * 0.005).max(1e-6);
            ui.add(egui::DragValue::new(c).range(1e-9..=1e12).speed(speed));
        }
    });
    ui.checkbox(&mut s.show_seeds, "Show seeds").on_hover_text("Mark the points the lines start from");
    ui.checkbox(&mut s.show_data, "Show data").on_hover_text("Off: only the lines are drawn, the mesh steps aside");
    ui.checkbox(&mut s.both, "Also backwards").on_hover_text("Follow the flow back to where it came from as well as forward");
}

pub(crate) fn outliers_panel(ui: &mut egui::Ui, enabled: &mut bool, o: &mut Outliers, bounds: Option<Bounds>, attrs: &[(String, (f32, f32))]) {
    enabled_row(
        ui,
        "Outliers",
        enabled,
        "Marks the points of a cloud that look wrong, in the frame shown. All points are checked, also those that clips and thresholds hide. The marks are not part of renders and videos. Only the first active outliers modifier of a dataset is used.",
    );
    ui.add_space(4.0);
    ui.label(egui::RichText::new("Flag points that are").color(ui.visuals().weak_text_color()));
    let col = 190.0;
    check_row(ui, &mut o.broken, "Not a number", "A coordinate or a value is NaN or infinite", col, |ui| {
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.label(egui::RichText::new("NaN or infinite").color(ui.visuals().weak_text_color()))
        });
    });
    let far = o.far;
    check_row(
        ui,
        &mut o.far,
        "Far from the rest",
        "Where the rest is: the box around all but the outermost 0.5 % along each axis. It is found anew in every frame, so a spreading flow takes it along.",
        col,
        |ui| {
            ui.add_enabled(far, egui::DragValue::new(&mut o.reach).range(0.0..=1000.0).speed(0.01).fixed_decimals(2))
                .on_hover_text("How far away a point has to be, in longest sides of that box");
            ui.label("\u{d7} dataset size");
        },
    );
    // What can be looked at: the vectors (by their length) and the scalars (not the parts of a vector, and not the
    // lengths that are made of them).
    let names: Vec<String> = attrs.iter().map(|a| a.0.clone()).collect();
    let groups = kf_core::vector_groups(&names);
    let vectors: Vec<String> = groups.iter().map(|g| g.0.clone()).collect();
    let scalars: Vec<String> = names
        .iter()
        .enumerate()
        .filter(|(i, n)| !groups.iter().any(|g| g.1.contains(i)) && !vectors.iter().any(|v| **n == kf_core::magnitude_name(v)))
        .map(|(_, n)| n.clone())
        .collect();
    let is_vector = o.attribute.as_ref().is_some_and(|a| vectors.contains(a));
    ui.add_enabled_ui(!vectors.is_empty() || !scalars.is_empty(), |ui| {
        let above = o.above;
        check_row(
            ui,
            &mut o.above,
            if is_vector { "Faster than" } else { "Above" },
            "The value of the attribute (for a vector: its length) is above a limit",
            col,
            |ui| {
                ui.add_enabled(above, egui::DragValue::new(&mut o.ceiling).speed(0.1));
                if is_vector {
                    ui.label(format!("{UNIT}/frame"));
                }
            },
        );
        let below = o.below;
        check_row(ui, &mut o.below, "Low values of", "The value of the attribute is below a limit", 130.0, |ui| {
            crate::ui::combo_id("outlier-attribute")
                .width(60.0)
                .selected_text(o.attribute.clone().unwrap_or_else(|| "(choose)".into()))
                .show_ui(ui, |ui| {
                    for v in vectors.iter().chain(&scalars) {
                        let text = if vectors.contains(v) { format!("{v} (length)") } else { v.clone() };
                        ui.selectable_value(&mut o.attribute, Some(v.clone()), text);
                    }
                })
                .response
                .on_hover_text("The attribute that \"Faster than\", \"Above\" and \"Low values\" look at");
            ui.label("below");
            ui.add_enabled(below, egui::DragValue::new(&mut o.floor).speed(0.1));
        });
    });
    ui.checkbox(&mut o.outside, "Outside a box").on_hover_text("For a tank or domain whose size you know");
    if o.outside
        && let ClipShape::Box { center, size } = &mut o.region.shape
    {
        box_panel(ui, &mut o.region.show_widget, center, size, bounds);
    }
}

/// What the panel of an outliers modifier was asked to do.
pub(crate) enum OutlierAction {
    FindFirst(u64),
    Stop(u64),
    Probe(u64, usize),
    Frame(Bounds),
}

/// How many of the points found are listed.
pub(crate) const LISTED_OUTLIERS: usize = 8;

/// What an outliers modifier found in one dataset.
pub(crate) fn outlier_results(ui: &mut egui::Ui, info: &session::OutlierInfo, named: bool) -> Option<OutlierAction> {
    let mut action = None;
    let r = &info.report;
    ui.separator();
    if named {
        ui.strong(&info.name);
    }
    if r.total == 0 {
        ui.label("None in this frame.");
    } else {
        ui.colored_label(egui::Color32::from_rgb(240, 110, 100), format!("{} outlier(s) in this frame", r.total));
    }
    let counts: Vec<String> = [(r.broken, "not a number"), (r.far, "far away"), (r.outside, "outside the box"), (r.high, "too high"), (r.low, "too low")]
        .iter()
        .filter(|c| c.0 > 0)
        .map(|c| format!("{} {}", c.0, c.1))
        .collect();
    if !counts.is_empty() {
        ui.weak(counts.join(", "));
    }
    if let (Some(hi), Some(lo)) = (r.highest, r.lowest) {
        ui.weak(format!("highest: {}, lowest: {}", fmt_value(hi), fmt_value(lo)));
    }
    for f in r.found.iter().take(LISTED_OUTLIERS) {
        if ui.link(format!("#{}  {}", f.index, outliers::reasons(f.why))).on_hover_text("Probe this point").clicked() {
            action = Some(OutlierAction::Probe(info.dataset, f.index as usize));
        }
    }
    if r.total > LISTED_OUTLIERS {
        ui.weak(format!("and {} more", r.total - LISTED_OUTLIERS));
    }
    if r.total > r.found.len() {
        ui.weak(format!("The first {} are marked in the view.", r.found.len()));
    }
    if !r.bounds.is_empty() && ui.button("Frame them").on_hover_text("Turn the view to the outliers").clicked() {
        action = Some(OutlierAction::Frame(r.bounds.transformed(&info.model)));
    }
    if info.animated {
        match info.searching {
            Some((done, total)) => {
                ui.add(egui::ProgressBar::new(done as f32 / total.max(1) as f32).text(format!("{done} of {total} frames")));
                if ui.button("Stop").clicked() {
                    action = Some(OutlierAction::Stop(info.dataset));
                }
            }
            None => {
                if ui
                    .button("Jump to first frame with outliers")
                    .on_hover_text("Reads the sequence from the start until a frame has one. Calculator attributes are not looked at.")
                    .clicked()
                {
                    action = Some(OutlierAction::FindFirst(info.dataset));
                }
                if let Some(text) = &info.searched {
                    ui.weak(text);
                }
            }
        }
    }
    action
}

pub(crate) fn isosurface_panel(
    ui: &mut egui::Ui,
    enabled: &mut bool,
    x: &mut Isosurface,
    attrs: &[(String, (f32, f32))],
    hist: Option<session::ThresholdHistogram>,
) {
    enabled_row(
        ui,
        "Iso-surface",
        enabled,
        "The surface inside the cells of a volume mesh where an attribute has one value (a pressure of 1, a vortex strength of 5). It carries the data of the mesh, so it can be colored by any of it. A calculated attribute works too.",
    );
    if attrs.is_empty() {
        ui.label("This dataset has no attributes to cut a surface through.");
        return;
    }
    let names: Vec<String> = attrs.iter().map(|a| a.0.clone()).collect();
    let before = x.attribute.clone();
    ui.add_space(4.0);
    form_row(ui, "Attribute", |ui| {
        attribute_picker(ui, "iso attribute", &names, &mut x.attribute);
    });
    let range = attrs.iter().find(|(n, _)| Some(n) == x.attribute.as_ref()).map(|a| a.1);
    let (lo, hi) = range.filter(|(lo, hi)| lo.is_finite() && hi.is_finite() && hi > lo).unwrap_or((0.0, 1.0));
    let ranged = range.is_some_and(|(lo, hi)| lo.is_finite() && hi.is_finite() && hi > lo);
    // A level typed for one quantity means nothing for another: start in the middle of the values.
    if x.attribute != before && ranged {
        for l in &mut x.levels {
            l.value = (lo + hi) * 0.5;
        }
    }
    let name = x.attribute.clone().unwrap_or_default();
    if let Some(h) = hist.as_ref().filter(|h| h.axis[1] > h.axis[0]) {
        let mut values: Vec<f32> = x.levels.iter().map(|l| l.value).collect();
        if hist::show_levels(ui, "iso-hist", &h.counts, h.axis, &mut values, &LEVEL_COLORS, false) {
            for (l, v) in x.levels.iter_mut().zip(values) {
                l.value = v;
            }
        }
        let weak = |ui: &mut egui::Ui, text: String| ui.label(egui::RichText::new(text).small().color(ui.visuals().weak_text_color()));
        ui.horizontal(|ui| {
            weak(ui, fmt_value(h.axis[0]));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                weak(ui, fmt_value(h.axis[1]));
                ui.centered_and_justified(|ui| weak(ui, format!("{name} in this frame")));
            });
        });
    }
    section(ui, "Levels");
    let mut remove = None;
    let several = x.levels.len() > 1;
    for (i, l) in x.levels.iter_mut().enumerate() {
        ui.horizontal(|ui| {
            let (dot, _) = ui.allocate_exact_size(egui::vec2(18.0, 18.0), egui::Sense::hover());
            ui.painter().circle_filled(dot.center(), 6.0, LEVEL_COLORS[i % LEVEL_COLORS.len()]);
            let gap = ui.spacing().item_spacing.x;
            let width = ((ui.available_width() - 30.0 - 2.0 * gap) * 0.5).max(60.0);
            let step = if ranged { ((hi - lo) / 200.0).max(1e-9) } else { 0.01 };
            ui.add_sized([width, 28.0], egui::DragValue::new(&mut l.value).speed(step).prefix(format!("{name}  ")).max_decimals(6));
            ui.add_sized([width, 28.0], egui::DragValue::new(&mut l.opacity).range(0.0..=1.0).speed(0.01).fixed_decimals(2).prefix("opacity  "));
            if several && crate::ui::x_button(ui, crate::ui::XKind::Delete).on_hover_text("Remove this level").clicked() {
                remove = Some(i);
            }
        });
    }
    if let Some(i) = remove {
        x.levels.remove(i);
    }
    if x.levels.len() < MAX_ISO_LEVELS {
        indented(ui, |ui| {
            if ui
                .add(egui::Button::new(egui::RichText::new("+ Add level").color(ui.visuals().hyperlink_color)).frame(false))
                .on_hover_text("Another surface, at another value")
                .clicked()
            {
                let last = x.levels.last().map_or((lo + hi) * 0.5, |l| l.value);
                // (Halfway between the last level and the top, or the bottom when the last is already near the top.)
                let value = if last < (lo + hi) * 0.5 + (hi - lo) * 0.4 { (last + hi) * 0.5 } else { (last + lo) * 0.5 };
                x.levels.push(IsoLevel { value, opacity: 1.0 });
            }
        });
    }
    if ranged && hist.is_none() {
        ui.label(egui::RichText::new(format!("{name} runs from {} to {}", fmt_value(lo), fmt_value(hi))).small().color(ui.visuals().weak_text_color()));
    }
    section(ui, "Appearance");
    ui.checkbox(&mut x.smooth, "Smooth shading").on_hover_text("Shade from the normals at the vertices, so the facets do not show");
    ui.checkbox(&mut x.hide_data, "Hide the data, show only the surfaces").on_hover_text("Show only the surface, not the mesh it lies in");
}

pub(crate) fn displace_panel(ui: &mut egui::Ui, enabled: &mut bool, x: &mut Displace, bounds: Option<Bounds>, attrs: &[(String, (f32, f32))]) {
    enabled_row(
        ui,
        "Displace",
        enabled,
        "Moves every point by its value of a vector, such as the displacement of a structural analysis, times a factor. Clips, slices, glyphs, sizes and probing work on the moved shape. Calculators keep seeing the points as loaded. Volume meshes need a vector at their points.",
    );
    let names: Vec<String> = attrs.iter().map(|a| a.0.clone()).collect();
    let groups = kf_core::vector_groups(&names);
    if groups.is_empty() {
        ui.label("There is no vector attribute here (three attributes like ux, uy, uz).");
        return;
    }
    ui.add_space(4.0);
    form_row(ui, "Vector", |ui| {
        row_combo(ui, "displace-vector", x.vector.clone().unwrap_or_else(|| "(choose)".to_string())).show_ui(ui, |ui| {
            for (name, _) in &groups {
                ui.selectable_value(&mut x.vector, Some(name.clone()), name);
            }
        });
    });
    // The longest vector, from the ranges of its length or else of its components.
    let longest = x.vector.as_ref().and_then(|v| {
        let range = |n: &str| attrs.iter().find(|a| a.0 == n).map(|a| a.1.0.abs().max(a.1.1.abs()));
        range(&kf_core::magnitude_name(v))
            .or_else(|| groups.iter().find(|g| g.0 == *v).and_then(|g| g.1.iter().filter_map(|&i| range(&names[i])).reduce(f32::max)))
    });
    let size = bounds.filter(|b| !b.is_empty()).map(|b| (b.max - b.min).length());
    let visible = longest.zip(size).filter(|(l, s)| *l > 0.0 && *s > 0.0).map(|(l, s)| round_factor(0.1 * s / l));
    let speed = (x.factor.abs() * 0.01).max(0.01);
    form_row(ui, "Scale", |ui| {
        ui.add_sized([80.0, 28.0], egui::DragValue::new(&mut x.factor).speed(speed).prefix("\u{d7}  ").max_decimals(4));
        if chip(ui, "True size").on_hover_text("Factor 1: the shape as it really is").clicked() {
            x.factor = 1.0;
        }
        if ui
            .add_enabled(
                visible.is_some(),
                egui::Button::new("Exaggerate").fill(egui::Color32::from_white_alpha(10)).stroke(egui::Stroke::NONE).corner_radius(6.0),
            )
            .on_hover_text("A factor that makes the largest movement about a tenth of the size of the data")
            .clicked()
            && let Some(f) = visible
        {
            x.factor = f;
        }
    });
    if let Some((l, s)) = longest.zip(size).filter(|(_, s)| *s > 0.0) {
        let shift = l * x.factor.abs();
        caption(ui, &format!("Largest shift {} {UNIT}, {}% of the model's size", fmt_value(shift), fmt_value(shift / s * 100.0)));
    }
}

/// `f` to two significant digits, as one would type it.
pub(crate) fn round_factor(f: f32) -> f32 {
    if !(f.is_finite() && f > 0.0) {
        return 1.0;
    }
    let unit = 10f32.powi(f.log10().floor() as i32 - 1);
    if unit >= 1.0 { (f / unit).round() * unit } else { (f / unit).round() / (1.0 / unit).round() }
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn compare_panel(
    ui: &mut egui::Ui,
    id: u64,
    enabled: &mut bool,
    c: &mut Compare,
    attrs: &[(String, (f32, f32))],
    others: &[(u64, String, Option<std::path::PathBuf>, Vec<String>)],
    errors: &[(String, String)],
    animated: bool,
) {
    enabled_row(
        ui,
        "Compare",
        enabled,
        "Sets an attribute against the same attribute of another sequence, or single file, of particles or of a surface (frame by frame: the frames with the same number), and makes the difference an attribute of this one, to color, cut, plot and so on. The other sequence has other particles or vertices: its values are brought to the places of these, from the particles around, or from the surface under them. Both sit where their transforms put them.",
    );
    // (A restored session names the other sequence by its first file.)
    let chosen = c.other.filter(|id| others.iter().any(|o| o.0 == *id)).or_else(|| others.iter().find(|o| c.file.is_some() && o.2 == c.file).map(|o| o.0));
    if others.is_empty() {
        ui.label(if animated { "There is no other sequence to compare with." } else { "There is no other single file to compare with." });
        return;
    }
    ui.add_space(4.0);
    form_row(ui, "Compare with", |ui| {
        row_combo(ui, ("compare-other", id), chosen.and_then(|id| others.iter().find(|o| o.0 == id)).map_or_else(|| "(choose)".to_string(), |o| o.1.clone()))
            .show_ui(ui, |ui| {
                for (other, name, file, _) in others {
                    if ui.selectable_label(chosen == Some(*other), name).clicked() {
                        (c.other, c.file) = (Some(*other), file.clone());
                    }
                }
            });
    });
    // What both have: a vector is one entry, with a second drop-down for its length or one of its components.
    let chosen = c.other.filter(|id| others.iter().any(|o| o.0 == *id)).or(chosen);
    let theirs = chosen.and_then(|id| others.iter().find(|o| o.0 == id)).map(|o| &o.3[..]).unwrap_or(&[]);
    let common: Vec<String> = attrs.iter().map(|a| a.0.clone()).filter(|n| theirs.contains(n)).collect();
    // (Another sequence may not have what was chosen.)
    if chosen.is_some() && c.attribute.as_ref().is_none_or(|a| !common.contains(a)) {
        c.attribute = common.iter().find(|n| *n != "id").or(common.first()).cloned();
    }
    form_row(ui, "Attribute", |ui| {
        attribute_picker(ui, &format!("compare-attribute-{id}"), &common, &mut c.attribute);
    });
    if chosen.is_some() && common.is_empty() {
        ui.label("The two have no attribute in common.");
    }
    form_row(ui, "Values from", |ui| {
        let now = usize::from(c.method == CompareMethod::Nearest);
        if let Some(i) = segmented(ui, "compare-method", &["Average", "Nearest"], now, 410.0) {
            c.method = if i == 0 { CompareMethod::Average } else { CompareMethod::Nearest };
        }
    });
    caption(
        ui,
        if c.method == CompareMethod::Average {
            "A weighted average of the ones around, the nearer the heavier: smooth wherever they are laid out."
        } else {
            "The value of the nearest one: exact, but as jumpy as they are."
        },
    );
    form_row(ui, "Reach", |ui| {
        ui.add_sized([80.0, 28.0], egui::DragValue::new(&mut c.reach).range(0.5..=20.0).speed(0.05).max_decimals(2))
            .on_hover_text("How far a particle or surface of the other sequence counts, in times the usual distance between its particles (or the length of an edge of its surface). Larger smooths more and fills gaps; smaller is truer to the places.");
        ui.label("\u{d7} cell spacing");
    });
    section(ui, "Result");
    form_row(ui, "Name", |ui| {
        let auto = c.difference_name();
        ui.add(egui::TextEdit::singleline(&mut c.name).hint_text(auto).desired_width(f32::INFINITY).margin(egui::Margin::symmetric(8, 6)));
    });
    if let (Some(a), Some(other)) = (&c.attribute, chosen.and_then(|id| others.iter().find(|o| o.0 == id))) {
        caption(ui, &format!("= {a} here \u{2212} {a} in {}", other.1));
    }
    indented(ui, |ui| {
        let what = c.attribute.clone().unwrap_or_default();
        ui.checkbox(&mut c.keep_other, format!("Also add the other's {what}"))
            .on_hover_text("Also makes an attribute with the values of the other sequence at these places");
    });
    form_row(ui, "Out of reach", |ui| {
        let before = c.uncovered;
        let now = match before {
            Uncovered::Hide => 0,
            Uncovered::Color(_) => 1,
            Uncovered::Zero => 2,
        };
        if let Some(i) = segmented(ui, "compare-uncovered", &["Hide", "Color", "Zero"], now, 410.0) {
            c.uncovered = match i {
                0 => Uncovered::Hide,
                1 if matches!(before, Uncovered::Color(_)) => before,
                1 => Uncovered::Color(Uncovered::GREY),
                _ => Uncovered::Zero,
            };
        }
    });
    indented(ui, |ui| {
        if let Uncovered::Color(rgb) = &mut c.uncovered {
            ui.color_edit_button_srgb(rgb);
        }
    });
    caption(
        ui,
        match c.uncovered {
            Uncovered::Hide => "Places with no match nearby are hidden.",
            Uncovered::Color(_) => "Places with no match nearby get a color of their own, whatever is colored.",
            Uncovered::Zero => "Places with no match nearby get a difference of 0.",
        },
    );
    for (dataset, message) in errors {
        ui.colored_label(egui::Color32::LIGHT_RED, format!("{dataset}: {message}"));
    }
    ui.add_space(6.0);
    notice(ui, Tone::Warn, "Frames are matched by number", "A frame waits until the other's is read.");
}

/// The fields a gradient can be taken of: the vectors by their group name, then the scalars that are no part of one.
pub(crate) fn gradient_fields(attrs: &[(String, (f32, f32))], made: &[String]) -> Vec<(String, bool)> {
    let names: Vec<String> = attrs.iter().map(|a| a.0.clone()).filter(|n| !made.contains(n)).collect();
    let groups = kf_core::vector_groups(&names);
    let vectors: Vec<String> = groups.iter().map(|g| g.0.clone()).collect();
    let scalars = names
        .iter()
        .enumerate()
        .filter(|(i, n)| !groups.iter().any(|g| g.1.contains(i)) && !vectors.iter().any(|v| **n == kf_core::magnitude_name(v)))
        .map(|(_, n)| (n.clone(), false));
    vectors.iter().map(|v| (v.clone(), true)).chain(scalars).collect()
}

pub(crate) fn gradient_panel(ui: &mut egui::Ui, enabled: &mut bool, g: &mut session::Gradient, attrs: &[(String, (f32, f32))], made: &[String]) {
    use kf_core::gradient::Method;
    enabled_row(
        ui,
        "Gradient",
        enabled,
        "Works out how a field changes from cell to cell of a volume mesh. For a vector (a velocity) it makes the vorticity, the Q-criterion and lambda2 that show vortices, and the divergence and the whole gradient tensor if asked; for a scalar (a pressure) its gradient as a vector. The results are data on the cells: color by them, cut iso-surfaces through them (Q-criterion above 0, lambda2 below 0), threshold on them. Works on the data in the files, not on what other modifiers made.",
    );
    let fields = gradient_fields(attrs, made);
    if fields.is_empty() {
        ui.label("There is no data to differentiate.");
        return;
    }
    let is_vector = g.attribute.as_ref().is_some_and(|a| fields.iter().any(|f| f.0 == *a && f.1));
    ui.add_space(4.0);
    form_row(ui, "Field", |ui| {
        row_combo(ui, "gradient field", g.attribute.clone().unwrap_or_else(|| "(choose)".into())).show_ui(ui, |ui| {
            for (name, vector) in &fields {
                ui.selectable_value(&mut g.attribute, Some(name.clone()), if *vector { format!("{name} (vector)") } else { name.clone() });
            }
        });
    });
    form_row(ui, "Method", |ui| {
        if let Some(i) = segmented(ui, "gradient-method", &["Green\u{2013}Gauss", "Least squares"], usize::from(g.method == Method::LeastSquares), 410.0) {
            g.method = if i == 0 { Method::GreenGauss } else { Method::LeastSquares };
        }
    });
    caption(
        ui,
        if g.method == Method::GreenGauss {
            "The field's value on each face times the face's area, summed over the faces (OpenFOAM's Gauss linear)."
        } else {
            "Least squares copes better with skewed cells."
        },
    );
    let field = g.attribute.clone().unwrap_or_default();
    if is_vector {
        section(ui, "Compute");
        let line = |ui: &mut egui::Ui, on: &mut bool, label: &str, name: String, hint: &str| {
            ui.horizontal(|ui| {
                ui.checkbox(on, label).on_hover_text(hint);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(egui::RichText::new(name).monospace().color(ui.visuals().weak_text_color()))
                });
            });
        };
        line(
            ui,
            &mut g.outputs.q,
            "Q criterion",
            "Q".into(),
            "Where it is positive the flow turns more than it is stretched: vortices (iso-surfaces at a small positive value)",
        );
        line(ui, &mut g.outputs.vorticity, "Vorticity", "vorticity".into(), "The curl of the vector, as vorticity_x, _y, _z and its magnitude");
        line(
            ui,
            &mut g.outputs.lambda2,
            "\u{3bb}\u{2082}",
            "lambda2".into(),
            "The middle eigenvalue of S\u{b2} + \u{3a9}\u{b2}: where it is negative, there is a vortex core (iso-surfaces at a small negative value)",
        );
        line(
            ui,
            &mut g.outputs.divergence,
            "Divergence",
            kf_core::gradient::DIVERGENCE.into(),
            "How much the vector spreads out: about 0 for an incompressible flow",
        );
        line(
            ui,
            &mut g.outputs.tensor,
            "Gradient tensor",
            format!("grad_{field}_xx \u{2026} zz"),
            "All nine derivatives as grad_<name>_xx ... zz, which the calculator's tensor functions read",
        );
    } else if g.attribute.is_some() {
        ui.add_space(4.0);
        ui.weak(format!("The gradient of a scalar is a vector: grad_{field}_x, _y, _z and its magnitude."));
    }
    ui.add_space(6.0);
    let mut chips: Vec<(String, String)> = vec![];
    if is_vector {
        for (on, text, name) in [
            (g.outputs.q, "Q criterion".to_string(), kf_core::gradient::Q_CRITERION.to_string()),
            (g.outputs.vorticity, "vorticity".to_string(), kf_core::magnitude_name("vorticity")),
            (g.outputs.lambda2, "lambda2".to_string(), kf_core::gradient::LAMBDA2.to_string()),
            (g.outputs.divergence, "divergence".to_string(), kf_core::gradient::DIVERGENCE.to_string()),
        ] {
            if on {
                chips.push((text, name));
            }
        }
    } else if g.attribute.is_some() {
        chips.push((format!("grad_{field}"), kf_core::magnitude_name(&format!("grad_{field}"))));
    }
    color_chips(ui, &chips, attrs);
    ui.add_space(6.0);
    notice(ui, Tone::Warn, "Uses the cells as in the file", "Before Transform. Zero gradient at the boundary.");
}

/// A number for a result: enough digits to be useful, and the exponent form for the very large and small.
fn number(v: f64) -> String {
    if v == 0.0 || (1e-3..1e6).contains(&v.abs()) { format!("{v:.6}").trim_end_matches('0').trim_end_matches('.').to_string() } else { format!("{v:.5e}") }
}

pub(crate) fn integrate_panel(
    ui: &mut egui::Ui,
    enabled: &mut bool,
    x: &mut session::Integrate,
    attrs: &[(String, (f32, f32))],
    result: Option<Result<std::sync::Arc<session::IntegralReport>, String>>,
    has_volume: bool,
    bounds: Option<Bounds>,
) {
    use session::IntegrateOver;
    enabled_row(
        ui,
        "Integral",
        enabled,
        "Adds up a field over the data: its integral, and its mean weighted by area or volume. Over the cells of a volume mesh (or the cells a threshold keeps) it is a volume integral; over a surface, an area integral. A plane through a volume mesh, or an iso-surface in it, gives the integral over that face, and for a vector the flux through it: the mass or volume flow rate for a velocity. Worked out on the data as it is in the file (a transform is not applied).",
    );
    let fields = gradient_fields(attrs, &[]);
    if fields.is_empty() {
        ui.label("There is no data to integrate.");
        return;
    }
    ui.add_space(4.0);
    form_row(ui, "Field", |ui| {
        row_combo(ui, "integral field", x.attribute.clone().unwrap_or_else(|| "(choose)".into())).show_ui(ui, |ui| {
            for (name, vector) in &fields {
                ui.selectable_value(&mut x.attribute, Some(name.clone()), if *vector { format!("{name} (vector)") } else { name.clone() });
            }
        });
    });
    let kind = match x.over {
        IntegrateOver::Data => 0,
        IntegrateOver::Plane { .. } => 1,
        IntegrateOver::Iso { .. } => 2,
    };
    let mut chosen = kind;
    form_row(ui, "Over", |ui| {
        let options: Vec<&str> = if has_volume { vec!["Cells", "Plane", "Iso-surface"] } else { vec!["Surface"] };
        if let Some(i) = segmented(ui, "integral-over", &options, kind.min(options.len() - 1), 410.0) {
            chosen = i;
        }
    });
    if chosen != kind {
        let middle = bounds.map_or(Vec3::ZERO, |b| (b.min + b.max) * 0.5);
        x.over = match chosen {
            1 => IntegrateOver::Plane { origin: middle, normal: Vec3::X },
            2 => {
                let attribute = fields.iter().find(|f| !f.1).map(|f| f.0.clone());
                let level = attribute.as_ref().and_then(|a| attrs.iter().find(|n| n.0 == *a)).map_or(0.0, |n| (n.1.0 + n.1.1) * 0.5);
                IntegrateOver::Iso { attribute, level }
            }
            _ => IntegrateOver::Data,
        };
    }
    match &mut x.over {
        IntegrateOver::Data => {}
        IntegrateOver::Plane { origin, normal } => {
            let span = bounds.map_or(1.0, |b| b.radius()).max(1e-6);
            form_row(ui, "Origin", |ui| {
                xyz(ui, origin, f64::from(span * 0.005), None);
            });
            form_row(ui, "Normal", |ui| {
                xyz(ui, normal, 0.01, None);
            });
            indented(ui, |ui| {
                for (label, axis) in [("X", Vec3::X), ("Y", Vec3::Y), ("Z", Vec3::Z)] {
                    if chip(ui, label).on_hover_text("Normal along this axis").clicked() {
                        *normal = axis;
                    }
                }
            });
        }
        IntegrateOver::Iso { attribute, level } => {
            let scalars: Vec<String> = attrs.iter().map(|a| a.0.clone()).collect();
            form_row(ui, "Attribute", |ui| {
                attribute_picker(ui, "integral iso attribute", &scalars, attribute);
            });
            form_row(ui, "Level", |ui| {
                let range = attribute.as_ref().and_then(|a| attrs.iter().find(|n| n.0 == *a)).map(|n| n.1);
                let step = range.map_or(0.01, |(lo, hi)| ((hi - lo) / 200.0).max(1e-9));
                ui.add_sized([120.0, 28.0], egui::DragValue::new(level).speed(step));
            });
        }
    }
    match result {
        None => {
            ui.add_space(4.0);
            ui.weak(if x.attribute.is_none() { "Choose a field." } else { "Nothing worked out yet." });
        }
        Some(Err(e)) => {
            ui.add_space(4.0);
            notice(ui, Tone::Bad, &e, "");
        }
        Some(Ok(r)) => {
            let i = &r.integral;
            section(ui, "Domain");
            value_row(ui, if r.volume { "Volume" } else { "Area" }, &number(i.measure));
            value_row(ui, if r.volume { "Cells" } else { "Triangles" }, &group_digits(i.count));
            if i.count == 0 {
                ui.weak(format!("There is nothing of {} to integrate over.", r.over));
            }
            if section_copy(ui, "Result") {
                ui.ctx().copy_text(r.text());
            }
            let weak = |ui: &mut egui::Ui, t: &str| ui.label(egui::RichText::new(t).small().color(ui.visuals().weak_text_color()));
            egui::Grid::new("integral values").num_columns(3).striped(true).spacing(egui::vec2(14.0, 8.0)).show(ui, |ui| {
                ui.label("");
                for h in ["integral", "mean"] {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| weak(ui, h));
                }
                ui.end_row();
                let row = |ui: &mut egui::Ui, name: &str, total: f64, mean: f64| {
                    ui.label(name);
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| ui.label(number(total)));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| ui.label(number(mean)));
                    ui.end_row();
                };
                for ((name, total), mean) in r.names.iter().zip(&i.totals).zip(i.means()) {
                    row(ui, name, *total, mean);
                }
                if let (Some(m), Some(mean)) = (i.magnitude, i.mean_magnitude()) {
                    row(ui, &format!("|{}|", r.attribute), m, mean);
                }
            });
            if let Some(flux) = i.flux {
                ui.add_space(4.0);
                value_row(ui, "Flux", &number(flux));
                ui.weak(match &x.over {
                    IntegrateOver::Plane { .. } => "Positive towards where the normal points.",
                    _ => "Positive towards higher values of the attribute.",
                });
            }
            if i.magnitude.is_some() {
                ui.add_space(4.0);
                ui.label(
                    egui::RichText::new(format!("Mean of |{0}| is the mean speed, not |mean {0}|.", r.attribute)).small().color(ui.visuals().weak_text_color()),
                );
            }
        }
    }
}

pub(crate) fn pathlines_panel(ui: &mut egui::Ui, enabled: &mut bool, p: &mut Pathlines, animated: bool, path_break: Option<i64>) {
    enabled_row(
        ui,
        "Pathlines",
        enabled,
        "A line through the positions that some particles had in the last frames, up to the frame shown. A particle is followed by its place in the file, so the files must keep their particles in the same order. Only the first active pathlines modifier of a dataset is drawn.",
    );
    if !animated {
        ui.label("Pathlines follow particles from frame to frame, so they need a sequence.");
    }
    ui.add_space(4.0);
    form_row(ui, "Particles", |ui| {
        ui.add_sized([80.0, 28.0], egui::DragValue::new(&mut p.count).range(1..=100_000).speed(1.0))
            .on_hover_text("How many particles get a path; they are spread evenly through the data");
        ui.label("picked evenly");
    });
    form_row(ui, "Trail length", |ui| {
        ui.add_sized([80.0, 28.0], egui::DragValue::new(&mut p.length).range(1..=10_000).speed(0.5))
            .on_hover_text("How many frames a path stays: the line reaches this far back from the frame shown");
        ui.label("frames");
    });
    form_row(ui, "Color", |ui| {
        color_row(ui, &mut p.color);
    });
    indented(ui, |ui| {
        ui.checkbox(&mut p.show_particles, "Show the particles").on_hover_text("Off: only the lines are drawn");
    });
    ui.add_space(6.0);
    match path_break {
        Some(frame) => notice(ui, Tone::Warn, &format!("Paths break at frame {frame}"), "It has a different number of points."),
        None => {
            ui.label(egui::RichText::new("A frame with another number of points breaks the paths.").small().color(ui.visuals().weak_text_color()));
        }
    }
}

pub(crate) fn glyphs_panel(ui: &mut egui::Ui, enabled: &mut bool, g: &mut Glyphs, attrs: &[(String, (f32, f32))], has_mesh: bool) {
    enabled_row(
        ui,
        "Glyphs",
        enabled,
        "An arrow at every point or vertex for a vector attribute, colored by its length. Only the first active glyphs modifier of a dataset is drawn.",
    );
    let names: Vec<String> = attrs.iter().map(|a| a.0.clone()).collect();
    let groups = kf_core::vector_groups(&names);
    if groups.is_empty() && !has_mesh {
        ui.label("There is no vector attribute here (three attributes like vx, vy, vz) and no mesh whose surface normals could be shown.");
        return;
    }
    let shown = |v: &str| if v == session::SURFACE_NORMAL { "Surface normal".to_string() } else { v.to_string() };
    ui.add_space(4.0);
    form_row(ui, "Vector", |ui| {
        row_combo(ui, "glyph-vector", g.vector.as_deref().map_or("(choose)".to_string(), shown)).show_ui(ui, |ui| {
            for (name, _) in &groups {
                ui.selectable_value(&mut g.vector, Some(name.clone()), name);
            }
            if has_mesh {
                ui.selectable_value(&mut g.vector, Some(session::SURFACE_NORMAL.to_string()), "Surface normal")
                    .on_hover_text("An arrow along the surface normal at every vertex of a mesh");
            }
        });
    });
    form_row(ui, "Length", |ui| {
        if let Some(i) = segmented(ui, "glyph-length", &["By magnitude", "All the same"], usize::from(g.normalize), 320.0) {
            g.normalize = i == 1;
        }
    });
    indented(ui, |ui| {
        ui.spacing_mut().slider_width = (ui.available_width() - 60.0).max(60.0);
        ui.add(egui::Slider::new(&mut g.scale, 0.005..=0.5).logarithmic(true).trailing_fill(true).custom_formatter(|v, _| format!("{v:.3}")))
            .on_hover_text("The length of the arrows, as a share of the size of the data. \"All the same\" ignores the vector's length; color still shows it.");
    });
    form_row(ui, "Max arrows", |ui| {
        ui.add_sized([120.0, 28.0], egui::DragValue::new(&mut g.max_count).range(100..=500_000).speed(100.0).custom_formatter(|v, _| group_digits(v as usize)));
    });
    indented(ui, |ui| {
        ui.checkbox(&mut g.show_data, if has_mesh { "Show the mesh too" } else { "Show the particles too" }).on_hover_text("Off: only the arrows are drawn");
    });
}

/// Put a new modifier on the selection: on the selected modifier if there is one (so it works on that
/// one's result), else on `target`, a dataset or group. The new modifier becomes the selected one. `false` if it could not be added.
pub(crate) fn add_to_selection(session: &mut Session, target: impl Into<ModOwner>, selected_mod: &mut Option<(ModOwner, u64)>, which: NewModifier) -> bool {
    // Next to the selected modifier's owner, and only a slice goes onto a slice.
    let (owner, parent) = match *selected_mod {
        Some((owner, m)) => {
            let on_slice = which == NewModifier::Slice
                && session.modifiers_of(owner).is_some_and(|ms| ms.iter().any(|x| x.id == m && matches!(x.kind, ModifierKind::Slice(_))));
            (owner, on_slice.then_some(m))
        }
        None => (target.into(), None),
    };
    match session.add_modifier(owner, parent, which) {
        Some(m) => {
            *selected_mod = Some((owner, m));
            true
        }
        None => false,
    }
}

/// The modifiers in the order they are offered.
pub(crate) const MODIFIERS: [NewModifier; 20] = [
    NewModifier::ClipPlane,
    NewModifier::Mirror,
    NewModifier::Isosurface,
    NewModifier::Quality,
    NewModifier::Transform,
    NewModifier::Displace,
    NewModifier::Slice,
    NewModifier::Threshold,
    NewModifier::Glyphs,
    NewModifier::Calculator,
    NewModifier::FaceOrientation,
    NewModifier::Size,
    NewModifier::Axes,
    NewModifier::Pathlines,
    NewModifier::Streaklines,
    NewModifier::Streamlines,
    NewModifier::Outliers,
    NewModifier::Compare,
    NewModifier::Gradient,
    NewModifier::Integrate,
];

/// Whether what was typed narrows down to this modifier.
#[cfg(test)]
pub(crate) fn modifier_matches(query: &str, which: NewModifier) -> bool {
    let (label, hint) = modifier_text(which);
    pick_matches(query, label, hint)
}

/// The name of a modifier and what it does.
pub(crate) fn modifier_text(which: NewModifier) -> (&'static str, &'static str) {
    match which {
        NewModifier::Axes => ("Axes", "A box with numbered ticks around the data, and a scale bar"),
        NewModifier::ClipPlane => ("Clip", "Cut away everything on one side of a plane, or outside a box"),
        NewModifier::Quality => ("Element quality", "Measure how good the elements are: shapes, angles and Jacobian"),
        NewModifier::Isosurface => ("Iso-surface", "The surface inside a volume mesh where an attribute has one value"),
        NewModifier::Mirror => ("Mirror", "A mirror image of the data in a plane, for a model that is cut in half by its symmetry"),
        NewModifier::Slice => ("Slice", "Draw the line where a plane cuts the surface (the face, for a volume)"),
        NewModifier::Transform => ("Transform", "Translate, rotate and scale"),
        NewModifier::Threshold => ("Threshold", "Keep only what has an attribute value in a range"),
        NewModifier::Glyphs => ("Glyphs", "Arrows for a vector attribute"),
        NewModifier::Calculator => ("Calculator", "A new attribute computed from the others"),
        NewModifier::FaceOrientation => ("Face orientation", "Triangles seen from the front green, from behind red"),
        NewModifier::Size => ("Size", "Area, volume and the size of every element (cells get it as data to color by)"),
        NewModifier::Pathlines => ("Pathlines", "Lines through the places some points had in the last frames"),
        NewModifier::Displace => ("Displace", "Move the points by a vector, such as a displacement"),
        NewModifier::Streaklines => ("Streaklines", "Lines for the points that pass through a box"),
        NewModifier::Streamlines => ("Streamlines", "Lines that follow a vector, such as a velocity, through a volume mesh"),
        NewModifier::Outliers => ("Outliers", "Mark the points with broken values, far from the rest or with a value too high or too low"),
        NewModifier::Gradient => ("Gradient", "The gradient of a field on the cells, and the vorticity, Q-criterion and lambda2 of a velocity"),
        NewModifier::Integrate => ("Integral", "The integral of a field over the data, a plane or an iso-surface: area or volume, total, mean and flux"),
        NewModifier::Compare => ("Compare", "Set an attribute against the same one of another sequence of points or of a surface"),
    }
}

/// Properties of the selected modifier. `bounds` is the dataset's extent (for the position slider).
/// What the properties of a modifier need to know about the data it works on.
pub(crate) struct PanelEnv {
    /// Extent of the data (for the position slider of a clip plane).
    pub(crate) bounds: Option<Bounds>,
    /// The direction the camera looks in (for "View" on a clip plane's normal).
    pub(crate) view_dir: Vec3,
    /// The data's attributes with their value ranges.
    pub(crate) attrs: Vec<(String, (f32, f32))>,
    /// Histogram of the attribute a threshold filters by.
    pub(crate) hist: Option<session::ThresholdHistogram>,
    /// The number of the frame where the paths of pathlines break, if one does.
    pub(crate) path_break: Option<i64>,
    /// Why a calculator could not be computed: (dataset, message).
    pub(crate) calc_errors: Vec<(String, String)>,
    /// There is a mesh in the data (so surface normals can be shown).
    pub(crate) has_mesh: bool,
    /// What a size modifier measured, and the scale the data is shown at.
    pub(crate) size: Option<std::sync::Arc<kf_core::SizeReport>>,
    /// What an element quality modifier measured.
    pub(crate) quality: Option<std::sync::Arc<kf_core::QualityReport>>,
    /// The other datasets a clip can cut with: closed meshes, as (id, name).
    pub(crate) meshes: Vec<(u64, String)>,
    /// The data is a sequence (pathlines need one).
    pub(crate) animated: bool,
    /// The other sequences a compare can use: id, name, first file and attribute names.
    pub(crate) others: Vec<(u64, String, Option<std::path::PathBuf>, Vec<String>)>,
    /// The data modifiers make on the cells (not among what a gradient can work on).
    pub(crate) made: Vec<String>,
    /// What an integral modifier found (or why not), and whether the data is a volume mesh (a plane or an iso-surface cut it).
    pub(crate) integral: Option<Result<std::sync::Arc<session::IntegralReport>, String>>,
    pub(crate) has_volume: bool,
}

pub(crate) fn modifier_panel(ui: &mut egui::Ui, m: &mut Modifier, env: PanelEnv) {
    let PanelEnv { bounds, view_dir, attrs, hist, path_break, calc_errors, has_mesh, size, quality, meshes, animated, others, made, integral, has_volume } =
        env;
    let meshes = &meshes[..];
    let (attrs, calc_errors) = (&attrs[..], &calc_errors[..]);
    let (slice, mirror) = (matches!(m.kind, ModifierKind::Slice(_)), matches!(m.kind, ModifierKind::Mirror(_)));
    let c = match &mut m.kind {
        ModifierKind::ClipPlane(c) | ModifierKind::Slice(c) | ModifierKind::Mirror(c) => c,
        ModifierKind::Axes(a) => return axes_panel(ui, &mut m.enabled, a, bounds),
        ModifierKind::Transform(t) => return transform_panel(ui, &mut m.enabled, t, bounds),
        ModifierKind::Threshold(t) => return threshold_panel(ui, &mut m.enabled, t, attrs, hist),
        ModifierKind::Glyphs(g) => return glyphs_panel(ui, &mut m.enabled, g, attrs, has_mesh),
        ModifierKind::Calculator(c) => return calculator_panel(ui, m.id, &mut m.enabled, c, attrs, calc_errors),
        ModifierKind::FaceOrientation => return face_orientation_panel(ui, &mut m.enabled),
        ModifierKind::Size => return size_panel(ui, &mut m.enabled, size, attrs),
        ModifierKind::Quality => return quality_panel(ui, &mut m.enabled, quality, attrs),
        ModifierKind::Pathlines(p) => return pathlines_panel(ui, &mut m.enabled, p, animated, path_break),
        ModifierKind::Displace(x) => return displace_panel(ui, &mut m.enabled, x, bounds, attrs),
        ModifierKind::Streaklines(s) => return streaklines_panel(ui, &mut m.enabled, s, bounds, animated),
        ModifierKind::Streamlines(s) => {
            return streamlines_panel(
                ui,
                &mut m.enabled,
                s,
                bounds,
                &kf_core::vector_groups(&attrs.iter().map(|a| a.0.clone()).collect::<Vec<_>>()).into_iter().map(|g| g.0).collect::<Vec<_>>(),
            );
        }
        ModifierKind::Outliers(o) => return outliers_panel(ui, &mut m.enabled, o, bounds, attrs),
        ModifierKind::Gradient(g) => return gradient_panel(ui, &mut m.enabled, g, attrs, &made),
        ModifierKind::Integrate(x) => return integrate_panel(ui, &mut m.enabled, x, attrs, integral, has_volume, bounds),
        ModifierKind::Isosurface(x) => return isosurface_panel(ui, &mut m.enabled, x, attrs, hist),
        ModifierKind::Compare(c) => return compare_panel(ui, m.id, &mut m.enabled, c, attrs, &others, calc_errors, animated),
    };
    enabled_row(
        ui,
        if slice {
            "Slice"
        } else if mirror {
            "Mirror"
        } else {
            "Clip"
        },
        &mut m.enabled,
        if slice {
            "Draws the line where the plane cuts the surface. Clips on the same dataset limit the line to what they keep."
        } else if mirror {
            "Adds a mirror image of the data in the plane. It shows what the data shows (clips, thresholds, colors), but cannot be clicked, and is not drawn for a volume rendering."
        } else {
            "Cuts away the part of the data on the far side of a plane, or outside a box. The data itself is unchanged."
        },
    );
    if !slice && !mirror {
        // 0 plane, 1 box, 2 mesh
        let kind = |s: &ClipShape| match s {
            ClipShape::Plane => 0,
            ClipShape::Box { .. } => 1,
            ClipShape::Mesh { .. } => 2,
        };
        let (before, mut shape) = (kind(&c.shape), kind(&c.shape));
        form_row(ui, "Shape", |ui| {
            if let Some(i) = segmented(ui, "clip-shape", &["Plane", "Box", "Mesh"], shape, f32::INFINITY)
                && (i != 2 || !meshes.is_empty())
            {
                shape = i;
            }
        });
        if shape != before {
            c.shape = match shape {
                1 => {
                    let (center, size) = bounds.map_or((c.origin, Vec3::ONE), |b| (b.center(), b.max - b.min));
                    ClipShape::Box { center, size }
                }
                2 => ClipShape::Mesh { dataset: meshes.first().map(|m| m.0), file: None },
                _ => ClipShape::Plane,
            };
        }
        if let ClipShape::Box { center, size } = &mut c.shape {
            return box_panel(ui, &mut c.show_widget, center, size, bounds);
        }
        if let ClipShape::Mesh { dataset, file } = &mut c.shape {
            return mesh_clip_panel(ui, dataset, file, &mut c.invert, meshes);
        }
    }
    section(
        ui,
        if slice {
            "Slice"
        } else if mirror {
            "Mirror"
        } else {
            "Plane"
        },
    );
    form_row(ui, "Normal", |ui| {
        xyz(ui, &mut c.normal, 0.01, None);
    });
    indented(ui, |ui| {
        for (name, axis) in [("X", Vec3::X), ("Y", Vec3::Y), ("Z", Vec3::Z)] {
            if chip(ui, name).on_hover_text(format!("Plane perpendicular to the {name} axis")).clicked() {
                c.normal = axis;
            }
        }
        if chip(ui, "Align to view").on_hover_text("Normal along the current view direction, pointing away from the camera").clicked() {
            c.normal = view_dir;
        }
    });
    if let Some(b) = bounds {
        // Position along the normal, over the extent of the dataset.
        let n = c.normal.try_normalize().unwrap_or(Vec3::X);
        let (mut lo, mut hi) = (f32::INFINITY, f32::NEG_INFINITY);
        for corner in (0..8).map(|i| {
            Vec3::new(if i & 1 == 0 { b.min.x } else { b.max.x }, if i & 2 == 0 { b.min.y } else { b.max.y }, if i & 4 == 0 { b.min.z } else { b.max.z })
        }) {
            lo = lo.min(n.dot(corner));
            hi = hi.max(n.dot(corner));
        }
        if hi > lo {
            let before = n.dot(c.origin);
            let mut at = before;
            form_row(ui, "Offset", |ui| {
                if fill_slider(ui, &mut at, lo..=hi, "", 36.0).changed() {
                    c.origin += n * (at - before);
                }
                if crosshair_button(ui).on_hover_text("Put the plane through the center of the dataset").clicked() {
                    c.origin = b.center();
                }
            });
        }
    }
    if !slice && !mirror {
        section(ui, "Result");
        form_row(ui, "Keep", |ui| {
            // (The normal points to the side that is kept, unless flipped.)
            if let Some(i) = segmented(ui, "clip-keep", &["Behind plane", "In front"], usize::from(!c.invert), 340.0) {
                c.invert = i == 0;
            }
        });
        indented(ui, |ui| {
            check_with_hint(ui, &mut c.crinkle, "Keep whole cells", "Cells crossing the plane stay intact")
                .on_hover_text("Volume meshes: keep every cell the plane touches whole, with a stepped surface, instead of cutting through the cells.");
        });
    }
    section(ui, "Viewport");
    indented(ui, |ui| {
        check_with_hint(ui, &mut c.show_widget, "Show plane", "Drag the plane or its arrow to move it");
    });
}

/// The part of a clip's panel that is about a mesh: which dataset, and which side to keep.
pub(crate) fn mesh_clip_panel(ui: &mut egui::Ui, dataset: &mut Option<u64>, file: &mut Option<std::path::PathBuf>, flip: &mut bool, meshes: &[(u64, String)]) {
    let shown = dataset.and_then(|id| meshes.iter().find(|m| m.0 == id)).map_or_else(|| "(choose)".to_string(), |m| m.1.clone());
    section(ui, "Mesh");
    form_row(ui, "Mesh", |ui| {
        crate::ui::combo_label("mesh").selected_text(shown).show_ui(ui, |ui| {
            for (id, name) in meshes {
                if ui.selectable_label(*dataset == Some(*id), name).clicked() {
                    *dataset = Some(*id);
                    *file = None;
                }
            }
        });
    });
    section(ui, "Result");
    form_row(ui, "Keep", |ui| {
        if let Some(i) = segmented(ui, "clip-mesh-keep", &["Inside", "Outside"], usize::from(*flip), 340.0) {
            *flip = i == 1;
        }
    });
    indented(ui, |ui| {
        ui.label(egui::RichText::new("The mesh must be a closed surface, else the inside is not told right. It is sampled on a 128 x 128 x 128 grid, so edges are as exact as that, and it follows the mesh when that moves.").small().color(ui.visuals().weak_text_color()));
    });
}

/// The part of a clip's panel that is about a box: where it is and how big, and the handles in the viewport.
pub(crate) fn box_panel(ui: &mut egui::Ui, show_widget: &mut bool, center: &mut Vec3, size: &mut Vec3, bounds: Option<Bounds>) {
    section(ui, "Box");
    box_fields(ui, center, size, bounds);
    section(ui, "Viewport");
    indented(ui, |ui| {
        check_with_hint(ui, show_widget, "Show box", "Drag the dots on its faces to resize it");
    });
}

/// Where a box is and how big, and a button to make it as big as the data.
pub(crate) fn box_fields(ui: &mut egui::Ui, center: &mut Vec3, size: &mut Vec3, bounds: Option<Bounds>) {
    form_row(ui, "Center", |ui| {
        xyz(ui, center, 0.01, None);
    });
    form_row(ui, "Size", |ui| {
        xyz(ui, size, 0.01, Some(0.0));
    });
    if let Some(b) = bounds {
        indented(ui, |ui| {
            if ui
                .add(egui::Button::new(egui::RichText::new("Fit to dataset").color(ui.visuals().hyperlink_color)).frame(false))
                .on_hover_text("As big as the data")
                .clicked()
            {
                (*center, *size) = (b.center(), b.max - b.min);
            }
        });
    }
}

/// Properties of a transform: the numbers behind the handles in the viewport.
/// The numbers of a transform: translate, rotate and scale.
pub(crate) fn transform_fields(ui: &mut egui::Ui, t: &mut Transform) {
    form_row(ui, "Move", |ui| {
        xyz_with(ui, &mut t.translate, 0.01, None, &format!(" {UNIT}"));
    });
    let mut e = t.euler_degrees();
    let before = e;
    form_row(ui, "Rotate", |ui| {
        xyz_with(ui, &mut e, 0.5, None, "\u{b0}");
    });
    if e != before {
        t.set_euler_degrees(e);
    }
    let before = t.scale;
    ui.horizontal(|ui| {
        let (rect, _) = ui.allocate_exact_size(egui::vec2(LABEL_WIDTH - 36.0, ui.spacing().interact_size.y), egui::Sense::hover());
        ui.painter().text(rect.left_center(), egui::Align2::LEFT_CENTER, "Scale", egui::TextStyle::Body.resolve(ui.style()), ui.visuals().weak_text_color());
        if link_button(ui, t.uniform).on_hover_text("Scale all three the same; off, each axis of the data has a scale of its own").clicked() {
            t.uniform = !t.uniform;
            if t.uniform {
                t.scale = Vec3::splat(t.scale.x);
            }
        }
        let gap = ui.spacing().item_spacing.x;
        let width = ((ui.available_width() - 2.0 * gap) / 3.0).max(40.0);
        for (k, (value, letter)) in [(&mut t.scale.x, "x  "), (&mut t.scale.y, "y  "), (&mut t.scale.z, "z  ")].into_iter().enumerate() {
            let response = ui.add_sized([width, 28.0], egui::DragValue::new(value).speed(0.005).range(1e-4..=1e4).max_decimals(4).prefix(letter));
            let bar = egui::Rect::from_min_size(response.rect.left_top() + egui::vec2(1.0, 5.0), egui::vec2(3.0, response.rect.height() - 10.0));
            ui.painter().rect_filled(bar, 1.5, AXIS_COLORS[k]);
        }
    });
    if t.uniform && t.scale != before {
        // The axis that was changed sets all three.
        let changed = if t.scale.x != before.x {
            t.scale.x
        } else if t.scale.y != before.y {
            t.scale.y
        } else {
            t.scale.z
        };
        t.scale = Vec3::splat(changed);
    }
    if t.uniform {
        caption(ui, "Scale is linked: all axes change together");
    }
}

pub(crate) fn transform_panel(ui: &mut egui::Ui, enabled: &mut bool, t: &mut Transform, bounds: Option<Bounds>) {
    enabled_row(
        ui,
        "Transform",
        enabled,
        "Translates, rotates and scales the data (also differently along x, y and z), which itself is unchanged. In the viewport: drag an arrow to translate along its axis, a colored ring to rotate around that axis, the white circle to scale. Clip planes and slices work in the world, after the transform.",
    );
    ui.add_space(4.0);
    transform_fields(ui, t);
    ui.add_space(6.0);
    let middle = bounds.map(|b| b.center());
    let mode = if t.pivot.length() < 1e-6 {
        0
    } else if middle.is_some_and(|c| (c - t.pivot).length() < 1e-5) {
        1
    } else {
        2
    };
    let mut to = None;
    form_row(ui, "Pivot", |ui| {
        if let Some(i) = segmented(ui, "transform-pivot", &["Origin", "Data center", "Custom"], mode, 420.0) {
            to = match i {
                0 => Some(Vec3::ZERO),
                1 => middle,
                _ => None,
            };
        }
    });
    if let Some(c) = to {
        // Keep everything where it is on screen: the point that was at the pivot stays at the handles.
        let m = t.matrix();
        t.pivot = c;
        t.translate = m.transform_point3(c) - c;
    }
    caption(ui, &format!("Rotation and scale happen around {}, {}, {}", fmt_value(t.pivot.x), fmt_value(t.pivot.y), fmt_value(t.pivot.z)));
    section(ui, "Viewport");
    indented(ui, |ui| {
        check_with_hint(ui, &mut t.show_widget, "Show handles", "Drag them in the 3D view to move, rotate or scale");
    });
}

/// Properties of a threshold. `attrs` lists the dataset's attributes with their value ranges.
pub(crate) fn threshold_panel(
    ui: &mut egui::Ui,
    enabled: &mut bool,
    t: &mut Threshold,
    attrs: &[(String, (f32, f32))],
    hist: Option<session::ThresholdHistogram>,
) {
    enabled_row(
        ui,
        "Threshold",
        enabled,
        "Keeps only what has an attribute value inside the range (outside it, if inverted); on surfaces the cut follows the values between vertices. Only the first active threshold of a dataset is applied.",
    );
    if attrs.is_empty() {
        ui.label("This dataset has no attributes to filter by.");
        return;
    }
    let names: Vec<String> = attrs.iter().map(|a| a.0.clone()).collect();
    let before = t.attribute.clone();
    ui.add_space(4.0);
    form_row(ui, "Attribute", |ui| {
        attribute_picker(ui, "threshold attribute", &names, &mut t.attribute);
    });
    if t.attribute != before
        && let Some((_, range)) = attrs.iter().find(|(n, _)| Some(n) == t.attribute.as_ref())
    {
        (t.lo, t.hi) = *range; // a range typed for one quantity means nothing for another
    }
    if let Some((_, (lo, hi))) = attrs.iter().find(|(n, _)| Some(n) == t.attribute.as_ref()) {
        if let Some(h) = &hist {
            let mut r = [t.lo, t.hi];
            if hist::show(ui, "threshold-hist", &h.counts, h.axis, &mut r, h.log) {
                // The left end of a log axis stands for the lowest value, also where that is zero or below.
                if h.log && r[0] != t.lo && r[0] <= h.axis[0] {
                    r[0] = *lo;
                }
                (t.lo, t.hi) = (r[0], r[1]);
            }
            let weak = |ui: &mut egui::Ui, text: String| ui.label(egui::RichText::new(text).small().color(ui.visuals().weak_text_color()));
            ui.horizontal(|ui| {
                weak(ui, fmt_value(h.axis[0]));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    weak(ui, fmt_value(h.axis[1]));
                    ui.centered_and_justified(|ui| weak(ui, format!("{} in this frame", t.attribute.clone().unwrap_or_default())));
                });
            });
            if h.below > 0 {
                ui.weak(format!("{} at or below zero, not in the histogram", h.below));
            }
        }
        let log = hist.as_ref().filter(|h| h.log).map(|h| h.axis[0]);
        ui.add_space(4.0);
        form_row(ui, "Range", |ui| {
            let gap = ui.spacing().item_spacing.x;
            let width = ((ui.available_width() - 28.0 - 2.0 * gap) / 2.0).max(60.0);
            for (value, prefix) in [(&mut t.lo, "from  "), (&mut t.hi, "to  ")] {
                match log {
                    // Steps in proportion to the value, written with the digits small values need.
                    Some(smallest) => {
                        let speed = (value.abs().max(smallest) * 0.02).max(f32::MIN_POSITIVE);
                        ui.add_sized(
                            [width, 28.0],
                            egui::DragValue::new(value)
                                .speed(speed)
                                .prefix(prefix)
                                .update_while_editing(false)
                                .max_decimals(45)
                                .custom_formatter(|v, _| fmt_value(v as f32)),
                        );
                    }
                    None => {
                        ui.add_sized(
                            [width, 28.0],
                            number_field(value, Notation::Auto).speed(((*hi - *lo) * 0.01).max(1e-6)).prefix(prefix).update_while_editing(false),
                        );
                    }
                }
            }
            if reset_button(ui).on_hover_text("Back to the whole range of the values").clicked() {
                (t.lo, t.hi) = (*lo, *hi);
            }
        });
        form_row(ui, "Keep", |ui| {
            if let Some(i) = segmented(ui, "threshold-keep", &["Inside range", "Outside"], usize::from(t.invert), 330.0) {
                t.invert = i == 1;
            }
        });
        // Only where there is a histogram to stretch, and something above zero to put on it.
        if hist.is_some() {
            indented(ui, |ui| {
                ui.add_enabled_ui(*hi > 0.0, |ui| {
                    pill(ui, &mut t.log, "Log scale")
                        .on_hover_text("Spreads the histogram and its handles over the orders of magnitude. What passes the threshold does not change.")
                })
                .response
                .on_disabled_hover_text("Needs values above zero");
            });
        }
        ui.add_space(4.0);
        if t.lo > t.hi {
            notice(ui, Tone::Warn, "From is above to: nothing passes", "");
        } else if let Some((kept, total, what)) = hist.as_ref().and_then(|h| h.kept) {
            let percent = if total > 0 { kept as f64 * 100.0 / total as f64 } else { 0.0 };
            if kept == 0 {
                notice(ui, Tone::Warn, &format!("Keeps no {what}"), &format!("Of {} in this frame", group_digits(total)));
            } else {
                notice(ui, Tone::Good, &format!("Keeps {} of {} {what} ({}%)", group_digits(kept), group_digits(total), fmt_value(percent as f32)), "");
            }
        }
    }
}
