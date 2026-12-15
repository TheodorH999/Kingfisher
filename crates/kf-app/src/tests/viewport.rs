//! What is drawn over the view, the mouse wheel and how numbers are written.
use super::*;
use crate::tests::RunUi;

#[test]
fn colour_bar_values_follow_the_scale_and_symmetric_ranges_centre_on_zero() {
    let cb = |log| Colorbar { title: String::new(), ramp: vec![[0; 3], [255; 3]], lo: 1.0, hi: 100.0, log, notation: Notation::Auto };
    assert!((colorbar_value(&cb(true), 0.5) - 10.0).abs() < 1e-3);
    assert!((colorbar_value(&cb(false), 0.5) - 50.5).abs() < 1e-3);
    assert_eq!(colorbar_value(&cb(true), 0.0), 1.0);
    assert_eq!(session::symmetric_range([-2.0, 5.0]), [-5.0, 5.0]);
    assert_eq!(session::symmetric_range([3.0, 4.0]), [-4.0, 4.0]);
}

#[test]
fn screen_positions_map_to_viewport_pixels() {
    let rect = egui::Rect::from_min_size(Pos2::new(100.0, 50.0), egui::vec2(400.0, 300.0));
    // A 2x display: the image has twice as many pixels as the rectangle has points.
    assert_eq!(viewport_pixel(Pos2::new(100.0, 50.0), rect, 2.0, [800, 600]), Some([0, 0]));
    assert_eq!(viewport_pixel(Pos2::new(150.0, 100.0), rect, 2.0, [800, 600]), Some([100, 100]));
    assert_eq!(viewport_pixel(Pos2::new(499.9, 349.9), rect, 2.0, [800, 600]), Some([799, 599]), "never past the last pixel");
    assert_eq!(viewport_pixel(Pos2::new(99.0, 60.0), rect, 2.0, [800, 600]), None, "outside the view");
    assert_eq!(viewport_pixel(Pos2::new(120.0, 360.0), rect, 2.0, [800, 600]), None);
}

#[test]
fn the_stats_sit_in_the_bottom_right_corner_of_the_viewport() {
    let view = egui::Rect::from_min_size(Pos2::new(300.0, 40.0), vec2(800.0, 600.0));
    let size = vec2(150.0, 60.0);
    let p = stats_position(view, size);
    assert_eq!((p.x + size.x, p.y + size.y), (view.right() - 12.0, view.bottom() - 12.0), "a margin from the corner");
    assert!(view.contains(p) && view.contains(p + size));
    // A viewport too small for it keeps the top-left corner visible.
    let tiny = egui::Rect::from_min_size(Pos2::new(10.0, 10.0), vec2(100.0, 30.0));
    assert_eq!(stats_position(tiny, size), Pos2::new(10.0, 10.0));
}

#[test]
fn stats_text_reports_time_memory_and_counts() {
    let t = stats_text(3.456, 3 * 1024 * 1024, 2, 10_000_000, 2 << 30, 16 << 30, false, "");
    assert!(t.contains("3.5 ms") && t.contains("GPU 3.0 MB") && t.contains("2 object(s)") && t.contains("10.0M"), "{t}");
    assert!(t.contains("RAM 2.00 GB of 16.00 GB") && !t.contains("LOW MEMORY"), "{t}");
    assert!(stats_text(0.0, 0, 0, 512, 0, 0, true, "").contains("512 verts") && stats_text(0.0, 0, 0, 512, 0, 0, true, "").contains("LOW MEMORY"));
    assert!(stats_text(1.0, 0, 0, 1, 0, 0, false, "\nloading 5 frames/s").ends_with("loading 5 frames/s"), "the loading lines come with the rest");
}

#[test]
fn byte_sizes_are_shown_in_binary_units() {
    assert_eq!(fmt_bytes(0), "0 B");
    assert_eq!(fmt_bytes(1023), "1023 B");
    assert_eq!(fmt_bytes(1024), "1.0 KB");
    assert_eq!(fmt_bytes(1536), "1.5 KB");
    assert_eq!(fmt_bytes(1 << 20), "1.0 MB");
    assert_eq!(fmt_bytes(120_000_000), "114.4 MB");
    assert_eq!(fmt_bytes(5 << 30), "5.00 GB");
}

#[test]
fn the_color_bar_starts_at_the_bottom_in_the_middle_and_stays_inside_the_view() {
    let area = Rect::from_min_size(Pos2::new(100.0, 50.0), vec2(1000.0, 600.0));
    let place = |at| colorbar_layout(area, at, COLORBAR_SIZE, 1.0).0;
    let home = place(vec2(0.5, 1.0));
    assert!((home.center().x - area.center().x).abs() < 1.0, "centered");
    assert!(home.bottom() <= area.bottom() && home.bottom() > area.bottom() - 20.0, "along the bottom");
    assert!(home.width() > home.height() * 4.0, "horizontal");
    for at in [vec2(-3.0, -3.0), vec2(0.0, 0.0), vec2(5.0, 5.0), vec2(0.3, 0.4)] {
        let r = place(at);
        assert!(area.contains_rect(r), "{at:?} -> {r:?}");
    }
    assert!((place(vec2(0.3, 0.4)).center().x - (area.left() + 0.3 * area.width())).abs() < 1.0, "it sits where it was put");
}

#[test]
fn the_text_size_leaves_the_color_bar_as_large_as_it_was_dragged() {
    let area = Rect::from_min_size(Pos2::ZERO, vec2(1000.0, 600.0));
    let (at, size) = (vec2(0.5, 0.5), vec2(0.4, 0.05));
    let (small, bar) = colorbar_layout(area, at, size, 1.0);
    let (large, same) = colorbar_layout(area, at, size, 3.0);
    assert_eq!((bar.size(), same.size()), (vec2(400.0, 30.0), vec2(400.0, 30.0)));
    assert!(large.height() > small.height() && large.contains_rect(same), "only the room for the text grows");
    // The same shares of a picture twice as large.
    let twice = Rect::from_min_size(Pos2::ZERO, area.size() * 2.0);
    assert_eq!(colorbar_layout(twice, at, size, 2.0).1.size(), vec2(800.0, 60.0));
    assert_eq!(colorbar_size_limit(vec2(f32::NAN, 1.0)), COLORBAR_SIZE);
    assert_eq!(colorbar_size_limit(vec2(3.0, 0.0)), vec2(0.95, 0.005));
}

#[test]
fn dragging_the_corner_resizes_the_color_bar_and_dragging_the_rest_moves_it() {
    let ctx = egui::Context::default();
    let area = Rect::from_min_size(Pos2::ZERO, vec2(1000.0, 600.0));
    let cb = Colorbar { title: "p".into(), ramp: vec![[0; 3], [255; 3]], lo: 0.0, hi: 1.0, log: false, notation: Default::default() };
    let (mut at, mut size) = (vec2(0.5, 1.0), COLORBAR_SIZE);
    let mut time = 0.0;
    let mut frame = |events: Vec<Event>, at: &mut egui::Vec2, size: &mut egui::Vec2| {
        time += 0.05;
        let input = egui::RawInput { time: Some(time), events, screen_rect: Some(area), ..Default::default() };
        let _ = ctx.run_ui_clean(input, |ui| draw_colorbar(ui, area, &cb, at, size, 1.0));
    };
    let button = |pos, pressed| Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Default::default() };
    let mut drag = |from: Pos2, by: egui::Vec2, at: &mut egui::Vec2, size: &mut egui::Vec2| {
        frame(vec![Event::PointerMoved(from)], at, size);
        frame(vec![button(from, true)], at, size);
        for k in 1..=4 {
            frame(vec![Event::PointerMoved(from + by * (k as f32 / 4.0))], at, size);
        }
        frame(vec![button(from + by, false)], at, size);
        frame(vec![], at, size);
    };
    drag(Pos2::new(-5.0, -5.0), vec2(0.0, 0.0), &mut at, &mut size);
    let before = colorbar_layout(area, at, size, 1.0).1;
    drag(before.right_bottom(), vec2(100.0, 12.0), &mut at, &mut size);
    let after = colorbar_layout(area, at, size, 1.0).1;
    assert!((after.width() - before.width() - 100.0).abs() < 8.0 && (after.height() - before.height() - 12.0).abs() < 3.0, "{before:?} -> {after:?}");
    assert!((after.left() - before.left()).abs() < 2.0, "the other end stays");
    // Elsewhere on it: it moves, from where it is drawn, and keeps its size.
    let kept = size;
    let start = after.center();
    drag(start, vec2(-150.0, -200.0), &mut at, &mut size);
    let moved = colorbar_layout(area, at, size, 1.0).1;
    assert_eq!(size, kept);
    assert!((moved.center() - after.center() - vec2(-150.0, -200.0)).length() < 8.0, "{after:?} -> {moved:?}");
}

#[test]
fn the_first_world_size_of_points_is_about_their_spacing() {
    let cube = Bounds { min: Vec3::ZERO, max: Vec3::splat(10.0) };
    assert!((kf_render::typical_point_spacing(&cube, 1000) - 1.0).abs() < 1e-4, "1000 points in a cube of 10: one unit apart");
    let sheet = Bounds { min: Vec3::ZERO, max: Vec3::new(10.0, 10.0, 0.0) };
    assert!((kf_render::typical_point_spacing(&sheet, 100) - 1.0).abs() < 1e-4, "in a flat sheet it is the area that counts");
    assert!(kf_render::typical_point_spacing(&cube, 0) > 0.0 && kf_render::typical_point_spacing(&Bounds::EMPTY, 5) > 0.0, "no data: still a usable size");
}

#[test]
fn scrolling_zooms_and_with_shift_it_moves_the_view() {
    let s = vec2(3.0, -8.0);
    assert_eq!(scroll_action(s, false), (-8.0, egui::Vec2::ZERO), "only the vertical part zooms");
    assert_eq!(scroll_action(s, true), (0.0, s), "with shift both directions move the view");
    // Shifted scrolling pans the camera along the screen's axes.
    let mut cam = Camera::default();
    let before = cam.target;
    let (_, pan) = scroll_action(vec2(20.0, 0.0), true);
    cam.pan(pan.x, pan.y, 600.0);
    let moved = cam.target - before;
    assert!(moved.length() > 0.0 && moved.dot(cam.right()) < 0.0, "content follows the fingers: the camera goes the other way");
}

#[test]
fn shifted_scrolling_keeps_both_directions_of_a_trackpad() {
    let ctx = egui::Context::default();
    let wheel = |delta| egui::Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        delta,
        phase: egui::TouchPhase::Move,
        source: egui::MouseWheelSource::Trackpad,
        modifiers: egui::Modifiers::SHIFT,
    };
    let input = egui::RawInput { events: vec![wheel(vec2(4.0, 10.0)), wheel(vec2(1.0, -2.0))], ..Default::default() };
    let mut seen = None;
    let _ = ctx.run_ui_clean(input, |ui| {
        seen = Some((raw_scroll(&ui.input(|i| i.clone())), ui.input(|i| i.smooth_scroll_delta)));
    });
    let (raw, folded) = seen.unwrap();
    assert_eq!(raw, vec2(5.0, 8.0), "both directions arrive, summed over the events");
    assert_eq!(folded.y, 0.0, "egui itself has turned the vertical part into a horizontal one");
}

#[test]
fn measurements_carry_their_unit() {
    assert_eq!(length_text(2.0), format!("2 {UNIT}"));
    assert_eq!(UNIT, "m", "one unit of the coordinates is a metre");
    assert!(area_text(2.0).ends_with("m²") && volume_text(2.0).ends_with("m³"));
}

#[test]
fn the_cache_numbers_do_not_mix_units() {
    assert_eq!(cache_text(1_638_000_000, 2.0), "1.53 / 2.0 GB");
    assert_eq!(cache_text(0, 2.0), "0.00 / 2.0 GB");
    assert_eq!(cache_text(12 * GB, 16.0), "12.0 / 16.0 GB");
    assert_eq!(cache_text((1.99 * GB as f64) as u64, 2.0), "2.00 / 2.0 GB", "99.5 % is full");
    assert_eq!(cache_text((1.97 * GB as f64) as u64, 2.0), "1.97 / 2.0 GB", "98.5 % is not");
}

#[test]
fn a_click_looks_into_a_dataset_only_once_it_is_selected() {
    assert!(!picks_inside(None, 1), "nothing selected: the click selects");
    assert!(!picks_inside(Some(2), 1), "another one selected: the click selects");
    assert!(picks_inside(Some(1), 1));
}
