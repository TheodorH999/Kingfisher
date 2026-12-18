//! The floating windows: welcome, add, add modifier, undo history, shortcuts, render, background and video export.
use super::*;
use crate::overlay;

/// Keep track of what has been opened, in the order it was opened: `windows` are the floating windows (each
/// has a number, its place in the slice) and 100 stands for a menu or other popup. Esc undoes the last one
/// first. A popup closes itself on Esc, so the key is only taken (by `escape`, which says whether it was
/// pressed) when a window is the last one opened.
pub(crate) fn close_last_window(stack: &mut Vec<u8>, windows: &mut [bool], popup_open: bool, escape: impl FnOnce() -> bool) {
    const POPUP: u8 = 100;
    for (id, open) in windows.iter().enumerate().map(|(i, o)| (i as u8, *o)).chain([(POPUP, popup_open)]) {
        if open && !stack.contains(&id) {
            stack.push(id);
        }
        if !open {
            stack.retain(|w| *w != id);
        }
    }
    if let Some(&top) = stack.last()
        && top != POPUP
        && escape()
    {
        windows[top as usize] = false;
        stack.pop();
    }
}

/// What is remembered about a floating window from frame to frame, to close it on a click elsewhere.
#[derive(Clone, Copy)]
struct Floating {
    /// The frame it was first shown in this time, and the last.
    since: u64,
    seen: u64,
    rect: egui::Rect,
    /// A menu or picker was open (this frame, or the one before): a click then belongs to it.
    popup: bool,
    popup_before: bool,
}

fn floating_id(name: &str) -> egui::Id {
    egui::Id::unique(("floating window", name))
}

/// Say that the window `name` is on screen at `rect`.
pub(crate) fn note_window(ctx: &egui::Context, name: &str, rect: egui::Rect) {
    let frame = ctx.cumulative_frame_nr();
    let popup = egui::Popup::is_any_open(ctx);
    let last = ctx.data(|d| d.get_temp::<Floating>(floating_id(name))).filter(|f| f.seen + 1 >= frame);
    let now = Floating {
        since: last.map_or(frame, |f| f.since),
        seen: frame,
        rect,
        popup,
        popup_before: last.is_some_and(|f| if f.seen == frame { f.popup_before } else { f.popup }),
    };
    ctx.data_mut(|d| d.insert_temp(floating_id(name), now));
}

/// Whether the user clicked somewhere else than on the window `name` (or on what `also` says belongs to it).
/// Dragging does not count, so the view can be turned with a window open. Asked after everything is drawn,
/// so that a button that closes the window itself comes first.
pub(crate) fn clicked_away(ctx: &egui::Context, name: &str, also: Option<egui::Rect>) -> bool {
    let frame = ctx.cumulative_frame_nr();
    let Some(f) = ctx.data(|d| d.get_temp::<Floating>(floating_id(name))) else { return false };
    // (Not in the frame it appeared: the click that opened it is not a click elsewhere.)
    if f.seen != frame || f.since == frame || f.popup || f.popup_before || egui::Popup::is_any_open(ctx) {
        return false;
    }
    ctx.input(|i| i.pointer.any_click().then(|| i.pointer.interact_pos()).flatten())
        .is_some_and(|at| !f.rect.contains(at) && !also.is_some_and(|r| r.contains(at)))
}

/// The undo history: a row per state, the current one marked and those that were taken back faded.
/// Returns the row that was clicked.
pub(crate) fn history_window(ctx: &egui::Context, open: &mut bool, names: &[String], current: usize) -> Option<usize> {
    if !*open {
        return None;
    }
    let mut clicked = None;
    let shown = egui::Window::new("Undo history").open(open).collapsible(false).default_width(260.0).default_pos([320.0, 48.0]).show(ctx, |ui| {
        // Where the list was last time, to bring the current row into view only when it moves.
        let key = egui::Id::unique("undo history row");
        let moved = ui.data(|d| d.get_temp::<(usize, usize)>(key)) != Some((current, names.len()));
        ui.data_mut(|d| d.insert_temp(key, (current, names.len())));
        egui::ScrollArea::vertical().max_height(320.0).auto_shrink([false, true]).show(ui, |ui| {
            for (i, name) in names.iter().enumerate() {
                let text = egui::RichText::new(name);
                let row = ui.add(
                    egui::Button::selectable(i == current, if i > current { text.weak() } else { text })
                        .truncate()
                        .min_size(egui::vec2(ui.available_width(), 0.0)),
                );
                if i == current && moved {
                    row.scroll_to_me(None);
                }
                if row.clicked() {
                    clicked = Some(i);
                }
            }
        });
        if names.len() == 1 {
            ui.weak("Nothing to undo yet.");
        }
        ui.separator();
        ui.weak("Covers datasets, groups and modifiers. Opening or closing data starts it over.");
    });
    if let Some(w) = shown {
        note_window(ctx, "history", w.response.rect);
    }
    clicked
}

/// A shortcut with the system's command key.
pub(crate) fn command_key(key: &str) -> String {
    format!("{}+{key}", if cfg!(target_os = "macos") { "Cmd" } else { "Ctrl" })
}

/// All the shortcuts, by what they are for: (heading, rows of (keys or mouse, what they do)).
pub(crate) fn shortcut_table() -> Vec<(&'static str, Vec<(String, &'static str)>)> {
    let row = |keys: &str, what: &'static str| (keys.to_string(), what);
    vec![
        (
            "Mouse in the view",
            vec![
                row("Drag", "Orbit"),
                row("Right or middle drag, Shift+drag", "Pan"),
                row("Scroll, pinch", "Zoom"),
                row("Shift+scroll", "Pan"),
                row("Click", "Select; on the selected dataset, pick a particle, cell or triangle"),
                row("Double click", "Fit everything in view"),
            ],
        ),
        (
            "View",
            vec![
                row(".", "Zoom to the picked particle or cell, else to the selection"),
                row("1, 2, 3", "View along Z, Y or X; again for the other side"),
                row("5", "Perspective or orthographic"),
                row("Space", "Play or pause"),
                row("Left, Right", "Previous or next frame"),
                row("Shift+Left, Shift+Right", "First or last frame"),
            ],
        ),
        (
            "Editing",
            vec![
                row("Up, Down", "Select the previous or next row of the list"),
                (command_key("Shift+P"), "Command palette: search every action and run it"),
                row("A", "Add data, a plot over time, a 3D view, a ruler or a protractor"),
                row("R", "Reload: changed files, new frames and new files in opened folders"),
                row("M", "Add a modifier"),
                row("H", "Hide or show the selection"),
                row("X, Delete", "Remove the selection"),
                (command_key("C"), "Copy the selected modifier"),
                (command_key("V"), "Paste it on the selected dataset or group"),
                (command_key("Z"), "Undo"),
                (format!("{}, {}", command_key("Shift+Z"), command_key("Y")), "Redo"),
            ],
        ),
        (
            "General",
            vec![
                (command_key("S"), "Save the session"),
                row("Esc", "Close the last window or menu, then let go of the picked particle"),
                row("?, F1", "This overview"),
            ],
        ),
    ]
}

/// The window with all the shortcuts.
pub(crate) fn shortcuts_window(ctx: &egui::Context, open: &mut bool) {
    if !*open {
        return;
    }
    // As tall as the list needs, scrolling only in a window too small for it.
    let room = (ctx.content_rect().height() - 80.0).max(120.0);
    let shown = egui::Window::new("Shortcuts")
        .open(open)
        .collapsible(false)
        .resizable(false)
        .default_height(room)
        .pivot(egui::Align2::CENTER_CENTER)
        .default_pos(ctx.content_rect().center())
        .show(ctx, |ui| {
            egui::ScrollArea::vertical().max_height(room).show(ui, |ui| {
                for (heading, rows) in shortcut_table() {
                    ui.strong(heading);
                    egui::Grid::new(heading).num_columns(2).striped(true).min_col_width(210.0).show(ui, |ui| {
                        for (keys, what) in rows {
                            ui.monospace(keys);
                            ui.label(what);
                            ui.end_row();
                        }
                    });
                    ui.add_space(6.0);
                }
            });
        });
    if let Some(w) = shown {
        note_window(ctx, "keys", w.response.rect);
    }
}

/// The settings of the text written into renders.
pub(crate) fn overlay_controls(ui: &mut egui::Ui, text: &mut overlay::Overlay, frame: Option<i64>, has_bar: bool) {
    let place = |ui: &mut egui::Ui, id: &str, at: &mut overlay::Place| {
        egui::ComboBox::from_id_salt(id).width(96.0).selected_text(at.name()).show_ui(ui, |ui| {
            for p in overlay::Place::ALL {
                ui.selectable_value(at, p, p.name());
            }
        });
    };
    egui::Grid::new("overlay-items").num_columns(2).show(ui, |ui| {
        ui.add_enabled_ui(frame.is_some(), |ui| ui.checkbox(&mut text.frame, "Frame number").on_disabled_hover_text("Open a numbered file sequence first"));
        place(ui, "frame-place", &mut text.frame_place);
        ui.end_row();
        ui.add_enabled_ui(frame.is_some(), |ui| ui.checkbox(&mut text.time, "Time").on_disabled_hover_text("Open a numbered file sequence first"));
        place(ui, "time-place", &mut text.time_place);
        ui.end_row();
    });
    ui.checkbox(&mut text.colorbar, "Color bar")
        .on_hover_text("The color bar of the selected dataset, placed and sized as in the view: drag it to move it, drag its lower right corner to resize it");
    if text.colorbar && !has_bar {
        ui.weak("The selected dataset has no color bar: color it by an attribute.");
    }
    if text.time {
        ui.horizontal(|ui| {
            ui.label("t =");
            ui.add(egui::DragValue::new(&mut text.time_start).speed(0.01).max_decimals(9)).on_hover_text("The time at frame number 0");
            ui.label("+ frame ×");
            ui.add(egui::DragValue::new(&mut text.time_step).speed(0.0001).max_decimals(9)).on_hover_text("The time from one frame number to the next");
            ui.add(egui::TextEdit::singleline(&mut text.time_unit).desired_width(32.0)).on_hover_text("Unit");
        });
        if let Some(f) = frame {
            ui.weak(format!("Frame {f}: {}", text.time_text(f)));
        }
    }
    ui.label("Labels");
    let mut remove = None;
    for (i, label) in text.labels.iter_mut().enumerate() {
        ui.horizontal(|ui| {
            ui.add(egui::TextEdit::singleline(&mut label.text).desired_width(150.0).hint_text("text"));
            place(ui, &format!("label-place-{i}"), &mut label.place);
            if crate::ui::x_button(ui, crate::ui::XKind::Delete).on_hover_text("Remove this label").clicked() {
                remove = Some(i);
            }
        });
    }
    if let Some(i) = remove {
        text.labels.remove(i);
    }
    if ui.button("+ Label").clicked() {
        text.labels.push(overlay::Label { text: String::new(), place: overlay::Place::BottomLeft });
    }
    ui.horizontal(|ui| {
        ui.add(egui::Slider::new(&mut text.size, 1.0..=12.0).text("size").suffix(" %"))
            .on_hover_text("Height of the letters, as a share of the picture's height (the color bar's size is set by dragging its corner)");
        ui.color_edit_button_srgb(&mut text.color).on_hover_text("Color of the letters");
    });
}

/// The background settings window: a flat colour, or a gradient from a top to a bottom colour.
/// (A window rather than a menu: a colour picker opened from inside a menu closes the menu again.)
/// Returns where the top colour button is, for tests.
pub(crate) fn background_window(ctx: &egui::Context, open: &mut bool, gradient: &mut bool, bg: &mut [[f32; 3]; 2]) -> Option<egui::Rect> {
    if !*open {
        return None;
    }
    let mut picker = None;
    let shown = egui::Window::new("Background").open(open).collapsible(false).resizable(false).show(ctx, |ui| {
        let (mut top, mut bottom) = (bg[0], bg[1]);
        if ui.checkbox(gradient, "Gradient").changed() {
            // Going to a gradient starts from a darker copy of the colour, so the change shows.
            bottom = if *gradient { top.map(|c| c * 0.5) } else { top };
        }
        ui.horizontal(|ui| {
            picker = Some(ui.color_edit_button_rgb(&mut top).rect);
            ui.label(if *gradient { "Top" } else { "Color" });
        });
        if *gradient {
            ui.horizontal(|ui| {
                ui.color_edit_button_rgb(&mut bottom);
                ui.label("Bottom");
            });
        } else {
            bottom = top;
        }
        if ui.button("Reset").clicked() {
            top = kf_render::DEFAULT_BACKGROUND[0];
            bottom = kf_render::DEFAULT_BACKGROUND[1];
            *gradient = top != bottom;
        }
        *bg = [top, bottom];
    });
    if let Some(w) = shown {
        note_window(ctx, "background", w.response.rect);
    }
    picker
}

/// The inside of the welcome window: what is on offer. Returns what was chosen.
pub(crate) fn welcome_contents(ui: &mut egui::Ui, icon: &egui::TextureHandle, recent: &[PathBuf], saved: Option<&str>) -> Option<Welcome> {
    let mut action = None;
    ui.horizontal(|ui| {
        ui.add(egui::Image::new(icon).fit_to_exact_size(egui::vec2(52.0, 52.0)));
        ui.vertical(|ui| {
            ui.heading("Kingfisher");
            ui.weak("Meshes, point clouds and numbered sequences");
        });
    });
    ui.add_space(6.0);
    ui.columns(2, |cols| {
        cols[0].weak("Start");
        if menu_item(&mut cols[0], Icon::File, "Open")
            .on_hover_text("Open data files (.stl, .ply, .obj, .vtk, .vtu, .vtp, .vti, .vts, .vtr, .pvtu, .pvd, .msh, .su2, .csv (SU2 results), .dat (SU2 restart), .case, .foam)")
            .clicked()
        {
            action = Some(Welcome::Open);
        }
        if menu_item(&mut cols[0], Icon::Folder, "Open folder").on_hover_text("Open a folder of numbered files as a sequence").clicked() {
            action = Some(Welcome::OpenFolder);
        }
        cols[1].weak("Recent");
        if recent.is_empty() {
            cols[1].weak("Nothing opened yet");
        }
        for p in recent {
            let resp = cols[1].add_enabled(p.exists(), egui::Button::new(recent::label(p).split("  —  ").next().unwrap_or_default()).frame(false));
            if resp.on_hover_text(p.display().to_string()).on_disabled_hover_text("Not found").clicked() {
                action = Some(Welcome::Recent(p.clone()));
            }
        }
    });
    ui.separator();
    ui.horizontal(|ui| {
        let restore = ui.add_enabled(saved.is_some(), egui::Button::new("Recover last session"));
        if restore
            .on_hover_text("Reopen what was open when the program last saved by itself (every 30 s and on quit)")
            .on_disabled_hover_text("No saved session yet")
            .clicked()
        {
            action = Some(Welcome::Recover);
        }
        if let Some(when) = saved {
            ui.weak(when);
        }
    });
    ui.add_space(2.0);
    ui.weak(build_info());
    action
}

/// What was chosen in the welcome window.
pub(crate) enum Welcome {
    Open,
    OpenFolder,
    Recent(PathBuf),
    Recover,
}

/// When the program was built: "Version 0.1.0 · built 2026-12-03 14:21 UTC · commit 1a2b3c4" (a "+" after the
/// commit: with changes that were not committed).
pub(crate) fn build_info() -> String {
    let git = env!("KF_GIT");
    format!(
        "Version {} · built {}{}",
        env!("CARGO_PKG_VERSION"),
        env!("KF_BUILD_TIME"),
        if git.is_empty() { String::new() } else { format!(" · commit {git}") }
    )
}

/// How long ago something was, roughly: "just now", "5 min ago", "3 h ago", "2 days ago".
pub(crate) fn ago(secs: u64) -> String {
    match secs {
        0..=59 => "just now".into(),
        60..=3599 => format!("{} min ago", secs / 60),
        3600..=86_399 => format!("{} h ago", secs / 3600),
        _ => format!("{} days ago", secs / 86_400),
    }
}

/// What the window of the A key offers.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum AddChoice {
    Open,
    Folder,
    Recent,
    Ruler,
    Protractor,
    /// The curves over time of the selected sequence.
    Plot,
    /// The values of the data along a ruler's line.
    LinePlot,
    /// Another 3D view beside the main one.
    View,
}

impl AddChoice {
    pub(crate) fn item(self) -> PickItem {
        let (icon, label, hint) = match self {
            AddChoice::Open => (
                Icon::File,
                "Open",
                "Open data files (.stl, .ply, .obj, .vtk, .vtu, .vtp, .vti, .vts, .vtr, .pvtu, .pvd, .msh, .su2, .csv (SU2 results), .dat (SU2 restart), .case, .foam)",
            ),
            AddChoice::Folder => (Icon::Folder, "Open folder", "Open a folder of numbered files as a sequence"),
            AddChoice::Recent => (Icon::RecentFile, "Open recent", "Pick one of the files and folders opened before"),
            AddChoice::Ruler => (Icon::Ruler, "Ruler", "A line between two points you can drag, with its length"),
            AddChoice::Plot => {
                (Icon::Plot, "Plot over time", "Curves of an attribute over all frames of the selected sequence: min, mean, max or sum, or the probed particle")
            }
            AddChoice::LinePlot => (
                Icon::LinePlot,
                "Plot over line",
                "Values of the data along a ruler's line (a ruler across the data if none is selected), to compare with a reference table",
            ),
            AddChoice::View => (
                Icon::Mesh,
                "3D view",
                "Another view of the scene beside this one: drag its tab (Settings: Edit window layout) to an edge of a view to split there",
            ),
            AddChoice::Protractor => (Icon::Protractor, "Protractor", "Two lines from a corner you can drag, with the angle between them"),
        };
        PickItem { icon, label: label.into(), hint: hint.into() }
    }
}

/// The choices in the order they are listed; "Open recent" only if something was opened before, "Plot over time" only
/// when a sequence is selected, "Plot over line" only when there is data.
pub(crate) fn add_choices(has_recent: bool, can_plot: bool, has_data: bool) -> Vec<AddChoice> {
    [AddChoice::Open, AddChoice::Folder, AddChoice::Recent, AddChoice::Plot, AddChoice::LinePlot, AddChoice::View, AddChoice::Ruler, AddChoice::Protractor]
        .into_iter()
        .filter(|c| (has_recent || *c != AddChoice::Recent) && (can_plot || *c != AddChoice::Plot) && (has_data || *c != AddChoice::LinePlot))
        .collect()
}

impl App {
    /// A click somewhere else closes the floating windows. (The color bar belongs to the render window, which
    /// stays while an export runs.)
    pub(crate) fn dismiss_windows(&mut self, ctx: &egui::Context) {
        if clicked_away(ctx, "background", None) {
            self.bg_open = false;
        }
        if clicked_away(ctx, "history", None) {
            self.history_open = false;
        }
        if clicked_away(ctx, "keys", None) {
            self.keys_open = false;
        }
        if clicked_away(ctx, "modifier edit", None) {
            self.mod_edit_open = false;
        }
        if clicked_away(ctx, "color range", None) {
            self.range_open = false;
        }
        if clicked_away(ctx, "settings", Some(self.settings_button)) {
            self.settings_open = false;
        }
        if self.export.is_none() && clicked_away(ctx, "render", self.bar_rect) {
            self.shot_open = false;
        }
        if clicked_away(ctx, self.modifier_pick.title, None) {
            self.modifier_pick.open = false;
        }
        if clicked_away(ctx, self.add_pick.title, None) {
            self.add_pick.open = false;
        }
        if clicked_away(ctx, self.command_pick.title, None) {
            self.command_pick.open = false;
        }
    }

    /// Show the undo history and go where a row of it says.
    pub(crate) fn history_steps_window(&mut self, ctx: &egui::Context) {
        if !self.history_open {
            return;
        }
        let names = self.step_names();
        let current = self.history.states().1;
        if let Some(i) = history_window(ctx, &mut self.history_open, &names, current) {
            self.go_to_step(i);
        }
    }

    /// The screenshot window: size and transparency, then a file dialog and the render.
    /// The axes and scale bar for a render of `size` pixels, as large in it as they are in the view.
    fn rendered_axes(&self, size: [u32; 2]) -> crate::axes::Drawing {
        crate::axes::drawing(&self.camera, [size[0] as f32, size[1] as f32], &self.session.axes_widgets(), size[1] as f32 / self.view_height.max(1.0))
    }

    /// The color bar to draw into renders: that of the selected dataset, if one is asked for.
    fn rendered_bar(&self) -> Option<session::Colorbar> {
        self.selected.filter(|_| self.shot.text.colorbar).and_then(|id| self.session.colorbar(id))
    }

    /// Whether the selected dataset has a color bar.
    fn has_bar(&self) -> bool {
        self.selected.and_then(|id| self.session.colorbar(id)).is_some()
    }

    pub(crate) fn screenshot_window(&mut self, ctx: &egui::Context, rs: &eframe::egui_wgpu::RenderState) {
        if !self.shot_open {
            return;
        }
        let mut open = true;
        let mut save = false;
        let mut export = false;
        let mut export_video = false;
        let mut cancel_export = false;
        let vp = self.viewport.size();
        let has_bar = self.has_bar();
        let frame = self.session.timeline.current_time();
        let shown = egui::Window::new("Render").open(&mut open).collapsible(false).resizable(false).show(ctx, |ui| {
            ui.radio_value(&mut self.shot.custom, false, format!("Viewport size ({} × {})", vp[0], vp[1]));
            ui.horizontal(|ui| {
                ui.radio_value(&mut self.shot.custom, true, "Custom");
                ui.add_enabled_ui(self.shot.custom, |ui| {
                    ui.add(egui::DragValue::new(&mut self.shot.size[0]).range(1..=capture::MAX_SIDE).suffix(" px"));
                    ui.label("×");
                    ui.add(egui::DragValue::new(&mut self.shot.size[1]).range(1..=capture::MAX_SIDE).suffix(" px"));
                });
            });
            ui.checkbox(&mut self.shot.transparent, "Transparent background").on_hover_text("For PNG pictures and frames. MP4 videos cannot be transparent.");
            ui.checkbox(&mut self.shot.no_overlays, "No grid and axes").on_hover_text("Leave the grid and the axes out of the pictures and videos");
            egui::CollapsingHeader::new("Text").default_open(true).show(ui, |ui| overlay_controls(ui, &mut self.shot.text, frame, has_bar));
            if ui.button("Save as PNG").clicked() {
                save = true;
            }
            ui.separator();
            ui.horizontal(|ui| {
                ui.label("Video:");
                ui.add(egui::DragValue::new(&mut self.shot.fps).range(1..=240).suffix(" fps"));
                let mut manual = self.shot.bitrate_mbps.is_some();
                ui.checkbox(&mut manual, "Bitrate");
                if manual != self.shot.bitrate_mbps.is_some() {
                    self.shot.bitrate_mbps = manual.then_some(20.0);
                }
                if let Some(m) = &mut self.shot.bitrate_mbps {
                    ui.add(egui::DragValue::new(m).range(0.1..=500.0).speed(0.1).suffix(" Mbit/s"));
                } else {
                    ui.weak("automatic");
                }
            });
            if self.shot.transparent {
                ui.weak("MP4 has no transparency: the video gets the background. PNG frames keep it.");
            }
            if let Some(ex) = &self.export {
                let (done, total) = ex.progress();
                ui.add(egui::ProgressBar::new(done as f32 / total.max(1) as f32).text(format!("Exporting frame {done} of {total}")));
                if ui.button("Cancel").clicked() {
                    cancel_export = true;
                }
            } else {
                let frames = self.session.timeline.times.len();
                ui.add_enabled_ui(frames > 1, |ui| {
                    if ui
                        .button(format!("Export all {frames} frames as PNGs"))
                        .on_hover_text("Writes frame_NNNNN.png for every timeline frame into a folder")
                        .on_disabled_hover_text("Open a numbered file sequence first")
                        .clicked()
                    {
                        export = true;
                    }
                    if ui
                        .button(format!("Export all {frames} frames as MP4"))
                        .on_hover_text("One AV1 video of every timeline frame, at the frame rate and bitrate above (sides are rounded down to even numbers). Encoding takes about half a second per full-HD frame. Plays in VLC, browsers and recent QuickTime; some older players need an AV1 extension.")
                        .on_disabled_hover_text("Open a numbered file sequence first")
                        .clicked()
                    {
                        export_video = true;
                    }
                });
            }
        });
        if save && let Some(path) = rfd::FileDialog::new().add_filter("PNG image", &["png"]).set_file_name("kingfisher.png").save_file() {
            let size = self.shot.output_size(vp);
            self.session.renderer.axes = self.show_axes;
            self.session.renderer.overlays = !self.shot.no_overlays;
            let mut rgba = self.session.renderer.render_to_rgba(&rs.device, &rs.queue, &self.camera, size, self.shot.transparent);
            self.session.renderer.overlays = true;
            overlay::burn_drawing(&mut rgba, size, &self.rendered_axes(size));
            if let Some(cb) = self.rendered_bar() {
                burn_bar(&mut rgba, size, &self.shot.text, &cb, self.colorbar_at, self.colorbar_size);
            }
            overlay::burn(&mut rgba, size, &self.shot.text, &self.shot.text.lines(frame));
            self.session.status = match capture::write_png(&path, size, &rgba) {
                Ok(()) => format!("Saved {} ({} × {})", path.display(), size[0], size[1]),
                Err(e) => format!("Could not save the screenshot: {e}"),
            };
        }
        if export && let Some(dir) = rfd::FileDialog::new().set_title("Folder for the frames").pick_folder() {
            let size = self.shot.output_size(vp);
            self.export = Some(capture::Export::start(dir, &self.session.timeline, size, self.shot.transparent));
        }
        if export_video && let Some(path) = rfd::FileDialog::new().add_filter("MP4 video", &["mp4"]).set_file_name("kingfisher.mp4").save_file() {
            let size = video::even(self.shot.output_size(vp));
            match capture::Export::start_mp4(&path, &self.session.timeline, size, self.shot.fps, self.shot.bitrate_mbps) {
                Ok(ex) => self.export = Some(ex),
                Err(e) => self.session.status = format!("Could not start the video: {e}"),
            }
        }
        if cancel_export && let Some(ex) = self.export.take() {
            ex.finish(&mut self.session.timeline);
            self.session.status = "Export cancelled".into();
        }
        if let Some(w) = shown {
            note_window(ctx, "render", w.response.rect);
        }
        if !open {
            self.shot_open = false;
        }
    }

    /// The window of the M key: pick a modifier to put on the selected dataset or group, or on the selected modifier.
    /// It opens at the mouse, with the search field ready: typing narrows the list, Enter takes the first.
    pub(crate) fn add_modifier_window(&mut self, ctx: &egui::Context) {
        if !self.modifier_pick.open {
            return;
        }
        // What the new modifier would go to. (A selected group comes before a modifier left over from elsewhere.)
        let (owner, selected_mod) = self.modifier_target();
        let name = owner.and_then(|o| match o {
            ModOwner::Dataset(ds) => self.session.datasets.iter().find(|d| d.id == ds).map(|d| shown_name(d).to_string()),
            ModOwner::Group(g) => self.session.groups.iter().find(|x| x.id == g).map(|x| x.name.clone()),
        });
        let modifier = selected_mod.and_then(|(owner, m)| self.session.modifiers_of(owner).and_then(|ms| ms.iter().find(|x| x.id == m)).map(|x| x.kind.name()));
        // Only what can do something with the data it would be added to (for a group: with any of it).
        let mut offered: Vec<NewModifier> = MODIFIERS.iter().copied().filter(|w| owner.is_none_or(|o| self.session.offers(o, *w))).collect();
        offered.sort_by_key(|w| modifier_text(*w).0);
        let items: Vec<PickItem> = offered
            .iter()
            .map(|w| {
                let (label, hint) = modifier_text(*w);
                PickItem { icon: modifier_icon(*w), label: label.into(), hint: hint.into() }
            })
            .collect();
        let (header, blocked) = match &name {
            None => (String::new(), Some(("Nothing is selected.", "Click a dataset or group in the list, or a dataset in the viewport, then press M."))),
            Some(n) => (
                match modifier {
                    Some(m) => format!("Works on {m} of {n}"),
                    None => format!("Added to {n}"),
                },
                None,
            ),
        };
        let pick = self.modifier_pick.show(ctx, &header, blocked, &items);
        if let (Some(i), Some(owner)) = (pick, owner) {
            let mut sel = selected_mod;
            if add_to_selection(&mut self.session, owner, &mut sel, offered[i]) {
                // As from the list: the new modifier is what is selected.
                (self.selected_mod, self.session.selected_group) = (sel, None);
                self.modifier_pick.open = false;
            } else {
                self.session.status = "The data has not loaded yet".into();
            }
        }
    }

    /// The window shown at the start: open something, or get back to where the last session ended.
    /// It goes away with a click anywhere else, with Esc, or once something is open.
    pub(crate) fn welcome_window(&mut self, ctx: &egui::Context) {
        if !self.welcome {
            return;
        }
        if !self.session.datasets.is_empty() {
            self.welcome = false;
            return;
        }
        let icon = self
            .welcome_icon
            .get_or_insert_with(|| {
                let icon = app_icon();
                ctx.load_texture(
                    "welcome-icon",
                    egui::ColorImage::from_rgba_unmultiplied([icon.width as usize, icon.height as usize], &icon.rgba),
                    egui::TextureOptions::LINEAR,
                )
            })
            .clone();
        ctx.layer_painter(egui::LayerId::new(egui::Order::Middle, egui::Id::NULL.with("welcome-dim"))).rect_filled(
            ctx.content_rect(),
            0.0,
            egui::Color32::from_black_alpha(120),
        );
        let saved = persist::session_path()
            .and_then(|p| std::fs::metadata(p).ok())
            .map(|m| m.modified().ok().and_then(|t| t.elapsed().ok()).map_or_else(|| "saved".to_string(), |d| format!("saved {}", ago(d.as_secs()))));
        let recent: Vec<PathBuf> = self.recent.iter().take(5).cloned().collect();
        let mut action = None;
        let shown = egui::Window::new("Welcome")
            .id(egui::Id::NULL.with("welcome"))
            .title_bar(false)
            .collapsible(false)
            .resizable(false)
            .order(egui::Order::Foreground)
            .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, -30.0))
            .default_width(460.0)
            .show(ctx, |ui| {
                action = welcome_contents(ui, &icon, &recent, saved.as_deref());
            });
        // A click anywhere but on the window closes it.
        if let Some(shown) = shown
            && ctx.input(|i| i.pointer.primary_pressed())
            && let Some(at) = ctx.input(|i| i.pointer.latest_pos())
            && !shown.response.rect.contains(at)
        {
            self.welcome = false;
        }
        if let Some(action) = action {
            self.welcome = false;
            match action {
                Welcome::Open => {
                    if let Some(paths) = rfd::FileDialog::new()
                        .add_filter(
                            "Geometry",
                            &[
                                "stl", "ply", "vtk", "vtu", "vtp", "vti", "vts", "vtr", "pvtu", "pvtp", "pvti", "pvts", "pvtr", "pvd", "obj", "msh", "su2",
                                "csv", "dat", "case", "foam",
                            ],
                        )
                        .pick_files()
                    {
                        self.open_paths(ctx, paths);
                    }
                }
                Welcome::OpenFolder => {
                    if let Some(dir) = rfd::FileDialog::new().pick_folder() {
                        self.open_paths(ctx, vec![dir]);
                    }
                }
                Welcome::Recent(p) => self.open_paths(ctx, vec![p]),
                Welcome::Recover => self.restore_session(ctx),
            }
        }
    }

    /// The window of the A key: open data, or put something new into the view.
    pub(crate) fn add_window(&mut self, ctx: &egui::Context) {
        if !self.add_pick.open {
            self.add_recent = false;
            return;
        }
        let recent: Vec<PathBuf> = self.recent.iter().filter(|p| p.exists()).take(8).cloned().collect();
        // "Open recent" is one choice; taking it lists the files and folders opened before in the same window.
        let plottable = self.selected.filter(|id| self.session.datasets.iter().any(|d| d.id == *id && d.is_animated() && d.object.is_some()));
        let choices = add_choices(!recent.is_empty(), plottable.is_some(), !self.session.datasets.is_empty());
        let items: Vec<PickItem> = if self.add_recent {
            recent
                .iter()
                .map(|p| PickItem { icon: if p.is_dir() { Icon::Folder } else { Icon::File }, label: recent::label(p), hint: p.display().to_string() })
                .collect()
        } else {
            choices.iter().map(|c| c.item()).collect()
        };
        let header = if self.add_recent { "Open recent" } else { "Add to the view" };
        let Some(i) = self.add_pick.show(ctx, header, None, &items) else { return };
        if self.add_recent {
            self.add_pick.open = false;
            self.add_recent = false;
            self.open_paths(ctx, vec![recent[i].clone()]);
            return;
        }
        let choice = choices[i];
        if choice == AddChoice::Recent {
            // Stay open, with the list of recent files in place of the choices and the search field emptied.
            self.add_recent = true;
            self.add_pick.query.clear();
            self.add_pick.refocus = true;
            return;
        }
        self.add_pick.open = false;
        match choice {
            AddChoice::Open => {
                if let Some(paths) = rfd::FileDialog::new().add_filter("Geometry", GEOMETRY_FILES).pick_files() {
                    self.open_paths(ctx, paths);
                }
            }
            AddChoice::Folder => {
                if let Some(dir) = rfd::FileDialog::new().pick_folder() {
                    self.open_paths(ctx, vec![dir]);
                }
            }
            AddChoice::Recent => {}
            AddChoice::View => self.add_view = true,
            AddChoice::Plot => {
                if let Some(id) = plottable {
                    self.session.open_plot(id, self.session.probes_particle(id));
                    // (A panel the user hid is wanted back now.)
                    self.layout.hidden[1] = false;
                }
            }
            AddChoice::LinePlot => self.open_line_plot(),
            AddChoice::Ruler => self.add_measure(false),
            AddChoice::Protractor => self.add_measure(true),
        }
    }

    /// A ruler or protractor in the middle of the view, selected.
    pub(crate) fn add_measure(&mut self, protractor: bool) {
        let right = self.camera.right().try_normalize().unwrap_or(Vec3::X);
        let up = right.cross(self.camera.target - self.camera.eye()).try_normalize().unwrap_or(Vec3::Z);
        let (middle, half) = (self.camera.target, right * self.camera.distance * 0.2);
        let id = if !protractor {
            // Across the middle of the view, a fifth of the way out to either side.
            self.session.add_ruler(middle - half, middle + half)
        } else {
            // Facing the view around its middle, opened by 45 degrees.
            let corner = middle - half;
            let arm = self.camera.distance * 0.35;
            self.session.add_protractor(corner, corner + right * arm, corner + (right + up).normalize() * arm)
        };
        self.selected_ruler = Some(id);
        self.selected = None;
        self.selected_mod = None;
    }

    /// One step of a running export: render the frame now on screen, then ask for the next.
    pub(crate) fn export_step(&mut self, ctx: &egui::Context, rs: &eframe::egui_wgpu::RenderState) {
        // (The export has put the timeline on the frame it writes next.)
        let lines = self.shot.text.lines(self.session.timeline.current_time());
        let axes = self.export.as_ref().map(|ex| self.rendered_axes(ex.size)).unwrap_or_default();
        let (bar, bar_at, bar_size) = (self.rendered_bar(), self.colorbar_at, self.colorbar_size);
        let Some(ex) = &mut self.export else { return };
        self.session.renderer.axes = self.show_axes;
        self.session.renderer.overlays = !self.shot.no_overlays;
        let (renderer, camera, size, transparent) = (&self.session.renderer, &self.camera, ex.size, ex.transparent);
        let text = &self.shot.text;
        let r = ex.after(&mut self.session.timeline, || {
            let mut rgba = renderer.render_to_rgba(&rs.device, &rs.queue, camera, size, transparent);
            overlay::burn_drawing(&mut rgba, size, &axes);
            if let Some(cb) = &bar {
                burn_bar(&mut rgba, size, text, cb, bar_at, bar_size);
            }
            overlay::burn(&mut rgba, size, text, &lines);
            rgba
        });
        self.session.renderer.overlays = true;
        match r {
            Ok(false) => {}
            Ok(true) => {
                self.session.status = format!("Exported {} frames{}", ex.progress().1, ex.target());
                self.export = None;
            }
            Err(e) => {
                ex.finish(&mut self.session.timeline);
                self.session.status = format!("Export stopped: {e}");
                self.export = None;
            }
        }
        ctx.request_repaint();
    }
}
