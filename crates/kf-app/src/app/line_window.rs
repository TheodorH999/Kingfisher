//! The window of the plot over a line: what is sampled along a ruler, the reference to set it against, the curves.
use super::*;
use crate::line_plot::{self, LinePlot, Spec};

impl App {
    /// Open the plot over a line: along the selected ruler, else along a new one across the data.
    pub(crate) fn open_line_plot(&mut self) {
        let ruler = self.selected_ruler.filter(|id| self.session.line_of(*id).is_some());
        let ruler = match ruler {
            Some(id) => id,
            None => {
                let Some(b) = self
                    .session
                    .selection_bounds(self.selected, None, None)
                    .or_else(|| self.session.datasets.first().and_then(|d| self.session.selection_bounds(Some(d.id), None, None)))
                else {
                    self.session.status = "Nothing to draw a line across yet".into();
                    return;
                };
                // Along the longest side, through the middle.
                let size = b.max - b.min;
                let axis = (0..3).max_by(|&i, &j| size[i].total_cmp(&size[j])).unwrap_or(0);
                let mut a = (b.min + b.max) * 0.5;
                let mut e = a;
                a[axis] = b.min[axis];
                e[axis] = b.max[axis];
                let id = self.session.add_line(a, e);
                self.selected_ruler = Some(id);
                id
            }
        };
        // A plot along this ruler is already there: show it.
        if let Some(n) = self.line_plots.iter().find(|p| p.1.ruler == ruler).map(|p| p.0) {
            self.line_focus = Some(n);
            return;
        }
        let chosen: Vec<u64> = match self.selected {
            Some(id) => vec![id],
            None => self.session.datasets.iter().map(|d| d.id).collect(),
        };
        let mut spec = Spec { datasets: chosen, ..Spec::default() };
        let shown = self.selected.and_then(|id| self.session.datasets.iter().find(|d| d.id == id)).and_then(|d| match &d.color_by {
            ColorBy::Attribute(n) => Some(n.clone()),
            _ => d.attr_names.iter().find(|n| *n != "id").cloned(),
        });
        spec.attributes = shown.into_iter().collect();
        self.line_count += 1;
        let n = self.line_count;
        self.line_plots.push((n, LinePlot::new(ruler, spec)));
        // (The tile is made when the tiles are next drawn: the ruler's button asks from inside of them.)
        self.line_focus = Some(n);
    }

    /// Drop the plots whose ruler is gone or that were closed, and the tiles of plots that are not there (a layout
    /// that was loaded brings tiles with it); give new plots their tile.
    pub(crate) fn reconcile_line_plots(&mut self, tree: &mut egui_tiles::Tree<Pane>) {
        let closed = std::mem::take(&mut self.line_close);
        let gone: Vec<u32> = self.line_plots.iter().filter(|(n, p)| closed.contains(n) || self.session.line_of(p.ruler).is_none()).map(|p| p.0).collect();
        for n in &gone {
            if let Some(i) = self.line_plots.iter().position(|p| p.0 == *n) {
                let (_, plot) = self.line_plots.remove(i);
                self.bury_line_plot(*n, plot);
            }
        }
        let tiles: Vec<(egui_tiles::TileId, u32)> =
            tree.tiles.iter().filter_map(|(id, t)| if let egui_tiles::Tile::Pane(Pane::LinePlot(n)) = t { Some((*id, *n)) } else { None }).collect();
        for (id, n) in &tiles {
            if !self.line_plots.iter().any(|p| p.0 == *n) {
                layout::give_back_height(tree, *id);
                tree.remove_recursively(*id);
            }
        }
        for n in self.line_plots.iter().map(|p| p.0).collect::<Vec<_>>() {
            if !tiles.iter().any(|t| t.1 == n) {
                layout::add_line_plot(tree, n);
            }
        }
        // A plot that was asked for comes to the front.
        if let Some(n) = self.line_focus.take() {
            tree.make_active(|_, t| matches!(t, egui_tiles::Tile::Pane(Pane::LinePlot(m)) if *m == n));
        }
    }

    /// One tile: the plot over a line, with its settings above the curves.
    pub(crate) fn line_plot_tile(&mut self, ui: &mut egui::Ui, rs: &eframe::egui_wgpu::RenderState, number: u32) {
        let Some(i) = self.line_plots.iter().position(|p| p.0 == number) else { return };
        let (_, mut plot) = self.line_plots.remove(i);
        if let Some((a, b)) = self.session.line_of(plot.ruler) {
            plot.spec.datasets.retain(|id| self.session.datasets.iter().any(|d| d.id == *id));
            self.session.update_line_plot(&mut plot, &rs.device, &rs.queue);
            let ruler_name = self.session.rulers.iter().find(|r| r.id == plot.ruler).map(|r| r.name.clone()).unwrap_or_default();
            let notation = plot.spec.datasets.first().and_then(|id| self.session.datasets.iter().find(|d| d.id == *id)).map_or(Notation::Auto, |d| d.notation);
            let mut save = false;
            let mut load = false;
            let mut fit = false;
            let mut close = false;
            ui.push_id(("line plot", number), |ui| {
                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new("Plot over line").size(16.0).strong());
                    ui.label(egui::RichText::new("along").color(ui.visuals().weak_text_color()));
                    ui.label(egui::RichText::new(format!("{ruler_name} {}", notation.short((b - a).length()))).strong());
                    ui.label(egui::RichText::new("through").color(ui.visuals().weak_text_color()));
                    for id in &plot.spec.datasets {
                        if let Some(d) = self.session.datasets.iter().find(|d| d.id == *id) {
                            crate::ui::icon(ui, crate::ui::dataset_icon(d));
                            ui.label(&d.name);
                        }
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        close = crate::ui::x_button(ui, crate::ui::XKind::Close).on_hover_text("Close this plot").clicked();
                        crate::ui::ghost_menu_button(ui, crate::ui::Ghost::More, |ui| {
                            if ui.button("Load reference\u{2026}").on_hover_text("A table of numbers (csv, txt or dat) to draw dashed over the curves").clicked() {
                                load = true;
                                ui.close();
                            }
                            if ui.add_enabled(plot.reference.is_some(), egui::Button::new("Remove reference")).clicked() {
                                plot.reference = None;
                                ui.close();
                            }
                            if ui.add_enabled(!plot.samples.curves.is_empty(), egui::Button::new("Save CSV\u{2026}")).clicked() {
                                save = true;
                                ui.close();
                            }
                        });
                    });
                });
                ui.separator();
                let avail = ui.available_rect_before_wrap();
                let left_width = 290.0_f32.min(avail.width() * 0.45);
                let left = egui::Rect::from_min_max(avail.min, egui::pos2(avail.min.x + left_width, avail.max.y));
                let right = egui::Rect::from_min_max(egui::pos2(avail.min.x + left_width + 12.0, avail.min.y), avail.max);
                ui.advance_cursor_after_rect(avail);
                ui.scope_builder(egui::UiBuilder::new().max_rect(left), |ui| {
                    egui::ScrollArea::vertical().id_salt("line controls").show(ui, |ui| {
                        let weak = ui.visuals().weak_text_color();
                        let mut names: Vec<String> = vec![];
                        for id in &plot.spec.datasets {
                            for n in self.session.line_attributes(*id) {
                                if !names.contains(&n) {
                                    names.push(n);
                                }
                            }
                        }
                        ui.label(egui::RichText::new("Series").color(weak));
                        ui.horizontal_wrapped(|ui| {
                            let mut remove = None;
                            for (i, n) in plot.spec.attributes.iter().enumerate() {
                                let mut on = true;
                                let color = line_plot::COLORS[i % line_plot::COLORS.len()];
                                crate::ui::stat_chip(ui, &mut on, color, n, "Click to remove it from the plot");
                                if !on {
                                    remove = Some(i);
                                }
                            }
                            if let Some(i) = remove {
                                plot.spec.attributes.remove(i);
                            }
                            let add = ui.add(egui::Button::new(egui::RichText::new("+ Add").color(ui.visuals().hyperlink_color)).frame(false));
                            let ids: Vec<u64> = self.session.datasets.iter().map(|d| d.id).collect();
                            egui::Popup::menu(&add).close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside).show(|ui| {
                                ui.set_min_width(180.0);
                                if ids.len() > 1 {
                                    ui.label(egui::RichText::new("Data").color(weak));
                                    for d in &self.session.datasets {
                                        let mut on = plot.spec.datasets.contains(&d.id);
                                        if ui.checkbox(&mut on, &d.name).changed() {
                                            if on {
                                                plot.spec.datasets.push(d.id);
                                            } else {
                                                plot.spec.datasets.retain(|x| *x != d.id);
                                            }
                                        }
                                    }
                                    ui.separator();
                                }
                                ui.label(egui::RichText::new("Attributes").color(weak));
                                egui::ScrollArea::vertical().id_salt("line attributes").max_height(260.0).show(ui, |ui| {
                                    for n in &names {
                                        let mut on = plot.spec.attributes.contains(n);
                                        if ui.checkbox(&mut on, n).changed() {
                                            if on {
                                                plot.spec.attributes.push(n.clone());
                                            } else {
                                                plot.spec.attributes.retain(|x| x != n);
                                            }
                                        }
                                    }
                                });
                            });
                        });
                        ui.add_space(8.0);
                        ui.label(egui::RichText::new("Sampling").color(weak));
                        ui.horizontal(|ui| {
                            ui.add(egui::DragValue::new(&mut plot.spec.count).range(2..=20000).prefix("samples "));
                            if plot.spec.datasets.iter().any(|id| !self.session.line_is_volume(*id)) {
                                crate::ui::combo_id("line method")
                                    .selected_text(if plot.spec.method == kf_core::compare::Method::Nearest { "Nearest" } else { "Average" })
                                    .show_ui(ui, |ui| {
                                        ui.selectable_value(&mut plot.spec.method, kf_core::compare::Method::Nearest, "Nearest");
                                        ui.selectable_value(&mut plot.spec.method, kf_core::compare::Method::Average, "Average");
                                    });
                            }
                        });
                        if plot.spec.datasets.iter().any(|id| !self.session.line_is_volume(*id)) {
                            ui.horizontal(|ui| {
                                ui.add(egui::DragValue::new(&mut plot.spec.reach).range(0.1..=20.0).speed(0.05).prefix("reach "));
                                ui.label(egui::RichText::new("\u{d7} spacing").color(weak));
                            });
                        }
                        if load {
                            load = false;
                            if let Some(path) = rfd::FileDialog::new().add_filter("Table", &["csv", "txt", "dat"]).pick_file() {
                                let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                                match std::fs::read_to_string(&path).map_err(|e| e.to_string()).and_then(|t| line_plot::parse_table(&name, &t)) {
                                    Ok(mut r) => {
                                        r.path = Some(path.clone());
                                        plot.reference = Some(r);
                                        plot.problem = None;
                                    }
                                    Err(e) => plot.problem = Some(e),
                                }
                            }
                        }
                        if let Some(p) = &plot.problem {
                            ui.colored_label(egui::Color32::LIGHT_RED, p);
                        }
                        if let Some(r) = &mut plot.reference {
                            ui.add_space(8.0);
                            ui.label(egui::RichText::new(format!("Reference: {}", r.name)).color(weak));
                            ui.horizontal_wrapped(|ui| {
                                for (label, column) in [("x", &mut r.x_column), ("y", &mut r.y_column)] {
                                    crate::ui::combo_id(("reference", label))
                                        .selected_text(format!("{label}: {}", r.columns.get(*column).map_or("-", |c| c.as_str())))
                                        .show_ui(ui, |ui| {
                                            for (i, c) in r.columns.iter().enumerate() {
                                                ui.selectable_value(column, i, c);
                                            }
                                        });
                                }
                                ui.add(egui::DragValue::new(&mut r.x_shift).speed(0.01).prefix("x + "));
                                ui.add(egui::DragValue::new(&mut r.x_scale).speed(0.01).prefix("x \u{d7} "));
                                ui.add(egui::DragValue::new(&mut r.y_scale).speed(0.01).prefix("y \u{d7} "));
                            });
                        }
                        ui.add_space(8.0);
                        ui.label(egui::RichText::new("Time").color(weak));
                        crate::ui::combo_id("time view").selected_text(plot.view.label()).show_ui(ui, |ui| {
                            for v in line_plot::TimeView::ALL {
                                ui.selectable_value(&mut plot.view, v, v.label());
                            }
                        });
                        if plot.view != line_plot::TimeView::Now {
                            ui.horizontal_wrapped(|ui| {
                                ui.add(egui::DragValue::new(&mut plot.keep).range(1..=line_plot::MAX_KEPT).prefix("last ").suffix(" times"))
                                    .on_hover_text("How many times are shown, the nearest to the current one. They are what the line had when the timeline was there: play or step through the frames, or sample all of them");
                                match plot.sweep.as_ref().map(|s| (s.target, s.of)) {
                                    Some((at, of)) => {
                                        ui.label(format!("Sampling frame {} of {of}", at + 1));
                                        if ui.button("Stop").clicked() {
                                            self.session.stop_line_sweep(&mut plot);
                                        }
                                        ui.ctx().request_repaint();
                                    }
                                    None => {
                                        if ui
                                            .add_enabled(self.session.timeline.times.len() > 1, egui::Button::new("Sample all frames"))
                                            .on_hover_text("Step the timeline through every frame to fill in all the times, then return to this one")
                                            .clicked()
                                        {
                                            self.session.start_line_sweep(&mut plot);
                                        }
                                    }
                                }
                            });
                        }
                        ui.horizontal(|ui| {
                            let (min, mean, max) = (crate::ui::plot_color(crate::plot::MIN), crate::ui::plot_color(crate::plot::MEAN), crate::ui::plot_color(crate::plot::MAX));
                            crate::ui::stat_chip(ui, &mut plot.envelope.max, max, "max", "At each point of the line, the largest value of all the times so far (dashed)");
                            crate::ui::stat_chip(ui, &mut plot.envelope.mean, mean, "mean", "At each point of the line, the mean of all the times so far (dotted)");
                            crate::ui::stat_chip(ui, &mut plot.envelope.min, min, "min", "At each point of the line, the smallest value of all the times so far (dashed)");
                        });
                        ui.label(egui::RichText::new("Envelope over the frames played").small().color(weak));
                    });
                });
                let ui = &mut ui.new_child(egui::UiBuilder::new().max_rect(right));
                ui.horizontal(|ui| {
                    let mut fixed = plot.y_range.is_some();
                    if ui
                        .selectable_label(fixed, "Lock y")
                        .on_hover_text("Keep the vertical axis where it is instead of fitting it to the curves as they change")
                        .clicked()
                    {
                        fixed = !fixed;
                        plot.y_range = fixed.then(|| line_plot::auto_range(&plot.samples, &[], plot.reference.as_ref()).unwrap_or((0.0, 1.0)));
                    }
                    if let Some((lo, hi)) = &mut plot.y_range {
                        let speed = ((*hi - *lo) * 0.01).max(1e-6);
                        ui.add(egui::DragValue::new(lo).speed(speed).prefix("min "));
                        ui.add(egui::DragValue::new(hi).speed(speed).prefix("max "));
                        if ui.button("Fit now").on_hover_text("Set the range to what the curves cover at the moment").clicked()
                            && let Some(r) = line_plot::auto_range(&plot.samples, &[], plot.reference.as_ref())
                        {
                            (*lo, *hi) = r;
                        }
                    }
                });
                if plot.view == line_plot::TimeView::Waterfall {
                    let count = plot.spec.datasets.len();
                    line_plot::draw_waterfall(ui, &mut plot, count, notation);
                } else {
                    let past = if plot.view == line_plot::TimeView::Ghosts { plot.past() } else { vec![] };
                    let bands = plot.bands();
                    line_plot::draw(ui, &plot, &past, &bands, notation);
                    if plot.samples.curves.is_empty() {
                        ui.weak("Choose data and attributes to plot.");
                    }
                    let missed = !plot.samples.curves.is_empty() && plot.samples.curves.iter().all(|c| c.values.iter().all(|v| v.is_nan()));
                    if missed {
                        ui.add_space(6.0);
                        crate::ui::notice(ui, crate::ui::Tone::Warn, &format!("{ruler_name} doesn't pass through the data"), "Drag its ends into the data, or fit it to the data.");
                        fit = ui.button("Fit line to data").clicked();
                    }
                }
            });
            if save {
                let stem: String = ruler_name.chars().map(|c| if c.is_alphanumeric() || "-_".contains(c) { c } else { '_' }).collect();
                if let Some(path) = rfd::FileDialog::new().add_filter("CSV table", &["csv"]).set_file_name(format!("{stem}.csv")).save_file() {
                    self.session.status = match std::fs::write(&path, line_plot::csv(&plot.samples, plot.spec.datasets.len())) {
                        Ok(()) => format!("Saved the values along the line to {}", path.display()),
                        Err(e) => format!("Could not save the values: {e}"),
                    };
                }
            }
            if fit && let Some(bb) = plot.spec.datasets.first().and_then(|id| self.session.selection_bounds(Some(*id), None, None)) {
                let size = bb.max - bb.min;
                let axis = (0..3).max_by(|&i, &j| size[i].total_cmp(&size[j])).unwrap_or(0);
                let mut p = (bb.min + bb.max) * 0.5;
                let mut q = p;
                p[axis] = bb.min[axis];
                q[axis] = bb.max[axis];
                if let Some(r) = self.session.rulers.iter_mut().find(|r| r.id == plot.ruler) {
                    r.a = p;
                    r.b = q;
                }
            }
            if close {
                self.line_close.push(number);
            }
        }
        self.line_plots.insert(i, (number, plot));
    }
}
