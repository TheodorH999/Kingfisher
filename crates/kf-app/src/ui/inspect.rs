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

/// The panel with the curves over time.
pub(crate) fn plot_panel(ui: &mut egui::Ui, session: &mut Session) {
    let Some(plot) = &mut session.plot else { return };
    let Some(d) = session.datasets.iter().find(|d| d.id == plot.ds) else { return };
    let (mut open, mut calculate, mut stop, mut save) = (true, false, false, false);
    let points = d.is_points();
    let notation = d.notation;
    let name = shown_name(d).to_string();
    let columns = plot.series().map(|s| s.columns.clone());
    ui.horizontal_wrapped(|ui| {
        ui.strong("Over time");
        ui.label(name);
        ui.separator();
        ui.selectable_value(&mut plot.particle, false, "Whole dataset")
            .on_hover_text("Values over the points of every frame that clips and thresholds keep; coordinates are where they are drawn");
        let one = match plot.series().map(|s| s.subject) {
            Some(plot::Subject::Particle(_, Some(id))) => format!("Particle id {}", probe::exact(id)),
            Some(plot::Subject::Particle(index, None)) => format!("Particle #{index}"),
            _ => "Particle".to_string(),
        };
        ui.add_enabled_ui(points, |ui| {
            ui.selectable_value(&mut plot.particle, true, one).on_hover_text("The particle picked by clicking it in the view");
        });
        if let Some(columns) = &columns {
            let mut column = Some(plot.column.clone());
            if attribute_picker(ui, "plot-column", columns, &mut column)
                && let Some(c) = column
            {
                plot.column = c;
            }
        }
        if let Some(s) = plot.series() {
            match s.reading {
                Some((done, total)) => {
                    ui.weak(format!("reading {done} of {total} frames"));
                    if ui.button("Stop").on_hover_text("What has been read stays").clicked() {
                        stop = true;
                    }
                }
                None => {
                    let missing = s.numbers.len() - s.known();
                    if ui
                        .add_enabled(missing > 0, egui::Button::new("Calculate all"))
                        .on_hover_text("Read all the frames that are not in the plot yet. Without this a frame is added when it is shown.")
                        .on_disabled_hover_text("Every frame is in the plot")
                        .clicked()
                    {
                        calculate = true;
                    }
                    ui.weak(format!("{} of {} frames", s.known(), s.numbers.len()));
                }
            }
            if s.unreadable > 0 {
                ui.colored_label(egui::Color32::LIGHT_RED, format!("{} unreadable", s.unreadable));
            }
            let drawn = plot.particle || plot.quantiles || plot.parts.contains(&true);
            if ui
                .add_enabled(drawn && s.rows.iter().any(Option::is_some), egui::Button::new("Save CSV"))
                .on_hover_text("The curves shown, a row per frame. Frames that are not in the plot yet are left empty: \"Calculate all\" reads them.")
                .clicked()
            {
                save = true;
            }
        }
        if ui.small_button("x").on_hover_text("Close the plot").clicked() {
            open = false;
        }
    });
    if !plot.particle {
        ui.horizontal(|ui| {
            ui.label("Show");
            for (part, name, hint) in PLOT_PARTS {
                ui.checkbox(&mut plot.parts[part], egui::RichText::new(name).color(plot_color(part))).on_hover_text(hint);
            }
            ui.separator();
            ui.checkbox(&mut plot.quantiles, egui::RichText::new("quantiles").color(QUANTILE_COLOR))
                .on_hover_text("A pair of curves: this share of the points lies below the lower one, and the same share above the upper one");
            ui.add_enabled(plot.quantiles, egui::DragValue::new(&mut plot.quantile).range(1..=50).speed(0.2).suffix(" %"))
                .on_hover_text("25 %: the quartiles. 10 %: the deciles. 1 %: the 1st and 99th percentile. 50 %: the median.");
        });
    }
    let cursor = session.timeline.current_time();
    let mut go_to = None;
    match plot.series().and_then(|s| s.columns.iter().position(|c| *c == plot.column).map(|k| (s, k))) {
        Some((s, k)) => {
            let line = |part: usize| s.line(k, part);
            let curves = if plot.particle {
                vec![plot::Curve { name: "value".into(), color: egui::Color32::from_rgb(255, 80, 220), values: line(plot::MEAN), right: false }]
            } else {
                // A sum gets a scale of its own when other curves would be flattened by it.
                let alone = !plot.quantiles && [plot::MIN, plot::MEAN, plot::MAX].iter().all(|&p| !plot.parts[p]);
                let mut curves: Vec<plot::Curve> = PLOT_PARTS
                    .iter()
                    .filter(|p| plot.parts[p.0])
                    .map(|&(part, name, _)| plot::Curve { name: name.into(), color: plot_color(part), values: line(part), right: part == plot::SUM && !alone })
                    .collect();
                if plot.quantiles {
                    let q = plot.quantile.clamp(1, 50);
                    // (At 50 % both are the median.)
                    let pair = if q == 50 {
                        vec![("median".to_string(), plot::LOW, QUANTILE_COLOR)]
                    } else {
                        vec![(format!("{} %", 100 - q), plot::HIGH, QUANTILE_COLOR), (format!("{q} %"), plot::LOW, QUANTILE_COLOR.gamma_multiply(0.7))]
                    };
                    curves.extend(pair.into_iter().map(|(name, part, color)| plot::Curve { name, color, values: line(part), right: false }));
                }
                curves
            };
            // What the frame shown holds.
            ui.horizontal(|ui| {
                let i = cursor.and_then(|n| s.numbers.iter().rposition(|&m| m <= n));
                if let Some(i) = i {
                    ui.weak(format!("frame {}:", s.numbers[i]));
                }
                for c in &curves {
                    let v = i.and_then(|i| c.values.get(i)).copied().filter(|v| v.is_finite());
                    ui.colored_label(c.color, format!("{} {}", c.name, v.map_or("-".into(), |v| notation.exact(v))));
                }
            });
            let at = cursor.and_then(|n| s.numbers.iter().rposition(|&m| m <= n)).map(|i| s.numbers[i]);
            if save {
                let file = csv_file_name(shown_name(d), &plot.column, plot.particle.then_some(s.subject));
                if let Some(path) = rfd::FileDialog::new().add_filter("CSV table", &["csv"]).set_file_name(file).save_file() {
                    session.status = match std::fs::write(&path, plot::csv(&s.numbers, &plot.column, &curves)) {
                        Ok(()) => {
                            let missing = s.numbers.len() - s.known();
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
                go_to = plot::draw(ui, &s.numbers, &curves, at, notation);
            }
        }
        None => {
            ui.weak(if plot.particle { "Click a particle in the view to plot it." } else { "Waiting for the data." });
            ui.allocate_space(ui.available_size());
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
    if calculate {
        session.calculate_plot(ui.ctx());
    }
    if stop {
        session.stop_plot();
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
            egui::ComboBox::from_id_salt(key).width(80.0).selected_text(parts[at].0).show_ui(ui, |ui| {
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
