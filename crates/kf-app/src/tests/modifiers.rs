//! Modifier panels, picking one to add, and the handles in the view.
use super::*;
use crate::tests::RunUi;

#[test]
fn splice_puts_text_in_place_of_a_selection_counting_characters() {
    assert_eq!(splice("abcdef", 2, 2, "XY"), "abXYcdef");
    assert_eq!(splice("abcdef", 4, 1, "-"), "a-ef", "the selection may be made backwards");
    assert_eq!(splice("", 0, 0, "x"), "x");
    assert_eq!(splice("äö", 1, 1, "|"), "ä|ö", "characters, not bytes");
    assert_eq!(variable_text("speed"), "speed");
    assert_eq!(variable_text("v magnitude"), "`v magnitude`");
    assert_eq!(variable_text("3d"), "`3d`");
}

#[test]
fn function_buttons_offer_every_function_and_put_the_call_in_with_the_cursor_between_the_brackets() {
    let ctx = egui::Context::default();
    let mut time = 0.0;
    let mut frame = |events: Vec<Event>| -> Option<(String, usize)> {
        time += 0.05;
        let mut pick = None;
        let input = egui::RawInput { time: Some(time), events, screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(320.0, 1200.0))), ..Default::default() };
        let _ = ctx.run_ui_clean(input, |ui| {
            pick = calculator_palette(ui, &["speed".to_string()], PaletteTab::All).map(|i| (i.text, i.back));
        });
        pick
    };
    frame(vec![]);
    frame(vec![]);
    let rect = |label: &str| PALETTE.with(|p| p.borrow().iter().find(|b| b.0 == label).map(|b| b.1));
    for f in kf_core::functions() {
        assert!(rect(f.name).is_some(), "{} has a button", f.name);
    }
    let click = |at: Pos2, down: bool| Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed: down, modifiers: Default::default() };
    let at = rect("sqrt").unwrap().center();
    frame(vec![Event::PointerMoved(at)]);
    frame(vec![click(at, true)]);
    let picked = frame(vec![click(at, false)]);
    assert_eq!(picked, Some(("sqrt()".to_string(), 1)), "the brackets come with it and the cursor goes back inside them");
    // Put into an expression at the cursor, that gives `2 * sqrt(|)`.
    let text = splice("2 * ", 4, 4, "sqrt()");
    assert_eq!((text.as_str(), 4 + "sqrt()".chars().count() - 1), ("2 * sqrt()", 9));
}

#[test]
fn the_calculator_palette_puts_variables_and_operators_into_the_expression() {
    let ctx = egui::Context::default();
    let attrs = vec![("speed".to_string(), (0.0, 1.0)), ("v magnitude".to_string(), (0.0, 1.0))];
    let mut calc = Calculator { name: "out".into(), expr: "1".into() };
    let mut enabled = true;
    let mut time = 0.0;
    let tab = std::cell::Cell::new(PaletteTab::Variables);
    let mut frame = |events: Vec<Event>, calc: &mut Calculator| -> String {
        time += 0.05;
        let mut text = String::new();
        let input = egui::RawInput { time: Some(time), events, screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(320.0, 700.0))), ..Default::default() };
        let _ = ctx.run_ui_clean(input, |ui| {
            let tab_key = ui.make_persistent_id(("calculator-tab", 7u64));
            ui.data_mut(|d| d.insert_temp(tab_key, tab.get()));
            calculator_panel(ui, 7, &mut enabled, calc, &attrs, &[]);
            let key = ui.make_persistent_id(("calculator-draft", 7u64));
            text = ui.data(|d| d.get_temp::<(String, String, String, String)>(key)).map(|d| d.3).unwrap_or_default();
        });
        text
    };
    let click = |at: Pos2, down: bool| Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed: down, modifiers: Default::default() };
    let rect_of = |label: &str| PALETTE.with(|p| p.borrow().iter().find(|b| b.0 == label).map(|b| b.1));
    let press = |label: &str, frame: &mut dyn FnMut(Vec<Event>, &mut Calculator) -> String, calc: &mut Calculator| -> String {
        let at = rect_of(label).unwrap_or_else(|| panic!("no palette button {label}")).center();
        frame(vec![Event::PointerMoved(at)], calc);
        frame(vec![click(at, true)], calc);
        frame(vec![click(at, false)], calc);
        frame(vec![], calc)
    };
    frame(vec![], &mut calc);
    assert_eq!(frame(vec![], &mut calc), "1");
    // Every kind of thing offered is there.
    for label in ["speed", "v magnitude", "x", "y", "z"] {
        assert!(rect_of(label).is_some(), "{label} is offered");
    }
    tab.set(PaletteTab::Constants);
    frame(vec![], &mut calc);
    frame(vec![], &mut calc);
    for label in ["pi", "e", "+", "-", "*", "/", "^", "%", "<", ">=", "==", "(", ")", ","] {
        assert!(rect_of(label).is_some(), "{label} is offered");
    }
    // Variables go in as they must be written, operators with spaces around them.
    assert_eq!(press("*", &mut frame, &mut calc), "1 * ");
    tab.set(PaletteTab::Variables);
    frame(vec![], &mut calc);
    assert_eq!(press("v magnitude", &mut frame, &mut calc), "1 * `v magnitude`");
    tab.set(PaletteTab::Constants);
    frame(vec![], &mut calc);
    assert_eq!(press("+", &mut frame, &mut calc), "1 * `v magnitude` + ");
    assert_eq!(press("pi", &mut frame, &mut calc), "1 * `v magnitude` + pi");
    // The attribute this calculator makes itself is not offered (it would refer to itself).
    calc.name = "speed".into();
    tab.set(PaletteTab::Variables);
    frame(vec![], &mut calc);
    assert!(rect_of("speed").is_none(), "its own output is not a variable");
}

#[test]
fn the_calculator_lists_the_vectors_a_row_each_above_the_scalars() {
    let ctx = egui::Context::default();
    let attrs: Vec<String> = ["density", "vx", "vy", "vz", "v magnitude", "pressure", "x", "y", "z"].map(String::from).to_vec();
    for _ in 0..2 {
        let input = egui::RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(320.0, 900.0))), ..Default::default() };
        let _ = ctx.run_ui_clean(input, |ui| {
            calculator_palette(ui, &attrs, PaletteTab::All);
        });
    }
    let rect = |name: &str| PALETTE.with(|p| p.borrow().iter().find(|b| b.0 == name).map(|b| b.1)).unwrap_or_else(|| panic!("no button for {name}"));
    let row = |names: &[&str]| {
        let r: Vec<Rect> = names.iter().map(|n| rect(n)).collect();
        assert!(r.windows(2).all(|w| (w[0].center().y - w[1].center().y).abs() < 1.0 && w[0].right() <= w[1].left()), "{names:?} side by side: {r:?}");
        r[0].center().y
    };
    let coordinates = row(&["x", "y", "z"]);
    let velocity = row(&["v magnitude", "vx", "vy", "vz"]);
    assert!(coordinates < velocity && velocity < rect("density").top() && velocity < rect("pressure").top());
    let offered = PALETTE.with(|p| p.borrow().iter().filter(|b| b.0 == "x" || b.0 == "vx").count());
    assert_eq!(offered, 2, "each variable once");
}

#[test]
fn an_exaggeration_factor_is_a_number_one_would_type() {
    assert_eq!(round_factor(1234.0), 1200.0);
    assert_eq!(round_factor(0.012345), 0.012);
    assert_eq!(round_factor(3.96), 4.0);
    assert_eq!(round_factor(0.0), 1.0);
}

#[test]
fn a_compare_offers_what_both_have_and_a_vector_by_its_parts() {
    let ctx = egui::Context::default();
    let names = |v: &[&str]| v.iter().map(|n| n.to_string()).collect::<Vec<_>>();
    let attrs: Vec<(String, (f32, f32))> = names(&["vx", "vy", "vz", "v magnitude", "pressure", "mass"]).into_iter().map(|n| (n, (0.0, 1.0))).collect();
    let others = vec![(7u64, "other".to_string(), None, names(&["vx", "vy", "vz", "v magnitude", "pressure"]))];
    let mut c = Compare::new(Some("mass".into()));
    c.other = Some(7);
    let mut enabled = true;
    let input = egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(400.0, 600.0))), ..Default::default() };
    let _ = ctx.run_ui_clean(input, |ui| compare_panel(ui, 1, &mut enabled, &mut c, &attrs, &others, &[], true));
    // What the other does not have is replaced by what it has.
    assert_eq!(c.attribute.as_deref(), Some("vx"));
    // The vector is one entry, with its length and components under it.
    let common = names(&["vx", "vy", "vz", "v magnitude", "pressure"]);
    let groups = attribute_groups(&common);
    assert_eq!(groups.len(), 1);
    assert_eq!((groups[0].0.as_str(), groups[0].1.iter().map(|p| p.0).collect::<Vec<_>>()), ("v", vec!["Magnitude", "X", "Y", "Z"]));
}

#[test]
fn the_m_window_puts_a_modifier_on_the_selected_dataset_and_only_a_slice_goes_under_a_slice() {
    let Some(paths) = files(&["sphere_scalar.ply", "torus_quads.ply"]) else { return };
    let Some((mut h, ds, _)) = Harness::with_files(paths, 0) else { return };
    let (a, b) = (ds[0], ds[1]);
    let mut sel = None;
    assert!(add_to_selection(&mut h.session, a, &mut sel, NewModifier::ClipPlane));
    let first = sel.unwrap();
    assert_eq!(first.0, ModOwner::Dataset(a));
    assert_eq!(h.session.datasets.iter().find(|d| d.id == a).unwrap().modifiers.len(), 1);
    assert!(h.session.datasets.iter().find(|d| d.id == b).unwrap().modifiers.is_empty(), "only the selected dataset");
    // With a clip selected the next one is next to it: modifiers do not work on each other.
    assert!(add_to_selection(&mut h.session, a, &mut sel, NewModifier::Threshold));
    let ms = &h.session.datasets.iter().find(|d| d.id == a).unwrap().modifiers;
    assert_eq!(ms.len(), 2);
    assert_eq!(ms[1].parent, None);
    assert_eq!(sel.map(|s| s.1), Some(ms[1].id), "the new one is selected");
    // A slice can be sliced again: the new one goes under it.
    assert!(add_to_selection(&mut h.session, a, &mut sel, NewModifier::Slice));
    let slice = sel.unwrap().1;
    assert!(add_to_selection(&mut h.session, a, &mut sel, NewModifier::Slice));
    let ms = &h.session.datasets.iter().find(|d| d.id == a).unwrap().modifiers;
    assert_eq!(ms.iter().find(|m| m.id == sel.unwrap().1).unwrap().parent, Some(slice));
    // A dataset that is not there cannot take one.
    assert!(!add_to_selection(&mut h.session, 9999, &mut None, NewModifier::Slice));
}

#[test]
fn typing_narrows_the_modifiers_down() {
    let found = |q: &str| MODIFIERS.iter().copied().filter(|w| modifier_matches(q, *w)).map(|w| modifier_text(w).0).collect::<Vec<_>>();
    assert_eq!(found("").len(), 20, "everything before anything is typed");
    assert_eq!(found("cl"), vec!["Clip"]);
    assert_eq!(found("SLI"), vec!["Slice"], "no matter the case");
    assert_eq!(found("tran"), vec!["Transform"]);
    assert_eq!(found("rotate"), vec!["Transform"], "the description counts too");
    assert!(found("plane").contains(&"Clip") && found("plane").contains(&"Slice"));
    assert_eq!(found("clip plane"), vec!["Clip"], "every word has to be there");
    assert_eq!(found("gradient"), vec!["Gradient"]);
    assert_eq!(found("flux"), vec!["Integral"], "the description counts");
    assert!(found("vorticity").contains(&"Gradient"), "the description counts: a vortex is found by it");
    assert!(found("zzz").is_empty());
}

#[test]
fn at_most_the_limit_of_planes_reach_the_renderer() {
    let Some(paths) = files(&["sphere_scalar.ply"]) else { return };
    let Some((mut h, ds, _)) = Harness::with_files(paths, 0) else { return };
    let n = kf_render::MAX_CLIP_PLANES + 2;
    for _ in 0..n {
        h.session.add_clip_plane(ds[0]).unwrap();
    }
    h.frame(vec![]);
    assert_eq!(h.session.datasets[0].modifiers.len(), n, "all of them are kept in the pipeline");
    assert_eq!(h.plane_count(ds[0]), kf_render::MAX_CLIP_PLANES, "the renderer applies the first ones");
}

#[test]
fn a_clip_box_is_six_planes_that_keep_the_inside_and_its_faces_can_be_dragged() {
    let Some(paths) = files(&["sphere_scalar.ply"]) else { return };
    let Some((mut h, ds, _)) = Harness::with_files(paths, 0) else { return };
    let m = h.session.add_clip_plane(ds[0]).unwrap();
    let ModifierKind::ClipPlane(c) = &mut h.session.datasets[0].modifiers[0].kind else { panic!() };
    c.shape = ClipShape::Box { center: Vec3::new(1.0, 2.0, 3.0), size: Vec3::new(2.0, 4.0, 6.0) };
    let inside = |c: &ClipPlane, p: Vec3| c.equations().iter().all(|e| Vec3::new(e[0], e[1], e[2]).dot(p) + e[3] >= 0.0);
    assert_eq!(c.equations().len(), 6);
    assert!(inside(c, Vec3::new(1.0, 2.0, 3.0)) && inside(c, Vec3::new(1.9, 3.9, 5.9)));
    assert!(!inside(c, Vec3::new(2.1, 2.0, 3.0)) && !inside(c, Vec3::new(1.0, 2.0, 6.1)) && !inside(c, Vec3::new(0.0, -0.1, 3.0)));
    h.frame(vec![]);
    assert_eq!(h.plane_count(ds[0]), 6, "the renderer gets all six");
    // Dragging the +x face out by 1 widens the box on that side only.
    h.session.resize_clip_box(ds[0], m, 0, true, 1.0);
    let ModifierKind::ClipPlane(ClipPlane { shape: ClipShape::Box { center, size }, .. }) = &h.session.datasets[0].modifiers[0].kind else { panic!() };
    assert_eq!((*center, *size), (Vec3::new(1.5, 2.0, 3.0), Vec3::new(3.0, 4.0, 6.0)));
    // Dragging a face past the opposite one stops at an empty box.
    h.session.resize_clip_box(ds[0], m, 1, false, -100.0);
    let ModifierKind::ClipPlane(ClipPlane { shape: ClipShape::Box { size, .. }, .. }) = &h.session.datasets[0].modifiers[0].kind else { panic!() };
    assert_eq!(size.y, 0.0);
}

#[test]
fn the_viewport_widget_follows_the_modifier_state() {
    let Some(paths) = files(&["sphere_scalar.ply"]) else { return };
    let Some((mut h, ds, _)) = Harness::with_files(paths, 0) else { return };
    let m = h.session.add_clip_plane(ds[0]).unwrap();
    assert!(h.session.clip_widget(ds[0], m).is_some());
    let set = |h: &mut Harness, f: &dyn Fn(&mut Modifier)| f(&mut h.session.datasets[0].modifiers[0]);
    set(&mut h, &|m| m.enabled = false);
    assert!(h.session.clip_widget(ds[0], m).is_none(), "no widget for a switched-off plane");
    set(&mut h, &|m| {
        m.enabled = true;
        let ModifierKind::ClipPlane(c) = &mut m.kind else { panic!("clip plane expected") };
        c.show_widget = false;
    });
    assert!(h.session.clip_widget(ds[0], m).is_none(), "nor when the user hides it");
    assert!(h.session.clip_widget(ds[0], 999).is_none());
    set(&mut h, &|m| {
        let ModifierKind::ClipPlane(c) = &mut m.kind else { panic!("clip plane expected") };
        c.show_widget = true;
    });
    assert!(h.session.clip_widget(ds[0], m).is_some());
    let obj = h.session.datasets[0].object.unwrap();
    h.session.renderer.object_mut(obj).unwrap().style.visible = false;
    assert!(h.session.clip_widget(ds[0], m).is_none(), "a hidden source hides its modifier's widget");
}

#[test]
fn a_threshold_filters_by_an_attribute_and_follows_its_switches() {
    let Some(paths) = files(&["sphere_scalar.ply"]) else { return };
    let Some((mut h, ds, _)) = Harness::with_files(paths, 0) else { return };
    let ds = ds[0];
    let obj = h.session.datasets[0].object.unwrap();
    let t = h.session.add_modifier(ds, None, NewModifier::Threshold).unwrap();
    let attr = h.session.datasets[0].attr_names[0].clone();
    let (lo, hi) = h.session.datasets[0].attribute_ranges()[0].1;
    let ModifierKind::Threshold(th) = &h.session.datasets[0].modifiers[0].kind else { panic!() };
    assert_eq!((th.attribute.as_deref(), th.lo, th.hi), (Some(attr.as_str()), lo, hi), "starts with the whole range of the first attribute");

    let mid = lo + (hi - lo) * 0.5;
    let set = |h: &mut Harness, lo: f32, hi: f32| {
        let ModifierKind::Threshold(th) = &mut h.session.datasets[0].modifiers[0].kind else { panic!() };
        (th.lo, th.hi) = (lo, hi);
        h.frame(vec![]);
    };
    set(&mut h, mid, hi);
    let o = h.session.renderer.object(obj).unwrap();
    assert_eq!((o.threshold, o.active_filter.as_deref()), (Some([mid, hi]), Some(attr.as_str())));
    set(&mut h, lo, mid);
    assert_eq!(h.session.renderer.object(obj).unwrap().threshold, Some([lo, mid]), "the range changes without reloading");

    let ModifierKind::Threshold(th) = &mut h.session.datasets[0].modifiers[0].kind else { panic!() };
    th.invert = true;
    h.frame(vec![]);
    assert!(h.session.renderer.object(obj).unwrap().threshold_invert, "inverted: what is outside the range stays");
    let ModifierKind::Threshold(th) = &mut h.session.datasets[0].modifiers[0].kind else { panic!() };
    th.invert = false;
    h.frame(vec![]);
    assert!(!h.session.renderer.object(obj).unwrap().threshold_invert);

    h.session.datasets[0].modifiers[0].enabled = false;
    h.frame(vec![]);
    assert_eq!(h.session.renderer.object(obj).unwrap().threshold, None, "switched off: everything shows");
    h.session.datasets[0].modifiers[0].enabled = true;
    h.frame(vec![]);
    assert!(h.session.renderer.object(obj).unwrap().threshold.is_some());
    h.session.remove_modifier(ds, t);
    h.frame(vec![]);
    assert_eq!(h.session.renderer.object(obj).unwrap().threshold, None, "removed");
}

#[test]
fn modifiers_nest_and_a_switched_off_parent_silences_what_works_on_it() {
    let Some(paths) = files(&["sphere_scalar.ply"]) else { return };
    let Some((mut h, ds, _)) = Harness::with_files(paths, 0) else { return };
    let ds = ds[0];
    let obj = h.session.datasets[0].object.unwrap();
    let a = h.session.add_clip_plane(ds).unwrap();
    let b = h.session.add_modifier(ds, Some(a), NewModifier::ClipPlane).unwrap();
    let c = h.session.add_modifier(ds, Some(b), NewModifier::Threshold).unwrap();
    let other = h.session.add_clip_plane(ds).unwrap();
    assert_eq!(h.session.add_modifier(ds, Some(999), NewModifier::ClipPlane), None, "unknown parent");
    let d = &h.session.datasets[0];
    let tree: Vec<(u64, usize)> = d.modifier_tree().iter().map(|&(i, depth)| (d.modifiers[i].id, depth)).collect();
    assert_eq!(tree, vec![(a, 0), (b, 1), (c, 2), (other, 0)]);
    assert!(d.is_below(c, a) && d.is_below(b, a) && !d.is_below(a, b) && !d.is_below(other, a));

    h.frame(vec![]);
    assert_eq!(h.plane_count(ds), 3);
    h.session.datasets[0].modifiers[0].enabled = false; // a
    h.frame(vec![]);
    assert_eq!(h.plane_count(ds), 1, "b works on a, so it is silent too; the unrelated one stays");
    assert!(!h.session.datasets[0].modifier_active(b) && h.session.datasets[0].modifier_active(other));
    assert!(h.session.clip_widget(ds, b).is_none(), "and its widget is gone");

    h.session.remove_modifier(ds, a);
    let ids: Vec<u64> = h.session.datasets[0].modifiers.iter().map(|m| m.id).collect();
    assert_eq!(ids, vec![other], "removing a modifier removes what worked on it");
    let _ = obj;
}

#[test]
fn the_plane_widget_is_a_square_in_the_plane() {
    let origin = Vec3::new(1.0, 2.0, 3.0);
    for normal in [Vec3::X, Vec3::Y, Vec3::Z, Vec3::new(1.0, 1.0, 0.3)] {
        let q = clip_plane_quad(origin, normal * 2.5, 4.0).unwrap();
        let n = normal.normalize();
        for c in q {
            assert!((c - origin).dot(n).abs() < 1e-4, "corner in the plane for normal {normal:?}");
        }
        let side = |a: usize, b: usize| (q[a] - q[b]).length();
        for (a, b) in [(0, 1), (1, 2), (2, 3), (3, 0)] {
            assert!((side(a, b) - 8.0).abs() < 1e-4, "side length is 2 * half");
        }
        assert!((q[1] - q[0]).dot(q[2] - q[1]).abs() < 1e-3, "right angles");
    }
    assert!(clip_plane_quad(origin, Vec3::ZERO, 1.0).is_none());
}

#[test]
fn dragging_the_arrow_sweeps_the_plane_by_the_matching_world_distance() {
    use egui::{pos2, vec2};
    // Arrow of world length 2 drawn 100 px to the right: 50 px per unit.
    let (o, tip) = (pos2(10.0, 10.0), pos2(110.0, 10.0));
    assert!((sweep_distance(o, tip, 2.0, vec2(50.0, 0.0)) - 1.0).abs() < 1e-5);
    assert!((sweep_distance(o, tip, 2.0, vec2(-25.0, 40.0)) + 0.5).abs() < 1e-5, "only the part along the arrow counts");
    assert_eq!(sweep_distance(o, o + vec2(0.1, 0.0), 2.0, vec2(30.0, 0.0)), 0.0, "end-on arrow doesn't move");
}

#[test]
fn typing_a_word_offers_the_functions_and_variables_that_start_with_it() {
    let vars = vec!["speed".to_string(), "sigma".to_string()];
    let found = completions("sqrt(U_x^2) * sq", 16, &vars, 5);
    assert!(found.iter().any(|f| f.2 == "sqrt()" && f.3 == 1), "{found:?}");
    assert!(completions("a + sp", 6, &vars, 5).iter().any(|f| f.2 == "speed"));
    assert!(completions("2 * ", 4, &vars, 5).is_empty(), "no word, no offer");
    assert!(completions("12", 2, &vars, 5).is_empty(), "a number is not a word");
    assert_eq!(word_at("sqrt(U_x) * sq", 14), (12, 14));
    assert_eq!(splice("1 * sq", 4, 6, "sqrt()"), "1 * sqrt()");
}

#[test]
fn a_percentile_range_leaves_out_the_extremes() {
    let values: Vec<f32> = (0..=1000).map(|i| i as f32).chain([f32::NAN, 1e9]).collect();
    let [lo, hi] = crate::ui::percentile_range(&values, 2.0, 98.0).unwrap();
    assert!((lo - 20.0).abs() <= 1.0 && (hi - 980.0).abs() <= 11.0, "{lo} {hi}");
    assert!(crate::ui::percentile_range(&[f32::NAN], 2.0, 98.0).is_none());
}

#[test]
fn thousands_are_grouped_with_commas() {
    assert_eq!([0, 999, 1000, 43200, 1234567].map(group_digits), ["0", "999", "1,000", "43,200", "1,234,567"]);
}
