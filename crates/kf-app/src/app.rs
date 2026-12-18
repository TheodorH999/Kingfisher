//! The application: its state, the camera and what happens every frame.
use super::*;

mod commands;
mod extra_views;
mod files;
mod input;
mod layout;
mod line_window;
mod modifier_commands;
mod view;
#[cfg(test)]
pub(crate) use view::picks_inside;
mod windows;
pub(crate) use commands::GEOMETRY_FILES;
pub(crate) use layout::{Pane, default_tree};
pub(crate) use windows::*;

/// What undo and redo work on: the session's editable state and which plots over a line are open.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct AppEdit {
    pub session: session::EditState,
    /// The numbers of the open plots over a line, in order. (What a closed plot had is kept by the app, so that undo
    /// brings it back exactly; changing its settings is not a step.)
    pub plots: Vec<u32>,
}

pub(crate) struct App {
    /// The Layout menu asked for another view (made when the render state is at hand).
    pub(crate) add_view: bool,
    /// A view the Layout menu asked to close.
    pub(crate) close_view: Option<u32>,
    /// Resetting the settings asked to close the extra views and lay the window out as at the start.
    pub(crate) reset_views: bool,
    /// The layout of a session that was opened, put in place at the next frame (which has the render state).
    pub(crate) pending_layout: Option<persist::Layout>,
    pub(crate) extra_views: Vec<extra_views::ExtraView>,
    /// How the views are laid out in the middle of the window.
    pub(crate) views: egui_tiles::Tree<Pane>,
    pub(crate) view_count: u32,
    /// The number of the view being drawn (1 is the main one), and of the one in which something was last picked: the
    /// window about it is shown there only.
    pub(crate) current_view: u32,
    pub(crate) probe_view: u32,
    /// Whether the tabs of the tiles show, to drag them by (they show anyway for tiles that hold several).
    pub(crate) edit_layout: bool,
    /// What the Layout menu changes besides the tiles: the panels that are hidden.
    pub(crate) layout: persist::Layout,
    /// The settings as last written, to write them again only when they change.
    pub(crate) last_settings: Option<persist::Settings>,
    /// What a data file is not believed beyond (from the machine's memory, or as the user set it).
    pub(crate) file_limits: persist::SavedLimits,
    pub(crate) viewport: Viewport,
    pub(crate) texture_id: egui::TextureId,
    pub(crate) session: Session,
    pub(crate) camera: Camera,
    /// Running "focus on this dataset" glide, if any.
    pub(crate) anim: Option<CameraAnimation>,
    /// A running quick turn to an axis view (clicked on the navigation ball).
    pub(crate) turn: Option<ViewTurn>,
    pub(crate) selected: Option<u64>,
    /// The modifier whose properties are shown: (dataset id, modifier id).
    pub(crate) selected_mod: Option<(ModOwner, u64)>,
    /// World axes (X, Y, Z) drawn in the viewport.
    pub(crate) show_axes: [bool; 3],
    /// The ruler of orthographic views.
    pub(crate) show_ruler: bool,
    /// The windows that are open, the one opened last at the end (0 background, 1 screenshot): Esc closes it.
    pub(crate) window_stack: Vec<u8>,
    /// The welcome window shown when the program starts, and its picture.
    pub(crate) welcome: bool,
    pub(crate) welcome_icon: Option<egui::TextureHandle>,
    /// The window that adds a modifier to the selection (key M), and the one that adds other things (key A).
    pub(crate) modifier_pick: PickWindow,
    /// The command palette (Cmd+Shift+P).
    pub(crate) command_pick: PickWindow,
    /// The commands of the palette used in this session, the latest first.
    pub(crate) recent_commands: Vec<commands::Command>,
    pub(crate) add_pick: PickWindow,
    /// The A window lists the recent files (after "Open recent" was chosen).
    pub(crate) add_recent: bool,
    /// The ruler selected in the list (it then shows its properties instead of a dataset's).
    pub(crate) selected_ruler: Option<u64>,
    /// Rows selected besides the selected one (Cmd/Ctrl- or Shift-click in the list): datasets and rulers. They are
    /// dropped when the selected row changes by anything but a click that adds to them (`marked_for`).
    pub(crate) marked: Vec<ListRow>,
    pub(crate) marked_for: Option<ListRow>,
    /// The end of the range that Shift with the arrow keys moves (the selected row is the other end).
    pub(crate) range_end: Option<ListRow>,
    /// A handle of a transform being dragged: whose, which, and where the pointer was last.
    pub(crate) gizmo_drag: Option<(ModOwner, u64, transform_gizmo::Handle, egui::Pos2)>,
    /// When the session was last written, and what was written (to skip writes that change nothing).
    pub(crate) last_save: std::time::Instant,
    pub(crate) last_saved: Option<persist::SavedSession>,
    /// Camera of a restored session, used instead of fitting once its data shows up.
    pub(crate) restore_camera: Option<Camera>,
    /// Corner readout of frame time and GPU memory.
    pub(crate) show_stats: bool,
    /// Draw the orange line around the selected dataset.
    pub(crate) show_outline: bool,
    /// Where the colour bar's middle is, as a fraction of the viewport (it starts at the bottom, in the middle).
    pub(crate) colorbar_at: egui::Vec2,
    /// Its length and thickness, see [`COLORBAR_SIZE`].
    pub(crate) colorbar_size: egui::Vec2,
    /// Height of the 3D view in points, so that renders can draw the axes in proportion.
    pub(crate) view_height: f32,
    /// Where the color bar is on screen, if there is one.
    pub(crate) bar_rect: Option<egui::Rect>,
    /// The screenshot window: whether it is open, and its settings.
    pub(crate) shot_open: bool,
    /// The background window: whether it is open, and whether it is set to a gradient.
    pub(crate) bg_open: bool,
    pub(crate) bg_gradient: bool,
    /// Watches the process's memory use and holds back loading when it gets too high.
    pub(crate) memory: memory::Monitor,
    /// Undo and redo over the editable state of the session.
    pub(crate) history: history::History<AppEdit>,
    /// The datasets the history was recording; when they change the history starts over.
    pub(crate) history_shape: Vec<(u64, bool)>,
    /// The window listing the steps of the history.
    pub(crate) history_open: bool,
    /// The overview of the shortcuts.
    pub(crate) keys_open: bool,
    /// The rows of the list as last drawn, for the arrow keys.
    pub(crate) list_order: Vec<ListRow>,
    /// The session file last saved or opened by name (not the automatic one).
    pub(crate) session_file: Option<PathBuf>,
    /// Recently opened files and folders, newest first.
    pub(crate) recent: Vec<PathBuf>,
    /// A colormap file the user picked, to be loaded once the GPU queue is at hand.
    pub(crate) cmap_file: Option<PathBuf>,
    /// The window that makes a colormap.
    pub(crate) cmap_maker: crate::cmap_maker::Maker,
    /// The settings window.
    pub(crate) settings_open: bool,
    /// The window for the minimum and maximum of the color range.
    pub(crate) range_open: bool,
    /// The plots over a line, each in a tile of its own (by the number of its pane), and the last number given.
    pub(crate) line_plots: Vec<(u32, crate::line_plot::LinePlot)>,
    pub(crate) line_count: u32,
    /// The plot to bring to the front when the tiles are next drawn.
    pub(crate) line_focus: Option<u32>,
    /// Plots whose close button was pressed.
    pub(crate) line_close: Vec<u32>,
    /// The plots that were closed (or lost their ruler), as they were, for undo to bring back.
    pub(crate) line_graveyard: Vec<(u32, crate::line_plot::LinePlot)>,
    /// The window for a clip's offset or a threshold's range, and which of them.
    pub(crate) mod_edit_open: bool,
    pub(crate) mod_edit: commands::ModEdit,
    /// Where the Settings button is, so that a click on it is not a click away from the window.
    pub(crate) settings_button: egui::Rect,
    pub(crate) shot: capture::ShotSettings,
    /// A running image-sequence export.
    pub(crate) export: Option<capture::Export>,
    /// Smoothed CPU time of one UI + render pass, in milliseconds.
    pub(crate) frame_ms: f32,
}

/// Which world axes are drawn, and where the color bar sits (0..1 over the viewport), in a fresh program.
const DEFAULT_SHOW_AXES: [bool; 3] = [true, true, false];
const DEFAULT_COLORBAR_AT: egui::Vec2 = egui::vec2(0.5, 1.0);

/// How often the session is written to disk.
pub(crate) const AUTOSAVE: std::time::Duration = std::time::Duration::from_secs(30);

impl eframe::App for App {
    fn on_exit(&mut self) {
        self.save_settings();
        self.save_session();
    }

    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        let Some(rs) = frame.wgpu_render_state().cloned() else { return };
        let frame_start = std::time::Instant::now();

        self.take_dropped_files(&ctx);
        self.keyboard(&ctx, &rs);

        let dt = ctx.input(|i| i.stable_dt);
        self.advance_camera(&ctx, dt);
        self.guard_memory();
        if let Some(ex) = &self.export {
            ex.before(&mut self.session.timeline);
        }
        self.session.update(&ctx, &rs.device, &rs.queue, dt);
        self.export_step(&ctx, &rs);
        self.record_edits(&ctx);
        self.fit_new_data();

        if self.last_save.elapsed() >= AUTOSAVE {
            self.save_settings();
            self.save_session();
        }
        ctx.request_repaint_after(AUTOSAVE);

        self.menu_bar(ui, &ctx);
        background_window(&ctx, &mut self.bg_open, &mut self.bg_gradient, &mut self.session.renderer.background);
        self.screenshot_window(&ctx, &rs);
        self.history_steps_window(&ctx);
        shortcuts_window(&ctx, &mut self.keys_open);
        self.add_modifier_window(&ctx);
        self.add_window(&ctx);
        self.command_window(&ctx, &rs);
        self.range_window(&ctx);
        self.modifier_edit_window(&ctx);
        self.welcome_window(&ctx);
        self.colormap_maker_window(&ctx, &rs);
        self.delete_asked_colormap(&ctx);
        self.export_asked_colormap(&ctx);
        self.adapt_asked_colormap(&ctx);
        self.settings_window(&ctx);
        self.load_picked_colormap(&rs);
        egui::Panel::bottom("status").show(ui, |ui| {
            ui.label(&self.session.status);
        });
        if let Some(saved) = self.pending_layout.take() {
            // A session came with its layout: the views are the ones it had.
            for n in self.extra_views.iter().map(|v| v.number()).collect::<Vec<_>>() {
                self.forget_view(&rs, n);
            }
            self.reset_layout();
            self.layout.hidden = saved.hidden;
            self.restore_layout(&rs, saved);
        }
        egui::CentralPanel::default().show(ui, |ui| self.tiles_ui(ui, &rs));
        if std::mem::take(&mut self.reset_views) {
            for n in self.extra_views.iter().map(|v| v.number()).collect::<Vec<_>>() {
                self.forget_view(&rs, n);
            }
            self.reset_layout();
        }
        if let Some(n) = self.close_view.take() {
            if let Some(tile) = self.views.tiles.find_pane(&Pane::View(n)) {
                self.views.remove_recursively(tile);
            }
            self.forget_view(&rs, n);
        }
        if std::mem::take(&mut self.add_view) {
            self.add_view(&rs);
        }
        self.dismiss_windows(&ctx);
        let ms = frame_start.elapsed().as_secs_f32() * 1000.0;
        self.frame_ms = if self.frame_ms == 0.0 { ms } else { self.frame_ms * 0.9 + ms * 0.1 };
    }
}

impl App {
    pub(crate) fn new(cc: &eframe::CreationContext<'_>) -> Option<Self> {
        // Lists stop at their ends instead of rubber-banding past them.
        cc.egui_ctx.all_styles_mut(|style| style.spacing.scroll.kinetic.rubber_band = false);
        let rs = cc.wgpu_render_state.as_ref()?;
        let viewport = Viewport::new(&rs.device, [800, 600]);
        let texture_id = rs.renderer.write().register_native_texture(&rs.device, viewport.color_view(), eframe::wgpu::FilterMode::Linear);
        let saved = persist::load_settings();
        let hidden_colormaps = saved.hidden_colormaps;
        let saved_layout = saved.layout;
        let file_limits = saved.limits;
        let mut app = Self {
            add_view: false,
            close_view: None,
            reset_views: false,
            pending_layout: None,
            extra_views: vec![],
            views: default_tree(),
            view_count: 0,
            current_view: 1,
            probe_view: 1,
            edit_layout: false,
            layout: persist::Layout { hidden: saved_layout.hidden, ..Default::default() },
            last_settings: None,
            file_limits,
            viewport,
            texture_id,
            session: Session::new(&rs.device, &rs.queue),
            camera: Camera::default(),
            anim: None,
            turn: None,
            selected: None,
            selected_mod: None,
            show_axes: DEFAULT_SHOW_AXES,
            last_save: std::time::Instant::now(),
            last_saved: None,
            restore_camera: None,
            show_stats: false,
            show_outline: true,
            colorbar_at: DEFAULT_COLORBAR_AT,
            colorbar_size: COLORBAR_SIZE,
            view_height: 600.0,
            bar_rect: None,
            show_ruler: true,
            window_stack: vec![],
            modifier_pick: PickWindow::new("Add modifier"),
            command_pick: PickWindow::new("Commands"),
            recent_commands: Vec::new(),
            add_pick: PickWindow::new("Add"),
            add_recent: false,
            selected_ruler: None,
            marked: vec![],
            marked_for: None,
            range_end: None,
            welcome: false,
            welcome_icon: None,
            gizmo_drag: None,
            shot_open: false,
            bg_open: false,
            bg_gradient: false,
            memory: memory::Monitor::start(),
            history: history::History::new(100),
            history_shape: vec![],
            history_open: false,
            keys_open: false,
            list_order: vec![],
            session_file: None,
            recent: recent::path().map(|p| recent::load(&p)).unwrap_or_default(),
            cmap_file: None,
            cmap_maker: Default::default(),
            settings_open: false,
            range_open: false,
            line_plots: vec![],
            line_count: 0,
            line_focus: None,
            line_close: vec![],
            line_graveyard: vec![],
            mod_edit_open: false,
            mod_edit: commands::ModEdit::default(),
            settings_button: egui::Rect::NOTHING,
            shot: Default::default(),
            export: None,
            frame_ms: 0.0,
        };
        let args: Vec<PathBuf> = std::env::args().skip(1).map(PathBuf::from).collect();
        if !args.is_empty() {
            app.open_paths(&cc.egui_ctx, args);
        } else {
            app.welcome = true;
        }
        app.session.hidden_colormaps = hidden_colormaps;
        app.apply_file_limits();
        app.restore_layout(rs, saved_layout);
        Some(app)
    }

    /// Everything in view; with nothing loaded, back to looking at the origin.
    pub(crate) fn go_home(&mut self) {
        let b = self.session.renderer.scene_bounds();
        self.focus_camera(&if b.is_empty() { Bounds { min: Vec3::splat(-1.0), max: Vec3::splat(1.0) } } else { b });
    }

    /// A pole of the navigation ball was clicked: turn to look from its side, and from the opposite side
    /// if that is where the camera already is (like Blender). The view becomes orthographic at once.
    pub(crate) fn look_from(&mut self, dir: Vec3) {
        let here = match &self.turn {
            Some(t) => t.direction(),
            None => (self.camera.eye() - self.camera.target).normalize_or(Vec3::X),
        };
        let dir = if here.dot(dir) > 0.999 { -dir } else { dir };
        self.anim = None;
        if !self.camera.ortho {
            self.camera.ortho = true;
            self.camera.auto_ortho = true;
        }
        self.turn = Some(ViewTurn::new(&self.camera, dir));
    }

    /// Center the camera on `b` and zoom so all of it is visible in the current viewport.
    pub(crate) fn fit_camera(&mut self, b: &Bounds) {
        let [w, h] = self.viewport.size();
        self.anim = None;
        self.turn = None;
        self.camera.fit_aspect(b, w as f32 / h as f32);
    }

    /// Like `fit_camera`, but glides there over `FOCUS_SECONDS` instead of snapping.
    pub(crate) fn focus_camera(&mut self, b: &Bounds) {
        if b.is_empty() {
            return;
        }
        let [w, h] = self.viewport.size();
        let mut goal = self.camera.clone();
        goal.fit_aspect(b, w as f32 / h as f32);
        self.anim = Some(CameraAnimation::new(&self.camera, goal.target, goal.distance));
    }

    pub(crate) fn timeline_panel(&mut self, ui: &mut egui::Ui) {
        let loading = self.session.loading_count();
        let cached = self.session.cached_bytes() as u64;
        let tl = &mut self.session.timeline;
        if tl.times.len() < 2 {
            return;
        }
        let n = tl.times.len();
        let narrow = ui.available_width() < 560.0;
        let mut transport = |ui: &mut egui::Ui| {
            if transport_button(ui, Transport::First).on_hover_text("First frame (Shift+Left)").clicked() {
                tl.go_first();
            }
            if transport_button(ui, Transport::Previous).on_hover_text("Previous frame (Left)").clicked() {
                tl.step(-1);
            }
            if transport_button(ui, if tl.playing { Transport::Pause } else { Transport::Play }).on_hover_text("Play / pause (Space)").clicked() {
                tl.playing = !tl.playing;
            }
            if transport_button(ui, Transport::Next).on_hover_text("Next (Right)").clicked() {
                tl.step(1);
            }
            if transport_button(ui, Transport::Last).on_hover_text("Last frame (Shift+Right)").clicked() {
                tl.go_last();
            }
            // The slider takes what the three number fields leave, so that they end at the right edge.
            let fields = 56.0 + 86.0 + 86.0 + ui.spacing().item_spacing.x * 3.0;
            ui.spacing_mut().slider_width = (ui.available_width() - fields).max(100.0);
            ui.add(egui::Slider::new(&mut tl.cur, 0..=n - 1).show_value(false));
            // Like Blender's: the frame you are on (type or drag a number), then the first and the last frame that play.
            let (first, last) = (tl.times[0], tl.times[n - 1]);
            let mut frame = tl.times[tl.cur];
            let before = frame;
            ui.add_sized([56.0, 20.0], egui::DragValue::new(&mut frame).range(first..=last).speed(0.2))
                .on_hover_text(format!("The frame shown ({} of {n}); type a number or drag", tl.cur + 1));
            if frame != before {
                tl.cur = tl.nearest(frame);
                tl.acc_reset();
            }
            let (lo, hi) = tl.range();
            let (mut start, mut end) = (tl.times[lo], tl.times[hi]);
            ui.add_sized([86.0, 20.0], egui::DragValue::new(&mut start).range(first..=last).speed(0.2).prefix("Start "))
                .on_hover_text("The first frame that plays: playing, looping and Shift+Left stay within Start and End");
            ui.add_sized([86.0, 20.0], egui::DragValue::new(&mut end).range(first..=last).speed(0.2).prefix("End "))
                .on_hover_text("The last frame that plays (Shift+Right goes there)");
            if start != tl.times[lo] {
                tl.start = Some(start).filter(|s| *s != first);
            }
            if end != tl.times[hi] {
                tl.end = Some(end).filter(|e| *e != last);
            }
        };
        if narrow {
            ui.horizontal_wrapped(&mut transport);
        } else {
            ui.horizontal(&mut transport);
        }
        ui.horizontal(|ui| {
            ui.add(egui::Slider::new(&mut tl.fps, 1.0..=60.0).logarithmic(true).text("fps"));
            ui.checkbox(&mut tl.looping, "loop");
            let frac = (cached as f32 / (tl.budget_gb.max(0.01) * GB as f32)).clamp(0.0, 1.0);
            let bar = ui.add(egui::ProgressBar::new(if frac > 0.99 { 1.0 } else { frac }).desired_width(96.0).desired_height(14.0).corner_radius(7.0));
            ui.painter().text(
                bar.rect.center(),
                egui::Align2::CENTER_CENTER,
                cache_text(cached, tl.budget_gb),
                egui::FontId::proportional(11.0),
                ui.visuals().strong_text_color(),
            );
            bar.on_hover_text("Frames kept in memory, of the budget. Older ones are dropped to stay within it.");
            ui.add(egui::DragValue::new(&mut tl.budget_gb).range(0.25..=64.0).speed(0.05).prefix("limit ").suffix(" GB"));
            if loading > 0 {
                ui.spinner();
                ui.label(format!("loading {loading}"));
            }
            if tl.buffering {
                ui.colored_label(egui::Color32::YELLOW, "buffering…");
            }
        });
    }
}

impl App {
    /// Turns and glides of the camera that are under way.
    fn advance_camera(&mut self, ctx: &egui::Context, dt: f32) {
        if let Some(turn) = &mut self.turn {
            if turn.advance(dt.min(0.05), &mut self.camera) {
                self.turn = None;
            } else {
                ctx.request_repaint();
            }
        }
        if let Some(anim) = &mut self.anim {
            // Clamp dt so one slow frame can't swallow the whole glide.
            if anim.advance(dt.min(0.05), &mut self.camera) {
                self.anim = None;
            } else {
                ctx.request_repaint();
            }
        }
    }

    /// Memory guard: above the limit nothing new is loaded, cached frames are dropped and exports stop.
    fn guard_memory(&mut self) {
        let was_held = self.session.memory_pressure;
        self.session.memory_pressure = self.memory.pressure();
        if self.session.memory_pressure && !was_held {
            self.session.status = format!(
                "Memory use is high ({} of {}): loading is paused and the frame cache was dropped",
                fmt_bytes(self.memory.rss()),
                fmt_bytes(self.memory.guard.total)
            );
            if let Some(ex) = self.export.take() {
                ex.finish(&mut self.session.timeline);
                self.session.status += "; the export was stopped";
            }
        }
    }

    /// Record edits for undo, once the user lets go of the mouse or leaves a text field.
    fn record_edits(&mut self, ctx: &egui::Context) {
        let shape = self.session.shape_key();
        // Datasets that were removed are a step of the history (undo opens them again), not the end of it.
        let removed = std::mem::take(&mut self.session.removed);
        let only_removed = !removed.is_empty() && {
            let mut was = self.history_shape.clone();
            was.retain(|(id, _)| !removed.contains(id));
            was == shape
        };
        if only_removed {
            self.history_shape = shape;
            self.history.observe(self.edit_state(), false);
        } else if shape != self.history_shape {
            self.history_shape = shape;
            self.history.reset(self.edit_state());
        } else {
            let settling = ctx.input(|i| i.pointer.any_down()) || ctx.egui_wants_keyboard_input();
            self.history.observe(self.edit_state(), settling);
        }
    }

    /// When data has arrived: look at it (or from the saved view) and select something.
    fn fit_new_data(&mut self) {
        if self.session.need_fit {
            self.session.need_fit = false;
            if self.restore_camera.is_some() {
                // Keep the saved view; it goes on once the last restored dataset has arrived.
                if !self.session.restoring() {
                    self.camera = self.restore_camera.take().unwrap();
                }
            } else {
                let b = self.session.renderer.scene_bounds();
                self.fit_camera(&b);
            }
            if self.selected.is_none() {
                self.selected = self.session.datasets.last().map(|d| d.id);
            }
        }
    }

    /// The bar along the top.
    fn menu_bar(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        egui::Panel::top("menu").show(ui, |ui| {
            ui.horizontal(|ui| {
                if ui.button("Open").clicked()
                    && let Some(paths) = rfd::FileDialog::new().add_filter("Geometry", GEOMETRY_FILES).pick_files()
                {
                    self.open_paths(ctx, paths);
                }
                if ui.button("Open folder").clicked()
                    && let Some(dir) = rfd::FileDialog::new().pick_folder()
                {
                    self.open_paths(ctx, vec![dir]);
                }
                self.recent_menu(ui, ctx);
                self.session_menu(ui, ctx);
                if arrow_button(ui, false, self.history.can_undo())
                    .on_hover_text("Undo: take back the last edit of a dataset, group or modifier (Cmd/Ctrl+Z)")
                    .clicked()
                {
                    self.undo();
                }
                if arrow_button(ui, true, self.history.can_redo()).on_hover_text("Redo (Cmd/Ctrl+Shift+Z)").clicked() {
                    self.redo();
                }
                if history_button(ui, self.history_open).on_hover_text("Undo history: the edits made, to go back or forward to any of them").clicked() {
                    self.history_open = !self.history_open;
                }
                ui.separator();
                if render_button(ui, self.shot_open).on_hover_text("Save pictures and videos, with text on them if you like").clicked() {
                    self.shot_open = !self.shot_open;
                }
                let button = ui.add(egui::Button::new("Settings").selected(self.settings_open)).on_hover_text("Settings of Kingfisher itself");
                self.settings_button = button.rect;
                if button.clicked() {
                    self.settings_open = !self.settings_open;
                }
                if ui.add(egui::Button::new("?").selected(self.keys_open)).on_hover_text("Mouse and keyboard shortcuts (? or F1)").clicked() {
                    self.keys_open = !self.keys_open;
                }
            });
        });
    }

    /// Delete a colormap the menu asked to delete: one that was made or loaded is forgotten (and its file removed if the
    /// program keeps it), a built-in one is taken out of the menu.
    fn delete_asked_colormap(&mut self, ctx: &egui::Context) {
        let Some(cm) = ctx.data_mut(|d| d.remove_temp::<crate::cmap_maker::Deleted>(egui::Id::NULL)).and_then(|d| d.0) else { return };
        let name = self.session.renderer.colormap_name(cm);
        if matches!(cm, kf_render::Colormap::Custom(_)) {
            self.forget_own_colormap(cm);
        } else if !self.session.hidden_colormaps.contains(&name) {
            self.session.hidden_colormaps.push(name.clone());
        }
        self.save_settings();
        self.session.status = format!("Deleted colormap {name}");
    }

    /// Open the maker with the colors of the colormap the menu asked to adapt (turned around if it is reversed).
    fn adapt_asked_colormap(&mut self, ctx: &egui::Context) {
        let Some((cm, reversed, below, above)) = ctx.data_mut(|d| d.remove_temp::<crate::cmap_maker::Adapt>(egui::Id::NULL)).and_then(|d| d.0) else { return };
        let name = self.session.renderer.colormap_name(cm);
        let renderer = &self.session.renderer;
        self.cmap_maker.adapt(&name, |t| renderer.colormap_sample(cm, if reversed { 1.0 - t } else { t }), below, above);
    }

    /// Save a colormap the menu asked to export, to a file the user names.
    fn export_asked_colormap(&mut self, ctx: &egui::Context) {
        let Some((cm, reversed)) = ctx.data_mut(|d| d.remove_temp::<crate::cmap_maker::Export>(egui::Id::NULL)).and_then(|d| d.0) else { return };
        let name = self.session.renderer.colormap_name(cm);
        let Some(path) =
            rfd::FileDialog::new().set_title("Export the colormap").add_filter("Colormap", &["txt"]).set_file_name(format!("{name}.txt")).save_file()
        else {
            return;
        };
        let n = kf_render::LUT_WIDTH;
        let colors: Vec<[u8; 3]> = (0..n)
            .map(|i| {
                let t = i as f32 / (n - 1) as f32;
                self.session.renderer.colormap_sample(cm, if reversed { 1.0 - t } else { t })
            })
            .collect();
        self.session.status = match std::fs::write(&path, crate::cmap_maker::text_of(&colors)) {
            Ok(()) => format!("Exported colormap {name} to {}", path.display()),
            Err(e) => format!("Could not export the colormap: {e}"),
        };
    }

    /// The settings of the program itself: which axis is up, and the way back to the defaults.
    fn settings_window(&mut self, ctx: &egui::Context) {
        let mut open = self.settings_open;
        let shown = egui::Window::new("Settings").open(&mut open).collapsible(false).resizable(false).show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.label("Up axis");
                for (i, name) in crate::gizmo::AXIS_NAMES.iter().enumerate() {
                    ui.selectable_value(&mut self.camera.up_axis, i, *name)
                        .on_hover_text(format!("{name} is up: the view turns around it, and the floor and the light follow"));
                }
            });
            ui.separator();
            ui.label("Layout");
            for (pane, name) in [(Pane::Datasets, "Datasets"), (Pane::Plot, "Plot over time"), (Pane::Timeline, "Timeline")] {
                let Some(i) = pane.hide_index() else { continue };
                let mut shown = !self.layout.hidden[i];
                if ui.checkbox(&mut shown, name).changed() {
                    self.layout.hidden[i] = !shown;
                }
            }
            if ui
                .button("Add a 3D view")
                .on_hover_text("Another view of the scene beside this one: drag its tab to an edge of a view to split there")
                .clicked()
            {
                self.add_view = true;
            }
            let numbers: Vec<u32> = self.extra_views.iter().map(|v| v.number()).collect();
            for n in numbers {
                if ui.button(format!("Close view {n}")).clicked() {
                    self.close_view = Some(n);
                }
            }
            ui.checkbox(&mut self.edit_layout, "Edit window layout")
                .on_hover_text("Show the tabs of the tiles: drag one to an edge of a tile to split there, onto a tile to stack with it");
            if ui.button("Reset the layout").clicked() {
                self.reset_layout();
            }
            ui.separator();
            ui.label("Data files");
            let before = self.file_limits.clone();
            let total = self.memory.guard.total;
            ui.checkbox(&mut self.file_limits.automatic, "Limits from this machine's memory").on_hover_text(
                "What a data file may ask for is limited, so that a damaged or hostile file cannot use up the memory: an array may not inflate to more than the first, and a grid that is only given by its sizes may not have more points than the second",
            );
            if self.file_limits.automatic {
                let l = self.file_limits.limits(total);
                ui.weak(format!("{} per array, {} million grid points", fmt_bytes(l.inflated as u64), l.grid_points / 1_000_000));
            } else {
                // (Start from what the machine would give, so that the numbers are in the right place.)
                ui.horizontal(|ui| {
                    ui.add(egui::DragValue::new(&mut self.file_limits.inflated_mb).range(64..=65536).speed(16).suffix(" MB per array"));
                    ui.add(egui::DragValue::new(&mut self.file_limits.grid_million).range(1..=2147).suffix(" million grid points"));
                });
                ui.weak("Higher limits let a file use more memory than the machine may have. Kept in these settings, not in sessions.");
            }
            if self.file_limits != before {
                self.apply_file_limits();
            }
            ui.separator();
            if ui
                .button("Reset Kingfisher")
                .on_hover_text("Put every setting back to its default: the view, the look of the data, and the built-in colormaps you deleted. Your data, modifiers and own colormaps stay.")
                .clicked()
            {
                self.reset_settings();
            }
        });
        if let Some(w) = shown {
            crate::app::note_window(ctx, "settings", w.response.rect);
        }
        self.settings_open = open;
    }

    /// Give the readers the limits the settings call for.
    pub(crate) fn apply_file_limits(&self) {
        kf_io::set_limits(self.file_limits.limits(self.memory.guard.total));
    }

    /// Every value that can be chosen in the program goes back to its default.
    fn reset_settings(&mut self) {
        self.session.hidden_colormaps.clear();
        self.file_limits = Default::default();
        self.apply_file_limits();
        self.save_settings();
        self.session.reset_display();
        let cam = Camera::default();
        (self.camera.ortho, self.camera.auto_ortho, self.camera.fov_y, self.camera.up_axis) = (false, false, cam.fov_y, cam.up_axis);
        (self.show_axes, self.show_stats, self.show_ruler, self.show_outline) = (DEFAULT_SHOW_AXES, false, true, true);
        (self.colorbar_at, self.colorbar_size) = (DEFAULT_COLORBAR_AT, COLORBAR_SIZE);
        self.shot = Default::default();
        self.reset_views = true;
        self.session.status = "Every setting is back to its default".into();
    }

    /// The layout as it is: the tiles, the hidden panels and the extra views with their cameras.
    pub(crate) fn saved_layout(&self) -> persist::Layout {
        let views = self
            .extra_views
            .iter()
            .map(|v| persist::SavedExtraView {
                number: v.number(),
                camera: persist::camera_to_saved(v.camera()),
                ortho: v.camera().ortho,
                up_axis: v.camera().up_axis as u8,
            })
            .collect();
        persist::Layout { hidden: self.layout.hidden, tiles: Some(self.views.clone()), views }
    }

    /// Write the settings, if they are not what was written last.
    pub(crate) fn save_settings(&mut self) {
        let layout = self.saved_layout();
        let settings = persist::Settings { hidden_colormaps: self.session.hidden_colormaps.clone(), layout, limits: self.file_limits.clone() };
        if self.last_settings.as_ref() != Some(&settings) {
            persist::save_settings(&settings);
            self.last_settings = Some(settings);
        }
    }

    /// Forget a made or loaded colormap, and remove its file when it is one the program keeps.
    fn forget_own_colormap(&mut self, cm: kf_render::Colormap) {
        let source = self.session.renderer.custom_colormaps().into_iter().find(|c| c.0 == cm).map(|c| PathBuf::from(c.2));
        self.session.forget_colormap(cm);
        if let (Some(path), Some(dir)) = (source, persist::colormap_dir())
            && path.parent() == Some(dir.as_path())
        {
            let _ = std::fs::remove_file(path);
        }
    }

    /// The colormap maker: opened from the colormap menu, it saves what was made and uses it on the selected dataset.
    fn colormap_maker_window(&mut self, ctx: &egui::Context, rs: &eframe::egui_wgpu::RenderState) {
        let asked = ctx.data_mut(|d| d.remove_temp::<crate::cmap_maker::Asked>(egui::Id::NULL));
        if asked.is_some() {
            self.cmap_maker.open = true;
        }
        if let Some(crate::cmap_maker::Wish::Create) = self.cmap_maker.show(ctx) {
            let m = &self.cmap_maker;
            // Kept next to the session file, which is where a session finds it again.
            let Some(dir) = crate::persist::colormap_dir() else {
                self.session.status = "Could not find a place to keep the colormap".into();
                return;
            };
            if let Err(e) = std::fs::create_dir_all(&dir) {
                self.session.status = format!("Could not save the colormap: {e}");
                return;
            }
            let path = crate::cmap_maker::free_file(&dir, &m.name);
            let text = crate::cmap_maker::file_text(&m.stops, m.steps, kf_render::LUT_WIDTH);
            if let Err(e) = std::fs::write(&path, text) {
                self.session.status = format!("Could not save the colormap: {e}");
                return;
            }
            let (below, above) = (m.below, m.above);
            match self.session.load_colormap(&rs.queue, &path) {
                Ok(cm) => {
                    let obj = self.selected.and_then(|id| self.session.datasets.iter().find(|d| d.id == id)).and_then(|d| d.object);
                    if let Some(o) = obj.and_then(|id| self.session.renderer.object_mut(id)) {
                        o.style.colormap = cm;
                        (o.style.below, o.style.above) = (below, above);
                    }
                    self.session.status = format!("Made colormap {}", self.session.renderer.colormap_name(cm));
                }
                Err(e) => self.session.status = format!("Could not use the colormap: {e}"),
            }
        }
    }

    /// A colormap file was chosen: load it and use it on the selected dataset.
    fn load_picked_colormap(&mut self, rs: &eframe::egui_wgpu::RenderState) {
        if let Some(path) = self.cmap_file.take() {
            match self.session.load_colormap(&rs.queue, &path) {
                Ok(cm) => {
                    let obj = self.selected.and_then(|id| self.session.datasets.iter().find(|d| d.id == id)).and_then(|d| d.object);
                    if let Some(o) = obj.and_then(|id| self.session.renderer.object_mut(id)) {
                        o.style.colormap = cm;
                    }
                    self.session.status = format!("Loaded colormap {}", self.session.renderer.colormap_name(cm));
                }
                Err(e) => self.session.status = format!("Could not load the colormap: {e}"),
            }
        }
    }
}
