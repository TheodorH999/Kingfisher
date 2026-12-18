//! The side panel: the list above, and below it the properties of what is selected.
use super::*;
use kf_render::SceneObject;

impl App {
    pub(crate) fn side_panel(&mut self, ui: &mut egui::Ui, rs: &eframe::egui_wgpu::RenderState) {
        let ctx = ui.ctx().clone();
        let mut act = ListActions::default();
        self.sync_marked();
        act.marked = self.marked.clone();
        act.selected_ruler = self.selected_ruler;
        // The tree has the height the divider under it was given (it scrolls when it is taller).
        let height_key = egui::Id::NULL.with("tree-height");
        let mut height = ctx.data(|x| x.get_temp::<f32>(height_key)).unwrap_or(320.0);
        egui::ScrollArea::vertical().id_salt("tree").max_height(height).auto_shrink([false, true]).show(ui, |ui| {
            dataset_list(ui, &mut self.session, self.selected, self.selected_mod, &mut act);
        });
        self.list_order = act.order.clone();
        {
            let (rect, handle) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 12.0), egui::Sense::drag());
            let handle = handle.on_hover_cursor(egui::CursorIcon::ResizeVertical).on_hover_text("Drag to make the list taller or shorter");
            if handle.dragged() {
                height = (height + handle.drag_delta().y).clamp(80.0, 1200.0);
                ctx.data_mut(|x| x.insert_temp(height_key, height));
            }
            let color =
                if handle.hovered() || handle.dragged() { ui.visuals().strong_text_color() } else { ui.visuals().widgets.noninteractive.bg_stroke.color };
            ui.painter().hline(rect.x_range(), rect.center().y, ui.visuals().widgets.noninteractive.bg_stroke);
            ui.painter().rect_filled(egui::Rect::from_center_size(rect.center(), egui::vec2(36.0, 4.0)), 2.0, color);
        }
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
        if std::mem::take(&mut act.open_data) {
            self.pick_files(&ctx);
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
        if ctx.data_mut(|d| d.remove_temp::<RulerDelete>(egui::Id::NULL)).is_some_and(|d| d.0)
            && let Some(id) = self.selected_ruler.take()
        {
            self.session.remove_ruler(id);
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
                            ModifierKind::Threshold(t) => Some((t.attribute.clone()?, t.log, Some((t.lo, t.hi, t.invert)))),
                            ModifierKind::Isosurface(x) => Some((x.attribute.clone()?, false, None)),
                            _ => None,
                        })
                    })
                    .and_then(|(name, log, keep)| {
                        let r = attrs.iter().find(|(n, _)| *n == name)?.1;
                        let mut h = self.session.threshold_histogram(&rs.device, &rs.queue, ds, &name, [r.0, r.1], log)?;
                        // How many a threshold keeps.
                        if let Some((lo, hi, invert)) = keep {
                            h.kept = self.session.datasets.iter_mut().find(|d| d.id == ds).and_then(|d| d.kept_by(&name, lo, hi, invert));
                        }
                        Some(h)
                    }),
                ModOwner::Group(_) => None,
            };
            let path_break = match owner {
                ModOwner::Dataset(ds) => self.session.datasets.iter().find(|d| d.id == ds).and_then(|d| d.paths_break()),
                ModOwner::Group(_) => None,
            };
            // What the dataset is colored by, for the chips that color it.
            let now = match owner {
                ModOwner::Dataset(ds) => self.session.datasets.iter().find(|d| d.id == ds).and_then(|d| match &d.color_by {
                    ColorBy::Attribute(n) => Some(n.clone()),
                    _ => None,
                }),
                ModOwner::Group(_) => None,
            };
            ctx.data_mut(|d| d.insert_temp(egui::Id::NULL, ColorNow(now)));
            // Where it belongs, above its name.
            let chain = |from: Option<u64>| {
                let mut names = vec![];
                let mut at = from;
                while let Some(g) = at.and_then(|id| self.session.groups.iter().find(|g| g.id == id)) {
                    names.push(g.name.clone());
                    at = g.parent;
                }
                names.reverse();
                names
            };
            let path = match owner {
                ModOwner::Group(g) => chain(Some(g)),
                ModOwner::Dataset(ds) => {
                    let d = self.session.datasets.iter().find(|d| d.id == ds);
                    let mut p = chain(d.and_then(|d| d.group));
                    p.extend(d.map(|d| shown_name(d).to_string()));
                    p
                }
            };
            let path = if path.is_empty() { String::new() } else { format!("{} \u{203a}", path.join(" \u{203a} ")) };
            let icon = self.session.modifiers_of(owner).and_then(|ms| ms.iter().find(|m| m.id == mid)).map(|m| kind_icon(&m.kind));
            ctx.data_mut(|d| d.insert_temp(egui::Id::NULL, ModHeader(icon.map(|i| (path, i)))));
            if let Some(m) = self.session.modifiers_of_mut(owner).and_then(|ms| ms.iter_mut().find(|m| m.id == mid)) {
                modifier_panel(
                    ui,
                    m,
                    PanelEnv {
                        bounds,
                        view_dir,
                        attrs,
                        hist,
                        path_break,
                        calc_errors,
                        has_mesh,
                        size,
                        quality,
                        meshes,
                        animated,
                        others,
                        made,
                        integral,
                        has_volume,
                    },
                );
                modifier_shown = true;
            }
            if let Some(name) = take_color_ask(&ctx)
                && let ModOwner::Dataset(ds) = owner
                && let Some(d) = self.session.datasets.iter_mut().find(|d| d.id == ds)
            {
                d.color_by = ColorBy::Attribute(name);
            }
            match take_menu(&ctx) {
                Some(ModMenu::Copy) => act.copy_modifier = Some((owner, mid)),
                Some(ModMenu::Paste) => act.paste_modifier = Some(owner),
                Some(ModMenu::Delete) => act.remove_modifier = Some((owner, mid)),
                Some(ModMenu::Reset) => {
                    let center = bounds.map_or(Vec3::ZERO, |b| b.center());
                    if let Some(m) = self.session.modifiers_of_mut(owner).and_then(|ms| ms.iter_mut().find(|m| m.id == mid)) {
                        match &mut m.kind {
                            ModifierKind::ClipPlane(c) => *c = ClipPlane::plane(center, Vec3::X),
                            ModifierKind::Calculator(c) => c.expr.clear(),
                            ModifierKind::Transform(t) => (t.translate, t.rotation, t.scale) = (Vec3::ZERO, glam::Quat::IDENTITY, Vec3::ONE),
                            _ => {}
                        }
                    }
                }
                None => {}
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
        let Session { datasets, groups, renderer, copied_display, hidden_colormaps, .. } = &mut self.session;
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
            let gpu = d.object.and_then(|o| renderer.object(o)).map(|o| o.gpu_bytes());
            let bounds = d.object.and_then(|o| renderer.object(o)).map(|o| o.display_bounds());
            let group_names: Vec<(u64, String)> = groups.iter().map(|g| (g.id, g.name.clone())).collect();
            let mut path = vec![];
            let mut at = d.group;
            while let Some(g) = at.and_then(|id| groups.iter().find(|g| g.id == id)) {
                path.push(g.name.clone());
                at = g.parent;
            }
            path.reverse();
            dataset_header(ui, d, &group_names, bounds, &path, act);
            if let Some(o) = d.object.and_then(|o| renderer.object_mut(o)) {
                shape = (o.bounds, o.is_points);
                let open = section_head(ui, "display", "Display", true, |ui| {
                    super::ghost::ghost_menu_button(ui, super::ghost::Ghost::More, |ui| {
                        if ui
                            .button("Copy display settings")
                            .on_hover_text("Take these display settings (coloring, colormap, range, size, look) to paste them on another dataset")
                            .clicked()
                        {
                            copy = Some(d.id);
                            ui.close();
                        }
                        if ui
                            .add_enabled(can_paste, egui::Button::new("Paste display settings"))
                            .on_hover_text("Take over the copied display settings. Coloring by data this dataset does not have is left out.")
                            .on_disabled_hover_text("Copy the display settings of a dataset first")
                            .clicked()
                        {
                            paste = Some(d.id);
                            ui.close();
                        }
                    });
                });
                if open {
                    section(ui, "Appearance");
                    if o.is_points {
                        point_style(ui, o, d.shown_count);
                    } else {
                        mesh_style(ui, o, d.has_cells(), d.volume_note());
                    }
                    section(ui, "Color");
                    color_by_picker(ui, d, o);
                    load_cmap = colormap_settings(ui, d, o, &cmap_choices, hidden_colormaps);
                    let colors = cmap_choices.iter().find(|c| c.0 == o.style.colormap).map(|c| c.2.clone()).unwrap_or_default();
                    color_range(ui, d, o, &colors);
                    // (With the range it settles; it holds the bounds too, so it is there however the data is colored.)
                    if d.is_animated() {
                        scan = whole_sequence(ui, d);
                    }
                }
            }
            super::load_panel::data_to_load(ui, d, shape, act);
            details(ui, d, gpu);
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

/// Taking bounds and color range from the whole sequence rather than the frame shown. Returns the dataset if
/// all its frames are to be scanned.
fn whole_sequence(ui: &mut egui::Ui, d: &mut Dataset) -> Option<u64> {
    let mut scan = None;
    let frames = d.frames.len();
    indented(ui, |ui| {
        let ticked = check_with_hint(ui, &mut d.lock_range, "Use whole sequence for range", &format!("Scans all {frames} frames once"))
            .on_hover_text("Keeps the bounds and the color range of every frame. Scanning loads each frame once to make it exact.");
        // (Ticking it starts the scan; a session that was saved ticked does not scan by itself.)
        if ticked.changed() && d.lock_range && matches!(d.scan, Scan::Idle) {
            scan = Some(d.id);
        }
    });
    match d.scan {
        Scan::Idle => {}
        Scan::Done => {
            indented(ui, |ui| {
                if chip(ui, "Rescan all frames").clicked() {
                    scan = Some(d.id);
                }
            });
        }
        Scan::Running { done } => {
            indented(ui, |ui| {
                ui.add(egui::ProgressBar::new(done as f32 / frames as f32).text(format!("scanning {done}/{frames}")));
            });
        }
    }
    scan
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
    form_row(ui, "Diameter", |ui| {
        ui.add(egui::DragValue::new(&mut o.style.point_world_size).speed(step).range(1e-9..=f32::MAX).max_decimals(6))
            .on_hover_text("Every point is a disc of this diameter in the data's own units, so it shrinks with distance");
    });
    let now = o.style.point_look;
    form_row(ui, "Look", |ui| {
        let combo = crate::ui::combo_id("look")
            .width(ui.available_width() - 24.0)
            .selected_text((egui::Atom::custom(egui::IdSalt::new("look-now"), egui::vec2(ICON, ICON)), now.name()))
            .show_ui(ui, |ui| {
                for l in kf_render::PointLook::ALL {
                    if look_item(ui, o.style.point_look == l, l).clicked() {
                        o.style.point_look = l;
                    }
                }
            });
        paint_look(ui.painter(), closed_icon_place(ui, &combo.response), now);
    });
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
    let combo = form_row(ui, "Representation", |ui| {
        crate::ui::combo_id("representation")
            .width(ui.available_width() - 24.0)
            .selected_text((egui::Atom::custom(place, egui::vec2(ICON, ICON)), name(now)))
            .show_ui(ui, |ui| {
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
            })
    });
    paint_representation(ui.painter(), closed_icon_place(ui, &combo.response), now);
    if o.style.representation == Representation::Volume && cells {
        volume_style(ui, o, volume);
        return;
    }
    if matches!(o.style.representation, Representation::FeatureEdges | Representation::SurfaceFeatureEdges) {
        form_row(ui, "Feature angle", |ui| {
            fill_slider(ui, &mut o.style.feature_angle, 1.0..=179.0, "\u{b0}", 0.0)
                .on_hover_text("Edges between faces whose normals differ by more than this angle");
        });
        indented(ui, |ui| {
            ui.checkbox(&mut o.style.boundary_edges, "Boundary (open) edges");
        });
    }
    if matches!(o.style.representation, Representation::SurfaceEdges | Representation::SurfaceFeatureEdges) {
        form_row(ui, "Edge color", |ui| {
            ui.color_edit_button_rgb(&mut o.style.edge_color);
        });
    }
    let mut smooth = !o.style.flat_shading;
    form_row(ui, "Shading", |ui| {
        if ui.checkbox(&mut smooth, "Smooth shading").on_hover_text("Off: every face is shaded flat. On: normals are blended across the faces").changed() {
            o.style.flat_shading = !smooth;
        }
    });
    form_row(ui, "Opacity", |ui| {
        ui.spacing_mut().slider_width = (ui.available_width() - 60.0).max(60.0);
        ui.add(egui::Slider::new(&mut o.style.opacity, 0.0..=1.0).trailing_fill(true).custom_formatter(|v, _| format!("{v:.2}")))
            .on_hover_text("Below 1 the surface is see-through; overlapping translucent surfaces blend in any viewing order");
    });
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
    crate::ui::combo_label("resolution")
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
    let has_part = matches!(d.color_by, ColorBy::Coordinate(_)) || current_group.is_some();
    form_row(ui, "Color by", |ui| {
        let gap = ui.spacing().item_spacing.x;
        let whole = ui.available_width();
        let first = if has_part { (whole - gap) * 0.55 } else { whole };
        crate::ui::combo_id("color by").width(first - 24.0).selected_text(label).show_ui(ui, |ui| {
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
            crate::ui::combo_id("color by part").width((whole - gap) * 0.45 - 24.0).selected_text(a.name()).show_ui(ui, |ui| {
                for a in Axis::ALL {
                    ui.selectable_value(&mut d.color_by, ColorBy::Coordinate(a), a.name());
                }
            });
        } else if let Some(g) = current_group {
            let parts = &group_names[g].1;
            let shown = |i: usize| ["Magnitude", "X", "Y", "Z"][i];
            let at = parts.iter().position(|p| d.color_by == ColorBy::Attribute(p.clone())).unwrap_or(0);
            crate::ui::combo_id("color by part").width((whole - gap) * 0.45 - 24.0).selected_text(shown(at)).show_ui(ui, |ui| {
                for (i, p) in parts.iter().enumerate() {
                    ui.selectable_value(&mut d.color_by, ColorBy::Attribute(p.clone()), shown(i));
                }
            });
        }
    });
}

/// What the coloring needs: the solid color, or the colormap and how values map to it. Returns whether a
/// colormap is to be loaded from a file.
fn colormap_settings(ui: &mut egui::Ui, d: &mut Dataset, o: &mut SceneObject, cmap_choices: &[(Colormap, String, Vec<[u8; 3]>)], hidden: &[String]) -> bool {
    let mut load_cmap = false;
    match &d.color_by {
        ColorBy::Solid => {
            let mut rgb = [o.style.color[0], o.style.color[1], o.style.color[2]];
            form_row(ui, "Color", |ui| {
                if ui.color_edit_button_rgb(&mut rgb).changed() {
                    o.style.color = [rgb[0], rgb[1], rgb[2], 1.0];
                }
                let byte = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
                ui.label(egui::RichText::new(format!("#{:02X}{:02X}{:02X}", byte(rgb[0]), byte(rgb[1]), byte(rgb[2]))).monospace());
            });
        }
        ColorBy::FileColors => {}
        ColorBy::Coordinate(_) | ColorBy::Attribute(_) => {
            let current = cmap_choices.iter().find(|c| c.0 == o.style.colormap).map_or("Custom".to_string(), |c| c.1.clone());
            let wish_delete = |ui: &egui::Ui, cm: Colormap| ui.ctx().data_mut(|d| d.insert_temp(egui::Id::NULL, crate::cmap_maker::Deleted(Some(cm))));
            form_row(ui, "Colormap", |ui| {
                crate::ui::combo_id("colormap").width(ui.available_width() - 56.0).selected_text(current).height(480.0).show_ui(ui, |ui| {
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
                super::ghost::ghost_menu_button(ui, super::ghost::Ghost::More, |ui| {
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
                .0
                .on_hover_text("Make, load or delete colormaps");
            });
            indented(ui, |ui| {
                pill(ui, &mut o.style.reverse_map, "Reverse").on_hover_text("Turn the colormap around");
                pill(ui, &mut d.symmetric, "Symmetric").on_hover_text("Automatic range centred on zero: -m .. m");
                pill(ui, &mut o.style.log_scale, "Log").on_hover_text("Logarithmic mapping; needs a range above zero");
            });
            if o.style.below.is_some() || o.style.above.is_some() {
                form_row(ui, "Outside range", |ui| {
                    for (label, color) in [("below", &mut o.style.below), ("above", &mut o.style.above)] {
                        if let Some(c) = color {
                            ui.color_edit_button_rgb(c).on_hover_text(format!("The color of values {label} the range"));
                        }
                    }
                    if crate::ui::x_button(ui, crate::ui::XKind::Close).on_hover_text("Back to the ends of the colormap").clicked() {
                        (o.style.below, o.style.above) = (None, None);
                    }
                });
            }
            if o.style.log_scale && !o.style.is_log() {
                ui.weak("log scale waits for a range above zero");
            }
            form_row(ui, "Numbers", |ui| {
                crate::ui::combo_id("numbers").width(ui.available_width() - 24.0).selected_text(d.notation.name()).show_ui(ui, |ui| {
                for n in Notation::ALL { ui.selectable_value(&mut d.notation, n, n.name()); }
            }).response.on_hover_text("How values are written on the color bar, in the range fields and in the plot. Auto uses scientific notation for very large and very small values.")
            });
        }
    }
    load_cmap
}

/// Where the range comes from for "Percentile": the values from `low` to `high` percent of what the data holds
/// (of a sample of it, when there are very many).
pub(crate) fn percentile_range(values: &[f32], low: f32, high: f32) -> Option<[f32; 2]> {
    let step = (values.len() / 200_000).max(1);
    let mut sample: Vec<f32> = values.iter().step_by(step).copied().filter(|v| v.is_finite()).collect();
    if sample.is_empty() {
        return None;
    }
    sample.sort_by(f32::total_cmp);
    let at = |percent: f32| sample[(((sample.len() - 1) as f32) * (percent / 100.0)).round() as usize];
    Some([at(low), at(high)])
}

/// Whether the range follows percentiles of the values (not kept in the session), and what it was set to.
#[derive(Clone, Default)]
struct PercentMode {
    on: bool,
    /// What the range was last worked out for: the attribute and the frame.
    key: (String, String),
    range: [f32; 2],
}

/// The colors of the colormap shown as a thin strip.
fn color_strip(ui: &mut egui::Ui, colors: &[[u8; 3]], reverse: bool) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(ui.available_width().clamp(120.0, 400.0), 10.0), egui::Sense::hover());
    if colors.len() < 2 {
        return;
    }
    let mut mesh = egui::Mesh::default();
    for (i, c) in colors.iter().enumerate() {
        let x = rect.left() + rect.width() * i as f32 / (colors.len() - 1) as f32;
        let color = egui::Color32::from_rgb(c[0], c[1], c[2]);
        let base = mesh.vertices.len() as u32;
        mesh.colored_vertex(egui::pos2(x, rect.top()), color);
        mesh.colored_vertex(egui::pos2(x, rect.bottom()), color);
        if i > 0 {
            mesh.add_triangle(base - 2, base - 1, base);
            mesh.add_triangle(base - 1, base, base + 1);
        }
    }
    if reverse {
        for v in &mut mesh.vertices {
            v.pos.x = rect.left() + rect.right() - v.pos.x;
        }
    }
    ui.painter().add(egui::Shape::mesh(mesh));
}

/// The range of the colors, with the histogram of the values.
fn color_range(ui: &mut egui::Ui, d: &mut Dataset, o: &SceneObject, colors: &[[u8; 3]]) {
    if matches!(d.color_by, ColorBy::Attribute(_) | ColorBy::Coordinate(_)) {
        let mut r = o.style.scalar_range;
        let speed = ((r[1] - r[0]) * 0.01).max(1e-6);
        section(ui, "Range");
        // Percentile follows the values: it is worked out again when the attribute or the frame changes.
        let pid = ui.make_persistent_id(("percent-range", d.id));
        let mut pm: PercentMode = ui.data(|x| x.get_temp(pid)).unwrap_or_default();
        if pm.on && (d.manual_range != Some(pm.range) || !matches!(d.color_by, ColorBy::Attribute(_))) {
            // (Edited by hand, or no longer an attribute.)
            pm.on = false;
        }
        let mode = if pm.on { 2 } else { usize::from(d.manual_range.is_some()) };
        form_row(ui, "Mode", |ui| match segmented(ui, "range-mode", &["Auto", "Manual", "Percentile"], mode, f32::INFINITY) {
            Some(0) => (pm.on, d.manual_range) = (false, None),
            Some(1) => (pm.on, d.manual_range) = (false, Some(r)),
            Some(_) => pm.on = matches!(d.color_by, ColorBy::Attribute(_)),
            None => {}
        });
        if pm.on
            && let ColorBy::Attribute(n) = &d.color_by
        {
            let key = (n.clone(), format!("{:?}", d.shown()));
            if pm.key != key || d.manual_range != Some(pm.range) {
                if let Some(found) = d.any_attr(n).and_then(|a| percentile_range(&a.values, 2.0, 98.0)) {
                    pm.range = found;
                    pm.key = key;
                    d.manual_range = Some(found);
                    r = found;
                } else {
                    pm.on = false;
                }
            }
            ui.label(
                egui::RichText::new("The 2nd to the 98th percentile of the values, worked out again for every frame")
                    .small()
                    .color(ui.visuals().weak_text_color()),
            );
        }
        ui.data_mut(|x| x.insert_temp(pid, pm));
        indented(ui, |ui| {
            let gap = ui.spacing().item_spacing.x;
            let width = (ui.available_width() - gap) / 2.0;
            let mut edited = false;
            for (value, prefix) in r.iter_mut().zip(["min  ", "max  "]) {
                edited |= ui.add_sized([width, 28.0], number_field(value, d.notation).speed(speed).prefix(prefix).update_while_editing(false)).changed();
            }
            if edited {
                d.manual_range = Some(r);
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
        color_strip(ui, colors, o.style.reverse_map);
        let source = if d.manual_range.is_some() {
            "manual"
        } else if d.lock_range {
            "whole sequence"
        } else if d.is_animated() && matches!(d.color_by, ColorBy::Attribute(_)) {
            "current frame"
        } else {
            "data"
        };
        ui.horizontal(|ui| {
            let weak = |ui: &mut egui::Ui, text: String| ui.label(egui::RichText::new(text).small().color(ui.visuals().weak_text_color()));
            if let ColorBy::Attribute(n) = &d.color_by
                && let Some((lo, hi)) = d.attr_ranges.get(n)
            {
                weak(ui, format!("Data {} \u{2013} {}", d.notation.short(*lo), d.notation.short(*hi)));
                if let Some([a, b]) = d.shown_range() {
                    weak(ui, format!("\u{b7} shown {} \u{2013} {}", d.notation.short(a), d.notation.short(b)));
                }
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| weak(ui, source.to_string()));
        });
    }
}

/// The top of what is shown of a dataset: where it sits, its icon, name and menu, and a line of what it holds.
fn dataset_header(ui: &mut egui::Ui, d: &mut Dataset, groups: &[(u64, String)], bounds: Option<Bounds>, path: &[String], act: &mut ListActions) {
    if !path.is_empty() {
        ui.label(egui::RichText::new(format!("{} \u{203a}", path.join(" \u{203a} "))).color(ui.visuals().weak_text_color()));
    }
    ui.horizontal(|ui| {
        icon(ui, dataset_icon(d));
        ui.heading(shown_name(d));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let config = egui::containers::menu::MenuConfig::new().close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside);
            ghost_menu_button_with(ui, Ghost::More, config, |ui| dataset_menu(ui, d, groups, bounds, act))
                .0
                .on_hover_text("Rename, frame or remove this dataset, or move it to a group");
        });
    });
    let mut parts = vec![];
    if d.object.is_some() {
        parts.push(format!("{} {}", group_digits(d.shown_count), if d.is_points() { "points" } else { "vertices" }));
    }
    if d.is_animated() {
        parts.push(format!("{} frames", d.frames.len()));
    }
    if !d.modifiers.is_empty() {
        parts.push(format!("{} modifier{}", d.modifiers.len(), if d.modifiers.len() == 1 { "" } else { "s" }));
    }
    if !parts.is_empty() {
        ui.label(egui::RichText::new(parts.join(" \u{b7} ")).color(ui.visuals().weak_text_color()));
    }
    if let Some(e) = &d.load_error {
        ui.colored_label(egui::Color32::LIGHT_RED, e);
    }
}

/// What is known about a dataset: where it is read from, its memory, and for a sequence the frames.
fn details(ui: &mut egui::Ui, d: &Dataset, gpu: Option<u64>) {
    let right =
        if d.object.is_some() { format!("{} {}", group_digits(d.shown_count), if d.is_points() { "points" } else { "vertices" }) } else { String::new() };
    let open = section_head(ui, "details", "Details", false, |ui| {
        ui.label(egui::RichText::new(right).color(ui.visuals().weak_text_color()));
    });
    if !open {
        return;
    }
    ui.label(&d.info);
    for line in memory_lines(d, gpu) {
        ui.label(egui::RichText::new(line).color(ui.visuals().weak_text_color()));
    }
    if d.is_animated() {
        let (a, b) = (d.frames[0].number, d.frames[d.frames.len() - 1].number);
        ui.label(format!("{} frames ({a} \u{2026} {b}), showing {}", d.frames.len(), d.shown_frame().map_or("-".into(), |i| d.frames[i].number.to_string())));
        if !d.failed.is_empty() {
            let (i, e) = d.failed.iter().min_by_key(|(i, _)| **i).unwrap();
            ui.colored_label(egui::Color32::LIGHT_RED, format!("{} frame(s) failed, e.g. frame {}: {e}", d.failed.len(), d.frames[*i].number));
        }
    }
}
