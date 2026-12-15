//! The command palette (Cmd+Shift+P): every action that can be taken, in one list that is searched by typing. Each
//! entry is a [`Command`]: [`Command::all`] says which apply right now, and [`Command::run`] does it.
use super::*;
use kf_render::{Representation, ViewMode};

/// Where the files that can be opened are looked for by their ending.
pub(crate) const GEOMETRY_FILES: &[&str] =
    &["stl", "ply", "vtk", "vtu", "vtp", "vti", "vts", "vtr", "pvtu", "pvtp", "pvti", "pvts", "pvtr", "pvd", "obj", "msh", "case", "foam"];

/// One thing the palette can do.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) enum Command {
    Open,
    OpenFolder,
    OpenSession,
    SaveSession,
    SaveSessionAs,
    Undo,
    Redo,
    Reload,
    /// How the meshes of the selected dataset are drawn.
    Representation(Representation),
    /// How the whole scene is drawn.
    ViewMode(ViewMode),
    ToggleOutline,
    ToggleRuler,
    ToggleStats,
    ToggleGrid,
    ToggleOrtho,
    /// Look along the X, Y or Z axis (0, 1, 2).
    LookAlong(u8),
    FitView,
    FocusSelection,
    PlayPause,
    FirstFrame,
    LastFrame,
    PlotOverTime,
    /// Show or hide the datasets, the plot or the timeline (0, 1, 2).
    Panel(usize),
    AddView,
    EditLayout,
    ResetLayout,
    AddModifier(NewModifier),
    Settings,
    Shortcuts,
    Render,
    NextFrame,
    PreviousFrame,
    ToggleLoop,
    /// Show or hide the selected dataset.
    ToggleVisible,
    Background,
    History,
    AddRuler,
    AddProtractor,
    AddGroup,
    ClearProbe,
}

fn representation_name(r: Representation) -> &'static str {
    match r {
        Representation::Surface => "Surface",
        Representation::SurfaceEdges => "Surface with edges",
        Representation::Wireframe => "Wireframe",
        Representation::SurfaceFeatureEdges => "Surface with feature edges",
        Representation::FeatureEdges => "Feature edges",
        Representation::Volume => "Volume",
    }
}

fn view_mode_name(m: ViewMode) -> &'static str {
    match m {
        ViewMode::Normal => "Normal",
        ViewMode::Wireframe => "Wireframe",
        ViewMode::Translucent => "Translucent",
    }
}

const PANELS: [&str; 3] = ["datasets panel", "plot over time panel", "timeline"];
const AXES: [&str; 3] = ["X", "Y", "Z"];

impl Command {
    /// The name in the palette: what is typed is looked for in it.
    pub(crate) fn title(self, app: &App) -> String {
        let on = |shown: bool, what: &str| format!("{} {what}", if shown { "Hide" } else { "Show" });
        match self {
            Command::Open => "Open files".into(),
            Command::OpenFolder => "Open folder".into(),
            Command::OpenSession => "Open session".into(),
            Command::SaveSession => "Save session".into(),
            Command::SaveSessionAs => "Save session as".into(),
            Command::Undo => "Undo".into(),
            Command::Redo => "Redo".into(),
            Command::Reload => "Reload from disk".into(),
            Command::Representation(r) => format!("Representation: {}", representation_name(r)),
            Command::ViewMode(m) => format!("View: {}", view_mode_name(m)),
            Command::ToggleOutline => on(app.show_outline, "selection outline"),
            Command::ToggleRuler => on(app.show_ruler, "rulers"),
            Command::ToggleStats => on(app.show_stats, "statistics"),
            Command::ToggleGrid => on(app.session.renderer.grid.show, "floor grid"),
            Command::ToggleOrtho => if app.camera.ortho { "Perspective view" } else { "Orthographic view" }.into(),
            Command::LookAlong(a) => format!("Look along {}", AXES[a as usize]),
            Command::FitView => "Show everything".into(),
            Command::FocusSelection => "Focus on the selection".into(),
            Command::PlayPause => if app.session.timeline.playing { "Pause" } else { "Play" }.into(),
            Command::FirstFrame => "Go to the first frame".into(),
            Command::LastFrame => "Go to the last frame".into(),
            Command::PlotOverTime => "Plot over time".into(),
            Command::Panel(i) => on(!app.layout.hidden[i], PANELS[i]),
            Command::AddView => "Add a 3D view".into(),
            Command::EditLayout => if app.edit_layout { "Stop editing window layout" } else { "Edit window layout" }.into(),
            Command::ResetLayout => "Reset window layout".into(),
            Command::AddModifier(w) => format!("Add modifier: {}", modifier_text(w).0),
            Command::Settings => "Settings".into(),
            Command::Shortcuts => "Keyboard shortcuts".into(),
            Command::Render => "Render a picture or video".into(),
            Command::NextFrame => "Next frame".into(),
            Command::PreviousFrame => "Previous frame".into(),
            Command::ToggleLoop => if app.session.timeline.looping { "Stop looping the playback" } else { "Loop the playback" }.into(),
            Command::ToggleVisible => {
                let shown = app.selected_object().is_some_and(|o| o.style.visible);
                on(shown, "the selected dataset")
            }
            Command::Background => "Background color".into(),
            Command::History => "Show the history of edits".into(),
            Command::AddRuler => "Add a ruler".into(),
            Command::AddProtractor => "Add a protractor".into(),
            Command::AddGroup => "Add a group".into(),
            Command::ClearProbe => "Let go of the probed particle".into(),
        }
    }

    /// What it does, and the key that does it as well (also searched).
    pub(crate) fn hint(self) -> String {
        let (what, key) = match self {
            Command::Open => ("Open data files", ""),
            Command::OpenFolder => ("Open a folder of numbered files as a sequence", ""),
            Command::OpenSession => ("Replace what is open by a saved session", ""),
            Command::SaveSession => ("Save the session (to the same file as last time)", "Cmd/Ctrl+S"),
            Command::SaveSessionAs => ("Save the session to a new file", ""),
            Command::Undo => ("Take back the last edit", "Cmd/Ctrl+Z"),
            Command::Redo => ("Do what was taken back again", "Cmd/Ctrl+Shift+Z"),
            Command::Reload => ("Changed files, new frames and new files in the folders that were opened", "R"),
            Command::Representation(_) => ("How the meshes of the selected dataset are drawn: surface, edges, feature edges, wireframe, volume", ""),
            Command::ViewMode(_) => ("How the whole scene is drawn: normal, wireframe or translucent", ""),
            Command::ToggleOutline => ("The orange outline round what is selected", ""),
            Command::ToggleRuler => ("The rulers and protractors in the view", ""),
            Command::ToggleStats => ("Frame rate and sizes in the view", ""),
            Command::ToggleGrid => ("The grid on the floor", ""),
            Command::ToggleOrtho => ("Switch between perspective and orthographic camera", "5"),
            Command::LookAlong(_) => ("Turn the camera to look along an axis; again, from the other side", ""),
            Command::FitView => ("Put everything in view", ""),
            Command::FocusSelection => ("Glide to what is selected", "."),
            Command::PlayPause => ("Start or stop the playback of the sequence", "Space"),
            Command::FirstFrame => ("The start of the sequence", "Shift+Left"),
            Command::LastFrame => ("The end of the sequence", "Shift+Right"),
            Command::PlotOverTime => ("Curves of an attribute over all frames of the selected sequence", ""),
            Command::Panel(_) => ("Show or hide a panel of the window", ""),
            Command::AddView => ("Another view of the scene beside this one", ""),
            Command::EditLayout => ("Show the tabs of the tiles: drag them to arrange the window", ""),
            Command::ResetLayout => ("Back to the layout the program starts with", ""),
            Command::AddModifier(w) => (modifier_text(w).1, if w == NewModifier::Slice { "" } else { "M" }),
            Command::Settings => ("Settings of Kingfisher itself", ""),
            Command::Shortcuts => ("Mouse and keyboard shortcuts", "?"),
            Command::Render => ("Save pictures and videos", ""),
            Command::NextFrame => ("One frame on in the sequence", "Right"),
            Command::PreviousFrame => ("One frame back in the sequence", "Left"),
            Command::ToggleLoop => ("Start again from the first frame when the playback reaches the end, or stop there", ""),
            Command::ToggleVisible => ("Show or hide the selected dataset in the views", ""),
            Command::Background => ("The color of the background of the views", ""),
            Command::History => ("The list of edits that can be undone", ""),
            Command::AddRuler => ("A line between two points you can drag, with its length", "A"),
            Command::AddProtractor => ("Two lines from a corner you can drag, with the angle between them", "A"),
            Command::AddGroup => ("A group in the list of datasets, to hold datasets and modifiers together", ""),
            Command::ClearProbe => ("Stop showing the values of the picked particle or cell", "Esc"),
        };
        let key = match self {
            Command::LookAlong(0) => "3",
            Command::LookAlong(1) => "2",
            Command::LookAlong(2) => "1",
            _ => key,
        };
        if key.is_empty() { what.to_string() } else { format!("{what} (key: {key})") }
    }

    fn icon(self) -> Icon {
        match self {
            Command::Open | Command::OpenSession => Icon::File,
            Command::OpenFolder => Icon::Folder,
            Command::PlotOverTime => Icon::Plot,
            Command::AddRuler => Icon::Ruler,
            Command::AddProtractor => Icon::Protractor,
            Command::AddModifier(w) => modifier_icon(w),
            _ => Icon::Command,
        }
    }

    /// The palette's row for it.
    pub(crate) fn item(self, app: &App) -> PickItem {
        PickItem { icon: self.icon(), label: self.title(app), hint: self.hint() }
    }

    /// The commands that make sense now, in the order they are listed.
    pub(crate) fn all(app: &App) -> Vec<Command> {
        let mut list = vec![Command::Open, Command::OpenFolder, Command::OpenSession, Command::SaveSession, Command::SaveSessionAs];
        let session = &app.session;
        let dataset = app.selected.and_then(|id| session.datasets.iter().find(|d| d.id == id));
        let loaded = dataset.is_some_and(|d| d.object.is_some());
        if app.history.can_undo() {
            list.push(Command::Undo);
        }
        if app.history.can_redo() {
            list.push(Command::Redo);
        }
        if !session.datasets.is_empty() {
            list.push(Command::Reload);
        }
        // How the selected mesh is drawn.
        if let Some(d) = dataset
            && let Some(o) = d.object.and_then(|o| session.renderer.object(o))
            && !o.is_points
        {
            for r in [
                Representation::Surface,
                Representation::SurfaceEdges,
                Representation::Wireframe,
                Representation::SurfaceFeatureEdges,
                Representation::FeatureEdges,
                Representation::Volume,
            ] {
                let fits = match r {
                    Representation::Surface => true,
                    Representation::Volume => d.has_cells(),
                    _ => o.has_edges,
                };
                if fits && o.style.representation != r {
                    list.push(Command::Representation(r));
                }
            }
        }
        for m in [ViewMode::Normal, ViewMode::Wireframe, ViewMode::Translucent] {
            if session.renderer.view_mode != m {
                list.push(Command::ViewMode(m));
            }
        }
        list.extend([Command::ToggleOutline, Command::ToggleRuler, Command::ToggleStats, Command::ToggleGrid, Command::ToggleOrtho]);
        list.extend([Command::LookAlong(2), Command::LookAlong(1), Command::LookAlong(0), Command::FitView]);
        if dataset.is_some() {
            list.extend([Command::FocusSelection, Command::ToggleVisible]);
        }
        if session.probe.is_some() {
            list.push(Command::ClearProbe);
        }
        if session.timeline.times.len() > 1 {
            list.extend([Command::PlayPause, Command::NextFrame, Command::PreviousFrame, Command::FirstFrame, Command::LastFrame, Command::ToggleLoop]);
        }
        if dataset.is_some_and(|d| d.is_animated()) && loaded {
            list.push(Command::PlotOverTime);
        }
        list.extend([Command::Panel(0), Command::Panel(1), Command::Panel(2), Command::AddView, Command::EditLayout, Command::ResetLayout]);
        let (owner, _) = app.modifier_target();
        list.extend(MODIFIERS.iter().filter(|w| owner.is_some_and(|o| session.offers(o, **w))).map(|w| Command::AddModifier(*w)));
        list.extend([Command::AddRuler, Command::AddProtractor, Command::AddGroup, Command::Background, Command::History]);
        list.extend([Command::Render, Command::Settings, Command::Shortcuts]);
        list
    }

    /// Do it.
    pub(crate) fn run(self, app: &mut App, ctx: &egui::Context, rs: &eframe::egui_wgpu::RenderState) {
        match self {
            Command::Open => {
                if let Some(paths) = rfd::FileDialog::new().add_filter("Geometry", GEOMETRY_FILES).pick_files() {
                    app.open_paths(ctx, paths);
                }
            }
            Command::OpenFolder => {
                if let Some(dir) = rfd::FileDialog::new().pick_folder() {
                    app.open_paths(ctx, vec![dir]);
                }
            }
            Command::OpenSession => app.open_session_file(ctx),
            Command::SaveSession => app.save_session_as(true),
            Command::SaveSessionAs => app.save_session_as(false),
            Command::Undo => app.undo(),
            Command::Redo => app.redo(),
            Command::Reload => app.session.reload_all(ctx),
            Command::Representation(r) => {
                let object = app.selected.and_then(|id| app.session.datasets.iter().find(|d| d.id == id)).and_then(|d| d.object);
                if let Some(o) = object.and_then(|o| app.session.renderer.object_mut(o)) {
                    o.style.representation = r;
                }
            }
            Command::ViewMode(m) => app.session.renderer.view_mode = m,
            Command::ToggleOutline => app.show_outline = !app.show_outline,
            Command::ToggleRuler => app.show_ruler = !app.show_ruler,
            Command::ToggleStats => app.show_stats = !app.show_stats,
            Command::ToggleGrid => app.session.renderer.grid.show = !app.session.renderer.grid.show,
            Command::ToggleOrtho => app.camera.set_ortho(!app.camera.ortho),
            Command::LookAlong(a) => app.look_from([Vec3::X, Vec3::Y, Vec3::Z][a as usize]),
            Command::FitView => app.go_home(),
            Command::FocusSelection => app.focus_selection(rs),
            Command::PlayPause => app.session.timeline.playing = !app.session.timeline.playing,
            Command::FirstFrame => app.session.timeline.go_first(),
            Command::LastFrame => app.session.timeline.go_last(),
            Command::PlotOverTime => {
                if let Some(id) = app.selected {
                    app.session.open_plot(id, app.session.probes_particle(id));
                    app.layout.hidden[1] = false;
                }
            }
            Command::Panel(i) => app.layout.hidden[i] = !app.layout.hidden[i],
            Command::AddView => app.add_view = true,
            Command::EditLayout => app.edit_layout = !app.edit_layout,
            Command::ResetLayout => app.reset_layout(),
            Command::AddModifier(w) => {
                let (owner, mut selected_mod) = app.modifier_target();
                if let Some(owner) = owner {
                    if add_to_selection(&mut app.session, owner, &mut selected_mod, w) {
                        (app.selected_mod, app.session.selected_group) = (selected_mod, None);
                    } else {
                        app.session.status = "The data has not loaded yet".into();
                    }
                }
            }
            Command::Settings => app.settings_open = true,
            Command::Shortcuts => app.keys_open = true,
            Command::Render => app.shot_open = true,
            Command::NextFrame => app.session.timeline.step(1),
            Command::PreviousFrame => app.session.timeline.step(-1),
            Command::ToggleLoop => app.session.timeline.looping = !app.session.timeline.looping,
            Command::ToggleVisible => {
                if let Some(o) = app.selected.and_then(|id| app.session.datasets.iter().find(|d| d.id == id)).and_then(|d| d.object)
                    && let Some(o) = app.session.renderer.object_mut(o)
                {
                    o.style.visible = !o.style.visible;
                }
            }
            Command::Background => app.bg_open = true,
            Command::History => app.history_open = true,
            Command::AddRuler => app.add_measure(false),
            Command::AddProtractor => app.add_measure(true),
            Command::AddGroup => {
                let id = app.session.new_group();
                app.session.selected_group = Some(id);
            }
            Command::ClearProbe => app.session.probe = None,
        }
    }
}

impl App {
    /// The renderer's object of the selected dataset.
    fn selected_object(&self) -> Option<&kf_render::SceneObject> {
        let o = self.selected.and_then(|id| self.session.datasets.iter().find(|d| d.id == id))?.object?;
        self.session.renderer.object(o)
    }

    /// What a new modifier would go to: the selected modifier's owner, else the selected group, else the selected
    /// dataset. (A selected group comes before a modifier left over from elsewhere.) With the selected modifier.
    pub(crate) fn modifier_target(&self) -> (Option<ModOwner>, Option<(ModOwner, u64)>) {
        let group = self.session.selected_group;
        let selected_mod = self.selected_mod.filter(|(owner, _)| group.is_none_or(|g| *owner == ModOwner::Group(g)));
        let owner = selected_mod.map(|m| m.0).or(group.map(ModOwner::Group)).or(self.selected.map(ModOwner::Dataset));
        (owner, selected_mod)
    }

    /// The window of Cmd+Shift+P.
    pub(crate) fn command_window(&mut self, ctx: &egui::Context, rs: &eframe::egui_wgpu::RenderState) {
        if !self.command_pick.open {
            return;
        }
        let mut commands = Command::all(self);
        // Before anything is typed, only what was used in this session is listed (the latest first).
        let typing = !self.command_pick.query.trim().is_empty();
        if !typing {
            let used = &self.recent_commands;
            commands = used.iter().filter(|c| commands.contains(c)).copied().collect();
        }
        let header = if typing || !commands.is_empty() { "" } else { "Nothing used yet: type to search all commands" };
        let items: Vec<PickItem> = commands.iter().map(|c| c.item(self)).collect();
        if let Some(i) = self.command_pick.show(ctx, header, None, &items) {
            self.command_pick.open = false;
            self.recent_commands.retain(|c| *c != commands[i]);
            self.recent_commands.insert(0, commands[i]);
            self.recent_commands.truncate(12);
            commands[i].run(self, ctx, rs);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_command_says_what_it_does_and_the_keys_are_the_real_ones() {
        let mut all = vec![
            Command::Open,
            Command::OpenFolder,
            Command::OpenSession,
            Command::SaveSession,
            Command::SaveSessionAs,
            Command::Undo,
            Command::Redo,
            Command::Reload,
            Command::Representation(Representation::FeatureEdges),
            Command::ViewMode(ViewMode::Wireframe),
            Command::ToggleOutline,
            Command::ToggleRuler,
            Command::ToggleStats,
            Command::ToggleGrid,
            Command::ToggleOrtho,
            Command::FitView,
            Command::FocusSelection,
            Command::PlayPause,
            Command::FirstFrame,
            Command::LastFrame,
            Command::PlotOverTime,
            Command::AddView,
            Command::EditLayout,
            Command::ResetLayout,
            Command::Settings,
            Command::Shortcuts,
            Command::Render,
            Command::NextFrame,
            Command::PreviousFrame,
            Command::ToggleLoop,
            Command::ToggleVisible,
            Command::Background,
            Command::History,
            Command::AddRuler,
            Command::AddProtractor,
            Command::AddGroup,
            Command::ClearProbe,
        ];
        all.extend((0..3).map(Command::LookAlong));
        all.extend((0..3).map(Command::Panel));
        all.extend(MODIFIERS.iter().map(|w| Command::AddModifier(*w)));
        for c in &all {
            assert!(c.hint().len() > 10, "{c:?}");
        }
        // The keys are those of the shortcuts (1, 2, 3 look along Z, Y, X).
        assert!(Command::LookAlong(2).hint().ends_with("(key: 1)") && Command::LookAlong(0).hint().ends_with("(key: 3)"));
        // What a search for a word finds: the hint counts too.
        let (title, hint) = ("Representation: Feature edges", Command::Representation(Representation::FeatureEdges).hint());
        assert!(pick_matches("feature", title, &hint) && pick_matches("repr edges", title, &hint) && !pick_matches("wireframe zzz", title, &hint));
        // Typed "feature edges", only the two that have it in their names are left, the plain one first.
        let item = |label: &str, hint: &str| PickItem { icon: Icon::Command, label: label.into(), hint: hint.into() };
        let all = "How the meshes are drawn: surface, edges, feature edges, wireframe, volume";
        let items = [
            item("Representation: Surface", all),
            item("Representation: Surface with feature edges", all),
            item("Representation: Wireframe", all),
            item("Representation: Feature edges", all),
        ];
        assert_eq!(pick_order("feature edges", &items), vec![3, 1]);
        assert_eq!(pick_order("", &items), vec![0, 1, 2, 3]);
        // No name has "mirror image": the descriptions are looked at then.
        let found = pick_order("sloping", &[item("Clip", "Cut away on one side of a sloping plane"), item("Mirror", "A mirror image")]);
        assert_eq!(found, vec![0]);
        assert!(GEOMETRY_FILES.contains(&"stl") && GEOMETRY_FILES.contains(&"vtu"));
    }
}
