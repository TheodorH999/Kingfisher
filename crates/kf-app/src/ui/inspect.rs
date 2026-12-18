//! Looking at single things: what a click found, outliers and the curves over time.
use super::*;

/// Rings around the outliers found, drawn over everything.
pub(crate) fn mark_outliers(ui: &egui::Ui, camera: &Camera, area: egui::Rect, info: &session::OutlierInfo) {
    let painter = ui.painter().with_clip_rect(area);
    let red = egui::Stroke::new(1.5, egui::Color32::from_rgb(255, 70, 60));
    for f in info.report.found.iter().filter(|f| f.position.is_finite()) {
        if let Some(at) = to_screen(camera, area, info.model.transform_point3(f.position)) {
            painter.circle_stroke(at, 6.0, red);
        }
    }
}

/// How far from the clicked pixel (in pixels) an object still counts as hit, so thin lines and
/// single points can be clicked.
pub(crate) const PICK_RADIUS: u32 = 4;

/// How far beside a particle (in points of the screen) a click still picks it.
pub(crate) const PROBE_SLACK: f32 = 8.0;

/// A ring around the probed particle, drawn over everything so that it is found even inside the fluid.
pub(crate) fn mark_particle(ui: &egui::Ui, camera: &Camera, area: egui::Rect, v: &session::ProbeValues, pixels_per_point: f32) {
    let Some(at) = to_screen(camera, area, v.world) else { return };
    let radius = if v.world_units {
        to_screen(camera, area, v.world + camera.right() * (0.5 * v.diameter)).map_or(0.0, |e| e.distance(at))
    } else {
        0.5 * v.diameter / pixels_per_point
    };
    let radius = (radius + 3.0).max(7.0);
    let painter = ui.painter().with_clip_rect(area);
    painter.circle_stroke(at, radius, egui::Stroke::new(4.0, egui::Color32::BLACK));
    painter.circle_stroke(at, radius, egui::Stroke::new(2.0, egui::Color32::from_rgb(255, 80, 220)));
    for dir in [egui::vec2(1.0, 0.0), egui::vec2(-1.0, 0.0), egui::vec2(0.0, 1.0), egui::vec2(0.0, -1.0)] {
        painter.line_segment([at + dir * (radius + 2.0), at + dir * (radius + 8.0)], egui::Stroke::new(2.0, egui::Color32::from_rgb(255, 80, 220)));
    }
}

/// Outline the probed cell, with a dot on the corner whose values are shown.
pub(crate) fn mark_cell(ui: &egui::Ui, camera: &Camera, area: egui::Rect, c: &session::CellInfo, corner: glam::Vec3) {
    let painter = ui.painter().with_clip_rect(area);
    let pink = egui::Color32::from_rgb(255, 80, 220);
    let lines: Vec<[egui::Pos2; 2]> = c.edges.iter().filter_map(|e| Some([to_screen(camera, area, e[0])?, to_screen(camera, area, e[1])?])).collect();
    for l in &lines {
        painter.line_segment(*l, egui::Stroke::new(4.0, egui::Color32::BLACK));
    }
    for l in &lines {
        painter.line_segment(*l, egui::Stroke::new(2.0, pink));
    }
    if let Some(at) = to_screen(camera, area, corner) {
        painter.circle(at, 4.5, pink, egui::Stroke::new(1.5, egui::Color32::BLACK));
    }
}

/// Everything about the probed particle or cell, in a window over the view. Returns whether it stays open, and
/// whether its curve over time was asked for.
pub(crate) fn probe_window(ctx: &egui::Context, area: egui::Rect, info: &session::ProbeInfo) -> (bool, bool) {
    let (mut open, mut plot) = (true, false);
    let triangle = info.cell.as_ref().is_some_and(|c| c.kind == "triangle");
    egui::Window::new(if triangle {
        "Triangle"
    } else if info.of_cell {
        "Cell"
    } else {
        "Particle"
    })
    .id(egui::Id::unique("probe"))
    .open(&mut open)
    .resizable(false)
    .default_pos(area.left_top() + egui::vec2(12.0, 48.0))
    .constrain_to(area)
    .show(ctx, |ui| {
        probe_contents(ui, info);
        if info.animated && !info.of_cell {
            plot = ui.button("Plot over time").on_hover_text("The values of this particle in every frame").clicked();
        }
    });
    (open, plot)
}

/// The curves of a whole dataset that can be ticked: which, its name and what it is.
pub(crate) const PLOT_PARTS: [(usize, &str, &str); 4] = [
    (plot::MAX, "max", "The highest value of all points in each frame"),
    (plot::MEAN, "mean", "The average over all points in each frame"),
    (plot::MIN, "min", "The lowest value of all points in each frame"),
    (plot::SUM, "sum", "All values of each frame added up. Next to other curves it has its own scale, on the right."),
];

pub(crate) const QUANTILE_COLOR: egui::Color32 = egui::Color32::from_rgb(230, 190, 80);

pub(crate) fn plot_color(part: usize) -> egui::Color32 {
    match part {
        plot::MIN => egui::Color32::from_rgb(90, 160, 240),
        plot::MAX => egui::Color32::from_rgb(240, 120, 90),
        plot::SUM => egui::Color32::from_rgb(120, 215, 130),
        _ => egui::Color32::from_rgb(235, 235, 235),
    }
}

/// What to call the table of a plot unless the user says otherwise.
pub(crate) fn csv_file_name(dataset: &str, column: &str, subject: Option<plot::Subject>) -> String {
    let particle = match subject {
        Some(plot::Subject::Particle(_, Some(id))) => format!("_id{}", probe::exact(id)),
        Some(plot::Subject::Particle(index, None)) => format!("_particle{index}"),
        _ => String::new(),
    };
    let stem: String = format!("{dataset}_{column}{particle}").chars().map(|c| if c.is_alphanumeric() || "-_".contains(c) { c } else { '_' }).collect();
    format!("{stem}.csv")
}

/// The colors the datasets of a plot are told apart by (after Okabe and Ito, which stay apart for color blindness).
const TRACE_COLORS: [egui::Color32; 6] = [
    egui::Color32::from_rgb(86, 180, 233),
    egui::Color32::from_rgb(230, 159, 0),
    egui::Color32::from_rgb(0, 190, 140),
    egui::Color32::from_rgb(204, 121, 167),
    egui::Color32::from_rgb(240, 228, 66),
    egui::Color32::from_rgb(180, 140, 255),
];

/// What a dataset in the plot is called: its name, and which particle if it is one.
fn trace_name(name: &str, t: &session::Trace) -> String {
    match (t.particle, t.series.as_ref().map(|s| s.subject)) {
        (false, _) => name.to_string(),
        (true, Some(plot::Subject::Particle(_, Some(id)))) => format!("{name}, particle id {}", probe::exact(id)),
        (true, Some(plot::Subject::Particle(index, None))) => format!("{name}, particle #{index}"),
        (true, _) => format!("{name}, particle"),
    }
}

/// The curves of the plot, and the table of what is drawn.
fn plot_curves(plot: &session::Plot, names: &[String]) -> Vec<plot::Curve> {
    use plot::{Curve, Line};
    let many = plot.traces.len() > 1;
    // A sum gets a scale of its own when other curves would be flattened by it.
    let others = plot.quantiles || [plot::MIN, plot::MEAN, plot::MAX].iter().any(|&p| plot.parts[p]) || plot.traces.iter().any(|t| t.particle);
    let mut curves = vec![];
    for (t, name) in plot.traces.iter().zip(names) {
        let Some(s) = &t.series else { continue };
        let Some(k) = s.columns.iter().position(|c| *c == plot.column) else { continue };
        let color = TRACE_COLORS[t.slot % TRACE_COLORS.len()];
        let owner = many.then(|| name.clone());
        let make = |name: &str, color, line, part: usize, right| Curve {
            name: name.into(),
            owner: owner.clone(),
            color,
            line,
            numbers: s.numbers.clone(),
            values: s.line(k, part),
            right,
        };
        if t.particle {
            curves.push(make("value", if many { color } else { egui::Color32::from_rgb(255, 80, 220) }, Line::Solid, plot::MEAN, false));
            continue;
        }
        let lines = [(plot::MAX, Line::Dashed), (plot::MEAN, Line::Solid), (plot::MIN, Line::Dashed), (plot::SUM, Line::Dotted)];
        for (part, line_style) in lines {
            if !plot.parts[part] {
                continue;
            }
            let label = PLOT_PARTS.iter().find(|p| p.0 == part).map_or("", |p| p.1);
            // (One dataset: the color tells the curve. Several: it tells the dataset, and the line the curve.)
            let (c, l) = if many { (color, line_style) } else { (plot_color(part), Line::Solid) };
            curves.push(make(label, c, l, part, part == plot::SUM && others));
        }
        if plot.quantiles {
            let q = plot.quantile.clamp(1, 50);
            // (At 50 % both are the median.)
            let pair = if q == 50 {
                vec![("median".to_string(), plot::LOW, QUANTILE_COLOR)]
            } else {
                vec![(format!("{} %", 100 - q), plot::HIGH, QUANTILE_COLOR), (format!("{q} %"), plot::LOW, QUANTILE_COLOR.gamma_multiply(0.7))]
            };
            for (label, part, c) in pair {
                let (c, l) = if many { (color.gamma_multiply(if part == plot::HIGH { 1.0 } else { 0.7 }), Line::Dotted) } else { (c, Line::Solid) };
                curves.push(make(&label, c, l, part, false));
            }
        }
    }
    curves
}

/// The panel with the curves over time.
pub(crate) fn plot_panel(ui: &mut egui::Ui, session: &mut Session) {
    let Some(plot) = &mut session.plot else { return };
    let (mut open, mut calculate, mut stop, mut save) = (true, false, false, false);
    let (mut add, mut remove): (Option<(u64, bool)>, Option<usize>) = (None, None);
    let many = plot.traces.len() > 1;
    let names: Vec<String> = plot.traces.iter().map(|t| trace_name(session.datasets.iter().find(|d| d.id == t.ds).map_or("?", shown_name), t)).collect();
    let notation = plot.traces.iter().find_map(|t| session.datasets.iter().find(|d| d.id == t.ds)).map_or(Notation::Auto, |d| d.notation);
    // The attributes of all the datasets in it, each once.
    let mut columns: Vec<String> = vec![];
    for t in &plot.traces {
        for c in t.series.iter().flat_map(|s| s.columns.iter()) {
            if !columns.contains(c) {
                columns.push(c.clone());
            }
        }
    }
    let series: Vec<&session::Series> = plot.traces.iter().filter_map(|t| t.series.as_ref()).collect();
    let reading: Option<(usize, usize)> = series.iter().filter_map(|s| s.reading).reduce(|a, b| (a.0 + b.0, a.1 + b.1));
    let (known, total) = series.iter().fold((0, 0), |a, s| (a.0 + s.known(), a.1 + s.numbers.len()));
    let unreadable: usize = series.iter().map(|s| s.unreadable).sum();
    let drawn = plot.traces.iter().any(|t| t.particle) || plot.quantiles || plot.parts.contains(&true);
    let any_rows = series.iter().any(|s| s.rows.iter().any(Option::is_some));
    ui.horizontal_wrapped(|ui| {
        ui.label(egui::RichText::new("Plot over time").size(16.0).strong());
        ui.label(egui::RichText::new("of").color(ui.visuals().weak_text_color()));
        for (i, t) in plot.traces.iter().enumerate() {
            if let Some(d) = session.datasets.iter().find(|d| d.id == t.ds) {
                icon(ui, dataset_icon(d));
            }
            let text = egui::RichText::new(&names[i]);
            ui.label(if many { text.color(TRACE_COLORS[t.slot % TRACE_COLORS.len()]) } else { text });
            if many && crate::ui::x_button(ui, crate::ui::XKind::Delete).on_hover_text("Take it out of the plot").clicked() {
                remove = Some(i);
            }
        }
        // What else can be added: a dataset as a whole, or its probed particle.
        let candidates: Vec<(u64, bool, String)> = session
            .datasets
            .iter()
            .filter(|d| d.is_animated() && d.object.is_some())
            .flat_map(|d| [(d.id, false, shown_name(d).to_string()), (d.id, true, format!("{}, probed particle", shown_name(d)))])
            .filter(|(id, particle, _)| !plot.traces.iter().any(|t| t.ds == *id && t.particle == *particle))
            .filter(|(id, particle, _)| !*particle || session.datasets.iter().any(|d| d.id == *id && d.is_points()))
            .collect();
        ui.add_enabled_ui(!candidates.is_empty(), |ui| {
            ui.menu_button("+", |ui| {
                for (id, particle, label) in &candidates {
                    let hint = if *particle {
                        "The particle picked by clicking it in the view"
                    } else {
                        "Values over the points of every frame that clips and thresholds keep"
                    };
                    if ui.button(label).on_hover_text(hint).clicked() {
                        add = Some((*id, *particle));
                        ui.close();
                    }
                }
            })
            .response
            .on_hover_text("Add another dataset, or the probed particle of one")
            .on_disabled_hover_text("Every sequence is in the plot");
        });
        if !columns.is_empty() {
            let mut column = Some(plot.column.clone());
            if attribute_picker(ui, "plot-column", &columns, &mut column)
                && let Some(c) = column
            {
                plot.column = c;
            }
        }
        match reading {
            Some((done, total)) => {
                ui.weak(format!("reading {done} of {total} frames"));
                if ui.button("Stop").on_hover_text("What has been read stays").clicked() {
                    stop = true;
                }
            }
            None => {
                if !series.is_empty() {
                    if ui
                        .add_enabled(known < total, egui::Button::new("Calculate all"))
                        .on_hover_text("Read all the frames that are not in the plot yet. Without this a frame is added when it is shown.")
                        .on_disabled_hover_text("Every frame is in the plot")
                        .clicked()
                    {
                        calculate = true;
                    }
                    ui.weak(format!("{known} of {total} frames read"));
                }
            }
        }
        if unreadable > 0 {
            ui.colored_label(egui::Color32::LIGHT_RED, format!("{unreadable} unreadable"));
        }
        // At the right end: the close button last, so it is the outermost.
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if crate::ui::x_button(ui, crate::ui::XKind::Close).on_hover_text("Close the plot").clicked() {
                open = false;
            }
            ghost_menu_button(ui, Ghost::More, |ui| {
                if ui
                    .add_enabled(drawn && any_rows, egui::Button::new("Save CSV\u{2026}"))
                    .on_hover_text("The curves shown, a row per frame. Frames that are not in the plot yet are left empty: \"Calculate all\" reads them.")
                    .clicked()
                {
                    save = true;
                    ui.close();
                }
            });
        });
    });
    ui.separator();
    let avail = ui.available_rect_before_wrap();
    let left_width = if plot.traces.iter().any(|t| !t.particle) { 250.0_f32.min(avail.width() * 0.4) } else { 0.0 };
    let left = egui::Rect::from_min_max(avail.min, egui::pos2(avail.min.x + left_width, avail.max.y));
    let right = egui::Rect::from_min_max(egui::pos2(avail.min.x + left_width + if left_width > 0.0 { 12.0 } else { 0.0 }, avail.min.y), avail.max);
    ui.advance_cursor_after_rect(avail);
    if left_width > 0.0 {
        ui.scope_builder(egui::UiBuilder::new().max_rect(left), |ui| {
            ui.label(egui::RichText::new("Show").color(ui.visuals().weak_text_color()));
            for (part, name, hint) in PLOT_PARTS {
                stat_chip(ui, &mut plot.parts[part], plot_color(part), name, hint);
            }
            ui.horizontal(|ui| {
                stat_chip(
                    ui,
                    &mut plot.quantiles,
                    QUANTILE_COLOR,
                    "quantiles",
                    "A pair of curves: this share of the points lies below the lower one, and the same share above the upper one",
                );
                ui.add_enabled(plot.quantiles, egui::DragValue::new(&mut plot.quantile).range(1..=50).speed(0.2).suffix(" %"))
                    .on_hover_text("25 %: the quartiles. 10 %: the deciles. 1 %: the 1st and 99th percentile. 50 %: the median.");
            });
            ui.add_space(4.0);
            ui.label(
                egui::RichText::new(if many {
                    "Click a statistic to show or hide it. Solid: mean, dashed: max and min, dotted: sum and quantiles."
                } else {
                    "Click a statistic to show or hide it."
                })
                .small()
                .color(ui.visuals().weak_text_color()),
            );
        });
    }
    let mut right_ui = ui.new_child(egui::UiBuilder::new().max_rect(right));
    let ui = &mut right_ui;
    let cursor = session.timeline.current_time();
    let mut go_to = None;
    let curves = plot_curves(plot, &names);
    // The datasets that have nothing of the attribute.
    let missing: Vec<&str> =
        plot.traces.iter().zip(&names).filter(|(t, _)| t.series.as_ref().is_some_and(|s| !s.columns.contains(&plot.column))).map(|(_, n)| n.as_str()).collect();
    if !missing.is_empty() && !curves.is_empty() {
        ui.weak(format!("No {} in {}", plot.column, missing.join(", ")));
    }
    if series.is_empty() {
        ui.weak(if plot.traces.iter().all(|t| t.particle) { "Click a particle in the view to plot it." } else { "Waiting for the data." });
        ui.allocate_space(ui.available_size());
    } else {
        // What the frame shown holds.
        ui.horizontal_wrapped(|ui| {
            if let Some(n) = cursor {
                ui.weak(format!("frame {n}:"));
            }
            for c in &curves {
                // (Where a dataset has no frame of that number, the last one before it.)
                let v = cursor.and_then(|n| c.numbers.iter().rposition(|&m| m <= n)).and_then(|i| c.values.get(i)).copied().filter(|v| v.is_finite());
                ui.colored_label(c.color, format!("{} {}", c.label(), v.map_or("-".into(), |v| notation.exact(v))));
            }
        });
        if save {
            let file = match plot.traces.as_slice() {
                [t] => csv_file_name(names.first().map_or("plot", |n| n.as_str()), &plot.column, t.series.as_ref().filter(|_| t.particle).map(|s| s.subject)),
                _ => csv_file_name("plot", &plot.column, None),
            };
            if let Some(path) = rfd::FileDialog::new().add_filter("CSV table", &["csv"]).set_file_name(file).save_file() {
                session.status = match std::fs::write(&path, plot::csv(&plot.column, &curves)) {
                    Ok(()) => {
                        let missing = total - known;
                        let note = if missing > 0 { format!(" ({missing} frame(s) not in the plot are left empty)") } else { String::new() };
                        format!("Saved the curves to {}{note}", path.display())
                    }
                    Err(e) => format!("Could not save the curves: {e}"),
                };
            }
        }
        if curves.is_empty() {
            ui.weak("Tick what to plot.");
            ui.allocate_space(ui.available_size());
        } else {
            go_to = plot::draw(ui, &curves, cursor, notation);
        }
    }
    if let Some(n) = go_to {
        let tl = &mut session.timeline;
        let i = tl.nearest(n);
        if tl.cur != i {
            tl.cur = i;
            tl.acc_reset();
        }
        tl.playing = false;
    }
    if let Some(i) = remove {
        plot.traces.remove(i);
    }
    if calculate {
        session.calculate_plot(ui.ctx());
    }
    if stop {
        session.stop_plot();
    }
    if let Some((id, particle)) = add {
        session.open_plot(id, particle);
    }
    if !open {
        session.plot = None;
    }
}

pub(crate) fn probe_contents(ui: &mut egui::Ui, info: &session::ProbeInfo) {
    ui.weak(&info.dataset);
    // A cell has values of its own and at its corners; one of the two is shown.
    let key = egui::Id::unique("probe-corner");
    let mut corner: bool = ui.data(|d| d.get_temp(key)).unwrap_or(false);
    if info.of_cell {
        ui.horizontal(|ui| {
            ui.selectable_value(&mut corner, false, "Element").on_hover_text("The data on the cell, and the data at its points averaged over them");
            ui.selectable_value(&mut corner, true, "Nearest point").on_hover_text("The data at the corner of the cell nearest to the click (the dot)");
        });
        ui.data_mut(|d| d.insert_temp(key, corner));
    }
    let row = |ui: &mut egui::Ui, name: &str, value: String| {
        ui.label(name);
        ui.monospace(value);
        ui.end_row();
    };
    egui::ScrollArea::vertical().max_height(360.0).show(ui, |ui| {
        egui::Grid::new("probe-values").num_columns(2).striped(true).show(ui, |ui| {
            match &info.cell {
                Some(c) if !corner => {
                    // (A triangle is the one drawn: faces with more corners were split.)
                    if c.kind == "triangle" {
                        row(ui, "triangle", info.index.to_string());
                    } else {
                        row(ui, "cell", info.index.to_string());
                        row(ui, "type", c.kind.to_string());
                    }
                    value_rows(ui, &c.data, None);
                    ui.strong(format!("Mean of its {} points", c.corners));
                    ui.end_row();
                    value_rows(ui, &c.mean, Some(c.center));
                }
                _ => {
                    match &info.cell {
                        Some(c) => row(ui, "point", c.point.to_string()),
                        None => row(ui, if info.of_cell { "cell" } else { "index" }, info.index.to_string()),
                    }
                    if let Some(id) = info.id {
                        row(ui, "id", probe::exact(id));
                    }
                    let Some(v) = &info.values else { return };
                    let attributes: Vec<(String, f32)> = v.attributes.iter().filter(|a| info.id.is_none() || a.0 != "id").cloned().collect();
                    value_rows(ui, &attributes, Some(v.position));
                    if v.world.distance(v.position) > 0.0 {
                        row(ui, "in the view", format!("{}  {}  {}", probe::exact(v.world.x), probe::exact(v.world.y), probe::exact(v.world.z)));
                    }
                }
            }
        });
    });
    if info.values.is_none() {
        ui.colored_label(egui::Color32::LIGHT_YELLOW, "Not in this frame.");
    }
    if info.cell.as_ref().is_some_and(|c| c.remeshed) {
        ui.weak("The mesh changed: this is the cell with the same number in this frame.");
    }
}

/// Rows of a grid for the coordinates (if a position is given) and attributes, grouped as "color by" offers them.
pub(crate) fn value_rows(ui: &mut egui::Ui, attributes: &[(String, f32)], position: Option<glam::Vec3>) {
    let mut values = attributes.to_vec();
    if let Some(p) = position {
        for (k, name) in session::COORDINATES.iter().enumerate() {
            if !values.iter().any(|a| a.0 == *name) {
                values.push((name.to_string(), p[k]));
            }
        }
    }
    let names: Vec<String> = values.iter().map(|a| a.0.clone()).collect();
    let value = |name: &str| values.iter().find(|a| a.0 == name).map_or(f32::NAN, |a| a.1);
    // (Without a position there is no coordinate group.)
    let groups: Vec<_> = attribute_groups(&names).into_iter().filter(|g| position.is_some() || g.0 != "Coordinate").collect();
    for (group, parts) in &groups {
        // Which part of this one is read stays as chosen, from particle to particle.
        let key = egui::Id::unique(("probe-part", group));
        let mut at: usize = ui.data(|d| d.get_temp(key)).unwrap_or(0).min(parts.len() - 1);
        ui.horizontal(|ui| {
            ui.label(group);
            crate::ui::combo_id(key).width(80.0).selected_text(parts[at].0).show_ui(ui, |ui| {
                for (i, part) in parts.iter().enumerate() {
                    ui.selectable_value(&mut at, i, part.0);
                }
            });
        });
        ui.data_mut(|d| d.insert_temp(key, at));
        let unit = if group == "Coordinate" { format!(" {UNIT}") } else { String::new() };
        ui.monospace(format!("{}{unit}", probe::exact(value(&parts[at].1))));
        ui.end_row();
    }
    for name in names.iter().filter(|n| !groups.iter().any(|g| g.1.iter().any(|p| p.1 == **n))) {
        ui.label(name);
        ui.monospace(probe::exact(value(name)));
        ui.end_row();
    }
}
