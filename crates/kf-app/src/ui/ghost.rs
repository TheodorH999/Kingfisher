//! Ghost buttons (no background at rest, a rounded square when the pointer is on them), the thin chevron of the
//! drop-downs and the icons they carry. The icons follow wrench.svg, more.svg, help.svg and chevron_down.svg (24 x 24
//! there), drawn by the painter like the other icons, so that no SVG loader is needed.
use super::*;
use egui::{Color32, Painter, Pos2, Rect, Response, Shape, Stroke, Ui, Vec2, pos2, vec2};
use std::f32::consts::TAU;

/// What a ghost button shows.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Ghost {
    Wrench,
    More,
    Help,
    /// A folder with a plus: a new group.
    FolderPlus,
    /// A plus: open data.
    Plus,
}

/// The points of an SVG arc of a circle of radius `r` from `from` to `to` (the end point included), as the `A`
/// command of a path has it with `large` and `sweep` for its two flags.
fn arc(from: Vec2, to: Vec2, r: f32, large: bool, sweep: bool) -> Vec<Vec2> {
    let half = (from - to) / 2.0;
    let d2 = half.length_sq().max(1e-9);
    let r = r.max(d2.sqrt());
    let coef = ((r * r - d2) / d2).max(0.0).sqrt() * if large != sweep { 1.0 } else { -1.0 };
    let centre = coef * vec2(half.y, -half.x) + (from + to) / 2.0;
    let (a0, a1) = ((from.y - centre.y).atan2(from.x - centre.x), (to.y - centre.y).atan2(to.x - centre.x));
    let mut delta = a1 - a0;
    if sweep && delta < 0.0 {
        delta += TAU;
    } else if !sweep && delta > 0.0 {
        delta -= TAU;
    }
    let steps = ((delta.abs() / TAU * 40.0).ceil() as usize).max(3);
    (1..=steps)
        .map(|k| {
            let a = a0 + delta * k as f32 / steps as f32;
            centre + r * vec2(a.cos(), a.sin())
        })
        .collect()
}

/// A point of a path of the 24 x 24 icon, on the screen in `rect`.
fn at(rect: Rect, p: Vec2) -> Pos2 {
    rect.min + p * (rect.height() / 24.0)
}

/// The wrench of wrench.svg: one outline.
pub(crate) fn paint_wrench(painter: &Painter, rect: Rect, color: Color32) {
    let v = |x: f32, y: f32| vec2(x, y);
    let mut path = vec![v(19.71, 6.48)];
    path.extend(arc(v(19.71, 6.48), v(13.28, 12.91), 4.8, false, true));
    path.push(v(7.06, 19.13));
    path.extend(arc(v(7.06, 19.13), v(4.87, 16.94), 1.55, false, true));
    path.push(v(11.09, 10.72));
    path.extend(arc(v(11.09, 10.72), v(17.52, 4.29), 4.8, false, true));
    path.extend([v(14.45, 7.36), v(16.64, 9.55)]);
    let points: Vec<Pos2> = path.into_iter().map(|p| at(rect, p)).collect();
    let stroke = Stroke::new(1.6 * rect.height() / 24.0, color);
    painter.add(Shape::closed_line(points.clone(), stroke));
    // (Round joins.)
    for p in points.iter().step_by(6) {
        painter.circle_filled(*p, stroke.width / 2.0, color);
    }
}

/// The three dots of more.svg.
pub(crate) fn paint_more(painter: &Painter, rect: Rect, color: Color32) {
    for x in [6.5, 12.0, 17.5] {
        painter.circle_filled(at(rect, vec2(x, 12.0)), 1.6 * rect.height() / 24.0, color);
    }
}

/// A plus.
pub(crate) fn paint_plus(painter: &Painter, rect: Rect, color: Color32) {
    let s = rect.height() / 24.0;
    let stroke = Stroke::new(1.8 * s, color);
    painter.line_segment([at(rect, vec2(12.0, 5.0)), at(rect, vec2(12.0, 19.0))], stroke);
    painter.line_segment([at(rect, vec2(5.0, 12.0)), at(rect, vec2(19.0, 12.0))], stroke);
}

/// A folder outline with a plus in it.
pub(crate) fn paint_folder_plus(painter: &Painter, rect: Rect, color: Color32) {
    let s = rect.height() / 24.0;
    let stroke = Stroke::new(1.6 * s, color);
    let outline: Vec<Pos2> = [(3.0, 7.0), (3.0, 18.0), (21.0, 18.0), (21.0, 8.5), (11.5, 8.5), (10.0, 6.0), (3.5, 6.0), (3.0, 7.0)]
        .iter()
        .map(|p| at(rect, vec2(p.0, p.1)))
        .collect();
    painter.add(Shape::line(outline, stroke));
    painter.line_segment([at(rect, vec2(12.0, 11.0)), at(rect, vec2(12.0, 16.0))], stroke);
    painter.line_segment([at(rect, vec2(9.5, 13.5)), at(rect, vec2(14.5, 13.5))], stroke);
}

/// The circled question mark of help.svg.
pub(crate) fn paint_help(painter: &Painter, rect: Rect, color: Color32) {
    let s = rect.height() / 24.0;
    let stroke = Stroke::new(1.6 * s, color);
    painter.circle_stroke(at(rect, vec2(12.0, 12.0)), 8.5 * s, stroke);
    // The hook of the question mark: an arc, then a curve and a short stem.
    let mut hook = vec![vec2(9.6, 9.6)];
    hook.extend(arc(vec2(9.6, 9.6), vec2(13.2, 11.8), 2.5, true, true));
    let (p0, c1, c2, p1) = (vec2(13.2, 11.8), vec2(12.4, 12.2), vec2(12.0, 12.7), vec2(12.0, 13.5));
    hook.extend((1..=8).map(|k| {
        let t = k as f32 / 8.0;
        let u = 1.0 - t;
        p0 * (u * u * u) + c1 * (3.0 * u * u * t) + c2 * (3.0 * u * t * t) + p1 * (t * t * t)
    }));
    hook.push(vec2(12.0, 13.9));
    let points: Vec<Pos2> = hook.into_iter().map(|p| at(rect, p)).collect();
    painter.add(Shape::line(points.clone(), stroke));
    for p in [points[0], points[points.len() - 1]] {
        painter.circle_filled(p, stroke.width / 2.0, color);
    }
    painter.circle_filled(at(rect, vec2(12.0, 16.6)), 0.95 * s, color);
}

/// Which way a chevron points.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Dir {
    Down,
    Up,
    Right,
}

/// A thin chevron, pointing down (or up): twice as wide as it is high, as in chevron_down.svg (9 wide, 4.5 high of 24).
pub(crate) fn paint_chevron(painter: &Painter, rect: Rect, color: Color32, pointing_up: bool) {
    paint_chevron_dir(painter, rect, color, if pointing_up { Dir::Up } else { Dir::Down });
}

/// The same pointing any of the ways.
pub(crate) fn paint_chevron_dir(painter: &Painter, rect: Rect, color: Color32, dir: Dir) {
    let c = rect.center();
    let unit = rect.width().min(rect.height()) / 24.0;
    let (half, height) = (4.5 * unit, 4.5 * unit);
    // Drawn pointing down, then turned.
    let turn = |x: f32, y: f32| match dir {
        Dir::Down => pos2(c.x + x, c.y + y),
        Dir::Up => pos2(c.x + x, c.y - y),
        Dir::Right => pos2(c.x + y, c.y + x),
    };
    let stroke = Stroke::new(1.8 * unit.max(0.6), color);
    let (a, b, d) = (turn(-half, -height * 0.5), turn(0.0, height * 0.5), turn(half, -height * 0.5));
    painter.add(Shape::line(vec![a, b, d], stroke));
    for p in [a, b, d] {
        painter.circle_filled(p, stroke.width / 2.0, color);
    }
}

/// The icon of a closed drop-down in place of the large filled triangle.
fn combo_icon(ui: &Ui, rect: Rect, visuals: &egui::style::WidgetVisuals, is_open: bool) {
    paint_chevron(ui.painter(), rect, visuals.fg_stroke.color, is_open);
}

/// A drop-down with a label after it, with the thin chevron.
pub(crate) fn combo_label(label: impl Into<egui::WidgetText>) -> egui::ComboBox<'static> {
    egui::ComboBox::from_label(label).icon(combo_icon)
}

/// A drop-down known by `salt`, with the thin chevron.
pub(crate) fn combo_id(salt: impl egui::AsIdSalt) -> egui::ComboBox<'static> {
    egui::ComboBox::from_id_salt(salt).icon(combo_icon)
}

/// The background and the color of an icon of a ghost button: grey at rest, lighter on a rounded square when the pointer
/// is on it, lighter still when pressed (or when what it opens is open: `lit`).
fn ghost_colors(response: &Response, lit: bool) -> (Color32, Color32) {
    if response.is_pointer_button_down_on() {
        (Color32::from_white_alpha(40), Color32::from_gray(240))
    } else if response.hovered() || response.has_focus() {
        (Color32::from_white_alpha(26), Color32::from_gray(230))
    } else if lit {
        (Color32::from_white_alpha(26), Color32::from_gray(240))
    } else {
        (Color32::TRANSPARENT, Color32::from_gray(154))
    }
}

/// Set while the buttons of a row are not to be seen (the row is neither hovered nor selected). They are still there
/// to be clicked, and show as soon as the pointer is on the row.
#[derive(Clone, Copy, Default)]
pub(crate) struct GhostHidden(pub bool);

/// Show or hide the ghost buttons that are drawn from now on.
pub(crate) fn ghosts_hidden(ctx: &egui::Context, hidden: bool) {
    ctx.data_mut(|d| d.insert_temp(egui::Id::NULL, GhostHidden(hidden)));
}

fn paint_ghost(ui: &Ui, response: &Response, icon: Ghost, lit: bool) {
    if !ui.is_rect_visible(response.rect) {
        return;
    }
    if !lit && !response.hovered() && ui.ctx().data(|d| d.get_temp::<GhostHidden>(egui::Id::NULL)).unwrap_or_default().0 {
        return;
    }
    let (bg, color) = ghost_colors(response, lit);
    let rect = response.rect;
    ui.painter().rect_filled(rect.shrink(1.0), rect.height() * 0.27, bg);
    let side = rect.height() * 0.78;
    let icon_rect = Rect::from_center_size(rect.center(), Vec2::splat(side));
    match icon {
        Ghost::Wrench => paint_wrench(ui.painter(), icon_rect, color),
        Ghost::More => paint_more(ui.painter(), icon_rect, color),
        Ghost::Help => paint_help(ui.painter(), icon_rect, color),
        Ghost::FolderPlus => paint_folder_plus(ui.painter(), icon_rect, color),
        Ghost::Plus => paint_plus(ui.painter(), icon_rect, color),
    }
}

/// A button with just an icon: no background at rest, a rounded square when the pointer is on it. `lit` marks it while
/// what it opens is open.
pub(crate) fn ghost_button(ui: &mut Ui, icon: Ghost, lit: bool) -> Response {
    let (rect, response) = ui.allocate_exact_size(vec2(24.0, ui.spacing().interact_size.y), egui::Sense::click());
    let _ = rect;
    paint_ghost(ui, &response, icon, lit);
    response
}

/// The same as a button that opens a menu.
pub(crate) fn ghost_menu_button(ui: &mut Ui, icon: Ghost, add_contents: impl FnOnce(&mut Ui)) -> (Response, Option<egui::InnerResponse<()>>) {
    ghost_menu_button_with(ui, icon, egui::containers::menu::MenuConfig::default(), add_contents)
}

/// The same with the configuration of the menu.
pub(crate) fn ghost_menu_button_with(
    ui: &mut Ui,
    icon: Ghost,
    config: egui::containers::menu::MenuConfig,
    add_contents: impl FnOnce(&mut Ui),
) -> (Response, Option<egui::InnerResponse<()>>) {
    let button = egui::Button::new("").frame(false).min_size(vec2(24.0, ui.spacing().interact_size.y));
    let (response, inner) = egui::containers::menu::MenuButton::from_button(button).config(config).ui(ui, add_contents);
    paint_ghost(ui, &response, icon, inner.is_some());
    (response, inner)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_arc_ends_where_it_is_told_to_and_bulges_the_way_its_flags_say() {
        // A half circle from the left to the right of (0, 0) with radius 1: with the sweep flag set it turns clockwise on
        // the screen (y down), which is over the top; without it, under.
        let over = arc(vec2(-1.0, 0.0), vec2(1.0, 0.0), 1.0, false, true);
        let under = arc(vec2(-1.0, 0.0), vec2(1.0, 0.0), 1.0, false, false);
        assert!((*over.last().unwrap() - vec2(1.0, 0.0)).length() < 1e-4);
        assert!(over.iter().all(|p| p.y <= 1e-4) && over.iter().any(|p| p.y < -0.9), "over the top");
        assert!(under.iter().all(|p| p.y >= -1e-4) && under.iter().any(|p| p.y > 0.9), "under");
        // Every point is on the circle.
        assert!(over.iter().chain(&under).all(|p| (p.length() - 1.0).abs() < 1e-3));
    }

    #[test]
    fn the_wrench_stays_inside_its_24_square() {
        let ctx = egui::Context::default();
        let painter = egui::Painter::new(ctx, egui::LayerId::background(), egui::Rect::EVERYTHING);
        let rect = Rect::from_min_size(pos2(0.0, 0.0), vec2(24.0, 24.0));
        paint_wrench(&painter, rect, Color32::WHITE);
        paint_help(&painter, rect, Color32::WHITE);
        paint_more(&painter, rect, Color32::WHITE);
        // (No panic, and the arcs of the path above keep the outline in the square: its extremes.)
        let mut path = vec![vec2(19.71, 6.48)];
        path.extend(arc(vec2(19.71, 6.48), vec2(13.28, 12.91), 4.8, false, true));
        path.extend(arc(vec2(7.06, 19.13), vec2(4.87, 16.94), 1.55, false, true));
        path.extend(arc(vec2(11.09, 10.72), vec2(17.52, 4.29), 4.8, false, true));
        assert!(path.iter().all(|p| (3.0..=21.5).contains(&p.x) && (3.0..=21.5).contains(&p.y)), "{path:?}");
    }
}
