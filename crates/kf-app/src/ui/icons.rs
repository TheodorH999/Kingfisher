//! The hand-drawn icons and the buttons that carry one.
use super::*;

/// Colors sampled from a colormap for its preview.
pub(crate) const SWATCH_STOPS: usize = 48;

/// A colormap in the menu: a strip of its colors from low to high (as applied, so turned around when the map is
/// reversed) and its name.
pub(crate) fn colormap_item(ui: &mut egui::Ui, selected: bool, name: &str, colors: &[[u8; 3]], reversed: bool) -> egui::Response {
    let swatch = egui::IdSalt::new("colormap-swatch");
    let item = egui::Button::selectable(selected, (egui::Atom::custom(swatch, egui::vec2(72.0, 12.0)), name)).atom_ui(ui);
    if let Some(rect) = item.rect(swatch)
        && colors.len() > 1
    {
        let mut mesh = egui::Mesh::default();
        for k in 0..colors.len() {
            let [r, g, b] = colors[if reversed { colors.len() - 1 - k } else { k }];
            let x = egui::lerp(rect.x_range(), k as f32 / (colors.len() - 1) as f32);
            let color = egui::Color32::from_rgb(r, g, b);
            mesh.colored_vertex(egui::pos2(x, rect.top()), color);
            mesh.colored_vertex(egui::pos2(x, rect.bottom()), color);
            if k > 0 {
                let v = 2 * k as u32;
                mesh.add_triangle(v - 2, v - 1, v);
                mesh.add_triangle(v - 1, v + 1, v);
            }
        }
        ui.painter().add(mesh);
    }
    item.response
}

/// Where the icon of a closed drop-down goes: it has room for it at its left but does not say where.
pub(crate) fn closed_icon_place(ui: &egui::Ui, combo: &egui::Response) -> egui::Rect {
    let left = combo.rect.left() + ui.spacing().button_padding.x;
    egui::Rect::from_center_size(egui::pos2(left + ICON * 0.5, combo.rect.center().y), egui::vec2(ICON, ICON))
}

/// A representation of a mesh in the menu: its icon and its name.
pub(crate) fn representation_item(ui: &mut egui::Ui, selected: bool, r: Representation, name: &str) -> egui::Response {
    let place = egui::IdSalt::new("representation-item-icon");
    let item = egui::Button::selectable(selected, (egui::Atom::custom(place, egui::vec2(ICON, ICON)), name)).atom_ui(ui);
    if let Some(rect) = item.rect(place) {
        // Faded like the name when the mode cannot be chosen.
        let mut painter = ui.painter().clone();
        if !ui.is_enabled() {
            painter.multiply_opacity(0.4);
        }
        paint_representation(&painter, rect, r);
    }
    item.response
}

/// A cube seen corner-on, drawn as `r` draws a mesh: its faces filled or not, with the edges of its sharp
/// corners (the feature edges) and, where every edge shows, the diagonals that split its faces into triangles.
pub(crate) fn paint_representation(painter: &egui::Painter, rect: egui::Rect, r: Representation) {
    use egui::{Color32, Shape, Stroke};
    let at = |x: f32, y: f32| rect.min + egui::vec2(x, y) * (rect.width() / 16.0);
    let (top, ur, lr, bot, ll, ul, c) = (at(8.0, 1.0), at(14.5, 4.5), at(14.5, 11.5), at(8.0, 15.0), at(1.5, 11.5), at(1.5, 4.5), at(8.0, 8.0));
    if r == Representation::Volume {
        // Fog: faint outside, denser toward the middle.
        for (radius, alpha) in [(7.0, 50), (5.0, 80), (3.0, 130), (1.5, 220)] {
            painter.circle_filled(c, radius * rect.width() / 16.0, Color32::from_rgba_unmultiplied(160, 205, 250, alpha));
        }
        return;
    }
    let filled = matches!(r, Representation::Surface | Representation::SurfaceEdges | Representation::SurfaceFeatureEdges);
    if filled {
        // Deeper under edges, which are drawn pale to be seen on the dark panel too.
        let shades =
            if r == Representation::Surface { [(160, 205, 250), (105, 160, 220), (70, 120, 180)] } else { [(75, 130, 195), (55, 100, 155), (40, 75, 120)] };
        for (face, (red, green, blue)) in [[ul, top, ur, c], [ul, c, bot, ll], [c, ur, lr, bot]].into_iter().zip(shades) {
            painter.add(Shape::convex_polygon(face.to_vec(), Color32::from_rgb(red, green, blue), Stroke::NONE));
        }
    }
    if r == Representation::Surface {
        return;
    }
    let line = if filled { Color32::from_gray(240) } else { Color32::from_rgb(160, 205, 250) };
    let edge = Stroke::new(1.2, line);
    painter.add(Shape::closed_line(vec![top, ur, lr, bot, ll, ul], edge));
    for corner in [ul, ur, bot] {
        painter.line_segment([c, corner], edge);
    }
    if matches!(r, Representation::SurfaceEdges | Representation::Wireframe) {
        for [a, b] in [[top, c], [c, ll], [c, lr]] {
            painter.line_segment([a, b], Stroke::new(0.9, line));
        }
    }
}

/// The small button that copies the display settings (two sheets) or pastes them (a clipboard).
pub(crate) fn clipboard_button(ui: &mut egui::Ui, enabled: bool, paste: bool) -> egui::Response {
    ui.add_enabled_ui(enabled, |ui| {
        let place = egui::IdSalt::new(("clipboard-icon", paste));
        let item = egui::Button::new(egui::Atom::custom(place, egui::vec2(ICON, ICON))).atom_ui(ui);
        if let Some(rect) = item.rect(place) {
            let color = ui.style().interact(&item.response).fg_stroke.color;
            let mut painter = ui.painter().clone();
            if !ui.is_enabled() {
                painter.multiply_opacity(0.4);
            }
            paint_clipboard(&painter, rect, color, paste);
        }
        item.response
    })
    .inner
}

pub(crate) fn paint_clipboard(painter: &egui::Painter, rect: egui::Rect, color: egui::Color32, paste: bool) {
    use egui::{Rect, Shape, Stroke, StrokeKind};
    let at = |x: f32, y: f32| rect.min + egui::vec2(x, y);
    let line = Stroke::new(1.3, color);
    if paste {
        // The board with its clip, and the lines of what is on it.
        painter.add(Shape::line(vec![at(5.5, 2.5), at(3.0, 2.5), at(3.0, 14.5), at(13.0, 14.5), at(13.0, 2.5), at(10.5, 2.5)], line));
        painter.rect_filled(Rect::from_min_max(at(5.5, 1.0), at(10.5, 4.0)), 1.0, color);
        for y in [7.5, 10.5] {
            painter.line_segment([at(5.5, y), at(10.5, y)], line);
        }
    } else {
        // A sheet in front of another.
        painter.add(Shape::line(vec![at(5.0, 11.0), at(2.0, 11.0), at(2.0, 1.5), at(10.5, 1.5), at(10.5, 4.5)], line));
        painter.rect_stroke(Rect::from_min_max(at(5.0, 4.5), at(14.0, 14.5)), 1.0, line, StrokeKind::Middle);
    }
}

/// A point look in the menu: its icon and its name.
pub(crate) fn look_item(ui: &mut egui::Ui, selected: bool, look: kf_render::PointLook) -> egui::Response {
    let place = egui::IdSalt::new("look-icon");
    let item = egui::Button::selectable(selected, (egui::Atom::custom(place, egui::vec2(ICON, ICON)), look.name())).atom_ui(ui);
    if let Some(rect) = item.rect(place) {
        paint_look(ui.painter(), rect, look);
    }
    item.response
}

/// One point drawn the way `look` draws it: a flat disc, a disc with a black rim, or a ball lit from the upper
/// left.
pub(crate) fn paint_look(painter: &egui::Painter, rect: egui::Rect, look: kf_render::PointLook) {
    use kf_render::PointLook;
    let blue = egui::Color32::from_rgb(110, 190, 255);
    let (center, radius) = (rect.center(), 6.5);
    match look {
        PointLook::Disc => {
            painter.circle_filled(center, radius, blue);
        }
        PointLook::Outlined => {
            // A thin pale edge around the black rim, which would else be lost on a dark menu.
            painter.circle_filled(center, radius + 0.8, egui::Color32::from_gray(150));
            painter.circle_filled(center, radius, egui::Color32::BLACK);
            painter.circle_filled(center, radius - 2.0, blue);
        }
        PointLook::Sphere => {
            painter.add(ball(center, radius, blue));
        }
    }
}

/// A disc shaded like a lit ball: brightest up and to the left of the middle, dark at the rim.
pub(crate) fn ball(center: egui::Pos2, radius: f32, color: egui::Color32) -> egui::Mesh {
    const AROUND: u32 = 20;
    let shade = |k: f32| egui::Color32::from_rgb((color.r() as f32 * k) as u8, (color.g() as f32 * k) as u8, (color.b() as f32 * k) as u8);
    let light = center + egui::vec2(-0.35, -0.4) * radius;
    let mut mesh = egui::Mesh::default();
    mesh.colored_vertex(light, egui::Color32::from_rgb(235, 248, 255));
    // A ring between the highlight and the rim, then the rim.
    for (t, color) in [(0.5, shade(0.85)), (1.0, shade(0.28))] {
        for k in 0..AROUND {
            let a = k as f32 / AROUND as f32 * std::f32::consts::TAU;
            let rim = center + egui::vec2(a.cos(), a.sin()) * radius;
            mesh.colored_vertex(light + (rim - light) * t, color);
        }
    }
    for k in 0..AROUND {
        let n = (k + 1) % AROUND;
        let (a, b, c, d) = (1 + k, 1 + n, 1 + AROUND + k, 1 + AROUND + n);
        mesh.add_triangle(0, a, b);
        mesh.add_triangle(a, c, d);
        mesh.add_triangle(a, d, b);
    }
    mesh
}

/// A square button showing a curved arrow: undo points back (counter-clockwise), redo forward.
/// Drawn from lines so it looks the same on every machine, whatever the fonts have.
/// The buttons of the timeline.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) enum Transport {
    First,
    Previous,
    Play,
    Pause,
    Next,
    Last,
}

/// A timeline button drawn as the usual play, pause and skip symbols.
pub(crate) fn transport_button(ui: &mut egui::Ui, kind: Transport) -> egui::Response {
    use egui::{Shape, Stroke, pos2, vec2};
    let (rect, response) = ui.allocate_exact_size(vec2(28.0, 22.0), egui::Sense::click());
    if ui.is_rect_visible(rect) {
        let visuals = ui.style().interact(&response);
        ui.painter().rect_filled(rect, visuals.corner_radius, visuals.weak_bg_fill);
        let c = rect.center();
        let colour = visuals.fg_stroke.color;
        let tri = |x: f32, dir: f32| {
            Shape::convex_polygon(vec![pos2(x + dir * 4.0, c.y), pos2(x - dir * 3.0, c.y - 5.0), pos2(x - dir * 3.0, c.y + 5.0)], colour, Stroke::NONE)
        };
        let bar = |x: f32| Shape::rect_filled(egui::Rect::from_center_size(pos2(x, c.y), vec2(2.2, 10.0)), 0.5, colour);
        let shapes = match kind {
            Transport::Play => vec![tri(c.x + 0.5, 1.0)],
            Transport::Pause => vec![bar(c.x - 3.0), bar(c.x + 3.0)],
            Transport::Previous => vec![bar(c.x - 4.0), tri(c.x + 1.5, -1.0)],
            Transport::Next => vec![tri(c.x - 1.5, 1.0), bar(c.x + 4.0)],
            Transport::First => vec![bar(c.x - 6.0), tri(c.x - 0.5, -1.0), tri(c.x + 5.0, -1.0)],
            Transport::Last => vec![tri(c.x - 5.0, 1.0), tri(c.x + 0.5, 1.0), bar(c.x + 6.0)],
        };
        ui.painter().extend(shapes);
    }
    response
}

/// The button of the render window: a camera and the word, marked while the window is open.
pub(crate) fn render_button(ui: &mut egui::Ui, open: bool) -> egui::Response {
    use egui::{Stroke, pos2, vec2};
    let font = egui::TextStyle::Button.resolve(ui.style());
    let word = ui.painter().layout_no_wrap("Render".into(), font, ui.visuals().text_color());
    let (rect, response) = ui.allocate_exact_size(vec2(word.size().x + 32.0, 22.0), egui::Sense::click());
    if ui.is_rect_visible(rect) {
        let visuals = ui.style().interact(&response);
        let fill = if open { ui.visuals().selection.bg_fill } else { visuals.weak_bg_fill };
        ui.painter().rect_filled(rect, visuals.corner_radius, fill);
        let colour = visuals.fg_stroke.color;
        let stroke = Stroke::new(1.4, colour);
        let c = pos2(rect.left() + 13.0, rect.center().y + 1.0);
        // The body, the hump with the viewfinder on top of it, and the lens.
        ui.painter().rect_stroke(egui::Rect::from_center_size(c, vec2(16.0, 11.0)), 2.0, stroke, egui::StrokeKind::Middle);
        ui.painter().line(vec![c + vec2(-4.0, -5.5), c + vec2(-2.5, -8.0), c + vec2(2.5, -8.0), c + vec2(4.0, -5.5)], stroke);
        ui.painter().circle_stroke(c, 3.0, stroke);
        ui.painter().galley_with_override_text_color(pos2(rect.left() + 26.0, rect.center().y - word.size().y * 0.5), word, colour);
    }
    response
}

/// A clock, for the undo history; marked while that window is open.
pub(crate) fn history_button(ui: &mut egui::Ui, open: bool) -> egui::Response {
    use egui::{Stroke, vec2};
    let (rect, response) = ui.allocate_exact_size(vec2(24.0, 22.0), egui::Sense::click());
    if ui.is_rect_visible(rect) {
        let visuals = ui.style().interact(&response);
        if open {
            ui.painter().rect_filled(rect.expand(1.0), visuals.corner_radius, ui.visuals().selection.bg_fill);
        } else if response.hovered() || response.has_focus() {
            ui.painter().rect_filled(rect.expand(1.0), visuals.corner_radius, visuals.weak_bg_fill);
        }
        // A clock face with its two hands.
        let stroke = Stroke::new(1.6, visuals.fg_stroke.color);
        let c = rect.center();
        ui.painter().circle_stroke(c, 7.0, stroke);
        ui.painter().line_segment([c, c + vec2(0.0, -4.5)], stroke);
        ui.painter().line_segment([c, c + vec2(3.5, 1.5)], stroke);
    }
    response
}

/// An undo or redo arrow.
pub(crate) fn arrow_button(ui: &mut egui::Ui, redo: bool, enabled: bool) -> egui::Response {
    use egui::{Shape, Stroke, pos2, vec2};
    let (rect, response) = ui.allocate_exact_size(vec2(24.0, 22.0), if enabled { egui::Sense::click() } else { egui::Sense::hover() });
    if ui.is_rect_visible(rect) {
        let visuals = ui.style().interact(&response);
        if enabled && (response.hovered() || response.has_focus()) {
            ui.painter().rect_filled(rect.expand(1.0), visuals.corner_radius, visuals.weak_bg_fill);
        }
        let colour = if enabled { visuals.fg_stroke.color } else { ui.visuals().text_color().gamma_multiply(0.35) };
        let stroke = Stroke::new(1.6, colour);
        // Mirror around the middle for redo.
        let (c, r, flip) = (rect.center() + vec2(0.0, 1.0), 6.0, if redo { -1.0 } else { 1.0 });
        let at = |deg: f32| {
            let a = deg.to_radians();
            pos2(c.x + flip * r * a.cos(), c.y - r * a.sin())
        };
        // From the lower right, over the top, down the left side; the arrow head sits at the end, pointing down.
        let arc: Vec<egui::Pos2> = (-30..=180).step_by(15).map(|d| at(d as f32)).collect();
        let end = *arc.last().unwrap();
        ui.painter().add(Shape::line(arc, stroke));
        ui.painter().add(Shape::convex_polygon(
            // Symmetric about the vertical, so the same for undo and redo.
            vec![end + vec2(-3.6, -0.5), end + vec2(3.6, -0.5), end + vec2(0.0, 4.5)],
            colour,
            Stroke::NONE,
        ));
    }
    response
}

/// Draw a wrench into the 16 x 16 square centred on `centre`: an open-ended head and a handle.
pub(crate) fn draw_wrench(painter: &egui::Painter, centre: egui::Pos2, colour: egui::Color32) {
    use egui::{Shape, Stroke, pos2, vec2};
    let origin = centre - vec2(8.0, 8.0);
    let at = |x: f32, y: f32| origin + vec2(x, y);
    // The head: a ring open toward the upper right, where the jaws are.
    let (c, r) = ((10.4, 5.6), 3.3);
    let ring: Vec<egui::Pos2> = (75..=375)
        .step_by(15)
        .map(|deg| {
            let a = (deg as f32).to_radians();
            at(c.0 + r * a.cos(), c.1 - r * a.sin())
        })
        .collect();
    painter.add(Shape::line(ring, Stroke::new(1.7, colour)));
    // The handle runs from the ring's lower left corner to the bottom left of the icon.
    let d = r * std::f32::consts::FRAC_1_SQRT_2;
    let join = pos2(at(c.0, c.1).x - d, at(c.0, c.1).y + d);
    painter.line_segment([join, at(3.2, 12.8)], Stroke::new(2.6, colour));
    painter.circle_filled(at(3.2, 12.8), 1.3, colour);
}

/// A menu button with a wrench on it: it opens the list of modifiers to add.
pub(crate) fn modifier_button(ui: &mut egui::Ui, add_contents: impl FnOnce(&mut egui::Ui)) -> (egui::Response, Option<egui::InnerResponse<()>>) {
    let button = egui::Button::new("").min_size(egui::vec2(24.0, ui.spacing().interact_size.y));
    let (response, inner) = egui::containers::menu::MenuButton::from_button(button).ui(ui, add_contents);
    let colour = ui.style().interact(&response).fg_stroke.color;
    draw_wrench(ui.painter(), response.rect.center(), colour);
    (response, inner)
}

/// The same button before there is anything to modify, greyed out.
pub(crate) fn modifier_button_disabled(ui: &mut egui::Ui) -> egui::Response {
    let button = egui::Button::new("").min_size(egui::vec2(24.0, ui.spacing().interact_size.y));
    let response = ui.add_enabled(false, button);
    draw_wrench(ui.painter(), response.rect.center(), ui.visuals().widgets.noninteractive.fg_stroke.color.gamma_multiply(0.5));
    response
}

/// Side of the square icons.
pub(crate) const ICON: f32 = 16.0;

/// A filled dot drawn as a small polygon. (egui's `circle_filled` samples a glyph-atlas texture
/// for tiny circles; polygons keep icons self-contained and identical everywhere.)
pub(crate) fn dot(painter: &egui::Painter, center: egui::Pos2, radius: f32, color: egui::Color32) {
    let points = (0..10)
        .map(|k| {
            let a = k as f32 / 10.0 * std::f32::consts::TAU;
            center + egui::vec2(a.cos(), a.sin()) * radius
        })
        .collect();
    painter.add(egui::Shape::convex_polygon(points, color, egui::Stroke::NONE));
}

/// The visibility toggle: an open eye when shown, a slashed one when hidden. `dimmed` draws it
/// faded, for something whose own switch is on but that is hidden by its group.
pub(crate) fn eye_toggle(ui: &mut egui::Ui, visible: &mut bool, dimmed: bool) -> egui::Response {
    eye_toggle_hint(ui, visible, dimmed, ("Visible. Click to hide.", "Hidden. Click to show."))
}

/// [`eye_toggle`] with its own tooltip texts for the on and off state.
pub(crate) fn eye_toggle_hint(ui: &mut egui::Ui, visible: &mut bool, dimmed: bool, hints: (&str, &str)) -> egui::Response {
    use egui::{Shape, Stroke};
    let size = egui::vec2(CHECK_W - 2.0, ICON + 4.0);
    let (rect, mut response) = ui.allocate_exact_size(size, egui::Sense::click());
    if response.clicked() {
        *visible = !*visible;
        response.mark_changed();
    }
    let painter = ui.painter();
    if response.hovered() {
        painter.rect_filled(rect, 4.0, ui.visuals().widgets.hovered.weak_bg_fill);
    }
    let mut ink = ui.visuals().strong_text_color();
    if dimmed {
        ink = ink.gamma_multiply(0.5);
    }
    if !*visible {
        ink = ink.gamma_multiply(0.45);
    }
    let stroke = Stroke::new(1.4, ink);
    let at = |x: f32, y: f32| rect.center() + egui::vec2(x, y); // x, y measured from the centre
    // Almond outline: two arcs meeting at the corners of the eye.
    let n = 14;
    let (half_w, half_h) = (7.0, 4.6);
    let lens = |sign: f32| {
        (0..=n).map(move |k| {
            let x = -1.0 + 2.0 * k as f32 / n as f32;
            at(x * half_w, sign * half_h * (1.0 - x * x))
        })
    };
    let outline: Vec<egui::Pos2> = lens(-1.0).chain(lens(1.0).collect::<Vec<_>>().into_iter().rev()).collect();
    painter.add(Shape::closed_line(outline, stroke));
    if *visible {
        dot(painter, at(0.0, 0.0), 2.4, ink);
    } else {
        painter.line_segment([at(-6.0, 6.0), at(6.0, -6.0)], Stroke::new(1.6, ink));
    }
    response.on_hover_text(if *visible { hints.0 } else { hints.1 })
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Icon {
    /// An axes modifier.
    Axes,
    Folder,
    Arrow,
    /// A face orientation modifier.
    Faces,
    /// A displace modifier.
    Displace,
    /// A compare modifier.
    Compare,
    /// A calculator modifier.
    Calc,
    Points,
    Mesh,
    /// A clip plane modifier.
    Plane,
    /// A slice modifier.
    Slice,
    /// A mirror modifier.
    Mirror,
    /// An iso-surface modifier.
    Iso,
    /// An element quality modifier.
    Quality,
    /// A transform modifier.
    Move,
    /// Opening data.
    File,
    /// A ruler in the view.
    Ruler,
    /// A protractor in the view.
    Protractor,
    /// A size modifier.
    Size,
    /// A volume mesh of hexahedra (or other cells that are not all tetrahedra).
    Hexes,
    /// A volume mesh of tetrahedra.
    Tets,
    /// A threshold modifier.
    Funnel,
    /// A pathlines modifier.
    Path,
    /// A streamlines modifier.
    Streamlines,
    /// A streaklines modifier (a placeholder drawing).
    Streak,
    Outlier,
    /// A gradient modifier (the nabla).
    Gradient,
    /// An integral modifier (the integral sign).
    Integral,
    /// The curves over time (a plot with a clock).
    Plot,
    /// The values along a line (a plot with the line they are read on).
    LinePlot,
    /// A line to plot along: a dashed stroke with a dot at either end.
    Line,
    /// A command of the command palette (a prompt).
    Command,
    /// A file from the list of those opened before (a page with a clock).
    RecentFile,
    /// Not loaded yet, so the kind isn't known.
    Pending,
}

/// Which icon represents a dataset: point cloud or mesh once loaded, a blank page before.
pub(crate) fn dataset_icon(d: &Dataset) -> Icon {
    if d.object.is_none() {
        Icon::Pending
    } else if d.is_points() {
        Icon::Points
    } else {
        match d.volume_is_tetrahedral() {
            Some(true) => Icon::Tets,
            Some(false) => Icon::Hexes,
            None => Icon::Mesh,
        }
    }
}

/// Draw a small vector icon (no font glyphs involved, so it renders the same everywhere).
pub(crate) fn icon(ui: &mut egui::Ui, kind: Icon) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(egui::vec2(ICON, ICON), egui::Sense::hover());
    paint_icon(ui, rect, kind);
    response
}

/// The icon a modifier is shown with.
pub(crate) fn modifier_icon(which: NewModifier) -> Icon {
    match which {
        NewModifier::ClipPlane => Icon::Plane,
        NewModifier::Slice => Icon::Slice,
        NewModifier::Mirror => Icon::Mirror,
        NewModifier::Isosurface => Icon::Iso,
        NewModifier::Quality => Icon::Quality,
        NewModifier::Transform => Icon::Move,
        NewModifier::Threshold => Icon::Funnel,
        NewModifier::Glyphs => Icon::Arrow,
        NewModifier::Calculator => Icon::Calc,
        NewModifier::Axes => Icon::Axes,
        NewModifier::FaceOrientation => Icon::Faces,
        NewModifier::Size => Icon::Size,
        NewModifier::Pathlines => Icon::Path,
        NewModifier::Displace => Icon::Displace,
        NewModifier::Streaklines => Icon::Streak,
        NewModifier::Streamlines => Icon::Streamlines,
        NewModifier::Outliers => Icon::Outlier,
        NewModifier::Compare => Icon::Compare,
        NewModifier::Gradient => Icon::Gradient,
        NewModifier::Integrate => Icon::Integral,
    }
}

pub(crate) fn paint_icon(ui: &egui::Ui, rect: egui::Rect, kind: Icon) {
    use egui::{Color32, Rect, Shape, Stroke};
    let painter = ui.painter();
    let at = |x: f32, y: f32| rect.min + egui::vec2(x, y); // coordinates inside the 16x16 box
    match kind {
        Icon::Folder => {
            let amber = Color32::from_rgb(235, 190, 70);
            painter.rect_filled(Rect::from_min_max(at(1.0, 2.5), at(7.5, 6.5)), 1.5, amber.gamma_multiply(0.8)); // tab
            painter.rect_filled(Rect::from_min_max(at(1.0, 4.5), at(15.0, 13.5)), 2.0, amber); // body
        }
        Icon::Points => {
            let blue = Color32::from_rgb(110, 190, 255);
            for (x, y, r) in
                [(3.0, 4.0, 1.5), (8.0, 2.5, 1.7), (12.5, 5.0, 1.5), (5.5, 8.5, 1.8), (10.5, 9.0, 1.6), (3.0, 12.5, 1.6), (8.0, 13.0, 1.4), (13.0, 12.5, 1.7)]
            {
                dot(painter, at(x, y), r, blue);
            }
        }
        Icon::Mesh => {
            // A cube seen corner-on: outline hexagon plus the three edges meeting at the centre.
            let line = Color32::from_rgb(150, 195, 240);
            let stroke = Stroke::new(1.2, line);
            let (top, ur, lr, bot, ll, ul, c) = (at(8.0, 1.5), at(14.0, 4.8), at(14.0, 11.2), at(8.0, 14.5), at(2.0, 11.2), at(2.0, 4.8), at(8.0, 8.0));
            painter.add(Shape::convex_polygon(vec![top, ur, lr, bot, ll, ul], line.gamma_multiply(0.25), stroke));
            for corner in [ul, ur, bot] {
                painter.line_segment([c, corner], stroke);
            }
        }
        // Follows assets/icons/clip_plane.svg (24 x 24 there, 16 x 16 here).
        Icon::Plane => {
            let cyan = Color32::from_rgb(103, 201, 232);
            let p = |x: f32, y: f32| at(x * 2.0 / 3.0, y * 2.0 / 3.0);
            let edge = Stroke::new(0.95, cyan);
            let poly = |pts: &[(f32, f32)], alpha: f32| Shape::convex_polygon(pts.iter().map(|&(x, y)| p(x, y)).collect(), cyan.gamma_multiply(alpha), edge);
            painter.add(poly(&[(2.5, 20.14), (13.39, 22.75), (13.39, 17.83), (5.47, 8.35), (2.5, 7.64)], 0.14));
            painter.add(poly(&[(2.5, 7.64), (5.47, 8.35), (15.27, 5.15), (10.13, 3.91)], 0.24));
            painter.add(poly(&[(13.39, 22.75), (21.02, 19.02), (21.02, 12.02), (13.39, 17.83)], 0.06));
            painter.add(poly(&[(13.39, 17.83), (21.02, 12.02), (15.27, 5.15), (5.47, 8.35)], 0.7));
            painter.line_segment([p(13.79, 10.84), p(19.75, 3.43)], edge);
            painter.add(Shape::convex_polygon(vec![p(21.5, 1.25), p(21.07, 4.5), p(18.42, 2.37)], cyan, Stroke::NONE));
        }
        Icon::Slice => {
            // The tilted square with an arrow along its normal, in the colour of the slice's line.
            let gold = Color32::from_rgb(255, 200, 60);
            let quad = vec![at(1.5, 10.0), at(9.5, 13.5), at(14.5, 7.0), at(6.5, 3.5)];
            painter.add(Shape::convex_polygon(quad, gold.gamma_multiply(0.3), Stroke::new(1.1, gold)));
            painter.line_segment([at(8.0, 8.5), at(8.0, 0.8)], Stroke::new(1.2, gold));
        }
        Icon::Quality => {
            // A good triangle with three equal edges, in green, and a worse one, tall and thin, in orange (the face
            // orientation icon has green and red).
            let (green, red) = (Color32::from_rgb(110, 210, 120), Color32::from_rgb(255, 160, 50));
            painter.add(Shape::convex_polygon(vec![at(1.0, 13.5), at(8.5, 13.5), at(4.75, 7.0)], green.gamma_multiply(0.4), Stroke::new(1.3, green)));
            painter.add(Shape::convex_polygon(vec![at(10.0, 13.5), at(14.5, 13.5), at(11.5, 2.5)], red.gamma_multiply(0.4), Stroke::new(1.3, red)));
        }
        Icon::Iso => {
            // A lumpy surface with the contour line of a level around it.
            let teal = Color32::from_rgb(90, 210, 190);
            let blob: Vec<egui::Pos2> = (0..12)
                .map(|k| {
                    let a = k as f32 / 12.0 * std::f32::consts::TAU;
                    let r = 5.6 + 1.3 * (3.0 * a).sin();
                    at(8.0 + r * a.cos(), 8.0 + 0.85 * r * a.sin())
                })
                .collect();
            painter.add(Shape::convex_polygon(blob, teal.gamma_multiply(0.35), Stroke::new(1.3, teal)));
            painter.line_segment([at(4.5, 9.0), at(11.5, 6.5)], Stroke::new(1.0, teal.gamma_multiply(0.8)));
            painter.line_segment([at(6.0, 11.0), at(10.5, 9.5)], Stroke::new(1.0, teal.gamma_multiply(0.6)));
        }
        Icon::Mirror => {
            // A shape and its image on the other side of a dashed line.
            let (blue, dim) = (Color32::from_rgb(110, 190, 255), Color32::from_rgb(110, 190, 255).gamma_multiply(0.45));
            painter.add(Shape::convex_polygon(vec![at(1.5, 12.5), at(6.5, 3.5), at(6.5, 12.5)], blue.gamma_multiply(0.5), Stroke::new(1.2, blue)));
            painter.add(Shape::convex_polygon(vec![at(14.5, 12.5), at(9.5, 3.5), at(9.5, 12.5)], dim.gamma_multiply(0.5), Stroke::new(1.2, dim)));
            for y in [1.5, 5.0, 8.5, 12.0] {
                painter.line_segment([at(8.0, y), at(8.0, y + 2.0)], Stroke::new(1.0, Color32::from_gray(190)));
            }
        }
        Icon::File | Icon::RecentFile => {
            // A page with a folded corner.
            let grey = Color32::from_rgb(190, 205, 225);
            painter.add(Shape::convex_polygon(
                vec![at(3.0, 1.5), at(9.5, 1.5), at(13.0, 5.0), at(13.0, 14.5), at(3.0, 14.5)],
                grey.gamma_multiply(0.25),
                Stroke::new(1.2, grey),
            ));
            painter.add(Shape::line(vec![at(9.5, 1.5), at(9.5, 5.0), at(13.0, 5.0)], Stroke::new(1.0, grey)));
            for y in [8.0, 10.5, 13.0] {
                painter.line_segment([at(5.0, y), at(11.0, y)], Stroke::new(0.9, grey.gamma_multiply(0.7)));
            }
            if kind == Icon::RecentFile {
                clock_badge(painter, ui, at(4.2, 12.2), at(8.0, 12.2).x - at(4.2, 12.2).x);
            }
        }
        // Follows assets/icons/size.svg (24 x 24 there, 16 x 16 here): a ruler with a slide, turned.
        Icon::Size => {
            let grey = Color32::from_rgb(185, 190, 201);
            // The picture is drawn upright and then turned by 140 degrees about its middle.
            let (sin, cos) = 140f32.to_radians().sin_cos();
            let p = |x: f32, y: f32| {
                let (x, y) = (x - 12.5, y - 11.0);
                let (x, y) = (x * cos - y * sin, x * sin + y * cos);
                at((x + 12.0) * 2.0 / 3.0, (y + 12.0) * 2.0 / 3.0)
            };
            let poly = |pts: &[(f32, f32)], alpha: f32| {
                Shape::convex_polygon(pts.iter().map(|&(x, y)| p(x, y)).collect(), grey.gamma_multiply(alpha), Stroke::new(0.9, grey))
            };
            painter.add(poly(&[(2.0, 6.0), (23.0, 6.0), (23.0, 9.6), (2.0, 9.6)], 0.18));
            for (x, y) in [(15.2, 6.7), (16.5, 7.5), (17.8, 6.7), (19.1, 7.5), (20.4, 6.7), (21.7, 7.5)] {
                painter.line_segment([p(x, 8.4), p(x, y)], Stroke::new(0.6, grey));
            }
            painter.add(poly(&[(2.0, 9.6), (2.0, 14.2), (4.8, 19.0), (4.8, 9.6)], 0.32));
            painter.add(poly(&[(9.2, 5.0), (13.8, 5.0), (13.8, 10.6), (9.2, 10.6)], 0.32));
            painter.add(poly(&[(9.2, 10.6), (9.2, 19.0), (12.0, 14.2), (12.0, 10.6)], 0.32));
        }
        Icon::Ruler => {
            // A slanted bar with ticks along one edge.
            let orange = Color32::from_rgb(255, 176, 64);
            painter.add(Shape::convex_polygon(
                vec![at(1.0, 11.5), at(11.5, 1.0), at(15.0, 4.5), at(4.5, 15.0)],
                orange.gamma_multiply(0.25),
                Stroke::new(1.2, orange),
            ));
            for k in 0..4 {
                let t = 0.18 + 0.2 * k as f32;
                let p0 = at(1.0 + 10.5 * t + 0.0, 11.5 - 10.5 * t);
                let len = if k % 2 == 0 { 3.2 } else { 2.0 };
                painter.line_segment([p0, p0 + egui::vec2(len * 0.7, len * 0.7)], Stroke::new(1.0, orange));
            }
        }
        Icon::Line => {
            let orange = Color32::from_rgb(240, 150, 90);
            painter.line_segment([at(3.0, 13.0), at(13.0, 3.0)], Stroke::new(1.6, orange));
            dot(painter, at(3.0, 13.0), 1.9, orange);
            dot(painter, at(13.0, 3.0), 1.9, orange);
        }
        Icon::Protractor => {
            // A half disc with ticks around its rim.
            let orange = Color32::from_rgb(255, 176, 64);
            let rim = |degrees: f32, radius: f32| {
                let (sin, cos) = degrees.to_radians().sin_cos();
                at(8.0 + radius * cos, 12.0 - radius * sin)
            };
            painter.add(Shape::convex_polygon((0..=16).map(|k| rim(k as f32 * 11.25, 7.5)).collect(), orange.gamma_multiply(0.25), Stroke::new(1.2, orange)));
            for degrees in [30.0, 60.0, 90.0, 120.0, 150.0] {
                painter.line_segment([rim(degrees, 7.5), rim(degrees, 5.0)], Stroke::new(1.0, orange));
            }
            painter.circle_filled(at(8.0, 12.0), 1.3, orange);
        }
        Icon::Move => {
            // Arrows to the sides and up, and a ring: move, turn, scale.
            let green = Color32::from_rgb(150, 210, 120);
            let red = Color32::from_rgb(235, 100, 100);
            let blue = Color32::from_rgb(110, 160, 245);
            painter.circle_stroke(at(8.0, 8.0), 5.0, Stroke::new(1.3, Color32::from_gray(225)));
            painter.line_segment([at(8.0, 8.0), at(8.0, 0.8)], Stroke::new(1.5, blue));
            painter.add(Shape::convex_polygon(vec![at(8.0, 0.2), at(6.2, 2.8), at(9.8, 2.8)], blue, Stroke::NONE));
            painter.line_segment([at(8.0, 8.0), at(15.2, 8.0)], Stroke::new(1.5, red));
            painter.add(Shape::convex_polygon(vec![at(15.8, 8.0), at(13.2, 6.2), at(13.2, 9.8)], red, Stroke::NONE));
            painter.line_segment([at(8.0, 8.0), at(3.0, 13.0)], Stroke::new(1.5, green));
        }
        // The next two follow assets/icons/hex_mesh.svg and tet_mesh.svg (24 x 24 there, 16 x 16 here).
        Icon::Hexes => {
            let blue = Color32::from_rgb(140, 196, 255);
            let p = |x: f32, y: f32| at(x * 2.0 / 3.0, y * 2.0 / 3.0);
            let face = Stroke::new(1.0, blue);
            let thin = Stroke::new(0.65, blue.gamma_multiply(0.85));
            painter.add(Shape::convex_polygon(vec![p(12.0, 3.0), p(20.0, 7.5), p(12.0, 12.0), p(4.0, 7.5)], blue.gamma_multiply(0.38), face));
            painter.add(Shape::convex_polygon(vec![p(4.0, 7.5), p(12.0, 12.0), p(12.0, 21.0), p(4.0, 16.5)], blue.gamma_multiply(0.22), face));
            painter.add(Shape::convex_polygon(vec![p(12.0, 12.0), p(20.0, 7.5), p(20.0, 16.5), p(12.0, 21.0)], blue.gamma_multiply(0.10), face));
            for (a, b) in [
                ((16.0, 5.25), (8.0, 9.75)),
                ((8.0, 5.25), (16.0, 9.75)),
                ((8.0, 9.75), (8.0, 18.75)),
                ((4.0, 12.0), (12.0, 16.5)),
                ((16.0, 9.75), (16.0, 18.75)),
                ((12.0, 16.5), (20.0, 12.0)),
            ] {
                painter.line_segment([p(a.0, a.1), p(b.0, b.1)], thin);
            }
        }
        Icon::Tets => {
            let blue = Color32::from_rgb(140, 196, 255);
            let p = |x: f32, y: f32| at(x * 2.0 / 3.0, y * 2.0 / 3.0);
            let face = Stroke::new(1.0, blue);
            let thin = Stroke::new(0.65, blue.gamma_multiply(0.85));
            painter.extend(Shape::dashed_line(&[p(3.0, 17.5), p(21.0, 16.0)], Stroke::new(0.6, blue.gamma_multiply(0.45)), 1.1, 0.9));
            painter.add(Shape::convex_polygon(vec![p(12.0, 3.0), p(3.0, 17.5), p(11.0, 21.5)], blue.gamma_multiply(0.32), face));
            painter.add(Shape::convex_polygon(vec![p(12.0, 3.0), p(11.0, 21.5), p(21.0, 16.0)], blue.gamma_multiply(0.12), face));
            for tri in [[(7.5, 10.25), (11.5, 12.25), (7.0, 19.5)], [(11.5, 12.25), (16.5, 9.5), (16.0, 18.75)]] {
                let mut pts: Vec<egui::Pos2> = tri.iter().map(|&(x, y)| p(x, y)).collect();
                pts.push(pts[0]);
                painter.add(Shape::line(pts, thin));
            }
        }
        // Follows assets/icons/threshold.svg: a wave with a dashed level; the part above it is kept.
        Icon::Funnel => {
            const WAVE: [(f32, f32); 39] = [
                (2.5, 14.74),
                (3.0, 14.46),
                (3.5, 13.96),
                (4.0, 13.14),
                (4.5, 11.94),
                (5.0, 10.36),
                (5.5, 8.52),
                (6.0, 6.67),
                (6.5, 5.13),
                (7.0, 4.24),
                (7.5, 4.23),
                (8.0, 5.16),
                (8.5, 6.87),
                (9.0, 9.09),
                (9.5, 11.5),
                (10.0, 13.84),
                (10.5, 15.92),
                (11.0, 17.63),
                (11.5, 18.9),
                (12.0, 19.7),
                (12.5, 19.99),
                (13.0, 19.79),
                (13.5, 19.1),
                (14.0, 17.96),
                (14.5, 16.44),
                (15.0, 14.59),
                (15.5, 12.54),
                (16.0, 10.5),
                (16.5, 8.74),
                (17.0, 7.56),
                (17.5, 7.18),
                (18.0, 7.62),
                (18.5, 8.72),
                (19.0, 10.16),
                (19.5, 11.63),
                (20.0, 12.87),
                (20.5, 13.78),
                (21.0, 14.36),
                (21.5, 14.7),
            ];
            let pink = Color32::from_rgb(236, 116, 181);
            let p = |(x, y): (f32, f32)| at(x * 2.0 / 3.0, y * 2.0 / 3.0);
            painter.extend(Shape::dashed_line(&[p((1.8, 12.0)), p((22.2, 12.0))], Stroke::new(0.7, pink), 1.1, 0.8));
            // Cut the wave where it crosses the level (y = 12): runs above it (y smaller) and below it.
            let mut runs: Vec<(bool, Vec<(f32, f32)>)> = vec![];
            for w in WAVE.windows(2) {
                let (a, b) = (w[0], w[1]);
                let above = |q: (f32, f32)| q.1 < 12.0;
                if runs.last().is_none_or(|r| r.0 != above(a)) {
                    runs.push((above(a), vec![a]));
                }
                if above(a) != above(b) {
                    let cross = (a.0 + (b.0 - a.0) * (12.0 - a.1) / (b.1 - a.1), 12.0);
                    runs.last_mut().unwrap().1.push(cross);
                    runs.push((above(b), vec![cross]));
                }
                runs.last_mut().unwrap().1.push(b);
            }
            for (above, pts) in runs {
                let screen: Vec<egui::Pos2> = pts.iter().map(|&q| p(q)).collect();
                if above {
                    painter.add(Shape::convex_polygon(screen.clone(), pink.gamma_multiply(0.3), Stroke::NONE));
                    painter.add(Shape::line(screen, Stroke::new(1.2, pink)));
                } else {
                    painter.add(Shape::line(screen, Stroke::new(0.8, pink.gamma_multiply(0.4))));
                }
            }
        }
        Icon::Calc => {
            // f(x), drawn from strokes: an f with a crossbar, a bracket, an x and a bracket.
            let violet = Color32::from_rgb(190, 150, 235);
            let stroke = Stroke::new(1.25, violet);
            let line = |pts: &[(f32, f32)]| painter.add(Shape::line(pts.iter().map(|&(x, y)| at(x, y)).collect(), stroke));
            line(&[(3.6, 14.0), (3.9, 8.5), (4.3, 5.0), (5.4, 2.8), (7.0, 2.4)]);
            line(&[(1.8, 7.2), (5.6, 7.2)]);
            line(&[(8.4, 3.6), (7.6, 6.2), (7.6, 9.8), (8.4, 12.4)]);
            line(&[(9.4, 6.8), (12.4, 11.6)]);
            line(&[(12.4, 6.8), (9.4, 11.6)]);
            line(&[(13.6, 3.6), (14.4, 6.2), (14.4, 9.8), (13.6, 12.4)]);
        }
        Icon::Axes => {
            // Two axes meeting in a corner, with ticks.
            let stroke = Stroke::new(1.4, Color32::from_rgb(190, 200, 215));
            painter.line_segment([at(3.0, 2.0), at(3.0, 13.0)], stroke);
            painter.line_segment([at(3.0, 13.0), at(14.0, 13.0)], stroke);
            for k in 1..=3 {
                let d = 3.2 * k as f32;
                painter.line_segment([at(1.0, 13.0 - d), at(3.0, 13.0 - d)], stroke);
                painter.line_segment([at(3.0 + d, 13.0), at(3.0 + d, 15.0)], stroke);
            }
        }
        Icon::Faces => {
            // Two triangles: the front side green, the back side red.
            let (green, red) = (Color32::from_rgb(90, 200, 100), Color32::from_rgb(225, 90, 80));
            painter.add(Shape::convex_polygon(vec![at(1.5, 13.0), at(9.0, 13.0), at(1.5, 3.0)], green.gamma_multiply(0.6), Stroke::new(1.0, green)));
            painter.add(Shape::convex_polygon(vec![at(14.5, 3.0), at(7.0, 3.0), at(14.5, 13.0)], red.gamma_multiply(0.6), Stroke::new(1.0, red)));
        }
        Icon::Arrow => {
            let green = Color32::from_rgb(150, 210, 120);
            painter.line_segment([at(2.0, 13.0), at(11.0, 4.0)], Stroke::new(1.5, green));
            painter.add(Shape::convex_polygon(vec![at(14.0, 1.5), at(14.0, 8.0), at(7.5, 1.5)], green.gamma_multiply(0.5), Stroke::new(1.1, green)));
        }
        // Follows assets/icons/pathlines.svg: a trail that fades toward its tail, with dots along it and a big one at its head.
        Icon::Path => {
            const TRAIL: [(f32, &[(f32, f32)]); 14] = [
                (0.21, &[(2.75, 9.02), (3.38, 8.71), (4.03, 8.44), (4.68, 8.2), (5.35, 7.98), (6.02, 7.8), (6.7, 7.65), (7.38, 7.52)]),
                (0.27, &[(7.38, 7.52), (8.06, 7.44), (8.74, 7.38), (9.42, 7.35), (10.1, 7.36), (10.77, 7.39), (11.43, 7.46), (12.09, 7.56), (12.25, 7.58)]),
                (0.33, &[(12.25, 7.58), (12.89, 7.72), (13.51, 7.88), (14.12, 8.07), (14.71, 8.29), (15.29, 8.53), (15.84, 8.79), (16.38, 9.08)]),
                (
                    0.39,
                    &[
                        (16.38, 9.08),
                        (16.89, 9.4),
                        (17.38, 9.73),
                        (17.84, 10.08),
                        (18.27, 10.45),
                        (18.68, 10.83),
                        (19.06, 11.23),
                        (19.41, 11.64),
                        (19.5, 11.75),
                    ],
                ),
                (0.45, &[(19.5, 11.75), (19.81, 12.18), (20.1, 12.61), (20.35, 13.05), (20.57, 13.5), (20.76, 13.94), (20.92, 14.39), (21.05, 14.84)]),
                (
                    0.51,
                    &[
                        (21.05, 14.84),
                        (21.15, 15.29),
                        (21.21, 15.73),
                        (21.24, 16.17),
                        (21.25, 16.6),
                        (21.22, 17.01),
                        (21.17, 17.42),
                        (21.08, 17.81),
                        (21.06, 17.91),
                    ],
                ),
                (0.57, &[(21.06, 17.91), (20.94, 18.28), (20.79, 18.64), (20.62, 18.97), (20.43, 19.29), (20.21, 19.59), (19.97, 19.86), (19.71, 20.11)]),
                (
                    0.64,
                    &[
                        (19.71, 20.11),
                        (19.43, 20.33),
                        (19.14, 20.53),
                        (18.82, 20.7),
                        (18.5, 20.84),
                        (18.16, 20.95),
                        (17.81, 21.03),
                        (17.46, 21.08),
                        (17.37, 21.09),
                    ],
                ),
                (0.7, &[(17.37, 21.09), (17.0, 21.1), (16.63, 21.08), (16.26, 21.03), (15.89, 20.95), (15.52, 20.84), (15.15, 20.69), (14.79, 20.52)]),
                (
                    0.76,
                    &[
                        (14.79, 20.52),
                        (14.43, 20.31),
                        (14.08, 20.07),
                        (13.75, 19.81),
                        (13.42, 19.51),
                        (13.11, 19.19),
                        (12.81, 18.84),
                        (12.54, 18.46),
                        (12.47, 18.36),
                    ],
                ),
                (0.82, &[(12.47, 18.36), (12.21, 17.95), (11.98, 17.52), (11.77, 17.06), (11.58, 16.58), (11.41, 16.09), (11.28, 15.57), (11.16, 15.04)]),
                (
                    0.88,
                    &[
                        (11.16, 15.04),
                        (11.08, 14.49),
                        (11.02, 13.93),
                        (11.0, 13.36),
                        (11.0, 12.77),
                        (11.03, 12.18),
                        (11.1, 11.59),
                        (11.19, 10.98),
                        (11.22, 10.83),
                    ],
                ),
                (0.94, &[(11.22, 10.83), (11.36, 10.23), (11.53, 9.62), (11.72, 9.02), (11.95, 8.42), (12.22, 7.82), (12.51, 7.24), (12.83, 6.66)]),
                (1.0, &[(12.83, 6.66), (13.18, 6.09), (13.56, 5.54), (13.97, 5.0), (14.41, 4.47), (14.87, 3.97), (15.36, 3.48), (15.87, 3.01), (16.0, 2.9)]),
            ];
            const DOTS: [(f32, f32, f32, f32); 6] = [
                (2.75, 9.02, 1.15, 0.3),
                (13.2, 7.79, 1.23, 0.42),
                (20.92, 14.39, 1.31, 0.54),
                (15.52, 20.84, 1.39, 0.66),
                (11.05, 12.03, 1.47, 0.78),
                (16.0, 2.9, 2.3, 1.0),
            ];
            let teal = Color32::from_rgb(79, 209, 181);
            let p = |(x, y): (f32, f32)| at(x * 2.0 / 3.0, y * 2.0 / 3.0);
            for (alpha, pts) in TRAIL {
                painter.add(Shape::line(pts.iter().map(|&q| p(q)).collect(), Stroke::new(1.0, teal.gamma_multiply(alpha))));
            }
            for (x, y, r, alpha) in DOTS {
                dot(painter, p((x, y)), r * 2.0 / 3.0, teal.gamma_multiply(alpha));
            }
        }
        // Follows assets/icons/streamlines_cylinder.svg: four streamlines bending around a cylinder, with arrow heads.
        Icon::Streamlines => {
            const LINES: [&[(f32, f32)]; 4] = [
                &[
                    (2.00, 17.31),
                    (2.78, 17.40),
                    (3.57, 17.51),
                    (4.35, 17.63),
                    (5.14, 17.77),
                    (5.92, 17.92),
                    (6.70, 18.09),
                    (7.49, 18.25),
                    (8.27, 18.40),
                    (9.06, 18.54),
                    (9.84, 18.64),
                    (10.62, 18.71),
                    (11.41, 18.73),
                    (12.19, 18.72),
                    (12.97, 18.66),
                    (13.76, 18.56),
                    (14.54, 18.44),
                    (15.33, 18.29),
                    (16.11, 18.13),
                    (16.89, 17.96),
                    (17.68, 17.81),
                    (18.46, 17.66),
                    (19.12, 17.56),
                ],
                &[
                    (2.00, 13.99),
                    (2.78, 14.05),
                    (3.57, 14.13),
                    (4.35, 14.25),
                    (5.14, 14.41),
                    (5.92, 14.65),
                    (6.70, 14.98),
                    (7.49, 15.38),
                    (8.27, 15.79),
                    (9.06, 16.15),
                    (9.84, 16.42),
                    (10.62, 16.58),
                    (11.41, 16.65),
                    (12.19, 16.61),
                    (12.97, 16.46),
                    (13.76, 16.22),
                    (14.54, 15.88),
                    (15.33, 15.48),
                    (16.11, 15.07),
                    (16.89, 14.72),
                    (17.68, 14.46),
                    (18.46, 14.28),
                    (19.11, 14.18),
                ],
                &[
                    (2.00, 10.01),
                    (2.78, 9.95),
                    (3.57, 9.87),
                    (4.35, 9.75),
                    (5.14, 9.59),
                    (5.92, 9.35),
                    (6.70, 9.02),
                    (7.49, 8.62),
                    (8.27, 8.21),
                    (9.06, 7.85),
                    (9.84, 7.58),
                    (10.62, 7.42),
                    (11.41, 7.35),
                    (12.19, 7.39),
                    (12.97, 7.54),
                    (13.76, 7.78),
                    (14.54, 8.12),
                    (15.33, 8.52),
                    (16.11, 8.93),
                    (16.89, 9.28),
                    (17.68, 9.54),
                    (18.46, 9.72),
                    (19.11, 9.82),
                ],
                &[
                    (2.00, 6.69),
                    (2.78, 6.60),
                    (3.57, 6.49),
                    (4.35, 6.37),
                    (5.14, 6.23),
                    (5.92, 6.08),
                    (6.70, 5.91),
                    (7.49, 5.75),
                    (8.27, 5.60),
                    (9.06, 5.46),
                    (9.84, 5.36),
                    (10.62, 5.29),
                    (11.41, 5.27),
                    (12.19, 5.28),
                    (12.97, 5.34),
                    (13.76, 5.44),
                    (14.54, 5.56),
                    (15.33, 5.71),
                    (16.11, 5.87),
                    (16.89, 6.04),
                    (17.68, 6.19),
                    (18.46, 6.34),
                    (19.12, 6.44),
                ],
            ];
            const HEADS: [[(f32, f32); 3]; 4] = [
                [(21.50, 17.26), (19.30, 19.05), (18.93, 16.07)],
                [(21.50, 13.96), (19.25, 15.67), (18.97, 12.68)],
                [(21.50, 10.04), (18.97, 11.32), (19.25, 8.33)],
                [(21.50, 6.74), (18.93, 7.93), (19.30, 4.95)],
            ];
            let teal = Color32::from_rgb(79, 209, 181);
            let p = |(x, y): (f32, f32)| at(x * 2.0 / 3.0, y * 2.0 / 3.0);
            painter.circle(p((11.5, 12.0)), 2.35 * 2.0 / 3.0, teal.gamma_multiply(0.3), Stroke::new(0.8, teal));
            for line in LINES {
                painter.add(Shape::line(line.iter().map(|&q| p(q)).collect(), Stroke::new(1.0, teal)));
            }
            for head in HEADS {
                painter.add(Shape::convex_polygon(head.iter().map(|&q| p(q)).collect(), teal, Stroke::NONE));
            }
        }
        Icon::Streak => {
            // A placeholder: a box with curved lines running out of it.
            let orange = Color32::from_rgb(255, 199, 90);
            painter.rect_stroke(Rect::from_min_max(at(1.5, 4.5), at(5.5, 11.5)), 1.0, Stroke::new(1.0, orange), egui::StrokeKind::Inside);
            for (dy, alpha) in [(-1.5, 1.0), (0.0, 0.8), (1.5, 0.6)] {
                painter.add(Shape::line(
                    vec![at(5.5, 8.0 + dy), at(8.0, 7.0 + dy * 1.6), at(11.0, 9.0 + dy * 2.2), at(14.5, 6.0 + dy * 2.6)],
                    Stroke::new(1.2, orange.gamma_multiply(alpha)),
                ));
            }
        }
        Icon::Displace => {
            // A beam clamped on the left: dashed as it was, and bent down.
            let rest = Color32::from_gray(140);
            for k in 0..4 {
                let x = 2.0 + k as f32 * 3.5;
                painter.line_segment([at(x, 4.0), at(x + 2.0, 4.0)], Stroke::new(1.2, rest));
            }
            let orange = Color32::from_rgb(255, 160, 90);
            painter.add(Shape::line(
                (0..=8)
                    .map(|k| {
                        let t = k as f32 / 8.0;
                        at(2.0 + 12.0 * t, 4.0 + 8.5 * t * t)
                    })
                    .collect(),
                Stroke::new(2.0, orange),
            ));
            painter.line_segment([at(1.5, 1.5), at(1.5, 8.0)], Stroke::new(1.8, rest));
            painter.line_segment([at(14.0, 5.0), at(14.0, 9.0)], Stroke::new(1.0, orange));
            painter.add(Shape::convex_polygon(vec![at(12.3, 8.2), at(15.7, 8.2), at(14.0, 10.6)], orange, Stroke::NONE));
        }
        Icon::Compare => {
            // Two clouds that overlap, one grey, one blue.
            let grey = ui.visuals().text_color().gamma_multiply(0.75);
            let blue = Color32::from_rgb(90, 160, 240);
            for (x, y) in [(3.0, 6.0), (5.0, 9.0), (3.5, 11.5), (6.5, 6.5), (7.0, 10.5)] {
                dot(painter, at(x, y), 1.4, grey);
            }
            for (x, y) in [(9.0, 5.5), (12.5, 7.0), (9.5, 9.5), (12.0, 11.0), (8.0, 12.5)] {
                dot(painter, at(x, y), 1.4, blue);
            }
        }
        Icon::Gradient => {
            // The nabla, a triangle on its tip, filled with bars that grow fainter downwards.
            let violet = Color32::from_rgb(170, 140, 245);
            painter.add(Shape::closed_line(vec![at(2.0, 3.0), at(14.0, 3.0), at(8.0, 14.0)], Stroke::new(1.4, violet)));
            for (y, x, fade) in [(5.5, 4.6, 0.9), (7.8, 5.9, 0.6), (10.1, 7.0, 0.35)] {
                painter.line_segment([at(x, y), at(16.0 - x, y)], Stroke::new(1.2, violet.gamma_multiply(fade)));
            }
        }
        Icon::Integral => {
            // The integral sign: a long S with a hook at each end.
            let amber = Color32::from_rgb(240, 180, 90);
            let pts: Vec<_> =
                [(11.5, 2.5), (10.0, 2.0), (8.8, 3.2), (8.4, 6.0), (8.0, 9.0), (7.2, 12.0), (6.0, 13.6), (4.6, 13.0)].iter().map(|&(x, y)| at(x, y)).collect();
            painter.add(egui::Shape::line(pts, Stroke::new(1.6, amber)));
        }
        Icon::Outlier => {
            // A bunch of points, and one apart from it with a ring around.
            let grey = ui.visuals().text_color().gamma_multiply(0.75);
            for (x, y) in [(3.0, 12.5), (6.0, 13.0), (4.5, 10.0), (7.5, 10.5), (3.0, 7.5), (6.0, 7.5)] {
                dot(painter, at(x, y), 1.3, grey);
            }
            let red = Color32::from_rgb(240, 95, 85);
            dot(painter, at(11.5, 4.5), 1.7, red);
            painter.circle_stroke(at(11.5, 4.5), at(15.2, 4.5).x - at(11.5, 4.5).x, Stroke::new(1.0, red));
        }
        Icon::Plot => {
            // Two axes and a curve that rises and falls.
            let grey = ui.visuals().text_color().gamma_multiply(0.6);
            painter.line_segment([at(2.5, 2.5), at(2.5, 13.5)], Stroke::new(1.0, grey));
            painter.line_segment([at(2.5, 13.5), at(14.0, 13.5)], Stroke::new(1.0, grey));
            let blue = Color32::from_rgb(110, 170, 240);
            let pts: Vec<_> = [(3.5, 11.0), (6.0, 6.0), (8.5, 9.5), (11.0, 3.5), (13.5, 7.0)].iter().map(|&(x, y)| at(x, y)).collect();
            painter.add(egui::Shape::line(pts, Stroke::new(1.5, blue)));
            clock_badge(painter, ui, at(4.2, 12.2), at(8.0, 12.2).x - at(4.2, 12.2).x);
        }
        Icon::LinePlot => {
            // Two axes, a curve, and the ruler's line under it with a dot at either end.
            let grey = ui.visuals().text_color().gamma_multiply(0.6);
            painter.line_segment([at(2.5, 2.5), at(2.5, 11.0)], Stroke::new(1.0, grey));
            painter.line_segment([at(2.5, 11.0), at(14.0, 11.0)], Stroke::new(1.0, grey));
            let blue = Color32::from_rgb(110, 170, 240);
            let pts: Vec<_> = [(3.5, 8.5), (6.0, 4.0), (8.5, 7.0), (11.0, 3.0), (13.5, 5.5)].iter().map(|&(x, y)| at(x, y)).collect();
            painter.add(egui::Shape::line(pts, Stroke::new(1.5, blue)));
            let orange = Color32::from_rgb(240, 150, 90);
            painter.line_segment([at(3.0, 14.0), at(13.5, 14.0)], Stroke::new(1.3, orange));
            dot(painter, at(3.0, 14.0), 1.4, orange);
            dot(painter, at(13.5, 14.0), 1.4, orange);
        }
        Icon::Command => {
            // A prompt: an angle bracket and the line it types on.
            let grey = Color32::from_rgb(190, 205, 225);
            painter.add(Shape::line(vec![at(3.5, 4.5), at(8.0, 8.0), at(3.5, 11.5)], Stroke::new(1.6, grey)));
            painter.line_segment([at(9.5, 12.0), at(13.0, 12.0)], Stroke::new(1.6, grey));
        }
        Icon::Pending => {
            painter.rect_stroke(
                Rect::from_min_max(at(3.0, 1.0), at(13.0, 15.0)),
                2.0,
                Stroke::new(1.0, ui.visuals().text_color().gamma_multiply(0.5)),
                egui::StrokeKind::Inside,
            );
        }
    }
}

/// A small clock face (a ring with two hands on the background) of radius `r` at `c`, put at the corner of an icon to say
/// "of the time": of the files opened before, of the frames of a sequence.
fn clock_badge(painter: &egui::Painter, ui: &egui::Ui, c: egui::Pos2, r: f32) {
    use egui::{Stroke, vec2};
    let ink = ui.visuals().text_color();
    painter.circle(c, r + 0.6, ui.visuals().panel_fill, Stroke::new(1.2, ink));
    let hand = Stroke::new(1.0, ink);
    painter.line_segment([c, c + vec2(0.0, -r * 0.6)], hand);
    painter.line_segment([c, c + vec2(r * 0.45, r * 0.25)], hand);
}

/// What a cross button does: close something (neutral when the pointer is on it) or delete something (red).
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum XKind {
    Close,
    Delete,
}

/// A small button with a cross: grey and plain at rest, in a rounded square when the pointer is on it, red for a
/// deletion.
pub(crate) fn x_button(ui: &mut egui::Ui, kind: XKind) -> egui::Response {
    use egui::{Color32, Stroke};
    let (rect, response) = ui.allocate_exact_size(egui::vec2(18.0, 18.0), egui::Sense::click());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), if kind == XKind::Close { "close" } else { "delete" }));
    if ui.is_rect_visible(rect) {
        let (hovered, pressed) = (response.hovered(), response.is_pointer_button_down_on());
        let visuals = ui.visuals();
        let (fill, ink) = match (kind, hovered, pressed) {
            (_, false, _) => (Color32::TRANSPARENT, visuals.weak_text_color()),
            (XKind::Close, true, false) => (visuals.widgets.hovered.bg_fill, visuals.strong_text_color()),
            (XKind::Close, true, true) => (visuals.widgets.active.bg_fill, visuals.strong_text_color()),
            (XKind::Delete, true, false) => (Color32::from_rgba_unmultiplied(255, 90, 90, 42), Color32::from_rgb(255, 125, 125)),
            (XKind::Delete, true, true) => (Color32::from_rgba_unmultiplied(255, 90, 90, 85), Color32::from_rgb(255, 150, 150)),
        };
        let painter = ui.painter();
        painter.rect_filled(rect, 4.0, fill);
        // The cross, with round ends.
        let (c, r, w) = (rect.center(), 3.6, 1.7);
        for (a, b) in [(egui::vec2(-r, -r), egui::vec2(r, r)), (egui::vec2(-r, r), egui::vec2(r, -r))] {
            painter.line_segment([c + a, c + b], Stroke::new(w, ink));
            painter.circle_filled(c + a, w / 2.0, ink);
            painter.circle_filled(c + b, w / 2.0, ink);
        }
    }
    response
}
