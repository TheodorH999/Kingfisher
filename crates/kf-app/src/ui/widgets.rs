//! Small widgets and the way numbers and sizes are written.
use super::*;

/// What the "..." menu of a modifier's panel asked for.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub(crate) enum ModMenu {
    #[default]
    Copy,
    Paste,
    Reset,
    Delete,
}

/// A rounded on/off switch.
pub(crate) fn switch(ui: &mut egui::Ui, on: &mut bool) -> egui::Response {
    let (rect, mut response) = ui.allocate_exact_size(egui::vec2(40.0, 22.0), egui::Sense::click());
    if response.clicked() {
        *on = !*on;
        response.mark_changed();
    }
    response.widget_info(|| egui::WidgetInfo::selected(egui::Role::Switch, ui.is_enabled(), *on, "Enabled"));
    let t = ui.ctx().animate_bool_responsive(response.id, *on);
    let off = egui::Color32::from_gray(70);
    let fill = off.lerp_to_gamma(ui.visuals().selection.bg_fill, t);
    let r = rect.height() / 2.0;
    ui.painter().rect_filled(rect, r, fill);
    let x = egui::lerp((rect.left() + r)..=(rect.right() - r), t);
    ui.painter().circle_filled(egui::pos2(x, rect.center().y), r - 3.0, egui::Color32::WHITE);
    response
}

/// The head of a modifier's panel: its name with a small question mark whose hover text explains the modifier, and
/// to the right the on/off switch and the "..." menu (copy, paste, reset, delete: what was asked is left for the caller,
/// see [`take_menu`]).
pub(crate) fn enabled_row(ui: &mut egui::Ui, title: &str, enabled: &mut bool, help: &str) {
    let whose = ui.ctx().data(|d| d.get_temp::<ModHeader>(egui::Id::NULL)).unwrap_or_default().0;
    if let Some((path, _)) = &whose
        && !path.is_empty()
    {
        ui.label(egui::RichText::new(path).color(ui.visuals().weak_text_color()));
    }
    ui.horizontal(|ui| {
        if let Some((_, kind)) = &whose {
            icon(ui, *kind);
        }
        ui.heading(title);
        let (rect, response) = ui.allocate_exact_size(egui::vec2(18.0, 18.0), egui::Sense::hover());
        let colour = if response.hovered() { ui.visuals().strong_text_color() } else { ui.visuals().weak_text_color() };
        ui.painter().circle_stroke(rect.center(), 7.5, egui::Stroke::new(1.2, colour));
        ui.painter().text(rect.center(), egui::Align2::CENTER_CENTER, "?", egui::FontId::proportional(11.0), colour);
        response.on_hover_ui(|ui| {
            ui.set_max_width(320.0);
            ui.label(help);
        });
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let mut asked = None;
            super::ghost::ghost_menu_button(ui, super::ghost::Ghost::More, |ui| {
                let key = |k: &str| command_key(k);
                if ui.add(egui::Button::new("Copy settings").shortcut_text(key("C"))).clicked() {
                    asked = Some(ModMenu::Copy);
                }
                if ui.add(egui::Button::new("Paste settings").shortcut_text(key("V"))).clicked() {
                    asked = Some(ModMenu::Paste);
                }
                if ui.add_enabled(matches!(title, "Clip" | "Calculator" | "Transform"), egui::Button::new("Reset to defaults")).clicked() {
                    asked = Some(ModMenu::Reset);
                }
                ui.separator();
                if ui.add(egui::Button::new(egui::RichText::new("Delete modifier").color(egui::Color32::from_rgb(240, 100, 110)))).clicked() {
                    asked = Some(ModMenu::Delete);
                }
                if asked.is_some() {
                    ui.close();
                }
            });
            if let Some(a) = asked {
                ui.ctx().data_mut(|d| d.insert_temp(egui::Id::NULL, a));
            }
            switch(ui, enabled).on_hover_text("Switch this modifier on or off");
        });
    });
}

/// What the "..." menu of the panel just drawn asked for, if anything.
pub(crate) fn take_menu(ctx: &egui::Context) -> Option<ModMenu> {
    ctx.data_mut(|d| d.remove_temp::<ModMenu>(egui::Id::NULL))
}

/// The width of the column of labels in a panel's rows.
pub(crate) const LABEL_WIDTH: f32 = 84.0;

/// A row of a panel: the label on the left in a column of its own, the control filling the rest.
pub(crate) fn form_row<R>(ui: &mut egui::Ui, label: &str, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    ui.horizontal(|ui| {
        let (rect, _) = ui.allocate_exact_size(egui::vec2(LABEL_WIDTH, ui.spacing().interact_size.y), egui::Sense::hover());
        ui.painter().text(rect.left_center(), egui::Align2::LEFT_CENTER, label, egui::TextStyle::Body.resolve(ui.style()), ui.visuals().weak_text_color());
        add(ui)
    })
    .inner
}

/// A row without a label, lined up with the controls of the rows that have one.
pub(crate) fn indented<R>(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    form_row(ui, "", add)
}

/// A section title with a rule after it.
pub(crate) fn section(ui: &mut egui::Ui, title: &str) {
    ui.add_space(6.0);
    ui.horizontal(|ui| {
        ui.label(egui::RichText::new(title).color(ui.visuals().weak_text_color()));
        let y = ui.cursor().center().y;
        let (from, to) = (ui.cursor().left() + 4.0, ui.max_rect().right());
        ui.painter().hline(from..=to, y, ui.visuals().widgets.noninteractive.bg_stroke);
    });
}

/// A rounded on/off toggle in place of a check box.
pub(crate) fn pill(ui: &mut egui::Ui, on: &mut bool, text: &str) -> egui::Response {
    let fill = if *on { ui.visuals().selection.bg_fill } else { egui::Color32::from_black_alpha(70) };
    let mut response = ui.add(egui::Button::new(text).fill(fill).corner_radius(egui::CornerRadius::same(12)).stroke(egui::Stroke::NONE));
    if response.clicked() {
        *on = !*on;
        response.mark_changed();
    }
    response
}

/// A small rounded button, to act or to insert.
pub(crate) fn chip(ui: &mut egui::Ui, text: impl Into<egui::WidgetText>) -> egui::Response {
    ui.add(egui::Button::new(text).fill(egui::Color32::from_white_alpha(10)).stroke(egui::Stroke::NONE).corner_radius(egui::CornerRadius::same(6)))
}

/// A check box with a line under it saying what it does.
pub(crate) fn check_with_hint(ui: &mut egui::Ui, on: &mut bool, label: &str, hint: &str) -> egui::Response {
    ui.vertical(|ui| {
        let response = ui.checkbox(on, label);
        ui.label(egui::RichText::new(hint).small().color(ui.visuals().weak_text_color()));
        response
    })
    .inner
}

/// The colors of the three axes.
pub(crate) const AXIS_COLORS: [egui::Color32; 3] =
    [egui::Color32::from_rgb(235, 90, 85), egui::Color32::from_rgb(100, 200, 100), egui::Color32::from_rgb(90, 150, 240)];

/// Three numbers side by side (x, y, z), each in a box that has its letter in front and a bar of its axis' color.
pub(crate) fn xyz(ui: &mut egui::Ui, v: &mut Vec3, speed: f64, min: Option<f32>) -> bool {
    xyz_with(ui, v, speed, min, "")
}

/// [`xyz`] with a `suffix` after every number (a unit).
pub(crate) fn xyz_with(ui: &mut egui::Ui, v: &mut Vec3, speed: f64, min: Option<f32>, suffix: &str) -> bool {
    let gap = ui.spacing().item_spacing.x;
    let width = ((ui.available_width() - 2.0 * gap) / 3.0).max(40.0);
    let mut changed = false;
    for (k, (value, letter)) in [(&mut v.x, "x  "), (&mut v.y, "y  "), (&mut v.z, "z  ")].into_iter().enumerate() {
        let mut field = egui::DragValue::new(value).speed(speed).prefix(letter).suffix(suffix);
        if let Some(min) = min {
            field = field.range(min..=f32::MAX);
        }
        let response = ui.add_sized([width, 28.0], field);
        changed |= response.changed();
        let bar = egui::Rect::from_min_size(response.rect.left_top() + egui::vec2(1.0, 5.0), egui::vec2(3.0, response.rect.height() - 10.0));
        ui.painter().rect_filled(bar, 1.5, AXIS_COLORS[k]);
    }
    changed
}

/// A color as a swatch to click and its hex code, for `rgb` in 0..=1.
pub(crate) fn color_row(ui: &mut egui::Ui, rgb: &mut [f32; 3]) -> bool {
    let changed = ui.color_edit_button_rgb(rgb).changed();
    let byte = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
    ui.label(egui::RichText::new(format!("#{:02X}{:02X}{:02X}", byte(rgb[0]), byte(rgb[1]), byte(rgb[2]))).monospace());
    changed
}

/// A check box with a control after it, lined up with those of the other rows (`label` takes `width`).
pub(crate) fn check_row(ui: &mut egui::Ui, on: &mut bool, label: &str, hint: &str, width: f32, add: impl FnOnce(&mut egui::Ui)) {
    ui.horizontal(|ui| {
        ui.allocate_ui_with_layout(egui::vec2(width, 28.0), egui::Layout::left_to_right(egui::Align::Center), |ui| {
            ui.checkbox(on, label).on_hover_text(hint);
        });
        add(ui);
    });
}

/// A button with an arrow going round, to put something back.
pub(crate) fn reset_button(ui: &mut egui::Ui) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(egui::vec2(28.0, 28.0), egui::Sense::click());
    let color = if response.hovered() { ui.visuals().strong_text_color() } else { ui.visuals().weak_text_color() };
    let (c, r) = (rect.center(), 7.0);
    let points: Vec<egui::Pos2> = (0..=22)
        .map(|i| {
            let angle = -1.0 + std::f32::consts::TAU * 0.85 * i as f32 / 22.0;
            c + egui::vec2(angle.cos(), angle.sin()) * r
        })
        .collect();
    ui.painter().add(egui::Shape::line(points.clone(), egui::Stroke::new(1.4, color)));
    // The head of the arrow at the start of the arc.
    let tip = points[0];
    ui.painter().add(egui::Shape::line(vec![tip + egui::vec2(-1.0, -4.5), tip, tip + egui::vec2(4.5, 0.5)], egui::Stroke::new(1.4, color)));
    response
}

/// Two rings linked, on when `on`. Returns whether it was clicked.
pub(crate) fn link_button(ui: &mut egui::Ui, on: bool) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(egui::vec2(32.0, 28.0), egui::Sense::click());
    let color = if on {
        ui.visuals().hyperlink_color
    } else if response.hovered() {
        ui.visuals().strong_text_color()
    } else {
        ui.visuals().weak_text_color()
    };
    let stroke = egui::Stroke::new(1.5, color);
    ui.painter().circle_stroke(rect.center() + egui::vec2(-4.5, 0.0), 6.0, stroke);
    ui.painter().circle_stroke(rect.center() + egui::vec2(4.5, 0.0), 6.0, stroke);
    response
}

/// A row of options of which one is chosen, in one rounded track `width` wide. Returns the one that was clicked.
pub(crate) fn segmented(ui: &mut egui::Ui, salt: &str, options: &[&str], chosen: usize, width: f32) -> Option<usize> {
    let height = 30.0;
    let (rect, _) = ui.allocate_exact_size(egui::vec2(width.min(ui.available_width()), height), egui::Sense::hover());
    ui.painter().rect_filled(rect, egui::CornerRadius::same(8), egui::Color32::from_black_alpha(70));
    let cell_width = rect.width() / options.len() as f32;
    let mut clicked = None;
    for (i, text) in options.iter().enumerate() {
        let cell = egui::Rect::from_min_size(rect.min + egui::vec2(cell_width * i as f32, 0.0), egui::vec2(cell_width, height));
        let response = ui.interact(cell.shrink(2.0), ui.make_persistent_id((salt, "segment", i)), egui::Sense::click());
        let selected = i == chosen;
        if selected {
            ui.painter().rect_filled(cell.shrink(3.0), egui::CornerRadius::same(6), ui.visuals().selection.bg_fill);
        } else if response.hovered() {
            ui.painter().rect_filled(cell.shrink(3.0), egui::CornerRadius::same(6), egui::Color32::from_white_alpha(10));
        }
        let color = if selected { egui::Color32::WHITE } else { ui.visuals().text_color() };
        ui.painter().text(cell.center(), egui::Align2::CENTER_CENTER, text, egui::TextStyle::Button.resolve(ui.style()), color);
        if response.clicked() {
            clicked = Some(i);
        }
    }
    clicked
}

/// A slider as a bar filled up to the value, which is written on it, over the whole width left less `keep`.
pub(crate) fn fill_slider(ui: &mut egui::Ui, value: &mut f32, range: std::ops::RangeInclusive<f32>, suffix: &str, keep: f32) -> egui::Response {
    ui.spacing_mut().slider_width = (ui.available_width() - keep - 60.0).max(60.0);
    ui.add(egui::Slider::new(value, range).trailing_fill(true).suffix(suffix))
}

/// A button with a crosshair (a target) on it.
pub(crate) fn crosshair_button(ui: &mut egui::Ui) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(egui::vec2(28.0, 28.0), egui::Sense::click());
    let color = if response.hovered() { ui.visuals().strong_text_color() } else { ui.visuals().weak_text_color() };
    let (c, stroke) = (rect.center(), egui::Stroke::new(1.3, color));
    ui.painter().circle_stroke(c, 6.0, stroke);
    for d in [egui::vec2(1.0, 0.0), egui::vec2(0.0, 1.0), egui::vec2(-1.0, 0.0), egui::vec2(0.0, -1.0)] {
        ui.painter().line_segment([c + d * 4.0, c + d * 10.0], stroke);
    }
    response
}

/// How a [`notice`] reads.
#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Tone {
    Good,
    Warn,
    Bad,
}

/// A tinted box with a mark, a title and a line under it.
pub(crate) fn notice(ui: &mut egui::Ui, tone: Tone, title: &str, body: &str) {
    let (color, fill) = match tone {
        Tone::Good => (egui::Color32::from_rgb(110, 210, 140), egui::Color32::from_rgba_unmultiplied(60, 160, 90, 30)),
        Tone::Warn => (egui::Color32::from_rgb(235, 180, 70), egui::Color32::from_rgba_unmultiplied(200, 140, 40, 36)),
        Tone::Bad => (egui::Color32::from_rgb(240, 110, 100), egui::Color32::from_rgba_unmultiplied(200, 60, 60, 36)),
    };
    egui::Frame::new().fill(fill).corner_radius(6.0).inner_margin(egui::Margin::symmetric(10, 8)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal(|ui| {
            let (rect, _) = ui.allocate_exact_size(egui::vec2(18.0, 18.0), egui::Sense::hover());
            let (c, stroke) = (rect.center(), egui::Stroke::new(1.3, color));
            ui.painter().circle_stroke(c, 7.5, stroke);
            if tone == Tone::Good {
                ui.painter().add(egui::Shape::line(
                    vec![c + egui::vec2(-3.5, 0.5), c + egui::vec2(-1.0, 3.0), c + egui::vec2(3.5, -2.5)],
                    egui::Stroke::new(1.5, color),
                ));
            } else {
                ui.painter().line_segment([c + egui::vec2(0.0, -3.5), c + egui::vec2(0.0, 1.0)], egui::Stroke::new(1.5, color));
                ui.painter().circle_filled(c + egui::vec2(0.0, 4.0), 0.9, color);
            }
            ui.vertical(|ui| {
                ui.label(egui::RichText::new(title).color(color));
                if !body.is_empty() {
                    ui.label(egui::RichText::new(body).small().color(ui.visuals().weak_text_color()));
                }
            });
        });
    });
}

/// A drop-down for a row of a panel, as wide as the row.
pub(crate) fn row_combo(ui: &mut egui::Ui, salt: impl egui::AsIdSalt, text: impl Into<egui::WidgetText>) -> egui::ComboBox<'static> {
    crate::ui::combo_id(salt).width(ui.available_width() - 24.0).selected_text(text)
}

/// A small caption under a control, in the column of the controls.
pub(crate) fn caption(ui: &mut egui::Ui, text: &str) {
    indented(ui, |ui| {
        ui.label(egui::RichText::new(text).small().color(ui.visuals().weak_text_color()));
    });
}

/// A section title with a rule and, at the right end, a button that copies the numbers under it. Returns whether
/// it was clicked.
pub(crate) fn section_copy(ui: &mut egui::Ui, title: &str) -> bool {
    ui.add_space(6.0);
    ui.horizontal(|ui| {
        ui.label(egui::RichText::new(title).color(ui.visuals().weak_text_color()));
        let size = egui::vec2(26.0, 26.0);
        let y = ui.cursor().center().y;
        let from = ui.cursor().left() + 4.0;
        let to = ui.max_rect().right() - size.x - 6.0;
        ui.painter().hline(from..=to, y, ui.visuals().widgets.noninteractive.bg_stroke);
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let (rect, response) = ui.allocate_exact_size(size, egui::Sense::click());
            let color = if response.hovered() { ui.visuals().strong_text_color() } else { ui.visuals().weak_text_color() };
            let stroke = egui::Stroke::new(1.3, color);
            let c = rect.center();
            ui.painter().rect_stroke(egui::Rect::from_center_size(c + egui::vec2(2.0, -2.0), egui::vec2(10.0, 11.0)), 2.0, stroke, egui::StrokeKind::Middle);
            ui.painter().rect_stroke(egui::Rect::from_center_size(c + egui::vec2(-2.0, 2.0), egui::vec2(10.0, 11.0)), 2.0, stroke, egui::StrokeKind::Middle);
            response.on_hover_text("Copy these numbers as text").clicked()
        })
        .inner
    })
    .inner
}

/// A name on the left and its value on the right.
pub(crate) fn value_row(ui: &mut egui::Ui, name: &str, value: &str) {
    ui.horizontal(|ui| {
        ui.label(name);
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| ui.label(value));
    });
}

/// The colors the levels of an iso-surface are marked with, in turn.
pub(crate) const LEVEL_COLORS: [egui::Color32; 4] = [
    egui::Color32::from_rgb(80, 205, 175),
    egui::Color32::from_rgb(240, 180, 70),
    egui::Color32::from_rgb(120, 160, 245),
    egui::Color32::from_rgb(235, 110, 150),
];

/// Who a modifier panel belongs to: the path above its name ("Group 1 ›") and its icon.
#[derive(Clone, Default)]
pub(crate) struct ModHeader(pub Option<(String, Icon)>);

/// The head of a section of the properties: a rule above it, a chevron and the title, and at the right whatever `right`
/// puts there. Click it to fold or unfold. Returns whether it is open (kept in memory under `key`).
pub(crate) fn section_head(ui: &mut egui::Ui, key: &str, title: &str, default_open: bool, right: impl FnOnce(&mut egui::Ui)) -> bool {
    ui.add_space(4.0);
    let rule_y = ui.cursor().top();
    ui.painter().hline(ui.max_rect().x_range(), rule_y, ui.visuals().widgets.noninteractive.bg_stroke);
    ui.add_space(4.0);
    let id = ui.make_persistent_id(("section-open", key));
    let mut open = ui.data_mut(|m| m.get_persisted::<bool>(id)).unwrap_or(default_open);
    let (head, response) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 30.0), egui::Sense::click());
    let chevron = egui::Rect::from_center_size(egui::pos2(head.left() + 8.0, head.center().y), egui::vec2(16.0, 16.0));
    super::ghost::paint_chevron_dir(ui.painter(), chevron, ui.visuals().text_color(), if open { super::ghost::Dir::Down } else { super::ghost::Dir::Right });
    ui.painter().text(
        egui::pos2(head.left() + 26.0, head.center().y),
        egui::Align2::LEFT_CENTER,
        title,
        egui::FontId::proportional(15.0),
        ui.visuals().strong_text_color(),
    );
    if response.clicked() {
        open = !open;
        ui.data_mut(|m| m.insert_persisted(id, open));
    }
    ui.scope_builder(egui::UiBuilder::new().max_rect(head).layout(egui::Layout::right_to_left(egui::Align::Center)), right);
    open
}

/// A statistic or series that is shown or hidden by clicking it: a rounded outline in its color, a dot that is filled
/// while it is shown, and its name.
pub(crate) fn stat_chip(ui: &mut egui::Ui, on: &mut bool, color: egui::Color32, text: &str, hint: &str) -> egui::Response {
    let font = egui::TextStyle::Body.resolve(ui.style());
    let galley = ui.painter().layout_no_wrap(text.to_string(), font, ui.visuals().text_color());
    let (rect, mut response) = ui.allocate_exact_size(egui::vec2(galley.size().x + 40.0, 28.0), egui::Sense::click());
    if response.clicked() {
        *on = !*on;
        response.mark_changed();
    }
    let (fill, border) =
        if *on { (color.gamma_multiply(0.16), color.gamma_multiply(0.85)) } else { (egui::Color32::TRANSPARENT, egui::Color32::from_gray(75)) };
    let radius = rect.height() / 2.0;
    ui.painter().rect(rect, radius, fill, egui::Stroke::new(1.0, border), egui::StrokeKind::Inside);
    let dot = egui::pos2(rect.left() + 15.0, rect.center().y);
    if *on {
        ui.painter().circle_filled(dot, 5.0, color);
    } else {
        ui.painter().circle_stroke(dot, 4.5, egui::Stroke::new(1.4, color.gamma_multiply(0.8)));
    }
    ui.painter().galley(egui::pos2(rect.left() + 28.0, rect.center().y - galley.size().y / 2.0), galley, ui.visuals().text_color());
    response.on_hover_text(hint)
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
    crate::ui::combo_id(salt).selected_text(label).show_ui(ui, |ui| {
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
        crate::ui::combo_id((salt, "part")).width(90.0).selected_text(shown).show_ui(ui, |ui| {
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
