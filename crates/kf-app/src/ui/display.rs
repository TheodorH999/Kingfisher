//! The side panel: the list above, and below it the properties of what is selected.
use super::*;
use kf_io::Thin;
use kf_render::SceneObject;

impl App {
    pub(crate) fn side_panel(&mut self, ui: &mut egui::Ui, rs: &eframe::egui_wgpu::RenderState) {
        let ctx = ui.ctx().clone();
        let mut act = ListActions::default();
        self.sync_marked();
        act.marked = self.marked.clone();
        act.selected_ruler = self.selected_ruler;
        // What is known about the selected dataset sits at the bottom, under its own header.
        if let Some(d) = self.selected.and_then(|id| self.session.datasets.iter().find(|d| d.id == id)) {
            let gpu = d.object.and_then(|o| self.session.renderer.object(o)).map(|o| o.gpu_bytes());
            egui::Panel::bottom("dataset_info").resizable(false).show(ui, |ui| {
                ui.heading("Information");
                if d.is_animated() && d.object.is_some() {
                    ui.label(format!("{} {} in current frame", d.shown_count, if d.is_points() { "points" } else { "vertices" }));
                } else {
                    ui.label(&d.info);
                }
                for line in memory_lines(d, gpu) {
                    ui.label(line);
                }
                if let Some(e) = &d.load_error {
                    ui.colored_label(egui::Color32::LIGHT_RED, e);
                }
                if d.is_animated() {
                    let (a, b) = (d.frames[0].number, d.frames[d.frames.len() - 1].number);
                    ui.label(format!(
                        "{} frames ({a} … {b}), showing {}",
                        d.frames.len(),
                        d.shown_frame().map_or("-".into(), |i| d.frames[i].number.to_string())
                    ));
                    if !d.failed.is_empty() {
                        let (i, e) = d.failed.iter().min_by_key(|(i, _)| **i).unwrap();
                        ui.colored_label(egui::Color32::LIGHT_RED, format!("{} frame(s) failed, e.g. frame {}: {e}", d.failed.len(), d.frames[*i].number));
                    }
                }
            });
        }
        dataset_list(ui, &mut self.session, self.selected, self.selected_mod, &mut act);
        self.list_order = act.order.clone();
        ui.separator();
        // What the selected modifier makes can be coloured by right here: the dataset has one colouring, this
        // sets it. It stays at the bottom, above what is known about the dataset.
        if let Some((ModOwner::Dataset(ds), mid)) = self.selected_mod
            && let Some(d) = self.session.datasets.iter_mut().find(|d| d.id == ds)
        {
            let made = match d.modifiers.iter().find(|m| m.id == mid).map(|m| &m.kind) {
                Some(ModifierKind::Size) => d
                    .size_attr_names()
                    .into_iter()
                    .filter(|n| [kf_core::CELL_VOLUME, kf_core::CELL_MIN_EDGE, kf_core::CELL_MAX_EDGE].contains(&n.as_str()))
                    .collect(),
                Some(ModifierKind::Gradient(_)) => d.made_by(mid),
                Some(ModifierKind::Quality) => {
                    kf_core::QUALITY_NAMES.iter().map(|n| n.to_string()).filter(|n| d.size_attr_names().contains(n) || d.attr_names.contains(n)).collect()
                }
                Some(ModifierKind::Calculator(c)) if d.attr_names.contains(&c.name) => vec![c.name.clone()],
                _ => vec![],
            };
            if !made.is_empty() {
                egui::Panel::bottom("color-by-made").resizable(false).show(ui, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        ui.label("Color by");
                        for n in made {
                            let on = d.color_by == ColorBy::Attribute(n.clone());
                            if ui.selectable_label(on, &n).on_hover_text("Color the dataset by this").clicked() {
                                d.color_by = if on { ColorBy::Solid } else { ColorBy::Attribute(n) };
                            }
                        }
                    });
                });
            }
        }
        // The properties scroll when they are taller than the room left. A calculator has its own scrolling
        // list of what it offers, which needs some room to be of use.
        let calculator = self
            .selected_mod
            .and_then(|(owner, mid)| self.session.modifiers_of(owner)?.iter().find(|m| m.id == mid))
            .is_some_and(|m| matches!(m.kind, ModifierKind::Calculator(_)));
        let (scan, load_cmap) = if calculator && ui.available_height() >= 360.0 {
            self.properties(ui, rs, &mut act)
        } else {
            egui::ScrollArea::vertical().id_salt("properties").auto_shrink([false, false]).show(ui, |ui| self.properties(ui, rs, &mut act)).inner
        };
        if load_cmap {
            self.cmap_file = rfd::FileDialog::new().set_title("Colormap file").add_filter("Colormap", &["txt", "csv", "cmap", "lut"]).pick_file();
        }
        if let Some(id) = scan {
            self.session.start_scan(&ctx, id);
        }
        self.apply_picks(&mut act);
        let selected_before = self.selected_rows();
        if act.select.is_some() || act.select_modifier.is_some() {
            self.selected_ruler = None;
        }
        if act.select_group.is_some() {
            self.selected_ruler = None;
        }
        apply_list_actions(&mut self.session, &mut self.selected, &mut self.selected_mod, &act);
        self.apply_moves(&act, &selected_before);
        // (Without text on the system clipboard the paste shortcut would not be reported.)
        if act.copy_modifier.is_some()
            && let Some(c) = &self.session.copied_modifier
        {
            ctx.copy_text(format!("Kingfisher modifier: {}", c.name()));
        }
        if let Some((id, folder)) = act.change_source {
            let dialog = rfd::FileDialog::new();
            let picked = if folder {
                dialog.set_title("Folder with the new frames").pick_folder()
            } else {
                dialog
                    .set_title("File to read instead")
                    .add_filter(
                        "Geometry",
                        &[
                            "stl", "ply", "vtk", "vtu", "vtp", "vti", "vts", "vtr", "pvtu", "pvtp", "pvti", "pvts", "pvtr", "pvd", "obj", "msh", "su2", "csv",
                            "dat", "case", "foam",
                        ],
                    )
                    .pick_file()
            };
            if let Some(path) = picked {
                self.session.change_source(&ctx, id, path);
            }
        }
        if let Some(id) = act.reload {
            self.session.reload(&ctx, id);
        }
        if let Some(id) = act.list_data {
            self.session.list_data(&ctx, id);
        }
        if let Some((id, select)) = act.choose_data.clone() {
            self.session.set_select(&ctx, id, select);
        }
        let frame = act.frame.or_else(|| act.frame_group.map(|g| self.session.group_bounds(g)));
        if let Some(b) = frame {
            self.focus_camera(&b);
        }
    }

    /// The properties of what is selected: a ruler, a modifier or how a dataset is displayed. Returns the
    /// dataset to scan and whether a colormap is to be loaded from a file.
    pub(crate) fn properties(&mut self, ui: &mut egui::Ui, rs: &eframe::egui_wgpu::RenderState, act: &mut ListActions) -> (Option<u64>, bool) {
        let modifier_shown = self.modifier_properties(ui, rs, act);
        self.display_properties(ui, modifier_shown, act)
    }

    /// The properties of a selected ruler or modifier. Returns whether a modifier's were shown, which then stand in
    /// place of the dataset's.
    fn modifier_properties(&mut self, ui: &mut egui::Ui, rs: &eframe::egui_wgpu::RenderState, act: &mut ListActions) -> bool {
        let ctx = ui.ctx().clone();
        let view_dir = (self.camera.target - self.camera.eye()).normalize_or(Vec3::X);
        // The properties of a selected ruler.
        let mut plot_line = false;
        if let Some(r) = self.selected_ruler.and_then(|id| self.session.rulers.iter_mut().find(|r| r.id == id))
            && ruler_panel(ui, r)
        {
            plot_line = true;
        }
        if plot_line {
            self.open_line_plot();
        }
        // While a modifier is selected its properties replace the dataset's.
        let mut modifier_shown = false;
        if let Some((owner, mid)) = self.selected_mod {
            let bounds = self.session.owner_bounds(owner);
            let attrs = self.session.owner_attributes(owner);
            let calc_errors = self.session.calc_errors(mid);
            let has_mesh = self.session.owner_has_mesh(owner);
            let animated = match owner {
                ModOwner::Dataset(ds) => self.session.datasets.iter().any(|d| d.id == ds && d.is_animated()),
                ModOwner::Group(_) => true,
            };
            let own = match owner {
                ModOwner::Dataset(ds) => Some(ds),
                ModOwner::Group(_) => None,
            };
            let meshes: Vec<(u64, String)> = self
                .session
                .datasets
                .iter()
                .filter(|d| Some(d.id) != own && d.object.is_some() && !d.is_points())
                .map(|d| (d.id, shown_name(d).to_string()))
                .collect();
            let others: Vec<(u64, String, Option<std::path::PathBuf>, Vec<String>)> = self
                .session
                .datasets
                .iter()
                .filter(|d| Some(d.id) != own && d.object.is_some() && (d.is_animated() || !animated))
                .map(|d| (d.id, shown_name(d).to_string(), d.frames.first().map(|f| f.path.clone()), d.attr_names.clone()))
                .collect();
            // The data the modifiers make on the cells (a gradient works on what the files hold).
            let made: Vec<String> = self.session.datasets.iter().filter(|d| owner == ModOwner::Dataset(d.id)).flat_map(|d| d.size_attr_names()).collect();
            let size = match owner {
                ModOwner::Dataset(ds) => self.session.datasets.iter().find(|d| d.id == ds).and_then(|d| d.size_report()),
                ModOwner::Group(_) => None,
            };
            let quality = match owner {
                ModOwner::Dataset(ds) => self.session.datasets.iter().find(|d| d.id == ds).and_then(|d| d.quality_report()),
                ModOwner::Group(_) => None,
            };
            let integral = match owner {
                ModOwner::Dataset(ds) => self.session.datasets.iter().find(|d| d.id == ds).and_then(|d| d.integral_report()),
                ModOwner::Group(_) => None,
            };
            let has_volume = match owner {
                ModOwner::Dataset(ds) => self.session.datasets.iter().find(|d| d.id == ds).is_some_and(|d| d.volume_is_tetrahedral().is_some()),
                ModOwner::Group(_) => false,
            };
            // Histogram of the attribute a threshold of a dataset filters by, over the attribute's whole range.
            let hist = match owner {
                ModOwner::Dataset(ds) => self
                    .session
                    .datasets
                    .iter()
                    .find(|d| d.id == ds)
                    .and_then(|d| {
                        d.modifiers.iter().find(|m| m.id == mid).and_then(|m| match &m.kind {
                            ModifierKind::Threshold(t) => Some((t.attribute.clone()?, t.log)),
                            _ => None,
                        })
                    })
                    .and_then(|(name, log)| {
                        let r = attrs.iter().find(|(n, _)| *n == name)?.1;
                        self.session.threshold_histogram(&rs.device, &rs.queue, ds, &name, [r.0, r.1], log)
                    }),
                ModOwner::Group(_) => None,
            };
            let copied = self.session.copied_modifier.as_ref().map(|c| c.name());
            ui.horizontal(|ui| {
                if clipboard_button(ui, true, false)
                    .on_hover_text(format!("Copy this modifier, to paste it on another dataset or group ({})", command_key("C")))
                    .clicked()
                {
                    act.copy_modifier = Some((owner, mid));
                }
                if clipboard_button(ui, copied.is_some(), true)
                    .on_hover_text(format!("Paste the copied {} here ({})", copied.unwrap_or("modifier"), command_key("V")))
                    .on_disabled_hover_text("Paste: copy a modifier first")
                    .clicked()
                {
                    act.paste_modifier = Some(owner);
                }
            });
            if let Some(m) = self.session.modifiers_of_mut(owner).and_then(|ms| ms.iter_mut().find(|m| m.id == mid)) {
                modifier_panel(
                    ui,
                    m,
                    PanelEnv { bounds, view_dir, attrs, hist, calc_errors, has_mesh, size, quality, meshes, animated, others, made, integral, has_volume },
                );
                modifier_shown = true;
            }
            if self.session.modifiers_of(owner).is_some_and(|ms| ms.iter().any(|m| m.id == mid && matches!(m.kind, ModifierKind::Outliers(_)))) {
                let infos = self.session.outlier_info(Some(owner));
                if infos.is_empty() {
                    ui.weak("Outliers are looked for in point clouds.");
                }
                let named = matches!(owner, ModOwner::Group(_));
                let mut asked = None;
                for info in &infos {
                    asked = outlier_results(ui, info, named).or(asked.take());
                }
                match asked {
                    Some(OutlierAction::FindFirst(ds)) => self.session.find_first_outlier(&ctx, ds),
                    Some(OutlierAction::Stop(ds)) => self.session.stop_outlier_search(ds),
                    Some(OutlierAction::Probe(ds, index)) => self.session.probe_particle(ds, index),
                    Some(OutlierAction::Frame(b)) => {
                        // A single point has no extent: leave some room around it.
                        let room = Vec3::splat(self.session.owner_bounds(owner).map_or(1.0, |all| all.radius() * 0.05).max(1e-3));
                        act.frame = Some(Bounds { min: b.min - room, max: b.max + room });
                    }
                    None => {}
                }
            }
        }
        modifier_shown
    }

    /// How the selected dataset is shown, unless a modifier's properties are. Returns the dataset to scan and
    /// whether a colormap is to be loaded from a file.
    fn display_properties(&mut self, ui: &mut egui::Ui, modifier_shown: bool, act: &mut ListActions) -> (Option<u64>, bool) {
        let Session { datasets, renderer, copied_display, hidden_colormaps, .. } = &mut self.session;
        let mut scan = None;
        let mut load_cmap = false;
        let mut shape = (Bounds::EMPTY, false);
        let (can_paste, mut copy, mut paste) = (copied_display.is_some(), None, None);
        // Each with its colors from low to high, for the preview in the menu.
        let cmap_choices: Vec<(Colormap, String, Vec<[u8; 3]>)> = Colormap::ALL
            .iter()
            .map(|c| (*c, c.name().to_string()))
            .chain(renderer.custom_colormaps().into_iter().map(|(c, n, _)| (c, n.to_string())))
            .map(|(c, n)| (c, n, (0..SWATCH_STOPS).map(|i| renderer.colormap_sample(c, i as f32 / (SWATCH_STOPS - 1) as f32)).collect()))
            .collect();
        let shown_dataset = if modifier_shown { None } else { self.selected };
        if let Some(d) = datasets.iter_mut().find(|d| Some(d.id) == shown_dataset) {
            if let Some(o) = d.object.and_then(|o| renderer.object_mut(o)) {
                ui.horizontal(|ui| {
                    ui.heading("Display");
                    if clipboard_button(ui, true, false)
                        .on_hover_text("Copy: take these display settings (coloring, colormap, range, size, look) to paste them on another dataset")
                        .clicked()
                    {
                        copy = Some(d.id);
                    }
                    if clipboard_button(ui, can_paste, true)
                        .on_hover_text("Paste: take over the copied display settings. Coloring by data this dataset does not have is left out.")
                        .on_disabled_hover_text("Paste: copy the display settings of a dataset first")
                        .clicked()
                    {
                        paste = Some(d.id);
                    }
                });
                if o.is_points {
                    point_style(ui, o, d.shown_count);
                } else {
                    mesh_style(ui, o, d.has_cells(), d.volume_note());
                }
                color_by_picker(ui, d, o);
                load_cmap = colormap_settings(ui, d, o, &cmap_choices, hidden_colormaps);
                color_range(ui, d, o);
                shape = (o.bounds, o.is_points);
            }
            data_to_load(ui, d, shape, act);
            // (Below the range it settles; it holds the bounds too, so it is there however the data is colored.)
            if d.is_animated() {
                scan = whole_sequence(ui, d);
            }
        }
        if let Some(ds) = copy {
            self.session.copy_display(ds);
        }
        if let Some(ds) = paste {
            self.session.paste_display(ds);
        }
        (scan, load_cmap)
    }
}

/// Choosing which of the attributes in the files are read at all: a mesh with a hundred fields on it rarely needs them all, and
/// leaving them unread saves the time and the memory.
fn data_to_load(ui: &mut egui::Ui, d: &mut Dataset, (bounds, points): (Bounds, bool), act: &mut ListActions) {
    if d.object.is_none() {
        return;
    }
    let part_now = (d.select.subset.region, d.select.subset.thin);
    let mut title = "Data to load".to_string();
    if let Some(n) = d.select.names() {
        title += &format!(" ({} attributes)", n.len());
    }
    if !d.select.subset.is_all() {
        title += if d.select.names().is_some() { ", part of it" } else { " (part of it)" };
    }
    egui::CollapsingHeader::new(title).id_salt(("data to load", d.id)).default_open(false).show(ui, |ui| {
        ui.weak("Read only some of what is in the files: less memory, and faster to load.");
        let what = if points { "points" } else { "cells" };
        let part = d.part_draft.get_or_insert(part_now);
        ui.label(format!("Which {what}"))
            .on_hover_text("A sequence takes the same ones from every frame, chosen from the first. The points a cell has are read with it.");
        ui.horizontal(|ui| {
            let (all, every, spaced) = (matches!(part.1, Thin::All), matches!(part.1, Thin::Every(_)), matches!(part.1, Thin::Spaced(_)));
            if ui.selectable_label(all, "All").clicked() {
                part.1 = Thin::All;
            }
            if ui.selectable_label(every, "Every Nth").on_hover_text("Every Nth in the order of the file: fast, and the same as long as the file is").clicked()
                && !every
            {
                part.1 = Thin::Every(10);
            }
            if ui
                .selectable_label(spaced, "Spread out")
                .on_hover_text(
                    "One in N, chosen at random but evenly spread: none close to another, as a plain random pick leaves them. Takes a moment on millions",
                )
                .clicked()
                && !spaced
            {
                part.1 = Thin::Spaced(10);
            }
            if let Thin::Every(n) | Thin::Spaced(n) = &mut part.1 {
                ui.add(egui::DragValue::new(n).range(2..=1_000_000).speed(0.2).prefix("1 in "));
            }
        });
        let mut boxed = part.0.is_some();
        if ui.checkbox(&mut boxed, "Only inside a box").changed() {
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
        ui.separator();
        ui.label("Attributes");
        let Some(names) = d.available.clone() else {
            if ui.add_enabled(!d.listing, egui::Button::new(if d.listing { "Listing…" } else { "List the data in the files" })).clicked() {
                act.list_data = Some(d.id);
            }
            apply_part(ui, d, part_now, None, act);
            return;
        };
        let all: std::collections::BTreeSet<String> = names.iter().cloned().collect();
        let applied = d.select.names().cloned().unwrap_or_else(|| all.clone());
        let draft = d.select_draft.get_or_insert_with(|| applied.clone());
        // A vector is one row (its three parts go together), the rest one row each.
        let groups = kf_core::vector_groups(&names);
        let mut rows: Vec<(String, Vec<String>)> =
            groups.iter().map(|g| (format!("{} (vector)", g.0), g.1.iter().map(|&i| names[i].clone()).collect())).collect();
        rows.extend(names.iter().enumerate().filter(|(i, _)| !groups.iter().any(|g| g.1.contains(i))).map(|(_, n)| (n.clone(), vec![n.clone()])));
        ui.horizontal(|ui| {
            if ui.small_button("All").clicked() {
                *draft = all.clone();
            }
            if ui.small_button("None").clicked() {
                draft.clear();
            }
            ui.weak(format!("{} of {} ticked", draft.len(), all.len()));
        });
        egui::ScrollArea::vertical().id_salt(("data rows", d.id)).max_height(220.0).show(ui, |ui| {
            for (label, parts) in &rows {
                let mut on = parts.iter().all(|p| draft.contains(p));
                if ui.checkbox(&mut on, label).changed() {
                    for p in parts {
                        if on {
                            draft.insert(p.clone());
                        } else {
                            draft.remove(p);
                        }
                    }
                }
            }
        });
        let chosen = (*draft != applied).then(|| if *draft == all { kf_io::Select::all() } else { kf_io::Select::only(draft.clone()) });
        apply_part(ui, d, part_now, Some((chosen, all)), act);
        ui.weak("Modifiers that use data that is not read do nothing until it is.");
    });
}

/// The buttons that read the files again with what was chosen in the panel (the attributes if `attrs` has them: what
/// changed, if anything, and all there are), or give it up.
fn apply_part(
    ui: &mut egui::Ui,
    d: &mut Dataset,
    part_now: (Option<[Vec3; 2]>, Thin),
    attrs: Option<(Option<kf_io::Select>, std::collections::BTreeSet<String>)>,
    act: &mut ListActions,
) {
    let part = d.part_draft.unwrap_or(part_now);
    let part_changed = part != part_now;
    let attrs_changed = attrs.as_ref().is_some_and(|a| a.0.is_some());
    let changed = part_changed || attrs_changed;
    let (mut read, mut undo) = (false, false);
    ui.horizontal(|ui| {
        read = ui.add_enabled(changed, egui::Button::new("Read these")).on_hover_text("Read the files again with only what is chosen").clicked();
        undo = ui.add_enabled(changed, egui::Button::new("Undo")).clicked();
    });
    if read {
        let base = attrs.and_then(|a| a.0).unwrap_or_else(|| d.select.clone());
        act.choose_data = Some((d.id, base.with_subset(kf_io::Subset::new(part.0, part.1))));
    }
    if read || undo {
        d.select_draft = None;
        d.part_draft = None;
    }
}

/// Taking bounds and color range from the whole sequence rather than the frame shown. Returns the dataset if
/// all its frames are to be scanned.
fn whole_sequence(ui: &mut egui::Ui, d: &mut Dataset) -> Option<u64> {
    ui.checkbox(&mut d.lock_range, "Lock bounds & color range to whole sequence")
        .on_hover_text("Uses the union of all frames seen so far. Scan loads every frame to make it exact.");
    match d.scan {
        Scan::Idle | Scan::Done => ui.button(if matches!(d.scan, Scan::Done) { "Rescan all frames" } else { "Scan all frames" }).clicked().then_some(d.id),
        Scan::Running { done } => {
            ui.add(egui::ProgressBar::new(done as f32 / d.frames.len() as f32).text(format!("scanning {done}/{}", d.frames.len())));
            None
        }
    }
}

/// Size and look of the points of a cloud.
fn point_style(ui: &mut egui::Ui, o: &mut SceneObject, shown_count: usize) {
    // The size is in the world (what a simulation needs: the particles keep their size and shrink with distance).
    // (A cloud that was set to pixels, by an older version, is put right.)
    if !o.style.point_world || o.style.point_world_size <= 0.0 {
        o.style.point_world = true;
        o.style.point_world_size = kf_render::typical_point_spacing(&o.bounds, shown_count);
    }
    let step = (o.style.point_world_size * 0.01).max(1e-9);
    ui.add(egui::DragValue::new(&mut o.style.point_world_size).speed(step).range(1e-9..=f32::MAX).prefix("point diameter ").max_decimals(6))
        .on_hover_text("Every point is a disc of this diameter in the data's own units, so it shrinks with distance");
    let now = o.style.point_look;
    let combo = egui::ComboBox::from_label("look")
        .selected_text((egui::Atom::custom(egui::IdSalt::new("look-now"), egui::vec2(ICON, ICON)), now.name()))
        .show_ui(ui, |ui| {
            for l in kf_render::PointLook::ALL {
                if look_item(ui, o.style.point_look == l, l).clicked() {
                    o.style.point_look = l;
                }
            }
        });
    paint_look(ui.painter(), closed_icon_place(ui, &combo.response), now);
}

/// Representation, edges, shading and opacity of a mesh. With `cells` it can be shown as a volume, and `volume`
/// is what is known about the grid of that.
fn mesh_style(ui: &mut egui::Ui, o: &mut SceneObject, cells: bool, volume: Option<Result<[usize; 3], String>>) {
    let name = |r: Representation| match r {
        Representation::Surface => "Surface",
        Representation::SurfaceEdges => "Surface with edges",
        Representation::Wireframe => "Wireframe",
        Representation::SurfaceFeatureEdges => "Surface with feature edges",
        Representation::FeatureEdges => "Feature edges",
        Representation::Volume => "Volume",
    };
    let place = egui::IdSalt::new("representation-icon");
    let now = o.style.representation;
    let combo = egui::ComboBox::from_label("representation").selected_text((egui::Atom::custom(place, egui::vec2(ICON, ICON)), name(now))).show_ui(ui, |ui| {
        let mut item = |ui: &mut egui::Ui, r: Representation| {
            if representation_item(ui, o.style.representation == r, r, name(r)).clicked() {
                o.style.representation = r;
            }
        };
        item(ui, Representation::Surface);
        ui.add_enabled_ui(o.has_edges, |ui| {
            for r in [Representation::SurfaceEdges, Representation::Wireframe, Representation::SurfaceFeatureEdges, Representation::FeatureEdges] {
                item(ui, r);
            }
        })
        .response
        .on_disabled_hover_text("This mesh is too large for edge modes on this GPU (storage buffer limit)");
        if cells {
            item(ui, Representation::Volume);
        }
    });
    paint_representation(ui.painter(), closed_icon_place(ui, &combo.response), now);
    if o.style.representation == Representation::Volume && cells {
        volume_style(ui, o, volume);
        return;
    }
    if matches!(o.style.representation, Representation::FeatureEdges | Representation::SurfaceFeatureEdges) {
        ui.add(egui::Slider::new(&mut o.style.feature_angle, 1.0..=179.0).suffix("\u{b0}").text("feature angle"))
            .on_hover_text("Edges between faces whose normals differ by more than this angle");
        ui.checkbox(&mut o.style.boundary_edges, "Boundary (open) edges");
    }
    if matches!(o.style.representation, Representation::SurfaceEdges | Representation::SurfaceFeatureEdges) {
        ui.horizontal(|ui| {
            ui.color_edit_button_rgb(&mut o.style.edge_color);
            ui.label("edge color");
        });
    }
    let mut smooth = !o.style.flat_shading;
    if ui.checkbox(&mut smooth, "Smooth shading").on_hover_text("Off: every face is shaded flat. On: normals are blended across the faces").changed() {
        o.style.flat_shading = !smooth;
    }
    ui.add(egui::Slider::new(&mut o.style.opacity, 0.0..=1.0).text("opacity"))
        .on_hover_text("Below 1 the surface is see-through; overlapping translucent surfaces blend in any viewing order");
}

/// Density, opacity ramp and resolution of a volume rendering.
fn volume_style(ui: &mut egui::Ui, o: &mut SceneObject, volume: Option<Result<[usize; 3], String>>) {
    ui.add(egui::Slider::new(&mut o.style.volume_density, 0.02..=50.0).logarithmic(true).text("density")).on_hover_text("How thick the fog is");
    let percent = |ui: &mut egui::Ui, value: &mut f32, text: &str| {
        ui.add(
            egui::Slider::new(value, 0.0..=1.0)
                .custom_formatter(|v, _| format!("{:.0}%", v * 100.0))
                .custom_parser(|s| s.trim().trim_end_matches('%').parse::<f64>().ok().map(|v| v / 100.0))
                .text(text),
        )
    };
    percent(ui, &mut o.style.volume_from, "clear at")
        .on_hover_text("Values up to this place in the color range are invisible. Above \"full at\" to see through the high values instead.");
    percent(ui, &mut o.style.volume_to, "full at").on_hover_text("Values from this place in the color range on are fully dense");
    egui::ComboBox::from_label("resolution")
        .selected_text(o.style.volume_resolution.to_string())
        .show_ui(ui, |ui| {
            for n in [128, 256, 384, 512] {
                ui.selectable_value(&mut o.style.volume_resolution, n, n.to_string());
            }
        })
        .response
        .on_hover_text("Samples along the longest side. Finer shows smaller cells, and takes longer and more memory.");
    match volume {
        Some(Ok([x, y, z])) => {
            ui.weak(format!("grid {x} × {y} × {z}"));
        }
        Some(Err(problem)) => {
            ui.colored_label(egui::Color32::YELLOW, format!("{problem}: the surface is shown"));
        }
        None => {}
    }
}

/// The "color by" drop-down, with a second one for the part of a vector or the coordinates.
fn color_by_picker(ui: &mut egui::Ui, d: &mut Dataset, o: &SceneObject) {
    // One entry per quantity: a vector (vx vy vz) is one entry named after its group, and a second
    // drop-down picks the magnitude or one component.
    let groups = kf_core::vector_groups(&d.attr_names);
    let group_names: Vec<(String, Vec<String>)> = groups
        .iter()
        .map(|(g, idx)| {
            let mut parts = vec![kf_core::magnitude_name(g)];
            parts.extend(idx.iter().map(|i| d.attr_names[*i].clone()));
            (g.clone(), parts)
        })
        .collect();
    let in_group = |n: &String| group_names.iter().any(|(_, p)| p.contains(n));
    let current_group = match &d.color_by {
        ColorBy::Attribute(n) => group_names.iter().position(|(_, p)| p.contains(n)),
        _ => None,
    };
    let label = match &d.color_by {
        ColorBy::Solid => "Solid color".to_string(),
        ColorBy::FileColors => "File colors".to_string(),
        ColorBy::Coordinate(_) => "Coordinate".to_string(),
        ColorBy::Attribute(n) => current_group.map_or_else(|| n.clone(), |g| group_names[g].0.clone()),
    };
    ui.horizontal(|ui| {
        egui::ComboBox::from_id_salt("color by").selected_text(label).show_ui(ui, |ui| {
            ui.selectable_value(&mut d.color_by, ColorBy::Solid, "Solid color");
            if o.has_colors {
                ui.selectable_value(&mut d.color_by, ColorBy::FileColors, "File colors");
            }
            let is_coord = matches!(d.color_by, ColorBy::Coordinate(_));
            if ui.selectable_label(is_coord, "Coordinate").clicked() && !is_coord {
                d.color_by = ColorBy::Coordinate(Axis::X);
            }
            for (gi, (name, parts)) in group_names.iter().enumerate() {
                if ui.selectable_label(current_group == Some(gi), name).clicked() && current_group != Some(gi) {
                    d.color_by = ColorBy::Attribute(parts[0].clone());
                }
            }
            for n in d.attr_names.iter().filter(|n| !in_group(n)) {
                ui.selectable_value(&mut d.color_by, ColorBy::Attribute(n.clone()), n);
            }
            for n in d.size_attr_names() {
                ui.selectable_value(&mut d.color_by, ColorBy::Attribute(n.clone()), n);
            }
        });
        if let ColorBy::Coordinate(a) = d.color_by {
            egui::ComboBox::from_id_salt("color by part").width(60.0).selected_text(a.name()).show_ui(ui, |ui| {
                for a in Axis::ALL {
                    ui.selectable_value(&mut d.color_by, ColorBy::Coordinate(a), a.name());
                }
            });
        } else if let Some(g) = current_group {
            let parts = &group_names[g].1;
            let shown = |i: usize| ["Magnitude", "X", "Y", "Z"][i];
            let at = parts.iter().position(|p| d.color_by == ColorBy::Attribute(p.clone())).unwrap_or(0);
            egui::ComboBox::from_id_salt("color by part").width(90.0).selected_text(shown(at)).show_ui(ui, |ui| {
                for (i, p) in parts.iter().enumerate() {
                    ui.selectable_value(&mut d.color_by, ColorBy::Attribute(p.clone()), shown(i));
                }
            });
        }
        ui.label("color by");
    });
}

/// What the coloring needs: the solid color, or the colormap and how values map to it. Returns whether a
/// colormap is to be loaded from a file.
fn colormap_settings(ui: &mut egui::Ui, d: &mut Dataset, o: &mut SceneObject, cmap_choices: &[(Colormap, String, Vec<[u8; 3]>)], hidden: &[String]) -> bool {
    let mut load_cmap = false;
    match &d.color_by {
        ColorBy::Solid => {
            let mut rgb = [o.style.color[0], o.style.color[1], o.style.color[2]];
            if ui.color_edit_button_rgb(&mut rgb).changed() {
                o.style.color = [rgb[0], rgb[1], rgb[2], 1.0];
            }
        }
        ColorBy::FileColors => {}
        ColorBy::Coordinate(_) | ColorBy::Attribute(_) => {
            let current = cmap_choices.iter().find(|c| c.0 == o.style.colormap).map_or("Custom".to_string(), |c| c.1.clone());
            let wish_delete = |ui: &egui::Ui, cm: Colormap| ui.ctx().data_mut(|d| d.insert_temp(egui::Id::NULL, crate::cmap_maker::Deleted(Some(cm))));
            ui.horizontal(|ui| {
                egui::ComboBox::from_label("colormap").selected_text(current).height(480.0).show_ui(ui, |ui| {
                    // (A deleted built-in one stays while something still uses it.)
                    let in_use = o.style.colormap;
                    for (cm, name, colors) in cmap_choices.iter().filter(|c| !hidden.contains(&c.1) || c.0 == in_use) {
                        let item = colormap_item(ui, o.style.colormap == *cm, name, colors, o.style.reverse_map);
                        if item.clicked() {
                            o.style.colormap = *cm;
                        }
                        item.context_menu(|ui| {
                            if ui.button("Delete").on_hover_text("Take it out of the menu (Settings can bring the built-in ones back)").clicked() {
                                wish_delete(ui, *cm);
                                ui.close();
                            }
                        });
                    }
                    ui.separator();
                    if ui
                        .button("Create colormap…")
                        .on_hover_text("Make one from colors you pick, with steps and colors for values outside the range")
                        .clicked()
                    {
                        ui.ctx().data_mut(|d| d.insert_temp(egui::Id::NULL, crate::cmap_maker::Asked));
                        ui.close();
                    }
                    if ui.button("Load from file").on_hover_text("Text file with one color per line: r g b, r,g,b (0..1 or 0..255) or #rrggbb").clicked() {
                        load_cmap = true;
                    }
                });
                ui.menu_button("…", |ui| {
                    if ui
                        .button("Create colormap…")
                        .on_hover_text("Make one from colors you pick, with steps and colors for values outside the range")
                        .clicked()
                    {
                        ui.ctx().data_mut(|d| d.insert_temp(egui::Id::NULL, crate::cmap_maker::Asked));
                        ui.close();
                    }
                    if ui.button("Load from file…").on_hover_text("Text file with one color per line: r g b, r,g,b (0..1 or 0..255) or #rrggbb").clicked() {
                        load_cmap = true;
                        ui.close();
                    }
                    if ui
                        .button("Adapt…")
                        .on_hover_text("Open the colormap maker with the colors of this one, to change them and keep the result as a new colormap")
                        .clicked()
                    {
                        let st = &o.style;
                        ui.ctx().data_mut(|d| d.insert_temp(egui::Id::NULL, crate::cmap_maker::Adapt(Some((st.colormap, st.reverse_map, st.below, st.above)))));
                        ui.close();
                    }
                    if ui
                        .button("Export…")
                        .on_hover_text(
                            "Save the colormap as a text file with one #rrggbb per line, which Load from file reads (turned around if it is reversed)",
                        )
                        .clicked()
                    {
                        let reversed = o.style.reverse_map;
                        ui.ctx().data_mut(|d| d.insert_temp(egui::Id::NULL, crate::cmap_maker::Export(Some((o.style.colormap, reversed)))));
                        ui.close();
                    }
                    ui.separator();
                    if ui
                        .button(format!("Delete {}", cmap_choices.iter().find(|c| c.0 == o.style.colormap).map_or("this colormap", |c| &c.1)))
                        .on_hover_text("Take it out of the menu. Right-click a colormap in the menu to delete another. Settings brings the built-in ones back.")
                        .clicked()
                    {
                        wish_delete(ui, o.style.colormap);
                        ui.close();
                    }
                })
                .response
                .on_hover_text("Make, load or delete colormaps");
            });
            ui.horizontal(|ui| {
                ui.checkbox(&mut o.style.reverse_map, "Reverse");
                ui.checkbox(&mut d.symmetric, "Symmetric").on_hover_text("Automatic range centred on zero: -m .. m");
                ui.checkbox(&mut o.style.log_scale, "Log").on_hover_text("Logarithmic mapping; needs a range above zero");
            });
            if o.style.below.is_some() || o.style.above.is_some() {
                ui.horizontal(|ui| {
                    for (label, color) in [("below", &mut o.style.below), ("above", &mut o.style.above)] {
                        if let Some(c) = color {
                            ui.color_edit_button_rgb(c).on_hover_text(format!("The color of values {label} the range"));
                        }
                    }
                    ui.label("outside the range");
                    if crate::ui::x_button(ui, crate::ui::XKind::Close).on_hover_text("Back to the ends of the colormap").clicked() {
                        (o.style.below, o.style.above) = (None, None);
                    }
                });
            }
            if o.style.log_scale && !o.style.is_log() {
                ui.weak("log scale waits for a range above zero");
            }
            egui::ComboBox::from_label("numbers").selected_text(d.notation.name()).show_ui(ui, |ui| {
                for n in Notation::ALL { ui.selectable_value(&mut d.notation, n, n.name()); }
            }).response.on_hover_text("How values are written on the color bar, in the range fields and in the plot. Auto uses scientific notation for very large and very small values.");
        }
    }
    load_cmap
}

/// The range of the colors, with the histogram of the values.
fn color_range(ui: &mut egui::Ui, d: &mut Dataset, o: &SceneObject) {
    if matches!(d.color_by, ColorBy::Attribute(_) | ColorBy::Coordinate(_)) {
        let mut r = o.style.scalar_range;
        let speed = ((r[1] - r[0]) * 0.01).max(1e-6);
        ui.horizontal(|ui| {
            let a = committed_number(ui, &mut r[0], speed, "min ", d.notation);
            let b = committed_number(ui, &mut r[1], speed, "max ", d.notation);
            if a || b {
                d.manual_range = Some(r);
            }
            if d.manual_range.is_some() && ui.small_button("Auto").on_hover_text("Back to the range of what is shown").clicked() {
                d.manual_range = None;
            }
        });
        // Where the values lie, with handles for the range.
        if let ColorBy::Attribute(n) = &d.color_by.clone()
            && let Some(data) = d.any_attr(n).map(|a| a.range)
        {
            let log = o.style.is_log();
            let axis = [data.0.min(r[0]), data.1.max(r[1])];
            if axis[1] > axis[0]
                && let Some(counts) = d.histogram(n, axis, log, true)
            {
                let mut edit = r;
                if hist::show(ui, "color-hist", &counts, axis, &mut edit, log) {
                    d.manual_range = Some(edit);
                }
            }
        }
        ui.weak(if d.manual_range.is_some() {
            "range: manual"
        } else if d.lock_range {
            "range: whole sequence"
        } else if d.is_animated() && matches!(d.color_by, ColorBy::Attribute(_)) {
            "range: current frame"
        } else {
            "range: data"
        });
        if let ColorBy::Attribute(n) = &d.color_by
            && let Some((lo, hi)) = d.attr_ranges.get(n)
        {
            ui.weak(format!("data: {} .. {}", d.notation.short(*lo), d.notation.short(*hi)));
            if let Some([a, b]) = d.shown_range() {
                ui.weak(format!("shown: {} .. {}", d.notation.short(a), d.notation.short(b)));
            }
        }
    }
}
