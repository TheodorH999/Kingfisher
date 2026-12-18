//! The list of datasets, groups, modifiers and rulers, with its menus and drag and drop.
use super::*;
use crate::session::Place;
use std::collections::HashMap;

/// What a ruler or protractor measures, as written.
pub(crate) fn reading(r: &Ruler) -> String {
    if r.line {
        return String::new();
    }
    if r.corner.is_none() {
        return length_text(r.length());
    }
    r.angle().map_or_else(|| "-".to_string(), |a| format!("{a:.1}\u{b0}"))
}

/// How a click in the list picks: alone, added to or taken from what is picked (Cmd/Ctrl), or everything from the
/// selected row to this one (Shift).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) enum Pick {
    #[default]
    Only,
    Toggle,
    Range,
}

impl Pick {
    /// What the keys held down now make a click.
    pub(crate) fn of(ui: &egui::Ui) -> Pick {
        let m = ui.input(|i| i.modifiers);
        if m.command {
            Pick::Toggle
        } else if m.shift {
            Pick::Range
        } else {
            Pick::Only
        }
    }
}

/// Drag-and-drop payload: the id of the ruler or protractor being moved.
pub(crate) struct DragRuler(pub(crate) u64);

/// The rulers and protractors of one group (`None`: of no group) as rows: an eye, an icon, the name (click to
/// select, drag to move) and what it measures. Another ruler dragged onto a row goes above or below it.
pub(crate) fn ruler_rows(
    ui: &mut egui::Ui,
    rulers: &mut [Ruler],
    places: &HashMap<u64, Place>,
    (group, place): (Option<u64>, Place),
    look: RowLook,
    selected: Option<u64>,
    act: &mut ListActions,
) -> Vec<f32> {
    let mut centers = vec![];
    for r in rulers.iter_mut().filter(|r| r.group == group && places.get(&r.id) == Some(&place)) {
        act.order.push(ListRow::Ruler(r.id));
        let on = selected == Some(r.id) || act.marked.contains(&ListRow::Ruler(r.id));
        let row = ui.horizontal(|ui| {
            let back = row_back(ui, on);
            left_column(ui, |ui| {
                eye_toggle(ui, &mut r.visible, look.hidden_by_group);
            });
            member_indent(ui, look.depth);
            gutter(ui);
            icon(
                ui,
                if r.corner.is_some() {
                    Icon::Protractor
                } else if r.line {
                    Icon::Line
                } else {
                    Icon::Ruler
                },
            )
            .on_hover_text(r.kind());
            let label = if r.name.trim().is_empty() { r.kind() } else { r.name.as_str() };
            let name = ui
                .add(row_name(label, on, !r.visible || look.hidden_by_group, false).sense(egui::Sense::click_and_drag()))
                .on_hover_text("Drag above or below another ruler to reorder, or onto a group to move it there");
            #[cfg(test)]
            act.ruler_rects.push((r.id, name.rect));
            name.dnd_set_drag_payload(DragRuler(r.id));
            if name.dragged() {
                drag_ghost(ui.ctx(), label);
            }
            if name.clicked() {
                act.select_ruler = Some(r.id);
                act.pick = Pick::of(ui);
            }
            // Its color, as in the views.
            let (swatch, _) = ui.allocate_exact_size(egui::vec2(8.0, 8.0), egui::Sense::hover());
            ui.painter().circle_filled(swatch.center(), 4.0, egui::Color32::from_rgb(r.color[0], r.color[1], r.color[2]));
            let text = if r.line { length_text(r.length()) } else { reading(r) };
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| ui.label(egui::RichText::new(text).weak()));
            paint_row_back(ui, back, on);
        });
        centers.push(row.response.rect.center().y);
        drop_next_to(ui, row.response.rect, row.response.rect.center().y, ListRow::Ruler(r.id), act);
    }
    centers
}

/// A key as the small box it is drawn as in a hint.
fn keycap(ui: &mut egui::Ui, key: &str) {
    egui::Frame::new().stroke(egui::Stroke::new(1.0, egui::Color32::from_gray(80))).corner_radius(4.0).inner_margin(egui::Margin::symmetric(5, 1)).show(
        ui,
        |ui| {
            ui.label(egui::RichText::new(key).small());
        },
    );
}

/// What a ruler panel's "..." menu asked for (kept for the caller).
#[derive(Clone, Copy, Default, PartialEq)]
pub(crate) struct RulerDelete(pub bool);

/// The properties of a ruler, line or protractor: its name, color and points, what it measures, and what to do with it.
/// Returns whether to plot over it.
pub(crate) fn ruler_panel(ui: &mut egui::Ui, r: &mut Ruler) -> bool {
    let protractor = r.corner.is_some();
    let kind = r.kind().to_string();
    ui.label(egui::RichText::new(&kind).color(ui.visuals().weak_text_color()));
    let editing_id = ui.make_persistent_id(("ruler-rename", r.id));
    let mut editing = ui.data(|d| d.get_temp::<bool>(editing_id)).unwrap_or(false);
    ui.horizontal(|ui| {
        icon(
            ui,
            if protractor {
                Icon::Protractor
            } else if r.line {
                Icon::Line
            } else {
                Icon::Ruler
            },
        );
        if editing {
            let edit = ui.add(egui::TextEdit::singleline(&mut r.name).hint_text(kind.as_str()).desired_width(160.0));
            edit.request_focus();
            if edit.lost_focus() {
                editing = false;
            }
        } else {
            ui.heading(if r.name.trim().is_empty() { kind.as_str() } else { r.name.as_str() });
            if ui.add(egui::Button::new("\u{270e}").frame(false)).on_hover_text("Rename").clicked() {
                editing = true;
            }
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ghost_menu_button(ui, Ghost::More, |ui| {
                if ui
                    .add(
                        egui::Button::new(egui::RichText::new(format!("Delete {}", kind.to_lowercase())).color(egui::Color32::from_rgb(240, 100, 110)))
                            .shortcut_text("X"),
                    )
                    .clicked()
                {
                    ui.ctx().data_mut(|d| d.insert_temp(egui::Id::NULL, RulerDelete(true)));
                    ui.close();
                }
            });
        });
    });
    ui.data_mut(|d| d.insert_temp(editing_id, editing));
    ui.add_space(4.0);
    form_row(ui, "Color", |ui| {
        ui.color_edit_button_srgb(&mut r.color);
        ui.label(egui::RichText::new(format!("#{:02X}{:02X}{:02X}", r.color[0], r.color[1], r.color[2])).monospace());
    });
    section(ui, "Points");
    let names = if protractor { ["Arm 1 end", "Arm 2 end"] } else { ["Start", "End"] };
    if let Some(c) = r.corner.as_mut() {
        form_row(ui, "Corner", |ui| {
            xyz(ui, c, 0.01, None);
        });
    }
    form_row(ui, names[0], |ui| {
        xyz(ui, &mut r.a, 0.01, None);
    });
    if !protractor {
        indented(ui, |ui| {
            if ui.add(egui::Button::new(egui::RichText::new("\u{21c5} Swap ends").color(ui.visuals().hyperlink_color)).frame(false)).clicked() {
                std::mem::swap(&mut r.a, &mut r.b);
            }
        });
    }
    form_row(ui, names[1], |ui| {
        xyz(ui, &mut r.b, 0.01, None);
    });
    ui.add_space(6.0);
    let (big, small) = match r.corner {
        Some(c) => (reading(r), format!("arms {} \u{b7} {}", length_text(c.distance(r.a)), length_text(c.distance(r.b)))),
        None => {
            let d = r.b - r.a;
            (length_text(r.length()), format!("\u{394} {}, {}, {}", fmt_value(d.x), fmt_value(d.y), fmt_value(d.z)))
        }
    };
    egui::Frame::new().fill(egui::Color32::from_white_alpha(10)).corner_radius(8.0).inner_margin(egui::Margin::symmetric(14, 12)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal(|ui| {
            ui.label(egui::RichText::new(big).size(26.0));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| ui.label(egui::RichText::new(small).color(ui.visuals().weak_text_color())));
        });
    });
    let mut plot = false;
    if !protractor {
        section(ui, "Use it");
        let hint = if r.line {
            "Values of the data along the line, to compare with a reference"
        } else {
            "Make this ruler a line (it then shows no length) and plot the values of the data along it"
        };
        let button = egui::Button::new(egui::RichText::new("Plot over this line").color(egui::Color32::WHITE))
            .fill(ui.visuals().selection.bg_fill)
            .min_size(egui::vec2(0.0, 32.0));
        if ui.add(button).on_hover_text(hint).clicked() {
            r.set_line(true);
            plot = true;
        }
        let mut ruler = !r.line;
        if ui.checkbox(&mut ruler, "Show as a ruler").on_hover_text("Shows its length again; off, it is a plain line to plot along").changed() {
            r.set_line(!ruler);
        }
    }
    ui.add_space(6.0);
    ui.label(egui::RichText::new(if protractor { "Drag the points in the view." } else { "Drag the ends in the view." }).color(ui.visuals().weak_text_color()));
    ui.horizontal_wrapped(|ui| {
        keycap(ui, if cfg!(target_os = "macos") { "Cmd" } else { "Ctrl" });
        ui.label(egui::RichText::new("snaps to a vertex or particle,").color(ui.visuals().weak_text_color()));
        keycap(ui, "X");
        ui.label(egui::RichText::new("deletes it.").color(ui.visuals().weak_text_color()));
    });
    plot
}

/// The icon a modifier has in the list.
pub(crate) fn kind_icon(kind: &ModifierKind) -> Icon {
    match kind {
        ModifierKind::Axes(_) => Icon::Axes,
        ModifierKind::ClipPlane(_) => Icon::Plane,
        ModifierKind::Slice(_) => Icon::Slice,
        ModifierKind::Mirror(_) => Icon::Mirror,
        ModifierKind::Isosurface(_) => Icon::Iso,
        ModifierKind::Quality => Icon::Quality,
        ModifierKind::Transform(_) => Icon::Move,
        ModifierKind::Threshold(_) => Icon::Funnel,
        ModifierKind::Glyphs(_) => Icon::Arrow,
        ModifierKind::Calculator(_) => Icon::Calc,
        ModifierKind::FaceOrientation => Icon::Faces,
        ModifierKind::Size => Icon::Size,
        ModifierKind::Pathlines(_) => Icon::Path,
        ModifierKind::Streaklines(_) => Icon::Streak,
        ModifierKind::Streamlines(_) => Icon::Streamlines,
        ModifierKind::Outliers(_) => Icon::Outlier,
        ModifierKind::Displace(_) => Icon::Displace,
        ModifierKind::Compare(_) => Icon::Compare,
        ModifierKind::Gradient(_) => Icon::Gradient,
        ModifierKind::Integrate(_) => Icon::Integral,
    }
}

/// The memory lines of the dataset info: GPU buffers, and what is kept on the CPU side.
pub(crate) fn memory_lines(d: &Dataset, gpu_bytes: Option<u64>) -> Vec<String> {
    let mut lines = vec![];
    if let Some(bytes) = gpu_bytes {
        lines.push(format!("GPU memory: {}", fmt_bytes(bytes)));
    }
    let cpu = d.cpu_bytes() as u64;
    if d.is_animated() {
        lines.push(format!("Frame cache: {} ({} of {} frames)", fmt_bytes(cpu), d.cached_frame_count(), d.frames.len()));
    } else if cpu > 0 {
        lines.push(format!("Attribute data in memory: {}", fmt_bytes(cpu)));
    }
    lines
}

/// A row of the list that can be selected.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum ListRow {
    Group(u64),
    Dataset(u64),
    Modifier(ModOwner, u64),
    Ruler(u64),
}

/// The row below `current` (or above it), going round at the ends. With nothing selected, or a selection that
/// is folded away, stepping down starts at the top and stepping up at the bottom.
pub(crate) fn next_row(rows: &[ListRow], current: Option<ListRow>, down: bool) -> Option<ListRow> {
    let n = rows.len();
    if n == 0 {
        return None;
    }
    let i = match current.and_then(|c| rows.iter().position(|r| *r == c)) {
        Some(i) => (i + if down { 1 } else { n - 1 }) % n,
        None => {
            if down {
                0
            } else {
                n - 1
            }
        }
    };
    Some(rows[i])
}

/// What the dataset list asks the app to do once it has finished drawing
/// (the session can't be changed while the list iterates over it).
#[derive(Default)]
pub(crate) struct ListActions {
    pub(crate) select: Option<u64>,
    pub(crate) select_group: Option<u64>,
    pub(crate) remove: Option<u64>,
    /// Look in the folder of this sequence for new frames.
    pub(crate) reload: Option<u64>,
    /// Read this dataset from another file or folder (which one is asked for after the list is drawn).
    pub(crate) change_source: Option<(u64, bool)>,
    /// Show the curves over time of this sequence.
    pub(crate) plot: Option<u64>,
    /// Find out which attributes the files of this dataset have.
    pub(crate) list_data: Option<u64>,
    /// Read only these attributes of the files of this dataset from now on.
    pub(crate) choose_data: Option<(u64, kf_io::Select)>,
    pub(crate) frame: Option<Bounds>,
    pub(crate) move_to: Option<(u64, Option<u64>)>,
    pub(crate) new_group_with: Option<u64>,
    pub(crate) new_group: bool,
    /// Put a dataset or ruler next to another row: (the one moved, the other, below it rather than above).
    pub(crate) place: Option<(ListRow, ListRow, bool)>,
    pub(crate) move_ruler_to: Option<(u64, Option<u64>)>,
    /// A ruler or protractor was clicked.
    pub(crate) select_ruler: Option<u64>,
    /// How the click that selected something picks it (with Cmd/Ctrl or Shift held, it adds to the selection).
    pub(crate) pick: Pick,
    /// Given to the list: the selected ruler, and the rows selected besides the one that is selected.
    pub(crate) selected_ruler: Option<u64>,
    pub(crate) marked: Vec<ListRow>,
    pub(crate) delete_group: Option<(u64, bool)>,
    pub(crate) frame_group: Option<u64>,
    /// Put a group inside another (`None` = top level): (group, new parent).
    pub(crate) move_group: Option<(u64, Option<u64>)>,
    /// Open files (the "+" of the list).
    pub(crate) open_data: bool,
    /// Add a clip plane to this dataset's pipeline.
    pub(crate) add_clip: Option<u64>,
    /// Add a modifier: (dataset or group, the modifier it works on, which kind).
    pub(crate) add_modifier: Option<(ModOwner, Option<u64>, NewModifier)>,
    pub(crate) select_modifier: Option<(ModOwner, u64)>,
    pub(crate) remove_modifier: Option<(ModOwner, u64)>,
    pub(crate) copy_modifier: Option<(ModOwner, u64)>,
    pub(crate) paste_modifier: Option<ModOwner>,
    /// The name of the copied modifier, for the menus that offer to paste it.
    pub(crate) copied: Option<&'static str>,
    /// The selectable rows as they were drawn, top to bottom (what the arrow keys walk through).
    pub(crate) order: Vec<ListRow>,
    // Screen rectangles of the list items, so tests can aim a simulated mouse at them.
    #[cfg(test)]
    pub(crate) row_rects: Vec<(u64, egui::Rect)>,
    /// Each dataset's row together with its modifiers' rows.
    #[cfg(test)]
    pub(crate) entry_rects: Vec<(u64, egui::Rect)>,
    #[cfg(test)]
    pub(crate) group_rects: Vec<(u64, egui::Rect)>,
    #[cfg(test)]
    pub(crate) ungrouped_rect: Option<egui::Rect>,
    #[cfg(test)]
    pub(crate) new_group_rect: Option<egui::Rect>,
    #[cfg(test)]
    pub(crate) check_rects: Vec<egui::Rect>,
    #[cfg(test)]
    pub(crate) name_rects: Vec<(u64, egui::Rect)>,
    #[cfg(test)]
    pub(crate) ruler_rects: Vec<(u64, egui::Rect)>,
    #[cfg(test)]
    pub(crate) tree_buttons: Vec<(u64, egui::Rect)>,
    #[cfg(test)]
    pub(crate) menu_buttons: Vec<(u64, egui::Rect)>,
    #[cfg(test)]
    pub(crate) group_titles: Vec<(u64, egui::Rect)>,
    #[cfg(test)]
    pub(crate) dataset_menus: Vec<(u64, egui::Rect)>,
    #[cfg(test)]
    pub(crate) add_buttons: Vec<(u64, egui::Rect)>,
    #[cfg(test)]
    pub(crate) group_add_buttons: Vec<(u64, egui::Rect)>,
    /// The folder icon of each group, and the hierarchy lines drawn (data line, modifier line, elbows).
    #[cfg(test)]
    pub(crate) group_folders: Vec<(u64, egui::Rect)>,
    #[cfg(test)]
    pub(crate) hier_lines: Vec<(&'static str, egui::Pos2, egui::Pos2)>,
    #[cfg(test)]
    pub(crate) clip_item: Option<egui::Rect>,
    #[cfg(test)]
    pub(crate) modifier_names: Vec<(u64, egui::Rect)>,
    #[cfg(test)]
    pub(crate) modifier_eyes: Vec<(u64, egui::Rect)>,
    #[cfg(test)]
    #[cfg(test)]
    pub(crate) name_edit: Option<egui::Rect>,
}

/// Drag-and-drop payload: the id of the dataset being moved.
pub(crate) struct DragDataset(pub(crate) u64);

/// Drag-and-drop payload: the id of the group being moved.
pub(crate) struct DragGroup(pub(crate) u64);

/// The Datasets heading, the groups with their members, and the ungrouped datasets.
/// Datasets can be dragged onto a group (or onto "No group", or onto "+ Group").
///
/// Every row starts with the visibility checkbox in one shared left column. Next comes the tree
/// column: a group's fold button, whose centre is also where the vertical hierarchy line runs
/// down to the group's last member.
pub(crate) fn dataset_list(ui: &mut egui::Ui, session: &mut Session, selected: Option<u64>, selected_mod: Option<(ModOwner, u64)>, act: &mut ListActions) {
    let Session { datasets, groups, renderer, selected_group, status, copied_modifier, rulers, .. } = session;
    act.copied = copied_modifier.as_ref().map(|c| c.name());
    let selected_group = *selected_group;
    // X or Delete removes what is selected: the group (its contents stay), the modifier (and the ones working
    // on it), else the dataset.
    if !ui.ctx().text_edit_focused()
        && act.marked.is_empty()
        && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::X) || i.consume_key(egui::Modifiers::NONE, egui::Key::Delete))
    {
        match (selected_group, selected_mod, selected) {
            (Some(g), ..) => act.delete_group = Some((g, false)),
            (None, Some(m), _) => act.remove_modifier = Some(m),
            (None, None, Some(d)) => act.remove = Some(d),
            _ => {}
        }
    }
    // H hides what is selected (or shows it again): the dataset, or the dataset a selected modifier belongs to.
    if !ui.ctx().text_edit_focused() && act.marked.is_empty() && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::H)) {
        let target = match selected_mod {
            Some((ModOwner::Dataset(d), _)) => Some(d),
            Some(_) => None,
            None => selected,
        };
        if let Some(obj) = target.and_then(|id| datasets.iter().find(|d| d.id == id)).and_then(|d| d.object)
            && let Some(o) = renderer.object_mut(obj)
        {
            o.style.visible = !o.style.visible;
            let name = datasets.iter().find(|d| d.object == Some(obj)).map_or("", |d| shown_name(d));
            *status = format!("{} {name}", if o.style.visible { "Showed" } else { "Hid" });
        }
    }
    // A selected modifier takes the highlight from its dataset.
    let selected = if selected_mod.is_some() { None } else { selected };
    ui.horizontal(|ui| {
        ui.heading("Datasets");
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ghost_button(ui, Ghost::Plus, false).on_hover_text("Open files (Cmd+O)").clicked() {
                act.open_data = true;
            }
            let add = ghost_button(ui, Ghost::FolderPlus, false).on_hover_text("Create an empty group, or drop a dataset here to start a new one");
            if add.clicked() {
                act.new_group = true;
            }
            if let Some(p) = add.dnd_release_payload::<DragDataset>() {
                act.new_group_with = Some(p.0);
            }
            if add.dnd_hover_payload::<DragDataset>().is_some() {
                ui.painter().rect_stroke(add.rect.expand(1.0), 3.0, drop_stroke(ui), egui::StrokeKind::Inside);
            }
            #[cfg(test)]
            {
                act.new_group_rect = Some(add.rect);
            }
        });
    });

    // A cleared name falls back to the file name once the rename menu is closed.
    if !egui::Popup::is_any_open(ui.ctx()) {
        for d in datasets.iter_mut().filter(|d| d.name.trim().is_empty()) {
            d.name = d.default_name.clone();
        }
    }

    let group_names: Vec<(u64, String)> = groups.iter().map(|g| (g.id, g.name.clone())).collect();
    let places = rulers.iter().map(|r| (r.id, session::effective_place(datasets, r))).collect();
    let mut env = ListEnv { datasets, rulers, places, renderer, group_names: &group_names, selected, selected_mod, selected_group };
    let roots: Vec<usize> = (0..groups.len()).filter(|&i| groups[i].parent.is_none_or(|p| !groups.iter().any(|g| g.id == p))).collect();
    for i in roots {
        group_block(ui, groups, i, 0, false, &mut env, act);
    }

    let ungrouped = ui
        .scope(|ui| {
            let look = RowLook { depth: 0, hidden_by_group: false };
            let selected_ruler = act.selected_ruler;
            ruler_rows(ui, env.rulers, &env.places, (None, Place::Top), look, selected_ruler, act);
            for d in env.datasets.iter_mut().filter(|d| d.group.is_none()) {
                dataset_entry(ui, d, env.renderer, env.group_names, (env.selected, env.selected_mod), look, act);
                ruler_rows(ui, env.rulers, &env.places, (None, Place::After(d.id)), look, selected_ruler, act);
            }
            ruler_rows(ui, env.rulers, &env.places, (None, Place::End), look, selected_ruler, act);
        })
        .response;
    drop_zone(ui, &ungrouped, None, act);
    #[cfg(test)]
    {
        act.ungrouped_rect = Some(ungrouped.rect);
    }
}

/// A dataset's row with its modifiers below. Another dataset dragged onto it goes above it (over the
/// upper half of its name's line) or below it and its modifiers. Returns the row's rectangle.
pub(crate) fn dataset_entry(
    ui: &mut egui::Ui,
    d: &mut Dataset,
    renderer: &mut Renderer,
    groups: &[(u64, String)],
    (selected, selected_mod): (Option<u64>, Option<(ModOwner, u64)>),
    look: RowLook,
    act: &mut ListActions,
) -> egui::Rect {
    let depth = look.depth;
    let block = ui.scope(|ui| {
        let row = dataset_row(ui, d, renderer, groups, selected, look, act);
        let dim = !d.object.and_then(|o| renderer.object(o)).is_some_and(|o| o.wanted());
        let folded = ui.data(|x| x.get_temp::<bool>(fold_key(d.id))).unwrap_or(false);
        if !folded {
            modifier_rows(ui, ModOwner::Dataset(d.id), &mut d.modifiers, selected_mod, depth, None, dim, act);
        }
        row
    });
    let (row, rect) = (block.inner, block.response.rect);
    #[cfg(test)]
    act.entry_rects.push((d.id, rect));
    drop_next_to(ui, rect, row.center().y, ListRow::Dataset(d.id), act);
    row
}

/// A dataset or ruler dragged over a row of the list goes above it (over the upper half of the line at `split`) or
/// below it (and what hangs from it, as far as `block` reaches), and a line shows where. Taken here, before the group
/// around gets to see it.
pub(crate) fn drop_next_to(ui: &mut egui::Ui, block: egui::Rect, split: f32, target: ListRow, act: &mut ListActions) {
    let ctx = ui.ctx().clone();
    let dragged = egui::DragAndDrop::payload::<DragDataset>(&ctx)
        .map(|p| ListRow::Dataset(p.0))
        .or_else(|| egui::DragAndDrop::payload::<DragRuler>(&ctx).map(|p| ListRow::Ruler(p.0)));
    let Some(dragged) = dragged.filter(|d| *d != target) else { return };
    let area = egui::Rect::from_min_max(block.min, egui::pos2(ui.max_rect().right().max(block.right()), block.max.y));
    let Some(pointer) = ctx.pointer_interact_pos().filter(|p| area.contains(*p) && ui.clip_rect().contains(*p)) else { return };
    let after = pointer.y > split;
    let y = if after { area.bottom() + 1.0 } else { area.top() - 1.0 };
    ui.painter().hline(area.x_range(), y, egui::Stroke::new(2.0, ui.visuals().selection.stroke.color));
    if ctx.input(|i| i.pointer.any_released()) {
        let taken = match dragged {
            ListRow::Dataset(_) => egui::DragAndDrop::take_payload::<DragDataset>(&ctx).is_some(),
            _ => egui::DragAndDrop::take_payload::<DragRuler>(&ctx).is_some(),
        };
        if taken {
            act.place = Some((dragged, target, after));
        }
    }
}

/// What the list needs while it is drawn, bundled so the group tree can recurse.
pub(crate) struct ListEnv<'a> {
    pub(crate) datasets: &'a mut Vec<Dataset>,
    pub(crate) rulers: &'a mut Vec<Ruler>,
    /// Where each ruler is really listed (by id).
    pub(crate) places: HashMap<u64, Place>,
    pub(crate) renderer: &'a mut Renderer,
    pub(crate) group_names: &'a [(u64, String)],
    pub(crate) selected: Option<u64>,
    pub(crate) selected_mod: Option<(ModOwner, u64)>,
    pub(crate) selected_group: Option<u64>,
}

/// One group at tree depth `depth` (0 = top level): its header, its datasets with their modifiers,
/// then the groups inside it. Returns the fold button's rectangle, the anchor of the hierarchy line.
pub(crate) fn group_block(
    ui: &mut egui::Ui,
    groups: &mut [Group],
    idx: usize,
    depth: usize,
    hidden_above: bool,
    env: &mut ListEnv,
    act: &mut ListActions,
) -> egui::Rect {
    let id = groups[idx].id;
    let hidden = hidden_above || !groups[idx].visible;
    let members = env.datasets.iter().filter(|d| d.group == Some(id)).count();
    let children: Vec<usize> = (0..groups.len()).filter(|&i| groups[i].parent == Some(id)).collect();
    // Where this group can be moved to: not into itself or what is inside it.
    let inside: Vec<u64> = {
        let mut all = vec![id];
        let mut i = 0;
        while i < all.len() {
            let cur = all[i];
            all.extend(groups.iter().filter(|g| g.parent == Some(cur)).map(|g| g.id));
            i += 1;
        }
        all
    };
    let targets: Vec<(u64, String)> = groups.iter().filter(|g| !inside.contains(&g.id)).map(|g| (g.id, g.name.clone())).collect();
    let has_parent = groups[idx].parent.is_some();
    let collapsed = groups[idx].collapsed;
    let mut ticks = vec![];
    let mut folder = egui::Rect::NOTHING;
    let (fold, own): (egui::Rect, _) = {
        let own = ui.scope(|ui| {
            let g = &mut groups[idx];
            let offered: Vec<NewModifier> = MODIFIERS
                .iter()
                .copied()
                .filter(|w| session::any_fits(env.datasets.iter().filter(|d| d.group.is_some_and(|x| inside.contains(&x))), *w))
                .collect();
            let (fold, folder_icon) = group_header(ui, g, depth, members, (&targets, &offered), (has_parent, env.selected_group == Some(id)), act);
            folder = folder_icon;
            if !collapsed {
                let look = RowLook { depth: depth + 1, hidden_by_group: hidden };
                let selected_ruler = act.selected_ruler;
                ticks.extend(ruler_rows(ui, env.rulers, &env.places, (Some(id), Place::Top), look, selected_ruler, act));
                for d in env.datasets.iter_mut().filter(|d| d.group == Some(id)) {
                    ticks.push(dataset_entry(ui, d, env.renderer, env.group_names, (env.selected, env.selected_mod), look, act).center().y);
                    ticks.extend(ruler_rows(ui, env.rulers, &env.places, (Some(id), Place::After(d.id)), look, selected_ruler, act));
                }
                ticks.extend(ruler_rows(ui, env.rulers, &env.places, (Some(id), Place::End), look, selected_ruler, act));
                if members == 0 && children.is_empty() && !env.rulers.iter().any(|r| r.group == Some(id)) {
                    ui.horizontal(|ui| {
                        ui.add_space(CHECK_W + GUTTER + 14.0 + folder_shift(ui) + depth as f32 * (GUTTER + MEMBER_INDENT + folder_shift(ui)));
                        ui.weak("empty: drag a dataset here");
                    });
                }
            }
            fold.rect
        });
        (own.inner, own.response)
    };
    drop_zone(ui, &own, Some(id), act);
    #[cfg(test)]
    {
        act.group_rects.push((id, own.rect));
        act.tree_buttons.push((id, fold));
        act.group_folders.push((id, folder));
    }
    if !collapsed {
        for c in children {
            let child_fold = group_block(ui, groups, c, depth + 1, hidden, env, act);
            ticks.push(child_fold.center().y);
        }
    }
    // The data's hierarchy line: from just under the folder icon down to the last entry, with a short tick to each.
    if let Some(last) = ticks.last() {
        let x = folder.center().x;
        let stroke = ui.visuals().widgets.noninteractive.bg_stroke;
        ui.painter().line_segment([egui::pos2(x, folder.bottom() + 1.0), egui::pos2(x, *last)], stroke);
        #[cfg(test)]
        act.hier_lines.push(("data", egui::pos2(x, folder.bottom() + 1.0), egui::pos2(x, *last)));
    }
    // What acts on everything in the group comes last, outside the data's tree: its own hierarchy line
    // hangs from the fold button and runs down alongside all of the group's contents.
    if !collapsed
        && let Some((_, last)) = modifier_rows(ui, ModOwner::Group(id), &mut groups[idx].modifiers, env.selected_mod, 0, Some(fold.center().x), hidden, act)
    {
        let stroke = ui.visuals().widgets.noninteractive.bg_stroke;
        ui.painter().line_segment([egui::pos2(fold.center().x, fold.bottom() + 1.0), egui::pos2(fold.center().x, last)], stroke);
        #[cfg(test)]
        act.hier_lines.push(("modifiers", egui::pos2(fold.center().x, fold.bottom() + 1.0), egui::pos2(fold.center().x, last)));
    }
    fold
}

pub(crate) fn drop_stroke(ui: &egui::Ui) -> egui::Stroke {
    egui::Stroke::new(1.5, ui.visuals().selection.stroke.color)
}

/// Make the full width of `block` a place where a dragged dataset can be dropped
/// (`target` = the group it joins, or `None` for "no group"), outlining it while one hovers.
pub(crate) fn drop_zone(ui: &mut egui::Ui, block: &egui::Response, target: Option<u64>, act: &mut ListActions) {
    let right = ui.max_rect().right().max(block.rect.right());
    let rect = egui::Rect::from_min_max(block.rect.min, egui::pos2(right, block.rect.max.y));
    let zone = ui.interact(rect, ui.scope_id().with(("dnd_zone", target)), egui::Sense::hover());
    if zone.dnd_hover_payload::<DragDataset>().is_some() {
        ui.painter().rect_stroke(rect.expand(1.0), 3.0, drop_stroke(ui), egui::StrokeKind::Inside);
    }
    // (taking a payload of the wrong type would throw it away, so look at the type first)
    let dataset_held = egui::DragAndDrop::has_payload_of_type::<DragDataset>(ui.ctx());
    if dataset_held && let Some(p) = zone.dnd_release_payload::<DragDataset>() {
        act.move_to = Some((p.0, target));
    }
    if zone.dnd_hover_payload::<DragGroup>().is_some() {
        ui.painter().rect_stroke(rect.expand(1.0), 3.0, drop_stroke(ui), egui::StrokeKind::Inside);
    }
    if zone.dnd_hover_payload::<DragRuler>().is_some() {
        ui.painter().rect_stroke(rect.expand(1.0), 3.0, drop_stroke(ui), egui::StrokeKind::Inside);
    }
    if egui::DragAndDrop::has_payload_of_type::<DragRuler>(ui.ctx())
        && let Some(p) = zone.dnd_release_payload::<DragRuler>()
    {
        act.move_ruler_to = Some((p.0, target));
    }
    if !dataset_held && let Some(p) = zone.dnd_release_payload::<DragGroup>() {
        act.move_group = Some((p.0, target));
    }
}

/// Put a dataset or a ruler right above or below another dataset or ruler.
pub(crate) fn place_row(session: &mut Session, row: ListRow, next_to: ListRow, after: bool) {
    match (row, next_to) {
        (ListRow::Dataset(d), ListRow::Dataset(t)) => session.move_dataset(d, t, after),
        (ListRow::Ruler(r), ListRow::Ruler(t)) => session.move_ruler(r, t, after),
        (ListRow::Ruler(r), ListRow::Dataset(t)) => session.place_ruler_by_dataset(r, t, after),
        (ListRow::Dataset(d), ListRow::Ruler(t)) => session.place_dataset_by_ruler(d, t, after),
        _ => {}
    }
}

/// Apply what the list asked for: selection, grouping and removal.
pub(crate) fn apply_list_actions(session: &mut Session, selected: &mut Option<u64>, selected_mod: &mut Option<(ModOwner, u64)>, act: &ListActions) {
    if let Some(id) = act.select {
        *selected = Some(id);
        *selected_mod = None;
        session.selected_group = None;
    }
    if let Some(g) = act.select_group {
        session.selected_group = Some(g);
        *selected = None;
        *selected_mod = None;
    }
    if let Some((owner, m)) = act.select_modifier {
        session.selected_group = None;
        if let ModOwner::Dataset(ds) = owner {
            *selected = Some(ds);
        }
        *selected_mod = Some((owner, m));
    }
    // A new modifier is selected at once, so its properties and its plane widget show up.
    if let Some(ds) = act.add_clip
        && let Some(m) = session.add_clip_plane(ds)
    {
        session.selected_group = None;
        *selected = Some(ds);
        *selected_mod = Some((ModOwner::Dataset(ds), m));
    }
    if let Some((owner, parent, which)) = act.add_modifier
        && let Some(m) = session.add_modifier(owner, parent, which)
    {
        session.selected_group = None;
        if let ModOwner::Dataset(ds) = owner {
            *selected = Some(ds);
        }
        *selected_mod = Some((owner, m));
    }
    if let Some((owner, m)) = act.remove_modifier {
        session.remove_modifier(owner, m);
    }
    if let Some((owner, m)) = act.copy_modifier {
        session.copy_modifier(owner, m);
    }
    // Like a new one, a pasted modifier is selected at once.
    if let Some(owner) = act.paste_modifier
        && let Some(m) = session.paste_modifier(owner)
    {
        session.selected_group = None;
        if let ModOwner::Dataset(ds) = owner {
            *selected = Some(ds);
        }
        *selected_mod = Some((owner, m));
    }
    if let Some((ds, g)) = act.move_to {
        session.assign_group(ds, g);
    }
    if let Some((r, g)) = act.move_ruler_to {
        session.assign_ruler_group(r, g);
    }
    if let Some((row, next_to, after)) = act.place {
        place_row(session, row, next_to, after);
    }
    if let Some((g, parent)) = act.move_group {
        session.set_group_parent(g, parent);
    }
    if act.new_group {
        session.new_group();
    }
    if let Some(ds) = act.new_group_with {
        let g = session.new_group();
        session.assign_group(ds, Some(g));
    }
    if let Some((g, with_datasets)) = act.delete_group {
        session.delete_group(g, with_datasets);
    }
    if let Some(id) = act.remove {
        session.remove(id);
    }
    if let Some(id) = act.plot {
        session.open_plot(id, session.probes_particle(id));
    }
    if session.selected_group.is_some_and(|g| !session.groups.iter().any(|x| x.id == g)) {
        session.selected_group = None;
    }
    if selected.is_some_and(|s| !session.datasets.iter().any(|d| d.id == s)) {
        *selected = session.datasets.last().map(|d| d.id);
    }
    if selected_mod.is_some_and(|(owner, m)| !session.modifiers_of(owner).is_some_and(|ms| ms.iter().any(|x| x.id == m))) {
        *selected_mod = None;
    }
}

// ---- row layout ----------------------------------------------------------------------------------

/// Width of the left column that holds every row's visibility checkbox.
pub(crate) const CHECK_W: f32 = 22.0;

/// What is painted behind a row once it is known how it looks: reserved first so that it lies under the row.
pub(crate) struct RowBack {
    slot: egui::layers::ShapeIdx,
    top: f32,
    hovered: bool,
}

/// Start a row (call it first thing inside the row's `horizontal`): notes where it is, whether the pointer is on it,
/// and lets the ghost buttons show only for a hovered or selected row.
pub(crate) fn row_back(ui: &mut egui::Ui, selected: bool) -> RowBack {
    let top = ui.cursor().top();
    let spacing = ui.spacing().item_spacing.y;
    let band = egui::Rect::from_min_max(
        egui::pos2(ui.max_rect().left(), top - spacing * 0.5),
        egui::pos2(ui.max_rect().right(), top + ui.spacing().interact_size.y + spacing * 0.5),
    );
    let hovered = ui.rect_contains_pointer(band);
    ghosts_hidden(ui.ctx(), !(hovered || selected));
    RowBack { slot: ui.painter().add(egui::Shape::Noop), top, hovered }
}

/// Paint the row's background: the whole width lit with a thin bar at the left when selected, a faint tint when the
/// pointer is on it.
pub(crate) fn paint_row_back(ui: &mut egui::Ui, back: RowBack, selected: bool) {
    let spacing = ui.spacing().item_spacing.y;
    let rect = egui::Rect::from_min_max(
        egui::pos2(ui.max_rect().left() - 2.0, back.top - spacing * 0.5),
        egui::pos2(ui.max_rect().right(), back.top + ui.spacing().interact_size.y + spacing * 0.5),
    );
    let accent = ui.visuals().selection.bg_fill;
    let mut shapes = vec![];
    if selected {
        shapes.push(egui::Shape::rect_filled(rect, 6.0, accent.gamma_multiply(0.45)));
        shapes.push(egui::Shape::rect_filled(
            egui::Rect::from_min_size(rect.left_top() + egui::vec2(0.0, 3.0), egui::vec2(3.0, rect.height() - 6.0)),
            1.5,
            accent.lerp_to_gamma(egui::Color32::WHITE, 0.25),
        ));
    } else if back.hovered {
        shapes.push(egui::Shape::rect_filled(rect, 6.0, egui::Color32::from_white_alpha(10)));
    }
    ui.painter().set(back.slot, egui::Shape::Vec(shapes));
    ghosts_hidden(ui.ctx(), false);
}

/// A name in a row: no frame (the row itself shows the selection), dimmed when what it names is hidden.
pub(crate) fn row_name(text: impl Into<String>, selected: bool, dim: bool, strong: bool) -> egui::Button<'static> {
    let mut t = egui::RichText::new(text);
    if strong {
        t = t.strong();
    }
    if selected {
        t = t.color(egui::Color32::WHITE);
    } else if dim {
        t = t.weak();
    }
    egui::Button::new(t).frame(false).frame_when_inactive(false)
}

/// The key under which the fold state of a dataset's modifiers is kept (in memory only).
pub(crate) fn fold_key(id: u64) -> egui::Id {
    egui::Id::NULL.with(("dataset-folded", id))
}

/// Width of the tree column (fold button / hierarchy line) that follows it.
pub(crate) const GUTTER: f32 = 20.0;

/// Extra indent of a group's members, so they read as children of the folder.
pub(crate) const MEMBER_INDENT: f32 = 6.0;

/// Run `add` inside the fixed-width left column, so checkboxes, spinners and warnings line up.
pub(crate) fn left_column(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui)) {
    let size = egui::vec2(CHECK_W, ui.spacing().interact_size.y);
    ui.allocate_ui_with_layout(size, egui::Layout::left_to_right(egui::Align::Center), add);
}

/// Empty space as wide as the tree column.
pub(crate) fn gutter(ui: &mut egui::Ui) {
    ui.allocate_exact_size(egui::vec2(GUTTER, ui.spacing().interact_size.y), egui::Sense::hover());
}

/// How far the folder icon's centre lies to the right of the fold button's centre. A group's data hangs
/// from its folder icon, its modifiers from its fold button, so each level of data steps in by this much more.
pub(crate) fn folder_shift(ui: &egui::Ui) -> f32 {
    GUTTER * 0.5 + ui.spacing().item_spacing.x + ICON * 0.5
}

/// Extra indent of what sits `depth` groups deep: one step to get under the group's folder icon's
/// content, then a further step per level.
pub(crate) fn member_indent(ui: &mut egui::Ui, depth: usize) {
    if depth > 0 {
        let width = MEMBER_INDENT + (depth - 1) as f32 * (GUTTER + MEMBER_INDENT) + depth as f32 * folder_shift(ui);
        ui.allocate_exact_size(egui::vec2(width, 1.0), egui::Sense::hover());
    }
}

/// How a dataset row is laid out relative to the groups.
#[derive(Clone, Copy)]
pub(crate) struct RowLook {
    /// How many groups it is inside (0 = ungrouped): each level indents one step further.
    pub(crate) depth: usize,
    /// Its group is hidden: the eye is drawn dimmed.
    pub(crate) hidden_by_group: bool,
}

/// One dataset line: visibility checkbox in the left column, tree column, type icon, name and a
/// remove button. The name is clickable (select, double-click frames) and draggable (onto a group).
/// `nested` rows belong to a group and are indented a little further; `hidden_by_group` dims the eye.
/// Returns the line's rectangle.
pub(crate) fn dataset_row(
    ui: &mut egui::Ui,
    d: &mut Dataset,
    renderer: &mut Renderer,
    groups: &[(u64, String)],
    selected: Option<u64>,
    look: RowLook,
    act: &mut ListActions,
) -> egui::Rect {
    let RowLook { depth, hidden_by_group } = look;
    act.order.push(ListRow::Dataset(d.id));
    let row = ui.scope(|ui| {
        ui.horizontal(|ui| {
            let is_selected = selected == Some(d.id) || act.marked.contains(&ListRow::Dataset(d.id));
            let back = row_back(ui, is_selected);
            let hidden = hidden_by_group || d.object.and_then(|o| renderer.object(o)).is_some_and(|o| !o.style.visible);
            left_column(ui, |ui| match d.object.and_then(|o| renderer.object_mut(o)) {
                Some(o) => {
                    let _eye = eye_toggle(ui, &mut o.style.visible, hidden_by_group);
                    #[cfg(test)]
                    act.check_rects.push(_eye.rect);
                }
                None if d.load_error.is_some() => {
                    ui.label("!");
                }
                None => {
                    ui.spinner();
                }
            });
            // A chevron folds the modifiers away (the tree column is there for it, also out of a group).
            member_indent(ui, depth);
            let folded = ui.data(|x| x.get_temp::<bool>(fold_key(d.id))).unwrap_or(false);
            if d.modifiers.is_empty() {
                gutter(ui);
            } else {
                let (rect, chevron) = ui.allocate_exact_size(egui::vec2(GUTTER, ui.spacing().interact_size.y), egui::Sense::click());
                let color = if chevron.hovered() { ui.visuals().strong_text_color() } else { ui.visuals().weak_text_color() };
                paint_chevron_dir(ui.painter(), rect, color, if folded { Dir::Right } else { Dir::Down });
                if chevron.on_hover_text(if folded { "Show the modifiers" } else { "Fold the modifiers away" }).clicked() {
                    ui.data_mut(|x| x.insert_temp(fold_key(d.id), !folded));
                }
            }
            let kind = dataset_icon(d);
            icon(ui, kind).on_hover_text(match kind {
                Icon::Points => "Point cloud",
                Icon::Mesh => "Mesh (triangles)",
                Icon::Hexes => "Volume mesh of hexahedral cells",
                Icon::Tets => "Volume mesh of tetrahedral cells",
                Icon::Pending
                | Icon::Axes
                | Icon::Folder
                | Icon::File
                | Icon::Ruler
                | Icon::Line
                | Icon::Protractor
                | Icon::Size
                | Icon::Plane
                | Icon::Slice
                | Icon::Mirror
                | Icon::Iso
                | Icon::Quality
                | Icon::Move
                | Icon::Funnel
                | Icon::Arrow
                | Icon::Faces
                | Icon::Calc
                | Icon::Path
                | Icon::Streamlines
                | Icon::Streak
                | Icon::Outlier
                | Icon::Gradient
                | Icon::Integral
                | Icon::Plot
                | Icon::LinePlot
                | Icon::Command
                | Icon::RecentFile
                | Icon::Compare
                | Icon::Displace => "Loading...",
            });
            // The name is both clickable and draggable (egui tells them apart by movement), so the
            // checkbox and the x button beside it are never covered by a drag overlay.
            let label = ui
                .add(row_name(shown_name(d), is_selected, hidden, false).sense(egui::Sense::click_and_drag()))
                .on_hover_text("Drag above or below another dataset to reorder, or onto a group to move it there. Double-click to frame in the view.");
            label.dnd_set_drag_payload(DragDataset(d.id));
            if label.dragged() {
                let more = act.marked.len();
                if more > 0 {
                    drag_ghost(ui.ctx(), &format!("{} and {more} more", shown_name(d)));
                } else {
                    drag_ghost(ui.ctx(), shown_name(d));
                }
            }
            if label.clicked() {
                act.select = Some(d.id);
                act.pick = Pick::of(ui);
            }
            if label.double_clicked() {
                act.frame = d.object.and_then(|o| renderer.object(o)).map(|o| o.display_bounds());
            }
            #[cfg(test)]
            act.name_rects.push((d.id, label.rect));
            if folded && !d.modifiers.is_empty() {
                ui.label(egui::RichText::new(format!("{} modifier{}", d.modifiers.len(), if d.modifiers.len() == 1 { "" } else { "s" })).small().weak());
            }
            // "+" adds a modifier to the dataset's pipeline. Before the data has loaded there is nothing to
            // modify, so a plain greyed-out button stands in (a menu inside a disabled section is flaky).
            if d.object.is_some() {
                let (add, _) = modifier_button(ui, |ui| {
                    // Only what can do something with this data is listed.
                    let fits = |which| session::dataset_fits(d, which);
                    if menu_item(ui, Icon::Axes, "Axes").on_hover_text("A box with numbered ticks around the data").clicked() {
                        act.add_modifier = Some((ModOwner::Dataset(d.id), None, NewModifier::Axes));
                        ui.close();
                    }
                    if menu_item(ui, Icon::Calc, "Calculator").on_hover_text("A new attribute computed from the others").clicked() {
                        act.add_modifier = Some((ModOwner::Dataset(d.id), None, NewModifier::Calculator));
                        ui.close();
                    }
                    let item = menu_item(ui, Icon::Plane, "Clip").on_hover_text("Cut away everything on one side of a plane, or outside a box");
                    #[cfg(test)]
                    {
                        act.clip_item = Some(item.rect);
                    }
                    if item.clicked() {
                        act.add_clip = Some(d.id);
                        ui.close();
                    }
                    if fits(NewModifier::Compare)
                        && menu_item(ui, Icon::Compare, "Compare")
                            .on_hover_text("Set an attribute against the same one of another sequence of particles")
                            .clicked()
                    {
                        act.add_modifier = Some((ModOwner::Dataset(d.id), None, NewModifier::Compare));
                        ui.close();
                    }
                    if fits(NewModifier::Displace)
                        && menu_item(ui, Icon::Displace, "Displace").on_hover_text("Move the points by a vector, such as a displacement").clicked()
                    {
                        act.add_modifier = Some((ModOwner::Dataset(d.id), None, NewModifier::Displace));
                        ui.close();
                    }
                    if fits(NewModifier::Quality)
                        && menu_item(ui, Icon::Quality, "Element quality")
                            .on_hover_text("Measure how good the elements are: edge ratio, angles and Jacobian, as data to color by")
                            .clicked()
                    {
                        act.add_modifier = Some((ModOwner::Dataset(d.id), None, NewModifier::Quality));
                        ui.close();
                    }
                    if fits(NewModifier::FaceOrientation)
                        && menu_item(ui, Icon::Faces, "Face orientation").on_hover_text("Triangles seen from the front green, from behind red").clicked()
                    {
                        act.add_modifier = Some((ModOwner::Dataset(d.id), None, NewModifier::FaceOrientation));
                        ui.close();
                    }
                    if fits(NewModifier::Glyphs) && menu_item(ui, Icon::Arrow, "Glyphs").on_hover_text("Arrows for a vector attribute").clicked() {
                        act.add_modifier = Some((ModOwner::Dataset(d.id), None, NewModifier::Glyphs));
                        ui.close();
                    }
                    if fits(NewModifier::Gradient)
                        && menu_item(ui, Icon::Gradient, "Gradient")
                            .on_hover_text("The gradient of a field on the cells, and the vorticity, Q-criterion and lambda2 of a velocity")
                            .clicked()
                    {
                        act.add_modifier = Some((ModOwner::Dataset(d.id), None, NewModifier::Gradient));
                        ui.close();
                    }
                    if fits(NewModifier::Integrate)
                        && menu_item(ui, Icon::Integral, "Integral")
                            .on_hover_text("The integral of a field over the data, a plane or an iso-surface: area or volume, total, mean and flux")
                            .clicked()
                    {
                        act.add_modifier = Some((ModOwner::Dataset(d.id), None, NewModifier::Integrate));
                        ui.close();
                    }
                    if fits(NewModifier::Isosurface)
                        && menu_item(ui, Icon::Iso, "Iso-surface").on_hover_text("The surface inside a volume mesh where an attribute has one value").clicked()
                    {
                        act.add_modifier = Some((ModOwner::Dataset(d.id), None, NewModifier::Isosurface));
                        ui.close();
                    }
                    if menu_item(ui, Icon::Mirror, "Mirror").on_hover_text("A mirror image of the data in a plane").clicked() {
                        act.add_modifier = Some((ModOwner::Dataset(d.id), None, NewModifier::Mirror));
                        ui.close();
                    }
                    if fits(NewModifier::Outliers)
                        && menu_item(ui, Icon::Outlier, "Outliers")
                            .on_hover_text("Mark the points with broken values, far from the rest or with a value too high or too low")
                            .clicked()
                    {
                        act.add_modifier = Some((ModOwner::Dataset(d.id), None, NewModifier::Outliers));
                        ui.close();
                    }
                    if fits(NewModifier::Pathlines)
                        && menu_item(ui, Icon::Path, "Pathlines").on_hover_text("Lines through the places some points had in the last frames").clicked()
                    {
                        act.add_modifier = Some((ModOwner::Dataset(d.id), None, NewModifier::Pathlines));
                        ui.close();
                    }
                    if menu_item(ui, Icon::Size, "Size").on_hover_text("Area, volume and the size of every element").clicked() {
                        act.add_modifier = Some((ModOwner::Dataset(d.id), None, NewModifier::Size));
                        ui.close();
                    }
                    if fits(NewModifier::Slice) && menu_item(ui, Icon::Slice, "Slice").on_hover_text("Draw the line where a plane cuts the surface").clicked() {
                        act.add_modifier = Some((ModOwner::Dataset(d.id), None, NewModifier::Slice));
                        ui.close();
                    }
                    if fits(NewModifier::Streaklines)
                        && menu_item(ui, Icon::Streak, "Streaklines").on_hover_text("Lines for the points that pass through a box").clicked()
                    {
                        act.add_modifier = Some((ModOwner::Dataset(d.id), None, NewModifier::Streaklines));
                        ui.close();
                    }
                    if fits(NewModifier::Streamlines)
                        && menu_item(ui, Icon::Streamlines, "Streamlines")
                            .on_hover_text("Lines that follow a vector, such as a velocity, through a volume mesh")
                            .clicked()
                    {
                        act.add_modifier = Some((ModOwner::Dataset(d.id), None, NewModifier::Streamlines));
                        ui.close();
                    }
                    if menu_item(ui, Icon::Funnel, "Threshold").on_hover_text("Keep only what has an attribute value in a range").clicked() {
                        act.add_modifier = Some((ModOwner::Dataset(d.id), None, NewModifier::Threshold));
                        ui.close();
                    }
                    if menu_item(ui, Icon::Move, "Transform").on_hover_text("Translate, rotate and scale the dataset").clicked() {
                        act.add_modifier = Some((ModOwner::Dataset(d.id), None, NewModifier::Transform));
                        ui.close();
                    }
                });
                let _add = add.on_hover_text("Add a modifier to this dataset (key: M)");
                #[cfg(test)]
                act.add_buttons.push((d.id, _add.rect));
            } else {
                let _add = modifier_button_disabled(ui).on_disabled_hover_text("Available once the data has loaded");
                #[cfg(test)]
                act.add_buttons.push((d.id, _add.rect));
            }
            // The same menu on right-click and behind a visible "..." button (not everyone has right-click).
            // It holds a text field, so it must close only on clicks outside it.
            let keep_open = egui::PopupCloseBehavior::CloseOnClickOutside;
            let bounds = d.object.and_then(|o| renderer.object(o)).map(|o| o.display_bounds());
            egui::Popup::context_menu(&label).close_behavior(keep_open).show(|ui| dataset_menu(ui, d, groups, bounds, act));
            let config = egui::containers::menu::MenuConfig::new().close_behavior(keep_open);
            let (menu, _) = ghost_menu_button_with(ui, Ghost::More, config, |ui| dataset_menu(ui, d, groups, bounds, act));
            let _menu = menu.on_hover_text("Rename, frame or remove this dataset, or move it to a group");
            #[cfg(test)]
            act.dataset_menus.push((d.id, _menu.rect));
            paint_row_back(ui, back, is_selected);
        });
    });
    #[cfg(test)]
    act.row_rects.push((d.id, row.response.rect));
    row.response.rect
}

/// A small label that follows the pointer while a dataset is being dragged.
pub(crate) fn drag_ghost(ctx: &egui::Context, name: &str) {
    ctx.set_cursor_icon(egui::CursorIcon::Grabbing);
    let Some(pos) = ctx.pointer_interact_pos() else { return };
    egui::Area::new(egui::Id::unique("dataset_drag_ghost")).order(egui::Order::Tooltip).fixed_pos(pos + egui::vec2(14.0, 10.0)).interactable(false).show(
        ctx,
        |ui| {
            egui::Frame::popup(ui.style()).show(ui, |ui| ui.label(name));
        },
    );
}

/// Extra indent of modifier rows, so they read as children of their dataset.
pub(crate) const MODIFIER_INDENT: f32 = 18.0;

/// A dataset's modifiers as a tree under its row: each modifier is indented below the one it works on.
/// With `anchor_x` the top-level modifiers hang from a line at that x (a group's fold button) instead
/// of from a dataset's icon (the caller then draws that line). Returns where the first row starts and
/// where the last top-level row's elbow is, if there are any rows.
#[allow(clippy::too_many_arguments)]
pub(crate) fn modifier_rows(
    ui: &mut egui::Ui,
    owner: ModOwner,
    mods: &mut [Modifier],
    selected_mod: Option<(ModOwner, u64)>,
    group_depth: usize,
    anchor_x: Option<f32>,
    dim: bool,
    act: &mut ListActions,
) -> Option<(f32, f32)> {
    let tree = session::modifier_tree(mods);
    // Where the first row starts, and where the elbow of the last top-level row is.
    let mut span: Option<(f32, f32)> = None;
    for (n, &(i, depth)) in tree.iter().enumerate() {
        // A vertical line at an ancestor's level goes on through this row if a later row hangs from it too.
        let continuing: Vec<bool> = (0..depth)
            .map(|level| {
                for &(_, later) in &tree[n + 1..] {
                    if later == level {
                        return true;
                    }
                    if later < level {
                        return false;
                    }
                }
                false
            })
            .collect();
        // ... and so does the row's own line, if a later row at the same level hangs from the same parent.
        let sibling_follows = tree[n + 1..].iter().map(|t| t.1).find(|&later| later <= depth).is_some_and(|later| later == depth);
        let parent_off = mods[i].parent.is_some_and(|p| !session::modifiers_active(mods, p));
        let (top, y) = modifier_row(
            ui,
            owner,
            &mut mods[i],
            ModifierLook { depth, continuing, sibling_follows, group_depth, anchor_x, dimmed: dim || parent_off },
            selected_mod,
            act,
        );
        let first = span.map_or(top, |s| s.0);
        span = Some((first, if depth == 0 { y } else { span.map_or(y, |s| s.1) }));
    }
    span
}

/// How a modifier row is placed in the tree.
pub(crate) struct ModifierLook {
    /// 0 = works on the dataset, 1 = on a modifier of the dataset, ...
    pub(crate) depth: usize,
    /// For each level above this row: does that level's vertical line go on below this row?
    pub(crate) continuing: Vec<bool>,
    /// The line at this row's own level goes on below it, to a later row at the same level.
    pub(crate) sibling_follows: bool,
    /// How many groups its dataset is inside.
    pub(crate) group_depth: usize,
    /// Where the top-level lines come from, if not from the dataset's icon (a group's fold button).
    pub(crate) anchor_x: Option<f32>,
    /// Its source is hidden or switched off: the switch is drawn dimmed.
    pub(crate) dimmed: bool,
}

/// One modifier line under its source: enable switch in the left column, hierarchy line, icon, name,
/// "+" (add a modifier working on this one) and remove button.
/// Clicking the name selects the modifier (its properties then replace the dataset's in the panel).
pub(crate) fn modifier_row(
    ui: &mut egui::Ui,
    owner: ModOwner,
    m: &mut Modifier,
    look: ModifierLook,
    selected_mod: Option<(ModOwner, u64)>,
    act: &mut ListActions,
) -> (f32, f32) {
    let ModifierLook { depth, continuing, sibling_follows, group_depth, anchor_x, dimmed } = look;
    act.order.push(ListRow::Modifier(owner, m.id));
    ui.horizontal(|ui| {
        let is_selected = selected_mod == Some((owner, m.id));
        let back = row_back(ui, is_selected);
        let top = ui.cursor().top() - ui.spacing().item_spacing.y;
        let bottom = ui.cursor().top() + ui.spacing().interact_size.y + ui.spacing().item_spacing.y;
        left_column(ui, |ui| {
            let _eye = eye_toggle_hint(ui, &mut m.enabled, dimmed, ("Enabled. Click to switch off.", "Switched off. Click to enable."));
            #[cfg(test)]
            act.modifier_eyes.push((m.id, _eye.rect));
        });
        // Hierarchy lines: one vertical line per level, starting under the dataset's icon (or at the
        // anchor), and an elbow to this modifier.
        let (x0, push) = match anchor_x {
            Some(ax) => (ax, (ax - ICON * 0.5 - ui.cursor().left()).max(0.0)),
            None => {
                member_indent(ui, group_depth);
                gutter(ui);
                (ui.cursor().left() + ICON * 0.5, 0.0)
            }
        };
        ui.allocate_exact_size(egui::vec2(MODIFIER_INDENT * (depth + 1) as f32 + push, 1.0), egui::Sense::hover());
        let icon_kind = kind_icon(&m.kind);
        let symbol = icon(ui, icon_kind).on_hover_text("Modifier");
        let (y, stroke) = (symbol.rect.center().y, ui.visuals().widgets.noninteractive.bg_stroke);
        let x = x0 + MODIFIER_INDENT * depth as f32;
        let painter = ui.painter();
        // (a group's line from its fold button is drawn as one piece by the group)
        let own_line_at = |level: usize| !(anchor_x.is_some() && level == 0);
        let own_line = own_line_at(depth);
        if own_line {
            painter.line_segment([egui::pos2(x, top), egui::pos2(x, y)], stroke);
        }
        #[cfg(test)]
        act.hier_lines.push(("elbow", egui::pos2(x, y), egui::pos2(x + MODIFIER_INDENT - 2.0, y)));
        if sibling_follows && own_line {
            painter.line_segment([egui::pos2(x, y), egui::pos2(x, bottom)], stroke);
        }
        for (level, goes_on) in continuing.iter().enumerate() {
            if *goes_on && own_line_at(level) {
                let lx = x0 + MODIFIER_INDENT * level as f32;
                painter.line_segment([egui::pos2(lx, top), egui::pos2(lx, bottom)], stroke);
            }
        }
        let name = ui.add(row_name(m.kind.name(), is_selected, dimmed || !m.enabled, false));
        if name.clicked() {
            act.select_modifier = Some((owner, m.id));
        }
        name.context_menu(|ui| {
            if ui.add(egui::Button::new("Copy").shortcut_text(command_key("C"))).on_hover_text("To paste it on another dataset or group").clicked() {
                act.copy_modifier = Some((owner, m.id));
                ui.close();
            }
            paste_item(ui, owner, act);
            if ui.add(egui::Button::new("Remove").shortcut_text("X")).clicked() {
                act.remove_modifier = Some((owner, m.id));
                ui.close();
            }
        });
        #[cfg(test)]
        act.modifier_names.push((m.id, name.rect));
        if matches!(owner, ModOwner::Group(_)) {
            ui.label(egui::RichText::new("applies to the whole group").small().weak());
        }
        // Modifiers do not work on each other (a clip next to a clip cuts the same as one inside the other), so
        // only the dataset has the wrench. The one exception is a slice, which can be sliced again.
        if matches!(m.kind, ModifierKind::Slice(_)) {
            let (add, _) = modifier_button(ui, |ui| {
                if menu_item(ui, modifier_icon(NewModifier::Slice), "Slice").clicked() {
                    act.add_modifier = Some((owner, Some(m.id), NewModifier::Slice));
                    ui.close();
                }
            });
            add.on_hover_text("Slice this slice again: the faces give a line, the line gives points");
        }
        paint_row_back(ui, back, is_selected);
        (top, y)
    })
    .inner
}

/// The menu entry that adds the copied modifier to `owner`.
fn paste_item(ui: &mut egui::Ui, owner: ModOwner, act: &mut ListActions) {
    let label = act.copied.map_or("Paste modifier".to_string(), |name| format!("Paste {name}"));
    if ui.add_enabled(act.copied.is_some(), egui::Button::new(label).shortcut_text(command_key("V"))).on_disabled_hover_text("Copy a modifier first").clicked()
    {
        act.paste_modifier = Some(owner);
        ui.close();
    }
}

/// Contents of a dataset's menu: rename field, frame, move to a group, remove.
pub(crate) fn dataset_menu(ui: &mut egui::Ui, d: &mut Dataset, groups: &[(u64, String)], bounds: Option<Bounds>, act: &mut ListActions) {
    ui.label("Name");
    let name = ui.text_edit_singleline(&mut d.name);
    #[cfg(test)]
    {
        act.name_edit = Some(name.rect);
    }
    if name.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
        ui.close();
    }
    ui.separator();
    if ui.add_enabled(bounds.is_some(), egui::Button::new("Frame in view")).clicked() {
        act.frame = bounds;
        ui.close();
    }
    if d.is_animated()
        && d.object.is_some()
        && ui
            .button("Plot over time")
            .on_hover_text("Curves of an attribute over all frames: min, mean, max or sum of the dataset, or the probed particle")
            .clicked()
    {
        act.plot = Some(d.id);
        ui.close();
    }
    for (folder, label, hover) in [
        (false, "Change file…", "Read another file (or the sequence it belongs to) in place of this one; the look and modifiers stay"),
        (true, "Change folder…", "Read the sequence in another folder in place of this one; the look and modifiers stay"),
    ] {
        if ui
            .add_enabled(d.object.is_some() || d.load_error.is_some(), egui::Button::new(label))
            .on_hover_text(hover)
            .on_disabled_hover_text("Still loading")
            .clicked()
        {
            act.change_source = Some((d.id, folder));
            ui.close();
        }
    }
    let reload = if d.is_animated() {
        "Look in the folder for frames that are new or were written again (R reloads everything)"
    } else {
        "Read the file again, keeping how it is shown and its modifiers"
    };
    if ui
        .add_enabled(d.is_animated() || d.object.is_some() || d.load_error.is_some(), egui::Button::new("Reload"))
        .on_hover_text(reload)
        .on_disabled_hover_text("Still loading")
        .clicked()
    {
        act.reload = Some(d.id);
        ui.close();
    }
    ui.menu_button("Move to group", |ui| {
        if ui.add_enabled(d.group.is_some(), egui::Button::new("(no group)")).clicked() {
            act.move_to = Some((d.id, None));
            ui.close();
        }
        for (id, name) in groups {
            if ui.add_enabled(d.group != Some(*id), egui::Button::new(name)).clicked() {
                act.move_to = Some((d.id, Some(*id)));
                ui.close();
            }
        }
        ui.separator();
        if ui.button("New group").clicked() {
            act.new_group_with = Some(d.id);
            ui.close();
        }
    });
    if d.object.is_some() {
        paste_item(ui, ModOwner::Dataset(d.id), act);
    }
    if ui.add(egui::Button::new("Remove").shortcut_text("X")).clicked() {
        act.remove = Some(d.id);
        ui.close();
    }
}

/// A group line: visibility checkbox in the left column, then the fold button (the top of the
/// hierarchy line), a folder icon, the name and a "..." menu (also on right-click).
/// Returns the fold button's response and the folder icon's rectangle.
pub(crate) fn group_header(
    ui: &mut egui::Ui,
    g: &mut Group,
    depth: usize,
    members: usize,
    (targets, offered): (&[(u64, String)], &[NewModifier]),
    (has_parent, selected): (bool, bool),
    act: &mut ListActions,
) -> (egui::Response, egui::Rect) {
    act.order.push(ListRow::Group(g.id));
    ui.horizontal(|ui| {
        let back = row_back(ui, selected);
        left_column(ui, |ui| {
            let _eye = eye_toggle(ui, &mut g.visible, false);
            #[cfg(test)]
            act.check_rects.push(_eye.rect);
        });
        ui.allocate_exact_size(egui::vec2(depth as f32 * (GUTTER + MEMBER_INDENT + folder_shift(ui)), 1.0), egui::Sense::hover());
        let size = egui::vec2(GUTTER, ui.spacing().interact_size.y);
        let (fold_rect, fold) = ui.allocate_exact_size(size, egui::Sense::click());
        let fold = fold.on_hover_text(if g.collapsed { "Unfold the group" } else { "Fold the group" });
        let color = if fold.hovered() { ui.visuals().strong_text_color() } else { ui.visuals().weak_text_color() };
        paint_chevron_dir(ui.painter(), fold_rect, color, if g.collapsed { Dir::Right } else { Dir::Down });
        if fold.clicked() {
            g.collapsed = !g.collapsed;
        }
        let folder = icon(ui, Icon::Folder).on_hover_text("Group").rect;
        let label = ui
            .add(row_name(g.name.clone(), selected, !g.visible, true).sense(egui::Sense::click_and_drag()))
            .on_hover_text("Click to select it (X removes the group, its contents stay). Double-click to frame the group. Drop datasets or groups here to add them; drag it onto another group to nest it.");
        // The number of what is inside, in a small badge.
        egui::Frame::new().fill(egui::Color32::from_white_alpha(14)).corner_radius(10.0).inner_margin(egui::Margin::symmetric(7, 1)).show(ui, |ui| {
            ui.label(egui::RichText::new(members.to_string()).small().weak());
        });
        label.dnd_set_drag_payload(DragGroup(g.id));
        if label.dragged() { drag_ghost(ui.ctx(), &g.name); }
        if label.clicked() { act.select_group = Some(g.id); }
        if label.double_clicked() { act.frame_group = Some(g.id); }
        // egui menus close on any click inside them by default, which would shut the menu the moment
        // you click into the name field. Close only on clicks outside (the buttons close it themselves).
        let keep_open = egui::PopupCloseBehavior::CloseOnClickOutside;
        egui::Popup::context_menu(&label).close_behavior(keep_open).show(|ui| group_menu(ui, g, targets, has_parent, act));
        let (add, _) = modifier_button(ui, |ui| {
            for (label, hint, which) in [
                ("Axes", "A box with numbered ticks around all of the group", NewModifier::Axes),
                ("Calculator", "A new attribute computed from the others, for every dataset in the group", NewModifier::Calculator),
                ("Clip", "Cut away everything on one side of a plane, or outside a box, in every dataset of the group", NewModifier::ClipPlane),
                ("Compare", "Set an attribute against the same one of another sequence of particles, in every sequence of the group", NewModifier::Compare),
                ("Displace", "Move the points of every dataset in the group by a vector", NewModifier::Displace),
                ("Element quality", "Measure how good the elements of every dataset in the group are", NewModifier::Quality),
                ("Face orientation", "Triangles seen from the front green, from behind red", NewModifier::FaceOrientation),
                ("Glyphs", "Arrows for a vector attribute", NewModifier::Glyphs),
                ("Gradient", "The gradient of a field, and the vorticity and Q-criterion of a velocity, in every volume mesh of the group", NewModifier::Gradient),
                ("Iso-surface", "The surface where an attribute has one value, in every volume mesh of the group", NewModifier::Isosurface),
                ("Mirror", "A mirror image of every dataset of the group in a plane", NewModifier::Mirror),
                ("Outliers", "Mark the points that look wrong, in every point cloud of the group", NewModifier::Outliers),
                ("Pathlines", "The paths of some particles of every sequence in the group", NewModifier::Pathlines),
                ("Size", "Measure every dataset of the group", NewModifier::Size),
                ("Slice", "Draw the line where a plane cuts the surface, in every dataset of the group", NewModifier::Slice),
                ("Streaklines", "Lines for the points that pass through a box, in every sequence of the group", NewModifier::Streaklines),
                ("Streamlines", "Lines that follow a vector through every volume mesh of the group", NewModifier::Streamlines),
                ("Threshold", "Keep only what has an attribute value in a range, in every dataset of the group", NewModifier::Threshold),
                ("Transform", "Translate, rotate and scale every dataset of the group together", NewModifier::Transform),
            ] {
                if !offered.contains(&which) { continue; }
                if menu_item(ui, modifier_icon(which), label).on_hover_text(hint).clicked() {
                    act.add_modifier = Some((ModOwner::Group(g.id), None, which));
                    ui.close();
                }
            }
        });
        let add = add.on_hover_text("Add a modifier that acts on everything in this group");
        #[cfg(test)]
        act.group_add_buttons.push((g.id, add.rect));
        #[cfg(not(test))]
        let _ = add;
        let config = egui::containers::menu::MenuConfig::new().close_behavior(keep_open);
        let (menu, _) = ghost_menu_button_with(ui, Ghost::More, config, |ui| group_menu(ui, g, targets, has_parent, act));
        let menu = menu.on_hover_text("Rename, frame or delete this group");
        #[cfg(test)]
        {
            act.menu_buttons.push((g.id, menu.rect));
            act.group_titles.push((g.id, label.rect));
        }
        #[cfg(not(test))]
        let _ = menu;
        paint_row_back(ui, back, selected);
        (fold, folder)
    })
    .inner
}

pub(crate) fn group_menu(ui: &mut egui::Ui, g: &mut Group, targets: &[(u64, String)], has_parent: bool, act: &mut ListActions) {
    ui.label("Name");
    let name = ui.text_edit_singleline(&mut g.name);
    #[cfg(test)]
    {
        act.name_edit = Some(name.rect);
    }
    if name.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
        ui.close();
    }
    ui.separator();
    if ui.button("Frame group").clicked() {
        act.frame_group = Some(g.id);
        ui.close();
    }
    ui.menu_button("Move to group", |ui| {
        if ui.add_enabled(has_parent, egui::Button::new("(top level)")).clicked() {
            act.move_group = Some((g.id, None));
            ui.close();
        }
        for (id, name) in targets {
            if ui.button(name).clicked() {
                act.move_group = Some((g.id, Some(*id)));
                ui.close();
            }
        }
    });
    paste_item(ui, ModOwner::Group(g.id), act);
    if ui.button("Delete group (keep contents)").clicked() {
        act.delete_group = Some((g.id, false));
        ui.close();
    }
    if ui.button("Remove group and everything in it").clicked() {
        act.delete_group = Some((g.id, true));
        ui.close();
    }
}
