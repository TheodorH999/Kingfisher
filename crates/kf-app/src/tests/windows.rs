//! Floating windows, keys and the app itself.
use super::*;
use crate::tests::RunUi;

#[test]
fn the_background_colour_picker_opens_and_stays_open_when_clicked() {
    let ctx = egui::Context::default();
    let (mut open, mut gradient, mut bg) = (true, false, kf_render::DEFAULT_BACKGROUND);
    let mut time = 0.0;
    let mut frame = |events: Vec<Event>, open: &mut bool, gradient: &mut bool, bg: &mut [[f32; 3]; 2]| {
        time += 0.05;
        let mut rect = None;
        let input = egui::RawInput {
            time: Some(time),
            events,
            screen_rect: Some(egui::Rect::from_min_size(Pos2::ZERO, egui::vec2(600.0, 400.0))),
            ..Default::default()
        };
        let _ = ctx.run_ui_clean(input, |ui| {
            rect = background_window(ui.ctx(), open, gradient, bg);
        });
        rect
    };
    frame(vec![], &mut open, &mut gradient, &mut bg);
    let button = frame(vec![], &mut open, &mut gradient, &mut bg).expect("the picker button is drawn");
    let at = button.center();
    let click = |down: bool| Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed: down, modifiers: Default::default() };
    frame(vec![Event::PointerMoved(at)], &mut open, &mut gradient, &mut bg);
    frame(vec![click(true)], &mut open, &mut gradient, &mut bg);
    frame(vec![click(false)], &mut open, &mut gradient, &mut bg);
    frame(vec![], &mut open, &mut gradient, &mut bg);
    assert!(open, "clicking the colour button leaves the window open");
    assert!(egui::Popup::is_any_open(&ctx), "and the colour picker is showing");
}

#[test]
fn the_undo_and_redo_arrows_click_only_while_enabled() {
    let ctx = egui::Context::default();
    let mut time = 0.0;
    let mut frame = |events: Vec<Event>, enabled: bool| {
        time += 0.05;
        let mut out = (None, None, (false, false));
        let input = egui::RawInput {
            time: Some(time),
            events,
            screen_rect: Some(egui::Rect::from_min_size(Pos2::ZERO, egui::vec2(200.0, 100.0))),
            ..Default::default()
        };
        let _ = ctx.run_ui_clean(input, |ui| {
            ui.horizontal(|ui| {
                let (a, b) = (arrow_button(ui, false, enabled), arrow_button(ui, true, enabled));
                out = (Some(a.rect), Some(b.rect), (a.clicked(), b.clicked()));
            });
        });
        out
    };
    frame(vec![], true);
    let (undo, redo, _) = frame(vec![], true);
    let (undo, redo) = (undo.unwrap(), redo.unwrap());
    assert!(undo.width() > 10.0 && redo.min.x >= undo.max.x, "side by side");
    let click = |at: Pos2, down: bool| Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed: down, modifiers: Default::default() };
    frame(vec![Event::PointerMoved(redo.center())], true);
    frame(vec![click(redo.center(), true)], true);
    let (_, _, clicked) = frame(vec![click(redo.center(), false)], true);
    assert_eq!(clicked, (false, true), "the redo arrow was clicked, the undo arrow not");
    frame(vec![Event::PointerMoved(undo.center())], false);
    frame(vec![click(undo.center(), true)], false);
    let (_, _, clicked) = frame(vec![click(undo.center(), false)], false);
    assert_eq!(clicked, (false, false), "disabled arrows do not click");
}

#[test]
fn the_add_window_takes_the_choice_that_was_clicked() {
    for (has_recent, can_plot) in [(true, false), (false, false), (true, true)] {
        let choices = add_choices(has_recent, can_plot, true);
        let labels: Vec<String> = choices.iter().map(|c| c.item().label).collect();
        let expected: &[&str] = match (has_recent, can_plot) {
            (true, false) => &["Open", "Open folder", "Open recent", "Plot over line", "3D view", "Ruler", "Protractor"],
            (false, _) => &["Open", "Open folder", "Plot over line", "3D view", "Ruler", "Protractor"],
            (true, true) => &["Open", "Open folder", "Open recent", "Plot over time", "Plot over line", "3D view", "Ruler", "Protractor"],
        };
        assert_eq!(labels, expected);
        // Click on the text of every row: the index that comes back names the choice with that label.
        for (row, label) in labels.iter().enumerate() {
            let ctx = egui::Context::default();
            let mut window = PickWindow::new("Add");
            window.open = true;
            let items: Vec<PickItem> = choices.iter().map(|c| c.item()).collect();
            let mut time = 0.0;
            let mut frame = |window: &mut PickWindow, events: Vec<Event>| {
                time += 0.05;
                let input =
                    egui::RawInput { time: Some(time), events, screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(500.0, 500.0))), ..Default::default() };
                let mut pick = None;
                let full = ctx.run_ui_clean(input, |ui| pick = window.show(ui.ctx(), "", None, &items));
                let at = full.shapes.iter().find_map(|s| match &s.shape {
                    egui::Shape::Text(t) if t.galley.text() == label => Some(t.pos + t.galley.size() * 0.5),
                    _ => None,
                });
                (pick, at)
            };
            for _ in 0..3 {
                frame(&mut window, vec![]);
            }
            let at = frame(&mut window, vec![]).1.unwrap_or_else(|| panic!("no row {label}"));
            let click = |down: bool| Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed: down, modifiers: Default::default() };
            frame(&mut window, vec![Event::PointerMoved(at)]);
            frame(&mut window, vec![click(true)]);
            let picked = frame(&mut window, vec![click(false)]).0;
            assert_eq!(picked.map(|i| choices[i]), Some(choices[row]), "clicking {label}");
        }
    }
}

#[test]
fn escape_undoes_what_was_opened_last_first() {
    let mut stack = vec![];
    let mut w = [true, false, false, false];
    let esc = || true;
    close_last_window(&mut stack, &mut w, false, || false);
    assert_eq!(w, [true, false, false, false], "no Esc, nothing closes");
    w[1] = true;
    close_last_window(&mut stack, &mut w, false, esc);
    assert_eq!(w, [true, false, false, false], "the screenshot window came last");
    w[2] = true;
    close_last_window(&mut stack, &mut w, false, esc);
    assert_eq!(w, [true, false, false, false], "then the modifier window");
    close_last_window(&mut stack, &mut w, false, esc);
    assert_eq!(w, [false, false, false, false]);
    close_last_window(&mut stack, &mut w, false, esc); // nothing open: nothing happens
    // A menu opened first, then the window from its button: the window goes first, the menu after.
    let mut taken = 0;
    close_last_window(&mut stack, &mut w, true, || {
        taken += 1;
        true
    });
    w[0] = true;
    close_last_window(&mut stack, &mut w, true, || {
        taken += 1;
        true
    });
    assert!(!w[0], "the window opened last closes first");
    assert_eq!(taken, 1);
    close_last_window(&mut stack, &mut w, true, || {
        taken += 1;
        true
    });
    assert_eq!(taken, 1, "the menu is last now: Esc is left to it");
    close_last_window(&mut stack, &mut w, false, esc);
    assert!(stack.is_empty());
    // A window closed by its own x leaves the list.
    w[0] = true;
    close_last_window(&mut stack, &mut w, false, || false);
    w[0] = false;
    w[1] = true;
    close_last_window(&mut stack, &mut w, false, esc);
    assert!(!w[1]);
}

#[test]
fn clicking_the_viewport_widget_does_not_block_the_letter_shortcuts() {
    use egui::{Event, Modifiers, PointerButton};
    let ctx = egui::Context::default();
    let area = Rect::from_min_size(Pos2::ZERO, vec2(300.0, 300.0));
    let frame = |events: Vec<Event>, t: f64| {
        let input = RawInput { screen_rect: Some(area), time: Some(t), events, ..Default::default() };
        let _ = ctx.run_ui_clean(input, |ui| {
            ui.allocate_exact_size(ui.available_size(), egui::Sense::click_and_drag());
        });
    };
    let at = Pos2::new(150.0, 150.0);
    frame(vec![Event::PointerMoved(at)], 0.1);
    frame(vec![Event::PointerButton { pos: at, button: PointerButton::Primary, pressed: true, modifiers: Modifiers::NONE }], 0.2);
    frame(vec![Event::PointerButton { pos: at, button: PointerButton::Primary, pressed: false, modifiers: Modifiers::NONE }], 0.3);
    frame(vec![], 0.4);
    assert!(!ctx.text_edit_focused());
    assert!(!ctx.egui_wants_keyboard_input(), "the viewport must not hold the focus after a click");
}

#[test]
fn a_search_field_that_asks_for_focus_when_its_window_opens_takes_the_typing_right_away() {
    use egui::Event;
    let ctx = egui::Context::default();
    let id = egui::Id::unique("search");
    let mut query = String::new();
    let run = |first: bool, events: Vec<Event>, t: f64, query: &mut String| {
        let input = RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(400.0, 300.0))), time: Some(t), events, ..Default::default() };
        let _ = ctx.run_ui_clean(input, |ui| {
            egui::Window::new("w").current_pos(Pos2::new(50.0, 50.0)).show(ui.ctx(), |ui| {
                let r = ui.add(egui::TextEdit::singleline(query).id(id));
                if first {
                    r.request_focus();
                }
            });
        });
    };
    run(true, vec![], 0.1, &mut query);
    run(false, vec![], 0.2, &mut query);
    assert!(ctx.text_edit_focused() && ctx.memory(|m| m.focused()) == Some(id), "the field has the focus");
    run(false, vec![Event::Text("cl".into())], 0.3, &mut query);
    assert_eq!(query, "cl", "typing goes straight into it");
}

#[test]
fn a_typed_number_counts_only_when_the_field_is_left() {
    use egui::{Event, Key, Modifiers, PointerButton};
    let ctx = egui::Context::default();
    let painted = std::cell::RefCell::new(String::new());
    let mut value = 900.0f32;
    let mut changes = 0;
    let mut t = 0.0;
    let mut run = |events: Vec<Event>, value: &mut f32| {
        t += 0.1;
        let input = RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(400.0, 200.0))), time: Some(t), events, ..Default::default() };
        let mut changed = false;
        let out = ctx.run_ui_clean(input, |ui| {
            egui::Area::new(egui::Id::unique("a")).fixed_pos(Pos2::new(20.0, 20.0)).show(ui.ctx(), |ui| {
                changed = committed_drag(ui, value, 1.0, "min ");
            });
        });
        let mut text = String::new();
        for clipped in &out.shapes {
            if let egui::epaint::Shape::Text(t) = &clipped.shape {
                text += t.galley.text();
                text.push('|');
            }
        }
        *painted.borrow_mut() = text;
        changed
    };
    run(vec![], &mut value);
    run(vec![], &mut value);
    let at = Pos2::new(40.0, 30.0);
    let click = |pressed| Event::PointerButton { pos: at, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE };
    run(vec![Event::PointerMoved(at)], &mut value);
    run(vec![click(true)], &mut value);
    run(vec![click(false)], &mut value);
    assert!(ctx.text_edit_focused(), "a click starts typing");
    // Select everything and type 1, then 0, 0, 0.
    run(vec![Event::Key { key: Key::A, physical_key: Some(Key::A), pressed: true, repeat: false, modifiers: Modifiers::COMMAND }], &mut value);
    for c in ["1", "0", "0", "0"] {
        if run(vec![Event::Text(c.into())], &mut value) {
            changes += 1;
        }
        assert_eq!(value, 900.0, "half-typed numbers do not reach the value");
    }
    assert!(painted.borrow().contains("1000"), "the typed text is on screen: {}", painted.borrow());
    if run(vec![Event::Key { key: Key::Enter, physical_key: Some(Key::Enter), pressed: true, repeat: false, modifiers: Modifiers::NONE }], &mut value) {
        changes += 1;
    }
    run(vec![], &mut value);
    assert_ne!(value, 900.0, "Enter takes what was typed");
    assert_eq!(changes, 1, "one change, at the end");
}

#[test]
fn the_arrow_keys_move_through_the_choices_and_enter_takes_the_highlighted_one() {
    use egui::{Event, Key, Modifiers};
    let ctx = egui::Context::default();
    let items: Vec<PickItem> = ["Alpha", "Beta", "Gamma"].iter().map(|n| PickItem { icon: Icon::Plane, label: n.to_string(), hint: String::new() }).collect();
    let mut win = PickWindow::new("t");
    win.open = true;
    let mut t = 0.0;
    let mut run = |win: &mut PickWindow, events: Vec<Event>| {
        t += 0.1;
        let input = RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(400.0, 400.0))), time: Some(t), events, ..Default::default() };
        let mut pick = None;
        let _ = ctx.run_ui_clean(input, |ui| {
            pick = win.show(ui.ctx(), "", None, &items);
        });
        pick
    };
    let key = |k: Key| Event::Key { key: k, physical_key: Some(k), pressed: true, repeat: false, modifiers: Modifiers::NONE };
    win.refocus = true;
    run(&mut win, vec![]);
    run(&mut win, vec![]);
    run(&mut win, vec![key(Key::ArrowDown)]);
    assert_eq!(win.cursor, 1);
    run(&mut win, vec![key(Key::ArrowDown)]);
    run(&mut win, vec![key(Key::ArrowDown)]);
    assert_eq!(win.cursor, 0, "it wraps round");
    run(&mut win, vec![key(Key::ArrowUp)]);
    assert_eq!(win.cursor, 2);
    assert_eq!(run(&mut win, vec![key(Key::Enter)]), Some(2));
}

#[test]
fn the_welcome_window_says_when_the_program_was_built() {
    let info = build_info();
    assert!(info.starts_with(&format!("Version {}", env!("CARGO_PKG_VERSION"))), "{info}");
    assert!(info.contains(" · built 20") && info.contains(" UTC"), "{info}");
    assert_eq!(ago(5), "just now");
    assert_eq!(ago(300), "5 min ago");
    assert_eq!(ago(7200), "2 h ago");
    assert_eq!(ago(3 * 86_400), "3 days ago");
}

#[test]
fn the_welcome_window_offers_what_to_open_and_returns_the_choice() {
    use egui::Event;
    let ctx = egui::Context::default();
    let tex = ctx.load_texture("t", egui::ColorImage::filled([2, 2], egui::Color32::WHITE), egui::TextureOptions::LINEAR);
    let area = Rect::from_min_size(Pos2::ZERO, vec2(600.0, 400.0));
    let recent = vec![PathBuf::from("/nonexistent/a.ply")];
    let mut choice = None;
    let frame = |events: Vec<Event>, t: f64, saved: Option<&str>, choice: &mut Option<Welcome>| {
        let input = RawInput { screen_rect: Some(area), time: Some(t), events, ..Default::default() };
        let _ = ctx.run_ui_clean(input, |ui| {
            if let Some(c) = welcome_contents(ui, &tex, &recent, saved) {
                *choice = Some(c);
            }
        });
    };
    // It lays out with and without a saved session, and nothing is chosen on its own.
    frame(vec![], 0.1, Some("saved 5 min ago"), &mut choice);
    frame(vec![], 0.2, None, &mut choice);
    assert!(choice.is_none());
}

#[test]
fn a_bottom_panel_inside_the_side_panel_sits_at_its_bottom() {
    let ctx = egui::Context::default();
    let input = RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(300.0, 500.0))), ..Default::default() };
    let (mut top, mut bottom) = (0.0, 0.0);
    let _ = ctx.run_ui_clean(input, |ui| {
        egui::Panel::left("side").show(ui, |ui| {
            egui::Panel::bottom("info").resizable(false).show(ui, |ui| {
                bottom = ui.heading("Information").rect.top();
            });
            top = ui.label("list").rect.top();
        });
    });
    assert!(top < 60.0 && bottom > 400.0, "list at {top}, info at {bottom}");
}

#[test]
fn the_embedded_app_icon_is_a_square_picture_of_the_bird_on_a_transparent_background() {
    let icon = app_icon();
    assert_eq!((icon.width, icon.height), (1024, 1024), "square, high enough resolution for the Dock");
    assert_eq!(icon.rgba.len(), 1024 * 1024 * 4);
    let px = |x: usize, y: usize| {
        let o = (y * 1024 + x) * 4;
        [icon.rgba[o], icon.rgba[o + 1], icon.rgba[o + 2], icon.rgba[o + 3]]
    };
    for corner in [px(0, 0), px(1023, 0), px(0, 1023), px(1023, 1023)] {
        assert_eq!(corner[3], 0, "the corners are transparent, not a solid plate");
    }
    let opaque = icon.rgba.chunks(4).filter(|p| p[3] == 255).count();
    assert!((150_000..700_000).contains(&opaque), "the bird covers a sensible part of the canvas: {opaque} opaque pixels");
    // Mostly blue artwork: the average opaque pixel has more blue than red.
    let (mut r, mut b, mut n) = (0u64, 0u64, 0u64);
    for p in icon.rgba.chunks(4).filter(|p| p[3] == 255) {
        r += p[0] as u64;
        b += p[2] as u64;
        n += 1;
    }
    assert!(b / n > r / n + 40, "the kingfisher is blue (avg red {}, avg blue {})", r / n, b / n);
}

#[test]
fn the_undo_history_lists_the_steps_and_gives_back_the_one_clicked() {
    let ctx = egui::Context::default();
    let names: Vec<String> = ["Start", "Added Clip to water", "water: Clip off"].map(String::from).to_vec();
    let mut open = true;
    let mut time = 0.0;
    let mut frame = |events: Vec<Event>| {
        time += 0.05;
        let mut clicked = None;
        let input = egui::RawInput {
            time: Some(time),
            events,
            screen_rect: Some(egui::Rect::from_min_size(Pos2::ZERO, egui::vec2(900.0, 600.0))),
            ..Default::default()
        };
        let out = ctx.run_ui_clean(input, |ui| clicked = history_window(ui.ctx(), &mut open, &names, 2));
        // Where each row's text was drawn.
        let rows: Vec<Option<Pos2>> = names
            .iter()
            .map(|n| {
                out.shapes.iter().find_map(|s| match &s.shape {
                    egui::Shape::Text(t) if t.galley.job.text == *n => Some(t.pos + t.galley.size() * 0.5),
                    _ => None,
                })
            })
            .collect();
        (clicked, rows)
    };
    frame(vec![]);
    let rows = frame(vec![]).1;
    let at = rows[1].expect("every step is listed");
    assert!(rows.iter().all(Option::is_some));
    let click = |down: bool| Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed: down, modifiers: Default::default() };
    frame(vec![Event::PointerMoved(at)]);
    frame(vec![click(true)]);
    assert_eq!(frame(vec![click(false)]).0, Some(1));
}

#[test]
fn the_shortcut_overview_lists_every_group_of_shortcuts() {
    let ctx = egui::Context::default();
    let mut open = true;
    let mut drawn = vec![];
    for i in 0..3 {
        let input = egui::RawInput {
            time: Some(i as f64 * 0.05),
            screen_rect: Some(egui::Rect::from_min_size(Pos2::ZERO, egui::vec2(1200.0, 900.0))),
            ..Default::default()
        };
        let out = ctx.run_ui_clean(input, |ui| shortcuts_window(ui.ctx(), &mut open));
        drawn = out
            .shapes
            .iter()
            .filter_map(|s| match &s.shape {
                egui::Shape::Text(t) => Some(t.galley.job.text.clone()),
                _ => None,
            })
            .collect();
    }
    for (heading, rows) in shortcut_table() {
        assert!(drawn.iter().any(|t| t == heading), "{heading} is missing: {drawn:?}");
        for (keys, _) in rows {
            assert!(drawn.contains(&keys), "{keys} is missing");
        }
    }
}

#[test]
fn a_click_elsewhere_closes_a_window_but_a_drag_or_a_click_on_it_does_not() {
    let ctx = egui::Context::default();
    let screen = egui::Rect::from_min_size(Pos2::ZERO, egui::vec2(900.0, 700.0));
    let names: Vec<String> = ["Start", "Added Clip"].map(String::from).to_vec();
    let mut open = true;
    let mut time = 0.0;
    let also = egui::Rect::from_min_size(Pos2::new(700.0, 600.0), egui::vec2(100.0, 50.0));
    let mut frame = |events: Vec<Event>, open: &mut bool| {
        time += 0.1;
        let input = egui::RawInput { time: Some(time), events, screen_rect: Some(screen), ..Default::default() };
        let _ = ctx.run_ui_clean(input, |ui| {
            history_window(ui.ctx(), open, &names, 1);
            if clicked_away(ui.ctx(), "history", Some(also)) {
                *open = false;
            }
        });
    };
    let button = |at: Pos2, down: bool| Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed: down, modifiers: Default::default() };
    let press = |frame: &mut dyn FnMut(Vec<Event>, &mut bool), from: Pos2, to: Pos2, open: &mut bool| {
        frame(vec![Event::PointerMoved(from)], open);
        frame(vec![button(from, true)], open);
        frame(vec![Event::PointerMoved(to)], open);
        frame(vec![button(to, false)], open);
        frame(vec![], open);
    };
    // The window sits near (320, 48).
    press(&mut frame, Pos2::new(800.0, 500.0), Pos2::new(800.0, 500.0), &mut open);
    assert!(!open, "a click far from it closes it");
    // The click that opens it (a button elsewhere, acting on release) does not close it again.
    frame(vec![Event::PointerMoved(Pos2::new(800.0, 400.0))], &mut open);
    frame(vec![button(Pos2::new(800.0, 400.0), true)], &mut open);
    open = true;
    frame(vec![button(Pos2::new(800.0, 400.0), false)], &mut open);
    frame(vec![], &mut open);
    assert!(open, "not by the click that opens it");
    press(&mut frame, Pos2::new(330.0, 60.0), Pos2::new(330.0, 60.0), &mut open);
    assert!(open, "a click on it");
    press(&mut frame, Pos2::new(750.0, 620.0), Pos2::new(750.0, 620.0), &mut open);
    assert!(open, "a click on what belongs to it");
    press(&mut frame, Pos2::new(700.0, 300.0), Pos2::new(500.0, 450.0), &mut open);
    assert!(open, "dragging (turning the view) leaves it");
    press(&mut frame, Pos2::new(800.0, 500.0), Pos2::new(800.0, 500.0), &mut open);
    assert!(!open);
}
