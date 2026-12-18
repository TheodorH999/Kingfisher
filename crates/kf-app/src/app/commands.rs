//! The command palette (Cmd+Shift+P): every action that can be taken, in one list that is searched by typing. Each
//! entry is a [`Command`]: [`Command::all`] says which apply right now, and [`Command::run`] does it.
use super::*;
use kf_render::{Representation, ViewMode};

/// Where the files that can be opened are looked for by their ending.
pub(crate) const GEOMETRY_FILES: &[&str] =
    &["stl", "ply", "vtk", "vtu", "vtp", "vti", "vts", "vtr", "pvtu", "pvtp", "pvti", "pvts", "pvtr", "pvd", "obj", "msh", "su2", "csv", "dat", "case", "foam"];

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
    /// Plot values of the data along a ruler's line (making a ruler across the data if none is selected).
    PlotOverLine,
    /// Back to the range of what is shown.
    AutoRange,
    /// Hide or show the selected modifier (switch it off or on).
    ToggleModifier,
    /// The selected clip's shape: 0 plane, 1 box.
    ClipShape(u8),
    /// A plane perpendicular to the X, Y or Z axis (0, 1, 2).
    ClipNormal(u8),
    ClipNormalView,
    ClipFlip,
    /// The window to set how far along its normal the plane is.
    ClipOffset,
    ClipCenter,
    ClipCrinkle,
    ClipShowWidget,
    /// The selected threshold looks at the n-th of its choices (see [`App::threshold_choices`]).
    ThresholdAttribute(u16),
    ThresholdInvert,
    ThresholdLog,
    ThresholdWhole,
    /// The window to type the range that passes into.
    ThresholdRange,
    IsoAttribute(u16),
    IsoAddLevel,
    IsoRemoveLevel,
    IsoLevels,
    IsoSmooth,
    IsoHideData,
    StreamVector(u16),
    StreamJittered,
    StreamReshuffle,
    StreamBoth,
    StreamShowSeeds,
    StreamShowData,
    StreamCutoff,
    StreamShowBox,
    StreamSeeds,
    DisplaceVector(u16),
    DisplaceTrueSize,
    DisplaceExaggerate,
    DisplaceReverse,
    DisplaceFactor,
    GlyphVector(u16),
    GlyphNormalize,
    GlyphShowData,
    /// The window for the arrow length and the most arrows drawn.
    GlyphSize,
    /// The window for the number of particles, the length and the color of the pathlines.
    PathSettings,
    PathShowParticles,
    StreakSettings,
    StreakShowParticles,
    StreakShowBox,
    StreakBoxFit,
    OutlierBroken,
    OutlierFar,
    OutlierAbove,
    OutlierBelow,
    OutlierOutside,
    OutlierAttribute(u16),
    /// The window for how far away, and how high and low a value may be.
    OutlierLimits,
    OutlierShowBox,
    OutlierBoxFit,
    OutlierFindFirst,
    AxesBox,
    AxesTicks,
    /// The window for the unit, size and color of the axes.
    AxesSettings,
    TransformHandles,
    TransformUniform,
    TransformReset,
    TransformPivot,
    /// The window for the move, turn and scale.
    TransformSettings,
    /// The window for the name and expression of a calculator.
    CalcEdit,
    CompareWith(u16),
    CompareAttribute(u16),
    CompareValuesFrom,
    CompareKeepOther,
    /// What is done with the places that have no match: 0 hide, 1 color, 2 zero.
    CompareUncovered(u8),
    /// The window for the reach and the name of a comparison.
    CompareSettings,
    /// The field the selected gradient works on (a vector or a scalar, by its place among the choices).
    GradientField(u16),
    GradientMethod,
    GradientQ,
    GradientVorticity,
    GradientLambda2,
    GradientDivergence,
    GradientTensor,
}

/// What the small window of a modifier's number is about.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub(crate) enum ModEdit {
    #[default]
    ClipOffset,
    ThresholdRange,
    IsoLevels,
    StreamSeeds,
    DisplaceFactor,
    GlyphSize,
    PathSettings,
    StreakSettings,
    OutlierLimits,
    AxesSettings,
    TransformSettings,
    CalcEdit,
    CompareSettings,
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
            Command::PlotOverLine => "Plot over a line".into(),
            Command::AutoRange => "Color range: automatic".into(),
            Command::ToggleModifier => {
                let enabled = app.selected_modifier().is_some_and(|m| m.enabled);
                format!("{} the selected modifier", if enabled { "Hide" } else { "Show" })
            }
            Command::ClipShape(s) => format!("Clip shape: {}", ["Plane", "Box"][s.min(1) as usize]),
            Command::ClipNormal(a) => format!("{} normal: {}", app.clip_label(), AXES[a as usize]),
            Command::ClipNormalView => format!("{} normal: along the view", app.clip_label()),
            Command::ClipFlip => "Clip: flip (keep the other side)".into(),
            Command::ClipOffset => format!("{}: offset of the plane", app.clip_label()),
            Command::ClipCenter => format!("{}: center on the dataset", app.clip_label()),
            Command::ClipCrinkle => on(app.selected_clip().is_some_and(|c| c.crinkle), "crinkle clip").replace("Hide", "Stop").replace("Show", "Use"),
            Command::ClipShowWidget => {
                let boxed = app.selected_clip().is_some_and(|c| matches!(c.shape, session::ClipShape::Box { .. }));
                let what = if boxed { "box" } else { "plane" };
                on(app.selected_clip().is_some_and(|c| c.show_widget), &format!("{} {what} in the viewport", app.clip_label().to_lowercase()))
            }
            Command::ThresholdAttribute(i) => format!("Threshold by: {}", app.threshold_choices().get(i as usize).map_or("", |c| c.0.as_str())),
            Command::ThresholdInvert => "Threshold: keep what is outside the range".into(),
            Command::ThresholdLog => "Threshold: logarithmic histogram".into(),
            Command::ThresholdWhole => "Threshold: the whole range".into(),
            Command::ThresholdRange => "Threshold: set from and to".into(),
            other => other.modifier_title(app).unwrap_or_default(),
        }
    }

    /// What it does, and the key that does it as well (also searched).
    pub(crate) fn hint(self) -> String {
        let (what, key) = match self {
            Command::Open => ("Open data files", "Cmd/Ctrl+O"),
            Command::OpenFolder => ("Open a folder of numbered files as a sequence", "Cmd/Ctrl+Shift+O"),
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
            Command::PlotOverLine => {
                ("Plot values along a ruler's line, to compare with a reference table; makes a ruler across the data if none is selected", "")
            }
            Command::AutoRange => ("Back to the color range of what is shown", ""),
            Command::ToggleModifier => ("Hide or show the selected modifier: its eye in the list, which switches it off or on without removing it", ""),
            Command::ClipShape(_) => ("What the selected clip cuts with: a plane or a box", ""),
            Command::ClipNormal(_) => ("Put the clip plane perpendicular to an axis", ""),
            Command::ClipNormalView => ("Put the clip plane across the view direction, keeping what is nearer to the camera", ""),
            Command::ClipFlip => ("Keep the other side of the clip plane", ""),
            Command::ClipOffset => ("Slide the clip plane along its normal over the extent of the data", ""),
            Command::ClipCenter => ("Move the clip plane (or box) to the middle of the dataset", ""),
            Command::ClipCrinkle => ("Volume meshes: keep every cell the plane touches whole, with a stepped surface", ""),
            Command::ClipShowWidget => ("Draw the clip plane or box in the viewport, with its handles", ""),
            Command::ThresholdAttribute(_) => ("The attribute the selected threshold filters by", ""),
            Command::ThresholdInvert => ("Keep what lies outside the range instead of inside it", ""),
            Command::ThresholdLog => ("Spread the histogram and its handles over the orders of magnitude", ""),
            Command::ThresholdWhole => ("Let everything pass: from the lowest to the highest value", ""),
            Command::ThresholdRange => ("Type the lowest and highest value that passes", ""),
            other => (other.modifier_hint().unwrap_or(""), ""),
        };
        let key = match self {
            Command::LookAlong(0) => "3",
            Command::LookAlong(1) => "2",
            Command::LookAlong(2) => "1",
            _ => key,
        };
        if key.is_empty() { what.to_string() } else { format!("{what} (key: {key})") }
    }

    /// The icon of the commands that act on the selected modifier is that modifier's.
    fn is_modifier_command(self) -> bool {
        matches!(
            self,
            Command::ToggleModifier
                | Command::CopyModifier
                | Command::RemoveModifier
                | Command::ClipShape(_)
                | Command::ClipNormal(_)
                | Command::ClipNormalView
                | Command::ClipFlip
                | Command::ClipOffset
                | Command::ClipCenter
                | Command::ClipCrinkle
                | Command::ClipShowWidget
                | Command::ThresholdAttribute(_)
                | Command::ThresholdInvert
                | Command::ThresholdLog
                | Command::ThresholdWhole
                | Command::ThresholdRange
                | Command::IsoAttribute(_)
                | Command::IsoAddLevel
                | Command::IsoRemoveLevel
                | Command::IsoLevels
                | Command::IsoSmooth
                | Command::IsoHideData
                | Command::StreamVector(_)
                | Command::StreamJittered
                | Command::StreamReshuffle
                | Command::StreamBoth
                | Command::StreamShowSeeds
                | Command::StreamShowData
                | Command::StreamCutoff
                | Command::StreamShowBox
                | Command::StreamSeeds
                | Command::DisplaceVector(_)
                | Command::DisplaceTrueSize
                | Command::DisplaceExaggerate
                | Command::DisplaceReverse
                | Command::DisplaceFactor
                | Command::GlyphVector(_)
                | Command::GlyphNormalize
                | Command::GlyphShowData
                | Command::GlyphSize
                | Command::PathSettings
                | Command::PathShowParticles
                | Command::StreakSettings
                | Command::StreakShowParticles
                | Command::StreakShowBox
                | Command::StreakBoxFit
                | Command::OutlierBroken
                | Command::OutlierFar
                | Command::OutlierAbove
                | Command::OutlierBelow
                | Command::OutlierOutside
                | Command::OutlierAttribute(_)
                | Command::OutlierLimits
                | Command::OutlierShowBox
                | Command::OutlierBoxFit
                | Command::OutlierFindFirst
                | Command::AxesBox
                | Command::AxesTicks
                | Command::AxesSettings
                | Command::TransformHandles
                | Command::TransformUniform
                | Command::TransformReset
                | Command::TransformPivot
                | Command::TransformSettings
                | Command::CalcEdit
                | Command::CompareWith(_)
                | Command::CompareAttribute(_)
                | Command::CompareValuesFrom
                | Command::CompareKeepOther
                | Command::CompareUncovered(_)
                | Command::CompareSettings
                | Command::GradientField(_)
                | Command::GradientMethod
                | Command::GradientQ
                | Command::GradientVorticity
                | Command::GradientLambda2
                | Command::GradientDivergence
                | Command::GradientTensor
        )
    }

    fn icon(self, app: &App) -> Icon {
        if self.is_modifier_command()
            && let Some(m) = app.selected_modifier()
        {
            return kind_icon(&m.kind);
        }
        match self {
            Command::Open | Command::OpenSession => Icon::File,
            Command::OpenFolder => Icon::Folder,
            Command::PlotOverTime => Icon::Plot,
            Command::PlotOverLine => Icon::LinePlot,
            Command::OpenRecent => Icon::RecentFile,
            Command::AddRuler => Icon::Ruler,
            Command::AddProtractor => Icon::Protractor,
            Command::AddModifier(w) => modifier_icon(w),
            _ => Icon::Command,
        }
    }

    /// The palette's row for it.
    pub(crate) fn item(self, app: &App) -> PickItem {
        PickItem { icon: self.icon(app), label: self.title(app), hint: self.hint() }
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
        if !app.session.datasets.is_empty() {
            list.push(Command::PlotOverLine);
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
        if app.selected_modifier().is_some() {
            list.push(Command::ToggleModifier);
        }
        if let Some(clip) = app.selected_clip() {
            let is_clip = matches!(app.selected_modifier().map(|m| &m.kind), Some(ModifierKind::ClipPlane(_)));
            let boxed = matches!(clip.shape, session::ClipShape::Box { .. });
            let plane = matches!(clip.shape, session::ClipShape::Plane);
            if is_clip {
                list.extend((0..2).filter(|s| (*s == 0) != plane).map(Command::ClipShape));
            }
            if plane || !is_clip {
                list.extend([Command::ClipNormal(0), Command::ClipNormal(1), Command::ClipNormal(2), Command::ClipNormalView]);
                if is_clip {
                    list.push(Command::ClipFlip);
                }
                list.push(Command::ClipOffset);
            }
            if plane || boxed || !is_clip {
                list.extend([Command::ClipCenter, Command::ClipShowWidget]);
            }
            if is_clip && plane && dataset.is_some_and(|d| d.has_cells()) {
                list.push(Command::ClipCrinkle);
            }
        }
        if app.selected_threshold().is_some() {
            list.extend((0..app.threshold_choices().len() as u16).map(Command::ThresholdAttribute));
            list.extend([Command::ThresholdInvert, Command::ThresholdLog, Command::ThresholdWhole, Command::ThresholdRange]);
        }
        list.extend(Command::modifier_all(app));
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
            Command::PlotOverLine => app.open_line_plot(),
            Command::ToggleModifier => {
                if let Some(m) = app.selected_modifier_mut() {
                    m.enabled = !m.enabled;
                }
            }
            Command::ClipShape(s) => {
                let bounds = app.selected_mod.and_then(|(owner, _)| app.session.owner_bounds(owner));
                if let Some(c) = app.selected_clip_mut() {
                    c.shape = if s == 1 {
                        let (center, size) = bounds.map_or((c.origin, Vec3::ONE), |b| (b.center(), b.max - b.min));
                        session::ClipShape::Box { center, size }
                    } else {
                        session::ClipShape::Plane
                    };
                }
            }
            Command::ClipNormal(a) => {
                if let Some(c) = app.selected_clip_mut() {
                    c.normal = [Vec3::X, Vec3::Y, Vec3::Z][a as usize];
                }
            }
            Command::ClipNormalView => {
                let view = (app.camera.target - app.camera.eye()).normalize_or(Vec3::X);
                if let Some(c) = app.selected_clip_mut() {
                    c.normal = view;
                }
            }
            Command::ClipFlip => {
                if let Some(c) = app.selected_clip_mut() {
                    c.invert = !c.invert;
                }
            }
            Command::ClipCenter => {
                let bounds = app.selected_mod.and_then(|(owner, _)| app.session.owner_bounds(owner));
                if let (Some(b), Some(c)) = (bounds, app.selected_clip_mut()) {
                    match &mut c.shape {
                        session::ClipShape::Box { center, .. } => *center = b.center(),
                        _ => c.origin = b.center(),
                    }
                }
            }
            Command::ClipCrinkle => {
                if let Some(c) = app.selected_clip_mut() {
                    c.crinkle = !c.crinkle;
                }
            }
            Command::ClipShowWidget => {
                if let Some(c) = app.selected_clip_mut() {
                    c.show_widget = !c.show_widget;
                }
            }
            Command::ClipOffset | Command::ThresholdRange => {
                app.mod_edit = if self == Command::ClipOffset { ModEdit::ClipOffset } else { ModEdit::ThresholdRange };
                app.mod_edit_open = true;
            }
            Command::ThresholdAttribute(i) => {
                if let Some((name, range)) = app.threshold_choices().into_iter().nth(i as usize)
                    && let Some(t) = app.selected_threshold_mut()
                {
                    t.attribute = Some(name);
                    (t.lo, t.hi) = range;
                }
            }
            Command::ThresholdInvert => {
                if let Some(t) = app.selected_threshold_mut() {
                    t.invert = !t.invert;
                }
            }
            Command::ThresholdLog => {
                if let Some(t) = app.selected_threshold_mut() {
                    t.log = !t.log;
                }
            }
            other if other.modifier_run(app, ctx) => {}
            Command::ThresholdWhole => {
                let range = app.selected_threshold().and_then(|t| t.attribute.clone()).and_then(|a| app.threshold_range_of(&a));
                if let (Some(r), Some(t)) = (range, app.selected_threshold_mut()) {
                    (t.lo, t.hi) = r;
                }
            }
            // (The iso-surface, streamlines and displace commands were done by the arm above.)
            _ => {}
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

    /// What a plane of the selected modifier is called: Clip, Slice or Mirror.
    pub(crate) fn clip_label(&self) -> &'static str {
        match self.selected_modifier().map(|m| &m.kind) {
            Some(ModifierKind::Slice(_)) => "Slice",
            Some(ModifierKind::Mirror(_)) => "Mirror",
            _ => "Clip",
        }
    }

    /// The selected modifier, if it still exists.
    pub(crate) fn selected_modifier(&self) -> Option<&Modifier> {
        let (owner, id) = self.selected_mod?;
        self.session.modifiers_of(owner)?.iter().find(|m| m.id == id)
    }

    fn selected_modifier_mut(&mut self) -> Option<&mut Modifier> {
        let (owner, id) = self.selected_mod?;
        self.session.modifiers_of_mut(owner)?.iter_mut().find(|m| m.id == id)
    }

    /// The selected modifier's plane or box: of a clip, a slice or a mirror.
    pub(crate) fn selected_clip(&self) -> Option<&session::ClipPlane> {
        match &self.selected_modifier()?.kind {
            ModifierKind::ClipPlane(c) | ModifierKind::Slice(c) | ModifierKind::Mirror(c) => Some(c),
            _ => None,
        }
    }

    fn selected_clip_mut(&mut self) -> Option<&mut session::ClipPlane> {
        match &mut self.selected_modifier_mut()?.kind {
            ModifierKind::ClipPlane(c) | ModifierKind::Slice(c) | ModifierKind::Mirror(c) => Some(c),
            _ => None,
        }
    }

    pub(crate) fn selected_threshold(&self) -> Option<&session::Threshold> {
        match &self.selected_modifier()?.kind {
            ModifierKind::Threshold(t) => Some(t),
            _ => None,
        }
    }

    fn selected_threshold_mut(&mut self) -> Option<&mut session::Threshold> {
        match &mut self.selected_modifier_mut()?.kind {
            ModifierKind::Threshold(t) => Some(t),
            _ => None,
        }
    }

    /// The lowest and highest value of an attribute of what the selected modifier works on.
    fn threshold_range_of(&self, attribute: &str) -> Option<(f32, f32)> {
        let (owner, _) = self.selected_mod?;
        self.session.owner_attributes(owner).into_iter().find(|(n, _)| n == attribute).map(|a| a.1)
    }

    /// The attributes the selected threshold could filter by instead of the one it has, with their ranges.
    pub(crate) fn threshold_choices(&self) -> Vec<(String, (f32, f32))> {
        let Some((owner, _)) = self.selected_mod else { return vec![] };
        let current = self.selected_threshold().and_then(|t| t.attribute.clone());
        session::preferred_attribute_order(&self.session.owner_attributes(owner)).into_iter().filter(|(n, _)| Some(n) != current.as_ref()).collect()
    }

    /// The small window of a clip's offset or a threshold's range.
    pub(crate) fn modifier_edit_window(&mut self, ctx: &egui::Context) {
        if !self.mod_edit_open {
            return;
        }
        let Some((owner, id)) = self.selected_mod else {
            self.mod_edit_open = false;
            return;
        };
        let bounds = self.session.owner_bounds(owner);
        let limits = self.selected_attribute_range();
        let edit = self.mod_edit;
        let Some(m) = self.session.modifiers_of_mut(owner).and_then(|ms| ms.iter_mut().find(|m| m.id == id)) else {
            self.mod_edit_open = false;
            return;
        };
        let mut open = true;
        let title = match edit {
            ModEdit::ClipOffset => "Clip offset",
            ModEdit::ThresholdRange => "Threshold range",
            ModEdit::IsoLevels => "Iso-surface levels",
            ModEdit::StreamSeeds => "Streamline seeds",
            ModEdit::DisplaceFactor => "Displace factor",
            ModEdit::GlyphSize => "Arrow size",
            ModEdit::PathSettings => "Pathlines",
            ModEdit::StreakSettings => "Streaklines",
            ModEdit::OutlierLimits => "Outlier limits",
            ModEdit::AxesSettings => "Axes",
            ModEdit::TransformSettings => "Transform",
            ModEdit::CalcEdit => "Calculator",
            ModEdit::CompareSettings => "Compare",
        };
        let shown = egui::Window::new(title).open(&mut open).collapsible(false).resizable(false).show(ctx, |ui| match &mut m.kind {
            ModifierKind::ClipPlane(c) | ModifierKind::Slice(c) | ModifierKind::Mirror(c) => {
                let n = c.normal.try_normalize().unwrap_or(Vec3::X);
                let Some(b) = bounds else {
                    ui.label("There is nothing to measure against yet.");
                    return;
                };
                let (mut lo, mut hi) = (f32::INFINITY, f32::NEG_INFINITY);
                for i in 0..8 {
                    let corner = Vec3::new(
                        if i & 1 == 0 { b.min.x } else { b.max.x },
                        if i & 2 == 0 { b.min.y } else { b.max.y },
                        if i & 4 == 0 { b.min.z } else { b.max.z },
                    );
                    lo = lo.min(n.dot(corner));
                    hi = hi.max(n.dot(corner));
                }
                if hi > lo {
                    let before = n.dot(c.origin);
                    let mut at = before;
                    if ui.add(egui::Slider::new(&mut at, lo..=hi).text("offset")).changed() {
                        c.origin += n * (at - before);
                    }
                }
            }
            ModifierKind::Threshold(t) => {
                let speed = limits.map_or(0.01, |(a, b)| ((b - a) * 0.01).max(1e-6));
                ui.horizontal(|ui| {
                    committed_drag(ui, &mut t.lo, speed, "from ");
                    committed_drag(ui, &mut t.hi, speed, "to ");
                    if let Some(r) = limits
                        && ui.small_button("Whole range").clicked()
                    {
                        (t.lo, t.hi) = r;
                    }
                });
            }
            ModifierKind::Isosurface(x) => {
                let ranged = limits.filter(|(lo, hi)| lo.is_finite() && hi.is_finite() && hi > lo);
                for l in &mut x.levels {
                    ui.horizontal(|ui| {
                        match ranged {
                            Some((lo, hi)) => ui.add(egui::Slider::new(&mut l.value, lo..=hi).clamping(egui::SliderClamping::Never).max_decimals(6)),
                            None => ui.add(egui::DragValue::new(&mut l.value).speed(0.01)),
                        };
                        ui.add(egui::DragValue::new(&mut l.opacity).range(0.0..=1.0).speed(0.01).fixed_decimals(2).prefix("opacity "));
                    });
                }
            }
            ModifierKind::Streamlines(s) => {
                if s.jittered {
                    ui.add(egui::DragValue::new(&mut s.seeds).range(1..=MAX_STREAM_SEEDS).speed(1.0).prefix("seeds "));
                } else {
                    ui.horizontal(|ui| {
                        for (n, axis) in s.grid.iter_mut().zip(["x", "y", "z"]) {
                            ui.add(egui::DragValue::new(n).range(1..=MAX_STREAM_GRID).speed(0.1).prefix(format!("{axis} ")))
                                .on_hover_text(format!("Cells along {axis}, with a seed in the middle of each"));
                        }
                    });
                }
                if let Some(cut) = &mut s.cutoff {
                    let speed = bounds.map_or(0.01, |b| (b.max - b.min).max_element() * 0.005).max(1e-6);
                    ui.add(egui::DragValue::new(cut).range(1e-9..=1e12).speed(speed).prefix("cutoff "));
                } else {
                    ui.weak("No cutoff length (set one with the palette)");
                }
            }
            ModifierKind::Pathlines(p) => {
                ui.add(egui::DragValue::new(&mut p.count).range(1..=100_000).speed(1.0).prefix("particles "));
                ui.add(egui::DragValue::new(&mut p.length).range(1..=10_000).speed(0.5).prefix("length ").suffix(" frames"));
                ui.horizontal(|ui| {
                    ui.color_edit_button_rgb(&mut p.color);
                    ui.label("color");
                });
            }
            ModifierKind::Streaklines(s) => {
                ui.add(egui::DragValue::new(&mut s.count).range(1..=100_000).speed(1.0).prefix("lines "));
                ui.add(egui::DragValue::new(&mut s.length).range(1..=10_000).speed(0.5).prefix("stay ").suffix(" frames"));
                ui.horizontal(|ui| {
                    ui.color_edit_button_rgb(&mut s.color);
                    ui.label("color");
                });
            }
            ModifierKind::Outliers(o) => {
                ui.add(egui::DragValue::new(&mut o.reach).range(0.0..=1000.0).speed(0.01).prefix("far: ").suffix(" x the size of the rest"));
                ui.add(egui::DragValue::new(&mut o.ceiling).speed(0.1).prefix("above "));
                ui.add(egui::DragValue::new(&mut o.floor).speed(0.1).prefix("below "));
            }
            ModifierKind::Glyphs(g) => {
                ui.add(egui::DragValue::new(&mut g.scale).range(0.001..=1.0).speed(0.001).fixed_decimals(3).prefix("length "))
                    .on_hover_text("Arrow length, as a fraction of the size of the data");
                ui.add(egui::DragValue::new(&mut g.max_count).range(1..=1_000_000).speed(10.0).prefix("at most "))
                    .on_hover_text("The most arrows drawn; the data is thinned evenly");
            }
            ModifierKind::Displace(x) => {
                let speed = (x.factor.abs() * 0.01).max(0.01);
                ui.add(egui::DragValue::new(&mut x.factor).speed(speed).prefix("factor ").max_decimals(4));
            }
            ModifierKind::Axes(a) => {
                ui.horizontal(|ui| {
                    ui.label("Unit");
                    ui.add(egui::TextEdit::singleline(&mut a.unit).desired_width(60.0).hint_text("none"));
                });
                ui.horizontal(|ui| {
                    ui.add(egui::Slider::new(&mut a.size, 0.5..=4.0).text("size"));
                    ui.color_edit_button_srgb(&mut a.color);
                });
            }
            ModifierKind::Transform(t) => crate::ui::transform_fields(ui, t),
            ModifierKind::Calculator(c) => calculator_edit(ui, id, c),
            ModifierKind::Compare(c) => {
                ui.add(egui::DragValue::new(&mut c.reach).range(0.5..=20.0).speed(0.05).prefix("reach ").suffix(" x spacing").max_decimals(2));
                ui.horizontal(|ui| {
                    ui.label("Name");
                    let auto = c.difference_name();
                    ui.add(egui::TextEdit::singleline(&mut c.name).hint_text(auto).desired_width(140.0));
                });
            }
            _ => {}
        });
        if let Some(w) = shown {
            note_window(ctx, "modifier edit", w.response.rect);
        }
        self.mod_edit_open = open;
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

/// The name and the expression of a calculator, typed and applied together (a half-written expression computes nothing).
fn calculator_edit(ui: &mut egui::Ui, modifier: u64, c: &mut Calculator) {
    // The draft remembers what it was started from, so a change made elsewhere (undo) replaces it.
    let key = ui.make_persistent_id(("calculator-edit-draft", modifier));
    let mut draft: (String, String, String, String) = ui.data(|d| d.get_temp(key)).unwrap_or_default();
    if (draft.0.as_str(), draft.1.as_str()) != (c.name.as_str(), c.expr.as_str()) {
        draft = (c.name.clone(), c.expr.clone(), c.name.clone(), c.expr.clone());
    }
    ui.label("Name of the new attribute");
    let name = ui.add(egui::TextEdit::singleline(&mut draft.2).desired_width(260.0));
    ui.label("Expression");
    let expr = ui.add(egui::TextEdit::singleline(&mut draft.3).hint_text("e.g. sqrt(vx^2 + vy^2)").desired_width(260.0));
    let enter = (name.lost_focus() || expr.lost_focus()) && ui.input(|i| i.key_pressed(egui::Key::Enter));
    let parsed = kf_core::Expr::parse(&draft.3);
    if let Err(e) = &parsed
        && !draft.3.trim().is_empty()
    {
        ui.colored_label(egui::Color32::LIGHT_RED, e);
    }
    let changed = (draft.2.trim(), draft.3.trim()) != (c.name.as_str(), c.expr.as_str());
    let ready = changed && parsed.is_ok() && !draft.2.trim().is_empty();
    if ui.add_enabled(ready, egui::Button::new("Apply")).clicked() || (enter && ready) {
        c.name = draft.2.trim().to_string();
        c.expr = draft.3.trim().to_string();
        draft = (c.name.clone(), c.expr.clone(), c.name.clone(), c.expr.clone());
    }
    ui.data_mut(|d| d.insert_temp(key, draft));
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
            Command::PlotOverLine,
            Command::AutoRange,
            Command::ToggleModifier,
            Command::ClipShape(1),
            Command::ClipNormalView,
            Command::ClipFlip,
            Command::ClipOffset,
            Command::ClipCenter,
            Command::ClipCrinkle,
            Command::ClipShowWidget,
            Command::ThresholdAttribute(0),
            Command::ThresholdInvert,
            Command::ThresholdLog,
            Command::ThresholdWhole,
            Command::ThresholdRange,
            Command::IsoAttribute(0),
            Command::IsoAddLevel,
            Command::IsoRemoveLevel,
            Command::IsoLevels,
            Command::IsoSmooth,
            Command::IsoHideData,
            Command::StreamVector(0),
            Command::StreamJittered,
            Command::StreamReshuffle,
            Command::StreamBoth,
            Command::StreamShowSeeds,
            Command::StreamShowData,
            Command::StreamCutoff,
            Command::StreamShowBox,
            Command::StreamSeeds,
            Command::DisplaceVector(0),
            Command::DisplaceTrueSize,
            Command::DisplaceExaggerate,
            Command::DisplaceReverse,
            Command::DisplaceFactor,
            Command::GlyphVector(0),
            Command::GlyphNormalize,
            Command::GlyphShowData,
            Command::GlyphSize,
            Command::PathSettings,
            Command::PathShowParticles,
            Command::StreakSettings,
            Command::StreakShowParticles,
            Command::StreakShowBox,
            Command::StreakBoxFit,
            Command::OutlierBroken,
            Command::OutlierFar,
            Command::OutlierAbove,
            Command::OutlierBelow,
            Command::OutlierOutside,
            Command::OutlierAttribute(0),
            Command::OutlierLimits,
            Command::OutlierShowBox,
            Command::OutlierBoxFit,
            Command::OutlierFindFirst,
            Command::AxesBox,
            Command::AxesTicks,
            Command::AxesSettings,
            Command::TransformHandles,
            Command::TransformUniform,
            Command::TransformReset,
            Command::TransformPivot,
            Command::TransformSettings,
            Command::CalcEdit,
            Command::CompareWith(0),
            Command::CompareAttribute(0),
            Command::CompareValuesFrom,
            Command::CompareKeepOther,
            Command::CompareUncovered(0),
            Command::CompareSettings,
            Command::GradientField(0),
            Command::GradientMethod,
            Command::GradientQ,
            Command::GradientVorticity,
            Command::GradientLambda2,
            Command::GradientDivergence,
            Command::GradientTensor,
        ];
        all.extend((0..3).map(Command::LookAlong));
        all.extend((0..3).map(Command::ClipNormal));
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
