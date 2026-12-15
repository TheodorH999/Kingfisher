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
    OpenRecent,
    /// Every dataset and ruler in the list.
    SelectAll,
    /// Remove the selected datasets and rulers.
    DeleteSelection,
    GroupSelection,
    ShowAll,
    HideAll,
    CopyModifier,
    PasteModifier,
    RemoveModifier,
    /// Color the selected dataset by the n-th of its choices (see [`App::color_choices`]).
    ColorBy(u16),
    Isometric,
    /// The playback starts or ends at the frame shown; or plays everything again.
    RangeStart,
    RangeEnd,
    RangeClear,
    /// How the points of the selected cloud are drawn.
    PointLook(kf_render::PointLook),
    /// The selected dataset's colormap: the n-th of its choices (see [`App::colormap_choices`]).
    Colormap(u16),
    ReverseColormap,
    LogScale,
    SymmetricRange,
    LockRange,
    /// The window to type the minimum and maximum of the color range into.
    ColorRange,
    /// Back to the range of what is shown.
    AutoRange,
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
                let shown = app.selected_object().is_some_and(|o| o.style.visible) || app.selected_rows().iter().any(|r| app.row_shown(r));
                on(shown, "the selection")
            }
            Command::Background => "Background color".into(),
            Command::History => "Show the history of edits".into(),
            Command::AddRuler => "Add a ruler".into(),
            Command::AddProtractor => "Add a protractor".into(),
            Command::AddGroup => "Add a group".into(),
            Command::ClearProbe => "Let go of the probed particle".into(),
            Command::OpenRecent => "Open recent".into(),
            Command::SelectAll => "Select all datasets and rulers".into(),
            Command::DeleteSelection => "Delete the selection".into(),
            Command::GroupSelection => "Group the selection".into(),
            Command::ShowAll => "Show all datasets".into(),
            Command::HideAll => "Hide all datasets".into(),
            Command::CopyModifier => "Copy the selected modifier".into(),
            Command::PasteModifier => format!("Paste {}", app.session.copied_modifier.as_ref().map_or("the copied modifier", |c| c.name())),
            Command::RemoveModifier => "Remove the selected modifier".into(),
            Command::ColorBy(i) => format!("Color by: {}", app.color_choices().get(i as usize).map_or("", |c| c.0.as_str())),
            Command::Isometric => "Isometric view".into(),
            Command::RangeStart => "Start the playback at this frame".into(),
            Command::RangeEnd => "End the playback at this frame".into(),
            Command::RangeClear => "Play all frames".into(),
            Command::PointLook(l) => format!("Points: {}", l.name()),
            Command::Colormap(i) => format!("Colormap: {}", app.colormap_choices().get(i as usize).map_or("", |c| c.1.as_str())),
            Command::ReverseColormap => "Reverse the colormap".into(),
            Command::LogScale => {
                on(app.selected_object().is_some_and(|o| o.style.log_scale), "logarithmic colors").replace("Hide", "Stop").replace("Show", "Use")
            }
            Command::SymmetricRange => "Color range symmetric about zero".into(),
            Command::LockRange => "Color range of the whole sequence".into(),
            Command::ColorRange => "Color range: set minimum and maximum".into(),
            Command::AutoRange => "Color range: automatic".into(),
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
            Command::ToggleVisible => ("Show or hide the selected datasets and rulers in the views", "H"),
            Command::Background => ("The color of the background of the views", ""),
            Command::History => ("The list of edits that can be undone", ""),
            Command::AddRuler => ("A line between two points you can drag, with its length", "A"),
            Command::AddProtractor => ("Two lines from a corner you can drag, with the angle between them", "A"),
            Command::AddGroup => ("A group in the list of datasets, to hold datasets and modifiers together", ""),
            Command::ClearProbe => ("Stop showing the values of the picked particle or cell", "Esc"),
            Command::OpenRecent => ("Pick one of the files and folders opened before", ""),
            Command::SelectAll => ("Select every dataset and ruler in the list, to move, hide or delete them together", ""),
            Command::DeleteSelection => ("Remove the selected datasets and rulers", "X"),
            Command::GroupSelection => ("Put the selected datasets and rulers into a new group", ""),
            Command::ShowAll => ("Make every dataset visible", ""),
            Command::HideAll => ("Hide every dataset", ""),
            Command::CopyModifier => ("Copy the selected modifier, to paste onto another dataset or group", "Cmd/Ctrl+C"),
            Command::PasteModifier => ("Add the copied modifier to the selected dataset or group", "Cmd/Ctrl+V"),
            Command::RemoveModifier => ("Take the selected modifier (and those working on it) away", "X"),
            Command::ColorBy(_) => ("What the selected dataset is colored by: a solid color, a coordinate, or an attribute", ""),
            Command::Isometric => ("Look at the scene from a corner, with no perspective", ""),
            Command::RangeStart => ("The first frame that plays, like Start in the timeline", ""),
            Command::RangeEnd => ("The last frame that plays, like End in the timeline", ""),
            Command::RangeClear => ("Play from the first to the last frame again", ""),
            Command::PointLook(_) => ("How the points of the selected cloud are drawn: disc, outlined disc or sphere", ""),
            Command::Colormap(_) => ("The colormap of the selected dataset", ""),
            Command::ReverseColormap => ("Run the colormap backwards", ""),
            Command::LogScale => ("Map values onto the colormap logarithmically (needs a range above zero)", ""),
            Command::SymmetricRange => ("Automatic color range centred on zero, from minus the largest value to plus it", ""),
            Command::LockRange => ("Keep one color range and bounds for all frames of the sequence", ""),
            Command::ColorRange => ("Type the lowest and highest value of the colormap", ""),
            Command::AutoRange => ("Back to the color range of what is shown", ""),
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
            Command::OpenRecent => Icon::RecentFile,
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
        list.extend([Command::LookAlong(2), Command::LookAlong(1), Command::LookAlong(0), Command::Isometric, Command::FitView]);
        if dataset.is_some() {
            list.push(Command::FocusSelection);
        }
        if !app.selected_rows().is_empty() {
            list.extend([Command::ToggleVisible, Command::DeleteSelection, Command::GroupSelection]);
        }
        if !session.datasets.is_empty() || !session.rulers.is_empty() {
            list.push(Command::SelectAll);
        }
        if !session.datasets.is_empty() {
            list.extend([Command::ShowAll, Command::HideAll]);
        }
        if !app.recent.is_empty() {
            list.push(Command::OpenRecent);
        }
        list.extend((0..app.color_choices().len() as u16).map(Command::ColorBy));
        if let Some(o) = app.selected_object() {
            if o.is_points {
                list.extend(kf_render::PointLook::ALL.into_iter().filter(|l| *l != o.style.point_look).map(Command::PointLook));
            }
            list.extend((0..app.colormap_choices().len() as u16).map(Command::Colormap));
            if dataset.is_some_and(|d| matches!(d.color_by, ColorBy::Attribute(_) | ColorBy::Coordinate(_))) {
                list.extend([Command::ReverseColormap, Command::LogScale, Command::SymmetricRange, Command::ColorRange]);
                if dataset.is_some_and(|d| d.manual_range.is_some()) {
                    list.push(Command::AutoRange);
                }
                if dataset.is_some_and(|d| d.is_animated()) {
                    list.push(Command::LockRange);
                }
            }
        }
        if let Some((owner, m)) = app.selected_mod
            && session.modifiers_of(owner).is_some_and(|ms| ms.iter().any(|x| x.id == m))
        {
            list.extend([Command::CopyModifier, Command::RemoveModifier]);
        }
        if session.copied_modifier.is_some() && app.modifier_target().0.is_some() {
            list.push(Command::PasteModifier);
        }
        if session.probe.is_some() {
            list.push(Command::ClearProbe);
        }
        if session.timeline.times.len() > 1 {
            list.extend([Command::PlayPause, Command::NextFrame, Command::PreviousFrame, Command::FirstFrame, Command::LastFrame, Command::ToggleLoop]);
            list.extend([Command::RangeStart, Command::RangeEnd]);
            if session.timeline.start.is_some() || session.timeline.end.is_some() {
                list.push(Command::RangeClear);
            }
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
            Command::ToggleVisible => app.toggle_selection_visible(),
            Command::Background => app.bg_open = true,
            Command::History => app.history_open = true,
            Command::AddRuler => app.add_measure(false),
            Command::AddProtractor => app.add_measure(true),
            Command::AddGroup => {
                let id = app.session.new_group();
                app.session.selected_group = Some(id);
            }
            Command::ClearProbe => app.session.probe = None,
            Command::OpenRecent => {
                app.add_pick.toggle(ctx);
                app.add_pick.opened_at = Some(ctx.content_rect().center() - egui::vec2(170.0, 160.0));
                app.add_recent = true;
            }
            Command::SelectAll => {
                let rows: Vec<ListRow> = app.list_order.iter().copied().filter(|r| matches!(r, ListRow::Dataset(_) | ListRow::Ruler(_))).collect();
                app.select_all(&rows);
            }
            Command::DeleteSelection => app.delete_selection(),
            Command::GroupSelection => {
                let rows = app.selected_rows();
                let group = app.session.new_group();
                for row in rows {
                    match row {
                        ListRow::Dataset(id) => app.session.assign_group(id, Some(group)),
                        ListRow::Ruler(id) => app.session.assign_ruler_group(id, Some(group)),
                        _ => {}
                    }
                }
                (app.selected, app.selected_ruler, app.selected_mod, app.session.selected_group) = (None, None, None, Some(group));
            }
            Command::ShowAll | Command::HideAll => {
                let show = self == Command::ShowAll;
                for o in app.session.datasets.iter().filter_map(|d| d.object).collect::<Vec<_>>() {
                    if let Some(o) = app.session.renderer.object_mut(o) {
                        o.style.visible = show;
                    }
                }
            }
            Command::CopyModifier => {
                if let Some((owner, m)) = app.selected_mod
                    && app.session.copy_modifier(owner, m)
                {
                    ctx.copy_text(format!("Kingfisher modifier: {}", app.session.copied_modifier.as_ref().map_or("", |c| c.name())));
                }
            }
            Command::PasteModifier => {
                if let (Some(owner), _) = app.modifier_target()
                    && let Some(m) = app.session.paste_modifier(owner)
                {
                    app.session.selected_group = None;
                    app.selected_mod = Some((owner, m));
                    if let ModOwner::Dataset(ds) = owner {
                        app.selected = Some(ds);
                    }
                }
            }
            Command::RemoveModifier => {
                if let Some((owner, m)) = app.selected_mod {
                    app.session.remove_modifier(owner, m);
                    app.selected_mod = None;
                }
            }
            Command::ColorBy(i) => {
                if let Some((_, by)) = app.color_choices().into_iter().nth(i as usize)
                    && let Some(d) = app.selected.and_then(|id| app.session.datasets.iter_mut().find(|d| d.id == id))
                {
                    d.color_by = by;
                }
            }
            Command::Isometric => app.look_from(Vec3::new(1.0, -1.0, 1.0).normalize()),
            Command::RangeStart | Command::RangeEnd => {
                let tl = &mut app.session.timeline;
                if let Some(&t) = tl.times.get(tl.cur) {
                    if self == Command::RangeStart {
                        tl.start = Some(t);
                    } else {
                        tl.end = Some(t);
                    }
                }
            }
            Command::RangeClear => (app.session.timeline.start, app.session.timeline.end) = (None, None),
            Command::PointLook(l) => {
                if let Some(o) = app.selected_object_mut() {
                    o.style.point_look = l;
                }
            }
            Command::Colormap(i) => {
                if let Some((cm, _)) = app.colormap_choices().into_iter().nth(i as usize)
                    && let Some(o) = app.selected_object_mut()
                {
                    o.style.colormap = cm;
                }
            }
            Command::ReverseColormap => {
                if let Some(o) = app.selected_object_mut() {
                    o.style.reverse_map = !o.style.reverse_map;
                }
            }
            Command::LogScale => {
                if let Some(o) = app.selected_object_mut() {
                    o.style.log_scale = !o.style.log_scale;
                }
            }
            Command::SymmetricRange | Command::LockRange | Command::AutoRange => {
                if let Some(d) = app.selected.and_then(|id| app.session.datasets.iter_mut().find(|d| d.id == id)) {
                    match self {
                        Command::SymmetricRange => d.symmetric = !d.symmetric,
                        Command::LockRange => d.lock_range = !d.lock_range,
                        _ => d.manual_range = None,
                    }
                }
            }
            Command::ColorRange => app.range_open = true,
        }
    }
}

impl App {
    /// Whether a dataset or ruler row is shown now.
    fn row_shown(&self, row: &ListRow) -> bool {
        match row {
            ListRow::Dataset(id) => self
                .session
                .datasets
                .iter()
                .find(|d| d.id == *id)
                .and_then(|d| d.object)
                .and_then(|o| self.session.renderer.object(o))
                .is_some_and(|o| o.style.visible),
            ListRow::Ruler(id) => self.session.rulers.iter().any(|r| r.id == *id && r.visible),
            _ => false,
        }
    }

    /// What the selected dataset can be colored by, other than as it is now: a solid color, file colors, a coordinate,
    /// a vector (by its length) or a scalar attribute.
    pub(crate) fn color_choices(&self) -> Vec<(String, ColorBy)> {
        let Some(d) = self.selected.and_then(|id| self.session.datasets.iter().find(|d| d.id == id)) else { return vec![] };
        let Some(o) = d.object.and_then(|o| self.session.renderer.object(o)) else { return vec![] };
        let groups = kf_core::vector_groups(&d.attr_names);
        let grouped: Vec<usize> = groups.iter().flat_map(|(_, idx)| idx.iter().copied()).collect();
        let mut all = vec![("Solid color".to_string(), ColorBy::Solid)];
        if o.has_colors {
            all.push(("File colors".into(), ColorBy::FileColors));
        }
        all.extend(Axis::ALL.iter().map(|a| (format!("{} coordinate", a.name()), ColorBy::Coordinate(*a))));
        all.extend(groups.iter().map(|(g, _)| (g.clone(), ColorBy::Attribute(kf_core::magnitude_name(g)))));
        all.extend(d.attr_names.iter().enumerate().filter(|(i, _)| !grouped.contains(i)).map(|(_, n)| (n.clone(), ColorBy::Attribute(n.clone()))));
        all.extend(d.size_attr_names().into_iter().map(|n| (n.clone(), ColorBy::Attribute(n))));
        all.retain(|(_, by)| *by != d.color_by);
        all
    }

    /// The colormaps the selected dataset can be given other than the one it has: the built-in ones that were not
    /// deleted, and those loaded from files.
    pub(crate) fn colormap_choices(&self) -> Vec<(kf_render::Colormap, String)> {
        let Some(o) = self.selected_object() else { return vec![] };
        let hidden = &self.session.hidden_colormaps;
        kf_render::Colormap::ALL
            .iter()
            .map(|c| (*c, c.name().to_string()))
            .chain(self.session.renderer.custom_colormaps().into_iter().map(|(c, n, _)| (c, n.to_string())))
            .filter(|(c, n)| *c != o.style.colormap && !hidden.contains(n))
            .collect()
    }

    fn selected_object_mut(&mut self) -> Option<&mut kf_render::SceneObject> {
        let o = self.selected.and_then(|id| self.session.datasets.iter().find(|d| d.id == id))?.object?;
        self.session.renderer.object_mut(o)
    }

    /// The window to type the color range into.
    pub(crate) fn range_window(&mut self, ctx: &egui::Context) {
        if !self.range_open {
            return;
        }
        let Some(id) = self.selected else {
            self.range_open = false;
            return;
        };
        let Session { datasets, renderer, .. } = &mut self.session;
        let Some((d, range)) = datasets.iter_mut().find(|d| d.id == id).and_then(|d| {
            let r = d.object.and_then(|o| renderer.object(o))?.style.scalar_range;
            Some((d, r))
        }) else {
            self.range_open = false;
            return;
        };
        let mut open = true;
        let shown = egui::Window::new("Color range").open(&mut open).collapsible(false).resizable(false).show(ctx, |ui| {
            let mut r = range;
            let speed = ((r[1] - r[0]) * 0.01).max(1e-6);
            ui.horizontal(|ui| {
                let a = committed_number(ui, &mut r[0], speed, "min ", d.notation);
                let b = committed_number(ui, &mut r[1], speed, "max ", d.notation);
                if a || b {
                    d.manual_range = Some(r);
                }
            });
            if d.manual_range.is_some() && ui.button("Automatic").on_hover_text("Back to the range of what is shown").clicked() {
                d.manual_range = None;
            }
            ui.weak(if d.manual_range.is_some() { "range: manual" } else { "range: from the data" });
        });
        if let Some(w) = shown {
            note_window(ctx, "color range", w.response.rect);
        }
        self.range_open = open;
    }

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
            // (What a color choice means depends on the dataset, so it is not remembered.)
            if !matches!(commands[i], Command::ColorBy(_) | Command::Colormap(_)) {
                self.recent_commands.retain(|c| *c != commands[i]);
                self.recent_commands.insert(0, commands[i]);
                self.recent_commands.truncate(12);
            }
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
            Command::OpenRecent,
            Command::SelectAll,
            Command::DeleteSelection,
            Command::GroupSelection,
            Command::ShowAll,
            Command::HideAll,
            Command::CopyModifier,
            Command::PasteModifier,
            Command::RemoveModifier,
            Command::ColorBy(0),
            Command::Isometric,
            Command::RangeStart,
            Command::RangeEnd,
            Command::RangeClear,
            Command::PointLook(kf_render::PointLook::Sphere),
            Command::Colormap(0),
            Command::ReverseColormap,
            Command::LogScale,
            Command::SymmetricRange,
            Command::LockRange,
            Command::ColorRange,
            Command::AutoRange,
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
