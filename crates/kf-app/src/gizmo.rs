//! Viewport overlays that are not scene data: the world axes and the navigation ball.
use eframe::egui::{self, Align2, Color32, FontId, Pos2, Rect, Stroke, Vec2, pos2, vec2};
use glam::Vec3;
use kf_render::{Camera, Cavity, GridSettings, ObjectColors, ViewMode};

pub const AXIS_COLORS: [Color32; 3] = [Color32::from_rgb(230, 80, 80), Color32::from_rgb(110, 200, 90), Color32::from_rgb(90, 140, 240)];
pub const AXIS_NAMES: [&str; 3] = ["X", "Y", "Z"];
const DIRS: [Vec3; 3] = [Vec3::X, Vec3::Y, Vec3::Z];

/// Radius of the navigation ball in points, and the margin to the viewport corner.
pub const NAV_RADIUS: f32 = 52.0;
const NAV_MARGIN: f32 = 14.0;
/// The ball and the buttons below it sit this close to the right edge.
const NAV_RIGHT: f32 = 4.0;

/// Where the navigation ball sits in the viewport.
pub fn nav_center(area: Rect) -> Pos2 {
    pos2(area.right() - NAV_RADIUS - NAV_RIGHT, area.top() + NAV_RADIUS + NAV_MARGIN)
}

/// One end of an axis on the navigation ball.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct NavPole {
    /// 0 = X, 1 = Y, 2 = Z.
    pub axis: usize,
    pub positive: bool,
    /// World direction of this pole.
    pub dir: Vec3,
    /// Offset from the ball's centre, in units of the ball radius (x right, y down).
    pub offset: Vec2,
    /// Depth towards the viewer: 1 faces the camera, -1 is on the far side.
    pub toward: f32,
}

/// The six poles as seen by `camera`, far ones first so that painting in order puts near ones on top.
pub fn nav_poles(camera: &Camera) -> Vec<NavPole> {
    let view = camera.view();
    let mut poles: Vec<NavPole> = (0..3)
        .flat_map(|axis| [true, false].map(move |positive| (axis, positive)))
        .map(|(axis, positive)| {
            let dir = DIRS[axis] * if positive { 1.0 } else { -1.0 };
            let c = view.transform_vector3(dir); // camera space: x right, y up, -z forward
            NavPole { axis, positive, dir, offset: vec2(c.x, -c.y), toward: c.z }
        })
        .collect();
    poles.sort_by(|a, b| a.toward.total_cmp(&b.toward));
    poles
}

/// The pole under `pos`, nearest to the viewer first.
pub fn nav_pick(camera: &Camera, center: Pos2, pos: Pos2) -> Option<NavPole> {
    nav_poles(camera).into_iter().rev().find(|p| (center + p.offset * NAV_RADIUS * 0.78 - pos).length() <= 10.0)
}

/// What the user did with the ball this frame.
#[derive(Default)]
pub struct NavAction {
    /// Look along this world direction (the camera goes to the pole's side).
    pub look_from: Option<Vec3>,
    /// Orbit by this many pixels.
    pub orbit: Vec2,
    /// Move the view by this many pixels (the hand), in the view plane.
    pub pan: Vec2,
    /// Dragged this many pixels with the magnifier: up (negative) zooms in, down zooms out.
    pub zoom: f32,
    /// The house was clicked: show everything, or go back to the origin if there is nothing.
    pub home: bool,
    /// The grid was clicked: switch between perspective and orthographic.
    pub toggle_ortho: bool,
}

/// The buttons under the ball, top to bottom.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum NavTool {
    Zoom,
    Pan,
    Home,
    Ortho,
}

const TOOLS: [NavTool; 4] = [NavTool::Zoom, NavTool::Pan, NavTool::Home, NavTool::Ortho];
const TOOL_RADIUS: f32 = 17.0;
const TOOL_GAP: f32 = 9.0;

/// Where a tool button sits: in a column below the navigation ball.
pub fn tool_center(area: Rect, tool: NavTool) -> Pos2 {
    let i = TOOLS.iter().position(|t| *t == tool).unwrap_or(0) as f32;
    let c = nav_center(area);
    pos2(c.x, c.y + NAV_RADIUS + 18.0 + TOOL_RADIUS + i * (TOOL_RADIUS * 2.0 + TOOL_GAP))
}

/// The hand of the pan button, after assets/icons/hand.svg: four fingers and a thumb as fat lines with round ends
/// and a rounded palm, drawn as an outline. The outline is made as the SVG does it: the shapes in the icon's color,
/// then the same shapes, thinner, in the button's color on top (so no line shows where the shapes overlap).
fn pan_hand(painter: &egui::Painter, c: Pos2, color: Color32, button: Color32) {
    // The SVG is 24 x 24 with its drawing scaled by 0.84 about (12, 12.4 / 12.6); this is about 20 points across.
    let k = 0.95;
    let at = |x: f32, y: f32| c + vec2((12.0 + 0.84 * (x - 12.0) - 12.0) * k, (12.4 + 0.84 * (y - 12.6) - 12.0) * k);
    // (from, to, width of the line inside, width of the whole)
    type Finger = ((f32, f32), (f32, f32), f32, f32);
    let fingers: [Finger; 5] = [
        ((8.0, 13.5), (6.81, 5.99), 2.9, 5.8),
        ((11.4, 13.5), (10.93, 4.51), 2.9, 5.8),
        ((14.8, 13.5), (15.23, 5.31), 2.9, 5.8),
        ((17.9, 13.5), (18.94, 7.59), 2.6, 5.5),
        ((7.6, 17.2), (3.6, 13.0), 2.9, 5.8),
    ];
    // The palm: M6.7 12.6 V16.4 C6.7 19.8 9.3 21.7 12.6 21.7 H13.7 C17.1 21.7 19.4 19.4 19.4 15.9 V13 Z
    let bezier = |p: [(f32, f32); 4]| {
        (1..=8).map(move |i| {
            let t = i as f32 / 8.0;
            let u = 1.0 - t;
            let f = |a: f32, b: f32, c: f32, d: f32| u * u * u * a + 3.0 * u * u * t * b + 3.0 * u * t * t * c + t * t * t * d;
            (f(p[0].0, p[1].0, p[2].0, p[3].0), f(p[0].1, p[1].1, p[2].1, p[3].1))
        })
    };
    let mut palm: Vec<(f32, f32)> = vec![(6.7, 12.6), (6.7, 16.4)];
    palm.extend(bezier([(6.7, 16.4), (6.7, 19.8), (9.3, 21.7), (12.6, 21.7)]));
    palm.push((13.7, 21.7));
    palm.extend(bezier([(13.7, 21.7), (17.1, 21.7), (19.4, 19.4), (19.4, 15.9)]));
    palm.push((19.4, 13.0));
    let scale = 0.84 * k;
    let palm_points: Vec<Pos2> = palm.iter().map(|&(x, y)| at(x, y)).collect();
    let capsule = |a: (f32, f32), b: (f32, f32), width: f32, col: Color32| {
        let (a, b, w) = (at(a.0, a.1), at(b.0, b.1), width * scale);
        painter.line_segment([a, b], Stroke::new(w, col));
        painter.circle_filled(a, w / 2.0, col);
        painter.circle_filled(b, w / 2.0, col);
    };
    for f in fingers {
        capsule(f.0, f.1, f.3, color);
    }
    painter.add(egui::Shape::convex_polygon(palm_points.clone(), color, Stroke::new(2.9 * scale, color)));
    for f in fingers {
        capsule(f.0, f.1, f.2, button);
    }
    painter.add(egui::Shape::convex_polygon(palm_points, button, Stroke::NONE));
}

/// Draw the icon of a tool, centred on `c` (about 20 points across).
fn tool_icon(painter: &egui::Painter, c: Pos2, tool: NavTool, ortho: bool, color: Color32, button: Color32) {
    let at = |x: f32, y: f32| c + vec2(x, y);
    let stroke = Stroke::new(1.6, color);
    let line = |pts: &[(f32, f32)]| {
        painter.add(egui::Shape::line(pts.iter().map(|&(x, y)| at(x, y)).collect(), stroke));
    };
    match tool {
        NavTool::Zoom => {
            painter.circle_stroke(at(-1.5, -1.5), 5.5, stroke);
            line(&[(2.6, 2.6), (7.5, 7.5)]);
            line(&[(-4.0, -1.5), (1.0, -1.5)]);
            line(&[(-1.5, -4.0), (-1.5, 1.0)]);
        }
        NavTool::Pan => pan_hand(painter, c, color, button),
        NavTool::Home => {
            line(&[(-8.0, 0.0), (0.0, -7.5), (8.0, 0.0)]);
            line(&[(-5.5, -1.5), (-5.5, 7.0), (5.5, 7.0), (5.5, -1.5)]);
            line(&[(-1.6, 7.0), (-1.6, 2.5), (1.6, 2.5), (1.6, 7.0)]);
        }
        NavTool::Ortho => {
            if ortho {
                // Square grid: parallel lines stay parallel.
                for k in [-6.0, 0.0, 6.0] {
                    line(&[(k, -6.0), (k, 6.0)]);
                    line(&[(-6.0, k), (6.0, k)]);
                }
            } else {
                // Grid in perspective: the lines run together towards the top.
                line(&[(-3.0, -6.0), (3.0, -6.0), (8.0, 6.0), (-8.0, 6.0), (-3.0, -6.0)]);
                line(&[(-1.0, -6.0), (-2.7, 6.0)]);
                line(&[(1.0, -6.0), (2.7, 6.0)]);
                line(&[(-5.5, 0.0), (5.5, 0.0)]);
            }
        }
    }
}

/// Draw the navigation ball and handle clicks (jump to a view) and drags (orbit).
pub fn navball(ui: &mut egui::Ui, area: Rect, camera: &Camera) -> NavAction {
    let center = nav_center(area);
    let hit = Rect::from_center_size(center, Vec2::splat(NAV_RADIUS * 2.0));
    let resp = ui.interact(hit, ui.scope_id().with("navball"), egui::Sense::click_and_drag());
    let hover = resp.hover_pos().and_then(|p| nav_pick(camera, center, p));
    let painter = ui.painter_at(hit.expand(6.0));
    for p in nav_poles(camera) {
        let at = center + p.offset * NAV_RADIUS * 0.78;
        let base = AXIS_COLORS[p.axis];
        let fade = 0.55 + 0.45 * (p.toward * 0.5 + 0.5);
        let color = base.gamma_multiply(fade);
        if p.positive {
            painter.line_segment([center, at], Stroke::new(2.0, color));
            crate::dot(&painter, at, 9.0, color);
            painter.text(at, Align2::CENTER_CENTER, AXIS_NAMES[p.axis], FontId::proportional(11.0), Color32::BLACK);
        } else {
            crate::dot(&painter, at, 6.5, base.gamma_multiply(0.45 * fade));
        }
        if hover == Some(p) {
            painter.circle_stroke(at, 11.0, Stroke::new(1.5, Color32::WHITE));
        }
    }
    let mut act = NavAction::default();
    // The buttons below the ball.
    for tool in TOOLS {
        let c = tool_center(area, tool);
        let r =
            ui.interact(Rect::from_center_size(c, Vec2::splat(TOOL_RADIUS * 2.0)), ui.scope_id().with(("nav-tool", tool as u8)), egui::Sense::click_and_drag());
        let active = r.hovered() || r.dragged();
        let bg = if active { Color32::from_rgb(95, 95, 100) } else { Color32::from_rgb(45, 45, 48) };
        let p = ui.painter_at(area);
        p.circle_filled(c, TOOL_RADIUS, bg);
        tool_icon(&p, c, tool, camera.ortho, Color32::from_gray(if active { 255 } else { 225 }), bg);
        let (hint, cursor) = match tool {
            NavTool::Zoom => ("Drag up or down to zoom (scroll wheel also works)", egui::CursorIcon::ResizeVertical),
            NavTool::Pan => (
                "Drag to move the view sideways and up or down (also middle or right mouse drag)",
                if r.dragged() { egui::CursorIcon::Grabbing } else { egui::CursorIcon::Grab },
            ),
            NavTool::Home => ("Show everything; with no data, go back to the origin", egui::CursorIcon::PointingHand),
            NavTool::Ortho => (
                if camera.ortho { "Orthographic view: click for perspective (key: 5)" } else { "Perspective view: click for orthographic (key: 5)" },
                egui::CursorIcon::PointingHand,
            ),
        };
        let r = r.on_hover_text(hint);
        if r.hovered() || r.dragged() {
            ui.ctx().set_cursor_icon(cursor);
        }
        match tool {
            NavTool::Zoom if r.dragged() => act.zoom += r.drag_delta().y,
            NavTool::Pan if r.dragged() => act.pan += r.drag_delta(),
            NavTool::Home if r.clicked() => act.home = true,
            NavTool::Ortho if r.clicked() => act.toggle_ortho = true,
            _ => {}
        }
    }
    if resp.dragged() {
        act.orbit = resp.drag_delta();
    }
    if resp.clicked()
        && let Some(p) = resp.interact_pointer_pos().and_then(|pos| nav_pick(camera, center, pos))
    {
        act.look_from = Some(p.dir);
    }
    act
}

/// What the header bar of the viewport changes.
pub struct ViewBar<'a> {
    pub mode: &'a mut ViewMode,
    pub grid: &'a mut GridSettings,
    pub axes: &'a mut [bool; 3],
    pub stats: &'a mut bool,
    pub ruler: &'a mut bool,
    /// Set when the background button was pressed.
    pub background: &'a mut bool,
    pub cavity: &'a mut Cavity,
    pub object_colors: &'a mut ObjectColors,
    pub highlights: &'a mut bool,
    /// The world axis that is up (0 X, 1 Y, 2 Z).
    pub up_axis: &'a mut usize,
    /// The orange line around the selected dataset.
    pub outline: &'a mut bool,
}

const BAR_BLUE: Color32 = Color32::from_rgb(66, 114, 196);

/// How wide the strip at the top right of the viewport is that the ball occupies.
pub fn nav_strip_width() -> f32 {
    NAV_RADIUS * 2.0 + NAV_RIGHT + NAV_MARGIN
}

/// A small icon for the header bar, centred on `c`.
fn bar_icon(painter: &egui::Painter, c: Pos2, kind: ViewMode, color: Color32) {
    let stroke = Stroke::new(1.4, color);
    match kind {
        ViewMode::Wireframe => {
            painter.circle_stroke(c, 7.5, stroke);
            painter.line_segment([c + vec2(-7.5, 0.0), c + vec2(7.5, 0.0)], Stroke::new(1.0, color));
            painter.add(egui::Shape::line(
                (0..=16)
                    .map(|i| {
                        let a = i as f32 / 16.0 * std::f32::consts::TAU;
                        c + vec2(a.cos() * 3.5, a.sin() * 7.5)
                    })
                    .collect(),
                Stroke::new(1.0, color),
            ));
        }
        ViewMode::Normal => {
            painter.circle_filled(c, 7.5, color);
        }
        ViewMode::Translucent => {
            painter.circle_stroke(c, 7.5, stroke);
            // The left half filled, the right half seen through.
            painter.add(egui::Shape::convex_polygon(
                (0..=12)
                    .map(|i| {
                        let a = std::f32::consts::FRAC_PI_2 + i as f32 / 12.0 * std::f32::consts::PI;
                        c + vec2(a.cos(), a.sin()) * 7.5
                    })
                    .collect(),
                color.gamma_multiply(0.7),
                Stroke::NONE,
            ));
        }
    }
}

/// A square header button; `selected` colours it blue.
fn bar_button(ui: &mut egui::Ui, selected: bool, hint: &str, draw: impl FnOnce(&egui::Painter, Pos2, Color32)) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(28.0, 24.0), egui::Sense::click());
    let bg = if selected {
        BAR_BLUE
    } else if resp.hovered() {
        Color32::from_gray(80)
    } else {
        Color32::from_gray(58)
    };
    ui.painter().rect_filled(rect, 4.0, bg);
    draw(ui.painter(), rect.center(), if selected { Color32::WHITE } else { Color32::from_gray(225) });
    resp.on_hover_text(hint)
}

/// The header bar at the top of the viewport, left of the ball: the overlays menu and the three view modes.
pub fn view_bar(ui: &mut egui::Ui, area: Rect, bar: ViewBar) {
    let pos = pos2(area.right() - nav_strip_width() - 6.0, area.top() + 8.0);
    egui::Area::new(ui.scope_id().with("view-bar")).fixed_pos(pos).pivot(Align2::RIGHT_TOP).order(egui::Order::Foreground).show(ui.ctx(), |ui| {
        egui::Frame::NONE.fill(Color32::from_black_alpha(120)).corner_radius(6.0).inner_margin(4.0).show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 3.0;
                // Overlays: a button with a drop-down.
                let button = egui::Button::new("").min_size(vec2(40.0, 24.0));
                let config = egui::containers::menu::MenuConfig::new().close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside);
                let (resp, _) = egui::containers::menu::MenuButton::from_button(button).config(config).ui(ui, |ui| {
                    overlays_menu(
                        ui,
                        bar.grid,
                        bar.axes,
                        bar.stats,
                        bar.ruler,
                        bar.background,
                        bar.cavity,
                        bar.object_colors,
                        bar.highlights,
                        bar.up_axis,
                        bar.outline,
                    )
                });
                let p = ui.painter();
                let c = resp.rect.center() + vec2(-6.0, 0.0);
                let col = if resp.hovered() { Color32::WHITE } else { Color32::from_gray(225) };
                p.circle_stroke(c + vec2(-2.5, 0.0), 6.0, Stroke::new(1.4, col));
                p.circle_filled(c + vec2(2.5, 0.0), 6.0, col.gamma_multiply(0.8));
                let a = resp.rect.center() + vec2(11.0, 0.0);
                p.add(egui::Shape::convex_polygon(vec![a + vec2(-3.5, -2.0), a + vec2(3.5, -2.0), a + vec2(0.0, 2.5)], col, Stroke::NONE));
                resp.on_hover_text("Viewport overlays: floor grid, axes, statistics");
                ui.add_space(6.0);
                for (mode, hint) in [
                    (ViewMode::Wireframe, "Wireframe: every mesh as lines, whatever its own look"),
                    (ViewMode::Translucent, "Translucent: every mesh seen through"),
                    (ViewMode::Normal, "Normal: every dataset as its own settings say"),
                ] {
                    if bar_button(ui, *bar.mode == mode, hint, |p, c, col| bar_icon(p, c, mode, col)).clicked() {
                        *bar.mode = mode;
                    }
                }
            });
        });
    });
}

#[allow(clippy::too_many_arguments)]
fn overlays_menu(
    ui: &mut egui::Ui,
    grid: &mut GridSettings,
    axes: &mut [bool; 3],
    stats: &mut bool,
    ruler: &mut bool,
    background: &mut bool,
    cavity: &mut Cavity,
    object_colors: &mut ObjectColors,
    highlights: &mut bool,
    up_axis: &mut usize,
    outline: &mut bool,
) {
    ui.set_min_width(230.0);
    ui.heading("Viewport Overlays");
    ui.separator();
    ui.label("Guides");
    ui.checkbox(&mut grid.show, "Floor").on_hover_text("A grid in the XY plane");
    ui.checkbox(ruler, "Scale bar").on_hover_text("In an orthographic view: a bar of a round length, to feel how large the data is");
    ui.horizontal(|ui| {
        ui.label("Axes");
        for (i, name) in AXIS_NAMES.iter().enumerate() {
            ui.toggle_value(&mut axes[i], *name).on_hover_text(format!("Show the {name} axis in the viewport"));
        }
    });
    ui.horizontal(|ui| {
        ui.label("Up axis");
        for (i, name) in AXIS_NAMES.iter().enumerate() {
            ui.selectable_value(up_axis, i, *name).on_hover_text(format!("{name} is up: the view turns around it, and the floor and the light follow"));
        }
    });
    ui.checkbox(outline, "Selection outline").on_hover_text("An orange line around the selected dataset");
    if ui.button("Background").on_hover_text("Color or gradient behind the data").clicked() {
        *background = true;
    }
    ui.separator();
    ui.label("Shading");
    ui.checkbox(&mut cavity.on, "Cavity")
        .on_hover_text("Creases a little darker and edges that stick out a little lighter, which makes the shape easier to read");
    if cavity.on {
        ui.horizontal(|ui| {
            ui.add(egui::DragValue::new(&mut cavity.ridge).speed(0.02).range(0.0..=4.0).prefix("ridge "));
            ui.add(egui::DragValue::new(&mut cavity.valley).speed(0.02).range(0.0..=4.0).prefix("valley "));
        });
    }
    ui.horizontal(|ui| {
        ui.label("Object color");
        let mut random = *object_colors == ObjectColors::Random;
        ui.selectable_value(&mut random, false, "Own").on_hover_text("Every dataset in the color it was given");
        ui.selectable_value(&mut random, true, "Random").on_hover_text(
            "A color of its own for every plain-coloured dataset, not too dark and not too light. Datasets coloured by their data keep their colormap.",
        );
        *object_colors = if random { ObjectColors::Random } else { ObjectColors::Own };
    });
    ui.checkbox(highlights, "Highlights").on_hover_text("The shine where a surface faces the viewer. Off: matt surfaces");
    ui.checkbox(stats, "Statistics").on_hover_text("Frame time and GPU memory in the viewport corner");
}

/// The longest "round" length (1, 2 or 5 times a power of ten) that fits in `max_points` of screen when
/// one point is `per_point` world units. Returns the length in world units and in points.
pub fn ruler_length(per_point: f32, max_points: f32) -> Option<(f32, f32)> {
    if !(per_point.is_finite() && per_point > 0.0 && max_points > 0.0) {
        return None;
    }
    let room = per_point * max_points;
    let base = 10f32.powf(room.log10().floor());
    [5.0, 2.0, 1.0].into_iter().map(|k| k * base).find(|l| *l <= room).map(|l| (l, l / per_point))
}

/// How a length reads on the ruler: no more digits than it needs.
pub fn ruler_label(len: f32) -> String {
    if len >= 1e6 || len < 1e-3 {
        format!("{len:e}")
    } else if len >= 1.0 {
        format!("{len:.0}")
    } else {
        format!("{len}")
    }
}

/// A bar in the bottom left corner of an orthographic view whose length is a round number of world units.
pub fn ruler(ui: &egui::Ui, area: Rect, camera: &Camera) {
    let per_point = 2.0 * camera.distance * (camera.fov_y * 0.5).tan() / area.height().max(1.0);
    let Some((len, pts)) = ruler_length(per_point, 160.0) else { return };
    if pts < 40.0 {
        return;
    }
    let label = format!("{} m", ruler_label(len));
    let origin = pos2(area.left() + 24.0, area.bottom() - 28.0);
    let painter = ui.painter_at(area);
    let color = Color32::from_gray(225);
    let galley = painter.layout_no_wrap(label, FontId::monospace(11.0), color);
    let bg = Rect::from_min_size(origin + vec2(-8.0, -galley.size().y - 12.0), vec2(pts.max(galley.size().x) + 16.0, galley.size().y + 22.0));
    painter.rect_filled(bg, 4.0, Color32::from_black_alpha(110));
    let stroke = Stroke::new(1.5, color);
    let end = origin + vec2(pts, 0.0);
    painter.line_segment([origin, end], stroke);
    for x in [origin, end] {
        painter.line_segment([x + vec2(0.0, -5.0), x + vec2(0.0, 5.0)], stroke);
    }
    // Small ticks at the tenths.
    for i in 1..10 {
        let x = origin + vec2(pts * i as f32 / 10.0, 0.0);
        painter.line_segment([x, x + vec2(0.0, -if i == 5 { 4.0 } else { 2.5 })], Stroke::new(1.0, color.gamma_multiply(0.7)));
    }
    painter.galley(origin + vec2(0.0, -galley.size().y - 7.0), galley, color);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_ruler_picks_a_round_length_that_fits() {
        // 0.01 world units per point, 160 points of room = 1.6 units: the longest of 1, 2, 5 x 10^k that fits is 1.
        let (len, pts) = ruler_length(0.01, 160.0).unwrap();
        assert!((len - 1.0).abs() < 1e-6 && (pts - 100.0).abs() < 1e-3);
        assert_eq!(ruler_length(0.05, 160.0).map(|r| r.0), Some(5.0)); // room 8
        assert_eq!(ruler_length(0.02, 160.0).map(|r| r.0), Some(2.0)); // room 3.2
        assert_eq!(ruler_length(300.0, 160.0).map(|r| r.0), Some(20000.0)); // room 48000
        assert!(ruler_length(0.0, 160.0).is_none() && ruler_length(f32::NAN, 160.0).is_none());
        assert_eq!(ruler_label(5.0), "5");
        assert_eq!(ruler_label(0.2), "0.2");
        assert_eq!(ruler_label(20000.0), "20000");
    }

    #[test]
    fn the_tool_buttons_sit_in_a_column_below_the_ball_without_touching_each_other() {
        let area = Rect::from_min_size(pos2(0.0, 0.0), vec2(800.0, 600.0));
        let centers: Vec<Pos2> = TOOLS.iter().map(|t| tool_center(area, *t)).collect();
        assert!(centers.iter().all(|c| c.x == nav_center(area).x));
        assert!(centers[0].y - nav_center(area).y > NAV_RADIUS + TOOL_RADIUS, "below the ball");
        assert!(centers.windows(2).all(|w| w[1].y - w[0].y > TOOL_RADIUS * 2.0));
        assert!(area.contains(*centers.last().unwrap()));
    }

    /// Run the ball for one frame with `events`; returns what it asked for.
    fn frame(ctx: &egui::Context, area: Rect, cam: &Camera, t: f64, events: Vec<egui::Event>) -> NavAction {
        let input = egui::RawInput { screen_rect: Some(area), time: Some(t), events, ..Default::default() };
        let mut act = NavAction::default();
        let _ = ctx.run_ui(input, |ui| {
            act = navball(ui, area, cam);
        });
        act
    }

    #[test]
    fn the_buttons_zoom_pan_go_home_and_switch_projection() {
        use egui::{Event, Modifiers, PointerButton};
        let ctx = egui::Context::default();
        let area = Rect::from_min_size(pos2(0.0, 0.0), vec2(800.0, 600.0));
        let cam = Camera::default();
        let btn = |pos, pressed| Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE };
        let mut t = 0.0;
        let mut run = |events: Vec<Event>| {
            t += 0.016;
            frame(&ctx, area, &cam, t, events)
        };
        run(vec![]);
        // Click a button: press and release without moving.
        let mut click = |tool: NavTool| {
            let at = tool_center(area, tool);
            run(vec![Event::PointerMoved(at)]);
            run(vec![btn(at, true)]);
            run(vec![btn(at, false)])
        };
        assert!(click(NavTool::Home).home);
        assert!(click(NavTool::Ortho).toggle_ortho);
        let a = click(NavTool::Zoom);
        assert!(!a.home && !a.toggle_ortho && a.zoom == 0.0, "a click on the magnifier does nothing");
        // Drag the hand: the view moves by the drag; the magnifier: up is negative.
        for (tool, to) in [(NavTool::Pan, vec2(20.0, -10.0)), (NavTool::Zoom, vec2(0.0, -30.0))] {
            let at = tool_center(area, tool);
            run(vec![Event::PointerMoved(at)]);
            run(vec![btn(at, true)]);
            let a = run(vec![Event::PointerMoved(at + to)]);
            let a2 = run(vec![Event::PointerMoved(at + to * 2.0)]);
            run(vec![btn(at + to * 2.0, false)]);
            match tool {
                NavTool::Pan => assert!((a.pan + a2.pan - to * 2.0).length() < 1.0, "{:?} {:?}", a.pan, a2.pan),
                _ => assert!(a.zoom + a2.zoom < -50.0 && a.pan == Vec2::ZERO),
            }
        }
    }

    #[test]
    fn looking_down_an_axis_puts_that_pole_at_the_centre_facing_the_viewer() {
        let mut cam = Camera::default();
        cam.set_direction(Vec3::Z);
        let poles = nav_poles(&cam);
        let top = poles.last().unwrap();
        assert_eq!((top.axis, top.positive), (2, true), "nearest pole is +Z");
        assert!(top.offset.length() < 0.05 && top.toward > 0.99);
        assert_eq!(poles.first().map(|p| (p.axis, p.positive)), Some((2, false)), "farthest is -Z");
        // Seen from above the other axes lie flat on the ball.
        let x = poles.iter().find(|p| p.axis == 0 && p.positive).unwrap();
        assert!(x.offset.length() > 0.9, "the other axes lie in the screen plane");
    }

    #[test]
    fn picking_selects_the_visible_pole_and_ignores_empty_space() {
        let mut cam = Camera::default();
        cam.set_direction(Vec3::X);
        let center = pos2(100.0, 100.0);
        // The near +X pole is in the middle and wins over the -X one hidden behind it.
        let hit = nav_pick(&cam, center, center).unwrap();
        assert_eq!((hit.axis, hit.positive), (0, true));
        assert!(nav_pick(&cam, center, center + vec2(200.0, 0.0)).is_none());
        // Click exactly on +Y wherever it is drawn.
        let y = nav_poles(&cam).into_iter().find(|p| p.axis == 1 && p.positive).unwrap();
        let hit = nav_pick(&cam, center, center + y.offset * NAV_RADIUS * 0.78).unwrap();
        assert_eq!((hit.axis, hit.positive), (1, true));
    }
}
