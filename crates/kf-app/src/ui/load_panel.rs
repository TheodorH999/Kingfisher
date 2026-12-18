//! The "Data to load" card of the display properties: which points or cells of the files are read, and which of their
//! attributes. Folded to one line that says what is read; open, it has the choices and, at the foot, what applying them
//! changes.
use super::*;
use egui::{Color32, CornerRadius, Sense, Stroke, vec2};
use kf_io::Thin;
use std::collections::BTreeSet;

/// "1.9 GB", "145 MB", "12 KB".
fn bytes_text(b: usize) -> String {
    let b = b as f64;
    if b >= 1e9 {
        format!("{:.1} GB", b / 1e9)
    } else if b >= 1e6 {
        format!("{:.0} MB", b / 1e6)
    } else {
        format!("{:.0} KB", (b / 1e3).max(1.0))
    }
}

/// What is read, in a few words: "1 in 10 cells · 6 of 8".
fn summary(d: &Dataset, points: bool) -> String {
    let sub = &d.select.subset;
    let what = if points { "points" } else { "cells" };
    let mut parts: Vec<String> = vec![];
    match sub.thin {
        Thin::Every(n) if n > 1 => parts.push(format!("1 in {n} {what}")),
        Thin::Spaced(n) if n > 1 => parts.push(format!("1 in {n} {what}, spread out")),
        _ => {}
    }
    if sub.region.is_some() {
        parts.push("in a box".into());
    }
    if let (Some(names), Some(all)) = (d.select.names(), &d.available) {
        parts.push(format!("{} of {}", names.len(), all.len()));
    } else if let Some(names) = d.select.names() {
        parts.push(format!("{} attributes", names.len()));
    }
    if parts.is_empty() { "all".into() } else { parts.join(" · ") }
}

/// A row of options of which one is chosen, in one rounded track. Returns the one that was clicked.
pub(super) fn segmented(ui: &mut egui::Ui, options: &[&str], chosen: usize) -> Option<usize> {
    let height = 30.0;
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
    let radius = CornerRadius::same(8);
    ui.painter().rect_filled(rect, radius, Color32::from_black_alpha(70));
    let width = rect.width() / options.len() as f32;
    let mut clicked = None;
    for (i, text) in options.iter().enumerate() {
        let cell = egui::Rect::from_min_size(rect.min + vec2(width * i as f32, 0.0), vec2(width, height));
        let response = ui.interact(cell.shrink(2.0), ui.make_persistent_id(("segment", i)), Sense::click());
        let selected = i == chosen;
        if selected {
            ui.painter().rect_filled(cell.shrink(3.0), CornerRadius::same(6), ui.visuals().selection.bg_fill);
        } else if response.hovered() {
            ui.painter().rect_filled(cell.shrink(3.0), CornerRadius::same(6), Color32::from_white_alpha(10));
        }
        let color = if selected { Color32::WHITE } else { ui.visuals().text_color() };
        ui.painter().text(cell.center(), egui::Align2::CENTER_CENTER, text, egui::TextStyle::Button.resolve(ui.style()), color);
        if response.clicked() {
            clicked = Some(i);
        }
    }
    clicked
}

/// One attribute as a chip: a box that is ticked, its name and the memory it takes. Returns whether it was clicked.
fn attribute_chip(ui: &mut egui::Ui, width: f32, label: &str, size: Option<usize>, on: bool, hint: &str) -> bool {
    let (rect, response) = ui.allocate_exact_size(vec2(width, 30.0), Sense::click());
    if ui.is_rect_visible(rect) {
        let accent = ui.visuals().selection.bg_fill;
        let (fill, border) = if on {
            (accent.gamma_multiply(0.45), accent.lerp_to_gamma(Color32::WHITE, 0.3))
        } else {
            (Color32::from_white_alpha(if response.hovered() { 10 } else { 4 }), Color32::from_white_alpha(28))
        };
        ui.painter().rect(rect, 7.0, fill, Stroke::new(1.0, border), egui::StrokeKind::Inside);
        let tick = egui::Rect::from_center_size(egui::pos2(rect.left() + 17.0, rect.center().y), vec2(17.0, 17.0));
        if on {
            ui.painter().rect_filled(tick, 4.0, accent.lerp_to_gamma(Color32::WHITE, 0.1));
            let c = tick.center();
            ui.painter().add(egui::Shape::line(vec![c + vec2(-4.0, 0.5), c + vec2(-1.2, 3.4), c + vec2(4.4, -3.2)], Stroke::new(1.8, Color32::WHITE)));
        } else {
            ui.painter().rect(tick, 4.0, Color32::from_white_alpha(8), Stroke::new(1.0, Color32::from_white_alpha(45)), egui::StrokeKind::Inside);
        }
        let ink = if on { ui.visuals().strong_text_color() } else { ui.visuals().weak_text_color() };
        ui.painter().text(egui::pos2(rect.left() + 34.0, rect.center().y), egui::Align2::LEFT_CENTER, label, egui::TextStyle::Body.resolve(ui.style()), ink);
        if let Some(b) = size {
            ui.painter().text(
                egui::pos2(rect.right() - 10.0, rect.center().y),
                egui::Align2::RIGHT_CENTER,
                bytes_text(b),
                egui::TextStyle::Small.resolve(ui.style()),
                ui.visuals().weak_text_color(),
            );
        }
    }
    response.on_hover_text(hint).clicked()
}

/// A line of text that is a link: coloured, and clickable.
fn link(ui: &mut egui::Ui, text: &str) -> bool {
    ui.add(egui::Label::new(egui::RichText::new(text).color(ui.visuals().hyperlink_color)).sense(Sense::click()))
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .clicked()
}

/// Choosing which of the attributes in the files are read at all, and which part of the points or cells: a mesh with a
/// hundred fields on it rarely needs them all, and leaving them unread saves the time and the memory.
pub(super) fn data_to_load(ui: &mut egui::Ui, d: &mut Dataset, (bounds, points): (Bounds, bool), act: &mut ListActions) {
    if d.object.is_none() {
        return;
    }
    let part_now = (d.select.subset.region, d.select.subset.thin);
    let id = ui.make_persistent_id(("data to load", d.id));
    let mut open = ui.data_mut(|m| m.get_persisted::<bool>(id)).unwrap_or(false);
    egui::Frame::new().fill(Color32::from_white_alpha(7)).corner_radius(10.0).inner_margin(12.0).show(ui, |ui| {
        ui.set_width(ui.available_width());
        // The head: the chevron, the title, and on the right what is read (folded) or what it takes (open).
        let (head, response) = ui.allocate_exact_size(vec2(ui.available_width(), 24.0), Sense::click());
        let ink = ui.visuals().text_color();
        let chev = egui::Rect::from_center_size(egui::pos2(head.left() + 8.0, head.center().y), vec2(16.0, 16.0));
        paint_chevron_dir(ui.painter(), chev, ink, if open { Dir::Down } else { Dir::Right });
        ui.painter().text(
            egui::pos2(head.left() + 26.0, head.center().y),
            egui::Align2::LEFT_CENTER,
            "Data to load",
            egui::FontId::proportional(15.0),
            ui.visuals().strong_text_color(),
        );
        let right = if open { format!("≈ {}", bytes_text(d.cpu_bytes())) } else { summary(d, points) };
        ui.painter().text(
            egui::pos2(head.right(), head.center().y),
            egui::Align2::RIGHT_CENTER,
            right,
            egui::TextStyle::Body.resolve(ui.style()),
            ui.visuals().weak_text_color(),
        );
        if response.on_hover_text("What is read of the files: part of the points or cells, and some of the attributes").clicked() {
            open = !open;
            ui.data_mut(|m| m.insert_persisted(id, open));
        }
        if !open {
            return;
        }
        ui.add_space(2.0);
        ui.weak("Load less to save memory and time.");
        ui.add_space(8.0);
        let what = if points { "points" } else { "cells" };
        let title = if points { "Points" } else { "Cells" };
        let part = d.part_draft.get_or_insert(part_now);
        ui.label(egui::RichText::new(title).color(ui.visuals().weak_text_color()))
            .on_hover_text("A sequence takes the same ones from every frame, chosen from the first. The points a cell has are read with it.");
        let now = match part.1 {
            Thin::Every(n) if n > 1 => 1,
            Thin::Spaced(n) if n > 1 => 2,
            _ => 0,
        };
        if let Some(i) = segmented(ui, &["All", "Every Nth", "Spread out"], now) {
            let n = if let Thin::Every(n) | Thin::Spaced(n) = part.1 { n.max(2) } else { 10 };
            part.1 = [Thin::All, Thin::Every(n), Thin::Spaced(n)][i];
        }
        if let Thin::Every(n) | Thin::Spaced(n) = &mut part.1 {
            ui.horizontal(|ui| {
                ui.label("Keep 1 in");
                ui.add(egui::DragValue::new(n).range(2..=1_000_000).speed(0.2));
                ui.label(what);
            });
        }
        match part.1 {
            Thin::Every(_) => {
                ui.weak(format!("Picks {what} by their number in the file: fast, but follows the layout of the mesh. Spread out gives even coverage."));
            }
            Thin::Spaced(_) => {
                ui.weak(format!("One in N, at random but evenly spread: none close to another. Takes a moment on millions of {what}."));
            }
            Thin::All => {}
        }
        ui.add_space(4.0);
        let mut boxed = part.0.is_some();
        if ui.checkbox(&mut boxed, format!("Only {what} inside a box")).changed() {
            part.0 = boxed.then(|| if bounds.is_empty() { [Vec3::splat(-1.0), Vec3::splat(1.0)] } else { [bounds.min, bounds.max] });
        }
        if let Some([lo, hi]) = &mut part.0 {
            let size = (bounds.max - bounds.min).max_element().max(1e-6);
            for (label, v) in [("min", lo), ("max", hi)] {
                ui.horizontal(|ui| {
                    ui.label(label);
                    for (c, axis) in ["x", "y", "z"].iter().enumerate() {
                        ui.add(egui::DragValue::new(&mut v[c]).speed(size * 0.005).prefix(format!("{axis} ")).max_decimals(6));
                    }
                });
            }
        }
        ui.add_space(6.0);
        ui.separator();
        ui.add_space(4.0);

        // The attributes.
        let Some(names) = d.available.clone() else {
            ui.label(egui::RichText::new("Attributes").color(ui.visuals().weak_text_color()));
            if ui.add_enabled(!d.listing, egui::Button::new(if d.listing { "Listing…" } else { "List the data in the files" })).clicked() {
                act.list_data = Some(d.id);
            }
            footer(ui, d, part_now, None, None, act);
            return;
        };
        let all: BTreeSet<String> = names.iter().cloned().collect();
        let applied = d.select.names().cloned().unwrap_or_else(|| all.clone());
        let mut draft = d.select_draft.take().unwrap_or_else(|| applied.clone());
        // A vector is one row (its three parts go together), the rest one row each.
        let groups = kf_core::vector_groups(&names);
        let mut rows: Vec<Row> = groups.iter().map(|g| (g.0.clone(), g.1.iter().map(|&i| names[i].clone()).collect(), true)).collect();
        rows.extend(names.iter().enumerate().filter(|(i, _)| !groups.iter().any(|g| g.1.contains(i))).map(|(_, n)| (n.clone(), vec![n.clone()], false)));
        ui.horizontal(|ui| {
            ui.label(egui::RichText::new("Attributes").color(ui.visuals().weak_text_color()));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if link(ui, "None") {
                    draft.clear();
                }
                ui.weak("·");
                if link(ui, "All") {
                    draft = all.clone();
                }
            });
        });
        ui.add_space(2.0);
        let gap = ui.spacing().item_spacing.x;
        let width = ((ui.available_width() - gap) / 2.0).floor();
        egui::ScrollArea::vertical().id_salt(("data rows", d.id)).max_height(260.0).auto_shrink([false, true]).show(ui, |ui| {
            for pair in rows.chunks(2) {
                ui.horizontal(|ui| {
                    for (label, parts, vector) in pair {
                        let on = parts.iter().all(|p| draft.contains(p));
                        let size = parts.iter().map(|p| d.attr_bytes(p)).sum::<Option<usize>>();
                        let hint = if *vector { "A vector: its three parts are read together" } else { "Read this attribute" };
                        if attribute_chip(ui, width, label, size, on, hint) {
                            for p in parts {
                                if on {
                                    draft.remove(p);
                                } else {
                                    draft.insert(p.clone());
                                }
                            }
                        }
                    }
                });
            }
        });

        // A modifier that works on an attribute that will not be read does nothing.
        let unread: Vec<(&'static str, String)> = d
            .modifiers
            .iter()
            .filter_map(|m| Some((m.kind.name(), m.kind.attribute_used()?.to_string())))
            .filter(|(_, a)| {
                let base = a.strip_suffix(" magnitude").unwrap_or(a);
                let from_files: Vec<&String> =
                    all.iter().filter(|n| *n == a || n.strip_prefix(base).is_some_and(|r| matches!(r, "_x" | "_y" | "_z"))).collect();
                !from_files.is_empty() && !from_files.iter().any(|n| draft.contains(*n))
            })
            .collect();
        if let Some((kind, attribute)) = unread.first() {
            ui.add_space(8.0);
            egui::Frame::new().fill(Color32::from_rgba_unmultiplied(220, 160, 40, 32)).corner_radius(8.0).inner_margin(egui::Margin::symmetric(10, 8)).show(
                ui,
                |ui| {
                    ui.set_width(ui.available_width());
                    let amber = Color32::from_rgb(235, 190, 90);
                    ui.horizontal_top(|ui| {
                        let (icon, _) = ui.allocate_exact_size(vec2(18.0, 18.0), Sense::hover());
                        ui.painter().circle_stroke(icon.center(), 8.0, Stroke::new(1.4, amber));
                        ui.painter().line_segment([icon.center() + vec2(0.0, -4.0), icon.center() + vec2(0.0, 1.0)], Stroke::new(1.6, amber));
                        ui.painter().circle_filled(icon.center() + vec2(0.0, 4.2), 1.0, amber);
                        let more = if unread.len() > 1 { format!(" (and {} more)", unread.len() - 1) } else { String::new() };
                        ui.vertical(|ui| {
                            ui.add(egui::Label::new(egui::RichText::new(format!("{kind} uses {attribute}, which won't be read{more}.")).color(amber)).wrap());
                            ui.add(egui::Label::new(egui::RichText::new("It will show nothing until you read it.").color(amber.gamma_multiply(0.8))).wrap());
                        });
                    });
                },
            );
        }

        let chosen = (draft != applied).then(|| if draft == all { kf_io::Select::all() } else { kf_io::Select::only(draft.clone()) });
        let changed_attributes = draft.symmetric_difference(&applied).count();
        if !footer(ui, d, part_now, Some((chosen, all.clone())), Some(Detail { draft: &draft, changed: changed_attributes, rows: &rows }), act) {
            d.select_draft = Some(draft);
        }
    });
}

/// What the attribute chips say, for the foot: the ones ticked, the ones read now, how many differ, and the rows.
struct Detail<'a> {
    draft: &'a BTreeSet<String>,
    changed: usize,
    rows: &'a [Row],
}

/// An attribute row: its name, the attributes of the files it stands for, and whether it is a vector.
type Row = (String, Vec<String>, bool);

/// The foot of the card: what applying the choices changes, and the buttons that read the files again with them or give
/// them up.
fn footer(
    ui: &mut egui::Ui,
    d: &mut Dataset,
    part_now: (Option<[Vec3; 2]>, Thin),
    attrs: Option<(Option<kf_io::Select>, BTreeSet<String>)>,
    detail: Option<Detail>,
    act: &mut ListActions,
) -> bool {
    let part = d.part_draft.unwrap_or(part_now);
    let attrs_changed = attrs.as_ref().is_some_and(|a| a.0.is_some());
    let changes = usize::from(part.1 != part_now.1) + usize::from(part.0 != part_now.0) + detail.as_ref().map_or(0, |x| x.changed);
    let changed = changes > 0 || attrs_changed;

    // What it comes to in memory, where that can be told: every attribute that stays is loaded now, and the box (which
    // keeps who knows how much) is not part of it.
    let estimate = detail.and_then(|Detail { draft, rows, .. }| {
        if part.0.is_some() || part_now.0.is_some() {
            return None;
        }
        let frames = d.cached_frame_count().max(1);
        let mut dropped = 0usize;
        for (_, parts, _) in rows {
            for p in parts {
                match (d.attr_bytes(p), draft.contains(p)) {
                    (Some(b), false) => dropped += b * frames,
                    (None, true) if !d.select.names().is_none_or(|n| n.contains(p)) => return None,
                    _ => {}
                }
            }
        }
        let factor = |t: Thin| match t {
            Thin::Every(n) | Thin::Spaced(n) if n > 1 => n as f64,
            _ => 1.0,
        };
        let now = d.cpu_bytes();
        let after = (now.saturating_sub(dropped) as f64 * factor(part_now.1) / factor(part.1)) as usize;
        Some((now, after))
    });

    ui.add_space(8.0);
    ui.separator();
    ui.add_space(4.0);
    let (mut apply, mut reset) = (false, false);
    ui.horizontal(|ui| {
        let text = match (changes, estimate) {
            (0, _) if !changed => "No changes".to_string(),
            (n, Some((a, b))) => format!("{n} change{} · {} → {}", if n == 1 { "" } else { "s" }, bytes_text(a), bytes_text(b)),
            (n, None) => format!("{} change{}", n.max(1), if n <= 1 { "" } else { "s" }),
        };
        ui.weak(text);
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let accent = ui.visuals().selection.bg_fill.lerp_to_gamma(Color32::from_rgb(40, 130, 210), 0.6);
            let button = egui::Button::new(egui::RichText::new("Apply").color(Color32::WHITE).strong()).fill(if changed {
                accent
            } else {
                Color32::from_white_alpha(10)
            });
            apply = ui.add_enabled(changed, button).on_hover_text("Read the files again with only what is chosen").clicked();
            reset = ui.add_enabled(changed, egui::Button::new("Reset")).on_hover_text("Give up the choices made here").clicked();
        });
    });
    if apply {
        let base = attrs.and_then(|a| a.0).unwrap_or_else(|| d.select.clone());
        act.choose_data = Some((d.id, base.with_subset(kf_io::Subset::new(part.0, part.1))));
    }
    if apply || reset {
        d.select_draft = None;
        d.part_draft = None;
    }
    apply || reset
}
