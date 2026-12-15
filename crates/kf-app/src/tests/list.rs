//! The list of datasets, groups and modifiers.
use super::*;
use crate::tests::RunUi;

#[test]
fn dragging_a_dataset_onto_a_group_moves_it_there() {
    let Some((mut h, [a, b], [g1, g2])) = Harness::new() else { return };
    assert_eq!((h.group_of(a), h.group_of(b)), (None, None));

    let from = h.name(a);
    h.drag(from, |act| header_of(act, g1));
    assert_eq!(h.group_of(a), Some(g1), "dropped on group 1's header");
    assert_eq!(h.group_of(b), None, "other datasets stay put");

    // Move b into the second group, then drag it onto the first group's member area.
    let from = h.name(b);
    h.drag(from, |act| header_of(act, g2));
    assert_eq!(h.group_of(b), Some(g2));
    let from = h.name(b);
    h.drag(from, |act| act.row_rects.iter().find(|r| r.0 == a).unwrap().1.center());
    assert_eq!(h.group_of(b), Some(g1), "dropping on a member row joins that member's group");
}

#[test]
fn a_ruler_can_be_dragged_into_a_group_and_next_to_another_ruler() {
    let Some((mut h, _, [g1, _])) = Harness::new() else { return };
    let (r1, r2) = (h.session.add_ruler(Vec3::ZERO, Vec3::X), h.session.add_ruler(Vec3::Y, Vec3::Z));
    h.frame(vec![]);
    let rect = |h: &Harness, id: u64| h.last.ruler_rects.iter().find(|r| r.0 == id).unwrap().1;
    let ruler_group = |h: &Harness, id: u64| h.session.rulers.iter().find(|r| r.id == id).unwrap().group;
    let from = rect(&h, r1).center();
    h.drag(from, |act| header_of(act, g1));
    assert_eq!(ruler_group(&h, r1), Some(g1), "dropped on the group's header");
    h.frame(vec![]);
    assert_eq!(ruler_group(&h, r2), None);
    // r2 dropped on the lower half of r1 (now in the group): below it, in the group.
    let from = rect(&h, r2).center();
    h.drag(from, |act| rect_of(act, r1).center_bottom() - vec2(0.0, 2.0));
    assert_eq!((ruler_group(&h, r2), h.session.rulers.iter().map(|r| r.id).collect::<Vec<_>>()), (Some(g1), vec![r1, r2]));
}

#[test]
fn a_ruler_can_be_dragged_above_or_below_a_dataset_and_a_dataset_next_to_a_ruler() {
    let Some((mut h, [a, b], _)) = Harness::new() else { return };
    let r = h.session.add_ruler(Vec3::ZERO, Vec3::X);
    h.frame(vec![]);
    let order = |h: &Harness| h.last.order.iter().copied().filter(|r| matches!(r, ListRow::Dataset(_) | ListRow::Ruler(_))).collect::<Vec<_>>();
    assert_eq!(order(&h), [ListRow::Dataset(a), ListRow::Dataset(b), ListRow::Ruler(r)], "at first below the datasets");
    // Onto the upper half of the first dataset: above everything.
    let from = rect_of(&h.last, r).center();
    h.drag(from, |act| act.entry_rects.iter().find(|e| e.0 == a).unwrap().1.center_top() + vec2(0.0, 3.0));
    assert_eq!(order(&h), [ListRow::Ruler(r), ListRow::Dataset(a), ListRow::Dataset(b)]);
    // Below the first dataset: between the two.
    let from = rect_of(&h.last, r).center();
    h.drag(from, |act| act.entry_rects.iter().find(|e| e.0 == a).unwrap().1.center_bottom() - vec2(0.0, 3.0));
    assert_eq!(order(&h), [ListRow::Dataset(a), ListRow::Ruler(r), ListRow::Dataset(b)]);
    // The second dataset onto the lower half of the ruler: it stays below it; onto the upper half: above it.
    let from = h.name(b);
    h.drag(from, |act| rect_of(act, r).center_top() + vec2(0.0, 2.0));
    assert_eq!(order(&h), [ListRow::Dataset(a), ListRow::Dataset(b), ListRow::Ruler(r)]);
    let from = h.name(a);
    h.drag(from, |act| rect_of(act, r).center_bottom() - vec2(0.0, 2.0));
    assert_eq!(order(&h), [ListRow::Dataset(b), ListRow::Ruler(r), ListRow::Dataset(a)]);
}

fn rect_of(a: &ListActions, ruler: u64) -> egui::Rect {
    a.ruler_rects.iter().find(|r| r.0 == ruler).unwrap().1
}

#[test]
fn dragging_a_dataset_above_or_below_another_reorders_the_list_and_undo_puts_it_back() {
    let Some((mut h, [a, b], [g1, _g2])) = Harness::new() else { return };
    let order = |h: &Harness| h.session.datasets.iter().map(|d| d.id).collect::<Vec<_>>();
    let entry = |act: &ListActions, id: u64| act.entry_rects.iter().find(|r| r.0 == id).unwrap().1;
    assert_eq!(order(&h), [a, b]);
    let before = h.session.edit_state();
    let shape = h.session.shape_key();

    // b onto the upper half of a: above it. Back onto the lower half: below it again.
    let from = h.name(b);
    h.drag(from, |act| entry(act, a).center_top() + vec2(0.0, 3.0));
    assert_eq!(order(&h), [b, a]);
    assert_eq!(h.session.shape_key(), shape, "a reorder does not start the undo history over");
    assert_ne!(h.session.edit_state(), before, "it is an edit");
    h.session.apply_edit_state(&before);
    assert_eq!(order(&h), [a, b], "undone");
    h.frame(vec![]);
    let from = h.name(a);
    h.drag(from, |act| entry(act, b).center_bottom() - vec2(0.0, 3.0));
    assert_eq!(order(&h), [b, a]);

    // Next to a member of a group, a dataset joins that group, at that place.
    h.session.assign_group(a, Some(g1));
    h.frame(vec![]);
    let from = h.name(b);
    h.drag(from, |act| entry(act, a).center_bottom() - vec2(0.0, 3.0));
    assert_eq!(order(&h), [a, b]);
    assert_eq!(h.group_of(b), Some(g1));
}

#[test]
fn groups_nest_by_dragging_a_group_onto_another_and_never_into_themselves() {
    let Some((mut h, [a, _b], [g1, g2])) = Harness::new() else { return };
    let parent_of = |h: &Harness, g: u64| h.session.groups.iter().find(|x| x.id == g).unwrap().parent;
    // Drag group 2's title onto group 1's header.
    let title = h.last.group_titles.iter().find(|t| t.0 == g2).unwrap().1.center();
    h.drag(title, |act| header_of(act, g1));
    assert_eq!(parent_of(&h, g2), Some(g1), "group 2 is now inside group 1");
    assert_eq!(parent_of(&h, g1), None);

    // A dataset dropped on the inner group joins that group, and the inner block sits inside the outer one.
    h.session.assign_group(a, Some(g2));
    h.frame(vec![]);
    let rect = |h: &Harness, g: u64| h.last.group_rects.iter().find(|r| r.0 == g).unwrap().1;
    assert!(rect(&h, g2).left() >= rect(&h, g1).left());
    let fold = |h: &Harness, g: u64| h.last.tree_buttons.iter().find(|r| r.0 == g).unwrap().1;
    assert!(fold(&h, g2).left() > fold(&h, g1).left(), "the inner group is indented under the outer one");
    assert!(h.last.name_rects.iter().find(|r| r.0 == a).unwrap().1.left() > fold(&h, g2).right(), "its member is indented further");

    // A group can't move into itself or into what it contains.
    h.session.set_group_parent(g1, Some(g2));
    h.session.set_group_parent(g1, Some(g1));
    assert_eq!(parent_of(&h, g1), None);
    // Dropped on "No group" it is a top-level group again.
    let title = h.last.group_titles.iter().find(|t| t.0 == g2).unwrap().1.center();
    h.drag(title, |act| act.ungrouped_rect.unwrap().center());
    assert_eq!(parent_of(&h, g2), None);
}

#[test]
fn dragging_to_no_group_ungroups_and_to_plus_group_creates_a_group() {
    let Some((mut h, [a, b], [g1, _g2])) = Harness::new() else { return };
    h.session.assign_group(a, Some(g1));
    h.frame(vec![]);

    let from = h.name(a);
    h.drag(from, |act| act.ungrouped_rect.unwrap().center());
    assert_eq!(h.group_of(a), None, "dropped on the ungrouped area");

    let groups_before = h.session.groups.len();
    let from = h.name(b);
    h.drag(from, |act| act.new_group_rect.unwrap().center());
    assert_eq!(h.session.groups.len(), groups_before + 1, "a new group was created");
    let new_group = h.session.groups.last().unwrap().id;
    assert_eq!(h.group_of(b), Some(new_group));
}

#[test]
fn a_plain_click_selects_and_never_moves() {
    let Some((mut h, [a, _b], [g1, _g2])) = Harness::new() else { return };
    h.session.assign_group(a, Some(g1));
    h.frame(vec![]);
    let at = h.name(a);
    h.frame(vec![Event::PointerMoved(at)]);
    h.frame(vec![Harness::button(at, true)]);
    h.frame(vec![Harness::button(at, false)]);
    h.frame(vec![]);
    assert_eq!(h.selected, Some(a), "click selects the dataset");
    assert_eq!(h.group_of(a), Some(g1), "and does not move it");
    // Dropping a dataset back on its own group changes nothing and doesn't panic.
    let from = h.name(a);
    h.drag(from, |act| header_of(act, g1));
    assert_eq!(h.group_of(a), Some(g1));
}

#[test]
fn every_row_has_its_visibility_eye_in_one_left_column_and_the_fold_button_tops_the_hierarchy_line() {
    let Some(paths) = files(&["sphere_scalar.ply", "torus_quads.ply", "torus_bin.stl"]) else { return };
    let Some((mut h, ds, gs)) = Harness::with_files(paths, 2) else { return };
    // Sphere ungrouped, torus_quads in group 1, torus_bin in group 2.
    let (sphere, torus, bin) = (ds[0], ds[1], ds[2]);
    h.session.assign_group(torus, Some(gs[0]));
    h.session.assign_group(bin, Some(gs[1]));
    h.frame(vec![]);

    let eyes = &h.last.check_rects;
    assert_eq!(eyes.len(), 5, "2 group headers + 3 datasets");
    assert!(eyes.iter().all(|c| (c.left() - eyes[0].left()).abs() < 0.5), "one left column: {:?}", eyes.iter().map(|c| c.left()).collect::<Vec<_>>());

    let fold = h.last.tree_buttons.iter().find(|t| t.0 == gs[0]).unwrap().1;
    assert!(fold.left() >= eyes[0].right(), "fold button comes after the eye column");
    let torus_name = h.last.name_rects.iter().find(|n| n.0 == torus).unwrap().1;
    assert!(torus_name.left() > fold.center().x, "group members sit right of the hierarchy line");
    assert!(torus_name.top() > fold.bottom() - 1.0, "and below the fold button");
    let sphere_name = h.last.name_rects.iter().find(|n| n.0 == sphere).unwrap().1;
    assert!(sphere_name.left() < torus_name.left(), "ungrouped datasets are not indented like members");

    // Icons follow the data: points for a cloud, mesh for triangles.
    let icon_of = |id: u64| dataset_icon(h.session.datasets.iter().find(|d| d.id == id).unwrap());
    assert_eq!((icon_of(sphere), icon_of(torus), icon_of(bin)), (Icon::Points, Icon::Mesh, Icon::Mesh));

    // Picture for a visual check: sphere hidden, group 2 hidden (so its member's eye is dimmed).
    if let Some(out) = std::env::var_os("KF_OUT") {
        let obj = h.session.datasets.iter().find(|d| d.id == sphere).unwrap().object.unwrap();
        h.session.renderer.object_mut(obj).unwrap().style.visible = false;
        h.session.groups.iter_mut().find(|g| g.id == gs[1]).unwrap().visible = false;
        h.frame(vec![]);
        h.frame(vec![]);
        let (w, hgt, scale) = (320 * 3, 200 * 3, 3.0);
        let rgba = rasterize(&h.prims, (w, hgt), scale);
        let file = std::fs::File::create(PathBuf::from(out).join("dataset_list.png")).unwrap();
        let mut enc = png::Encoder::new(std::io::BufWriter::new(file), w as u32, hgt as u32);
        enc.set_color(png::ColorType::Rgba);
        enc.set_depth(png::BitDepth::Eight);
        enc.write_header().unwrap().write_image_data(&rgba).unwrap();
    }
}

#[test]
fn clicking_an_eye_shows_or_hides_a_dataset_or_a_whole_group() {
    let Some(paths) = files(&["sphere_scalar.ply", "torus_quads.ply"]) else { return };
    let Some((mut h, ds, gs)) = Harness::with_files(paths, 1) else { return };
    let (sphere, torus) = (ds[0], ds[1]);
    h.session.assign_group(torus, Some(gs[0]));
    h.frame(vec![]);
    assert!(h.object(sphere).is_visible() && h.object(torus).is_visible());

    // A dataset's own eye.
    let eye = h.dataset_eye(sphere);
    h.click(eye);
    assert!(!h.object(sphere).style.visible, "first click hides");
    assert!(h.object(torus).is_visible(), "other datasets are untouched");
    let eye = h.dataset_eye(sphere);
    h.click(eye);
    assert!(h.object(sphere).style.visible, "second click shows it again");

    // A group's eye hides its members without touching their own switches.
    let eye = h.group_eye(gs[0]);
    h.click(eye);
    h.frame(vec![]);
    assert!(!h.session.groups[0].visible);
    assert!(!h.object(torus).is_visible(), "member hidden by its group");
    assert!(h.object(torus).style.visible, "while its own switch is still on");
    assert!(h.object(sphere).is_visible(), "ungrouped dataset unaffected");
    let eye = h.group_eye(gs[0]);
    h.click(eye);
    h.frame(vec![]);
    assert!(h.object(torus).is_visible());
}

#[test]
fn the_group_menu_stays_open_while_you_edit_the_name() {
    let Some((mut h, _ds, [g1, _g2])) = Harness::new() else { return };
    let button = h.last.menu_buttons.iter().find(|m| m.0 == g1).expect("... button").1.center();
    h.click(button);
    assert!(egui::Popup::is_any_open(&h.ctx), "the ... button opens the group menu");

    let field = h.last.name_edit.expect("the open menu shows a name field").center();
    h.click(field);
    assert!(egui::Popup::is_any_open(&h.ctx), "clicking into the name field must not close the menu");

    // Typing renames the group.
    h.frame(vec![Event::Text("Renamed".into())]);
    h.frame(vec![]);
    let name = h.session.groups.iter().find(|g| g.id == g1).unwrap().name.clone();
    assert!(name.contains("Renamed"), "typed text went into the name: {name:?}");
    assert!(egui::Popup::is_any_open(&h.ctx), "still open after typing");

    // Enter confirms and closes the menu.
    h.frame(vec![Event::Key { key: egui::Key::Enter, physical_key: None, pressed: true, repeat: false, modifiers: Modifiers::NONE }]);
    h.frame(vec![Event::Key { key: egui::Key::Enter, physical_key: None, pressed: false, repeat: false, modifiers: Modifiers::NONE }]);
    h.frame(vec![]);
    assert!(!egui::Popup::is_any_open(&h.ctx), "Enter closes the menu");
    assert!(h.session.groups.iter().find(|g| g.id == g1).unwrap().name.contains("Renamed"), "the new name is kept");
}

#[test]
fn the_right_click_group_menu_also_stays_open_while_you_edit_the_name() {
    let Some((mut h, _ds, [g1, _g2])) = Harness::new() else { return };
    let title = h.last.group_titles.iter().find(|m| m.0 == g1).expect("group title").1.center();
    let secondary = |pressed| Event::PointerButton { pos: title, button: PointerButton::Secondary, pressed, modifiers: Modifiers::NONE };
    h.frame(vec![Event::PointerMoved(title)]);
    h.frame(vec![secondary(true)]);
    h.frame(vec![secondary(false)]);
    h.frame(vec![]);
    assert!(egui::Popup::is_any_open(&h.ctx), "right-click opens the group menu");
    let field = h.last.name_edit.expect("name field in the open menu").center();
    h.click(field);
    assert!(egui::Popup::is_any_open(&h.ctx), "clicking into the name field must not close the right-click menu either");
    h.frame(vec![Event::Text("X".into())]);
    h.frame(vec![]);
    assert!(h.session.groups.iter().find(|g| g.id == g1).unwrap().name.contains('X'));
}

#[test]
fn a_dataset_can_be_renamed_from_its_menu_button() {
    let Some((mut h, [a, b], _)) = Harness::new() else { return };
    assert_eq!(dataset_name(&h, a), "a.ply");
    let button = h.last.dataset_menus.iter().find(|m| m.0 == a).expect("... button").1.center();
    h.click(button);
    assert!(egui::Popup::is_any_open(&h.ctx), "the ... button opens the dataset menu");

    let field = h.last.name_edit.expect("name field in the menu").center();
    h.click(field);
    assert!(egui::Popup::is_any_open(&h.ctx), "clicking into the name field keeps the menu open");
    h.frame(vec![Event::Text("Renamed".into())]);
    h.frame(vec![]);
    assert!(dataset_name(&h, a).contains("Renamed"), "typed text went into the name: {:?}", dataset_name(&h, a));
    assert!(egui::Popup::is_any_open(&h.ctx));

    h.frame(vec![key(egui::Key::Enter, true)]);
    h.frame(vec![key(egui::Key::Enter, false)]);
    h.frame(vec![]);
    assert!(!egui::Popup::is_any_open(&h.ctx), "Enter closes the menu");
    assert!(dataset_name(&h, a).contains("Renamed"));
    assert_eq!(dataset_name(&h, b), "b.ply", "other datasets keep their names");
    // The file it was loaded from is remembered.
    assert_eq!(h.session.datasets.iter().find(|d| d.id == a).unwrap().default_name, "a.ply");
}

#[test]
fn a_dataset_can_be_renamed_from_its_right_click_menu() {
    let Some((mut h, [a, _b], _)) = Harness::new() else { return };
    let name = h.last.name_rects.iter().find(|n| n.0 == a).unwrap().1.center();
    let secondary = |pressed| Event::PointerButton { pos: name, button: PointerButton::Secondary, pressed, modifiers: Modifiers::NONE };
    h.frame(vec![Event::PointerMoved(name)]);
    h.frame(vec![secondary(true)]);
    h.frame(vec![secondary(false)]);
    h.frame(vec![]);
    assert!(egui::Popup::is_any_open(&h.ctx), "right-click opens the dataset menu");
    let field = h.last.name_edit.expect("name field").center();
    h.click(field);
    assert!(egui::Popup::is_any_open(&h.ctx), "and clicking into the field keeps it open");
    h.frame(vec![Event::Text("X".into())]);
    h.frame(vec![]);
    assert!(dataset_name(&h, a).contains('X'));
}

#[test]
fn a_cleared_name_shows_the_file_name_and_is_restored_when_the_menu_closes() {
    let Some((mut h, [a, _b], _)) = Harness::new() else { return };
    let d = |h: &Harness| h.session.datasets.iter().find(|d| d.id == a).unwrap().default_name.clone();
    assert_eq!(shown_name(h.session.datasets.iter().find(|d| d.id == a).unwrap()), "a.ply");

    // While the menu is open the field may be empty (you are about to type a new name), but the
    // row still shows something clickable.
    let button = h.last.dataset_menus.iter().find(|m| m.0 == a).unwrap().1.center();
    h.click(button);
    h.session.datasets.iter_mut().find(|x| x.id == a).unwrap().name.clear();
    h.frame(vec![]);
    assert_eq!(dataset_name(&h, a), "", "left empty while the menu is open");
    assert_eq!(shown_name(h.session.datasets.iter().find(|x| x.id == a).unwrap()), d(&h), "row falls back to the file name");

    // Escape closes the menu, and the name is restored.
    h.frame(vec![key(egui::Key::Escape, true)]);
    h.frame(vec![key(egui::Key::Escape, false)]);
    h.frame(vec![]);
    h.frame(vec![]);
    assert!(!egui::Popup::is_any_open(&h.ctx));
    assert_eq!(dataset_name(&h, a), "a.ply", "blank name reverts to the file name");

    // Whitespace only counts as blank too.
    h.session.datasets.iter_mut().find(|x| x.id == a).unwrap().name = "   ".into();
    h.frame(vec![]);
    assert_eq!(dataset_name(&h, a), "a.ply");
}

#[test]
fn the_dataset_info_lists_gpu_and_cpu_memory() {
    let Some(paths) = files(&["sphere_scalar.ply", "particles"]) else { return };
    let Some((mut h, ds, _)) = Harness::with_files(paths, 0) else { return };
    let find = |h: &Harness, animated: bool| h.session.datasets.iter().position(|d| d.is_animated() == animated).unwrap();
    let (st, an) = (find(&h, false), find(&h, true));
    let gpu = |h: &Harness, i: usize| h.session.renderer.object(h.session.datasets[i].object.unwrap()).unwrap().gpu_bytes();

    // Static cloud: 2000 points * (12 position + 4 color + 4 scalar + 4 filter) on the GPU, one 2000-value attribute kept on the CPU.
    let lines = memory_lines(&h.session.datasets[st], Some(gpu(&h, st)));
    assert_eq!(lines, vec!["GPU memory: 46.9 KB".to_string(), "Attribute data in memory: 7.8 KB".to_string()]);

    // Sequence: reports the frame cache, which grows as frames are loaded.
    let before = memory_lines(&h.session.datasets[an], Some(gpu(&h, an)));
    assert!(before[1].starts_with("Frame cache: "), "{before:?}");
    assert!(before[1].ends_with(" of 10 frames)"), "{before:?}");
    h.session.timeline.cur = 9;
    let start = std::time::Instant::now();
    while h.session.datasets[an].shown_frame() != Some(9) {
        assert!(start.elapsed().as_secs() < 30, "frame 9 never showed");
        h.frame(vec![]);
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    let d = &h.session.datasets[an];
    assert!(d.cached_frame_count() >= 1 && d.cpu_bytes() > 0);
    assert_eq!(d.cpu_bytes(), h.session.cached_bytes(), "the dataset's cache is all the session's cache here");
    let after = memory_lines(d, Some(gpu(&h, an)));
    assert_ne!(before[0], after[0], "GPU buffers grew to hold the 9011-point frame: {before:?} -> {after:?}");
    let _ = ds;
}

#[test]
fn the_plus_button_adds_a_clip_plane_that_is_selected_and_applied() {
    let Some(paths) = files(&["sphere_scalar.ply"]) else { return };
    let Some((mut h, ds, _)) = Harness::with_files(paths, 0) else { return };
    let ds = ds[0];
    assert!(h.modifiers(ds).is_empty());
    assert_eq!(h.plane_count(ds), 0);

    h.add_clip_plane(ds);
    let mods = h.modifiers(ds);
    assert_eq!(mods.len(), 1, "one modifier was added");
    assert_eq!(mods[0].kind.name(), "Clip");
    assert!(mods[0].enabled);
    assert_eq!(h.selected_mod, Some((ModOwner::Dataset(ds), mods[0].id)), "the new modifier is selected, so its properties and widget show");
    assert_eq!(h.plane_count(ds), 1, "and the renderer cuts with it");

    // The default plane runs through the middle of the data and keeps the +X half.
    let ModifierKind::ClipPlane(c) = &mods[0].kind else { panic!("clip plane expected") };
    let b = h.session.dataset_bounds(ds).unwrap();
    assert_eq!((c.origin, c.normal, c.invert), (b.center(), Vec3::X, false));
    assert!(h.last.modifier_names.iter().any(|m| m.0 == mods[0].id), "a modifier row is listed under the dataset");
}

#[test]
fn the_plus_button_is_inert_until_the_data_has_loaded() {
    let Some((mut h, [a, _b], _)) = Harness::new() else { return }; // files that do not exist
    let plus = h.last.add_buttons.iter().find(|b| b.0 == a).expect("+ button").1.center();
    h.click(plus);
    assert!(!egui::Popup::is_any_open(&h.ctx), "nothing to modify yet, so the menu does not open");
    assert!(h.modifiers(a).is_empty());
    assert_eq!(h.session.add_clip_plane(a), None);
}

#[test]
fn a_modifier_can_be_switched_off_selected_and_removed() {
    let Some(paths) = files(&["sphere_scalar.ply", "torus_quads.ply"]) else { return };
    let Some((mut h, ds, _)) = Harness::with_files(paths, 0) else { return };
    let (sphere, torus) = (ds[0], ds[1]);
    h.add_clip_plane(sphere);
    h.add_clip_plane(torus);
    let (m_sphere, m_torus) = (h.modifiers(sphere)[0].id, h.modifiers(torus)[0].id);
    assert_eq!((h.plane_count(sphere), h.plane_count(torus)), (1, 1));
    assert_eq!(h.selected_mod, Some((ModOwner::Dataset(torus), m_torus)), "the latest one is selected");

    // Its eye switches the modifier off and on without removing it; other datasets are untouched.
    let eye = h.last.modifier_eyes.iter().find(|e| e.0 == m_sphere).unwrap().1.center();
    h.click(eye);
    h.frame(vec![]);
    assert!(!h.modifiers(sphere)[0].enabled);
    assert_eq!((h.plane_count(sphere), h.plane_count(torus)), (0, 1));
    let eye = h.last.modifier_eyes.iter().find(|e| e.0 == m_sphere).unwrap().1.center();
    h.click(eye);
    h.frame(vec![]);
    assert_eq!(h.plane_count(sphere), 1, "switched back on");

    // Clicking a modifier's name selects it; clicking a dataset's name selects the dataset again.
    let name = h.last.modifier_names.iter().find(|n| n.0 == m_sphere).unwrap().1.center();
    h.click(name);
    assert_eq!(h.selected_mod, Some((ModOwner::Dataset(sphere), m_sphere)));
    let dataset_name = h.name(torus);
    h.click(dataset_name);
    assert_eq!((h.selected, h.selected_mod), (Some(torus), None), "selecting a dataset leaves the modifier");

    // Pressing x removes the selected modifier and its effect.
    h.click(name);
    h.frame(vec![key(egui::Key::X, true)]);
    h.frame(vec![key(egui::Key::X, false)]);
    assert!(h.modifiers(sphere).is_empty());
    assert_eq!(h.plane_count(sphere), 0, "the cut is gone with the modifier");
    assert_eq!(h.plane_count(torus), 1, "the other dataset keeps its plane");
}

#[test]
fn x_removes_the_selected_dataset() {
    let Some((mut h, [a, b], _)) = Harness::new() else { return };
    let name = h.name(a);
    h.click(name);
    assert_eq!(h.selected, Some(a));
    let press = |h: &mut Harness| {
        h.frame(vec![key(egui::Key::X, true)]);
        h.frame(vec![key(egui::Key::X, false)]);
    };
    press(&mut h);
    assert!(h.session.datasets.iter().all(|d| d.id != a) && h.session.datasets.iter().any(|d| d.id == b));
    assert!(h.session.status.starts_with("Removed "), "the status line says what was done: {}", h.session.status);
}

#[test]
fn a_group_can_be_selected_and_removed_with_x_while_its_datasets_stay() {
    let Some((mut h, [a, b], gs)) = Harness::new() else { return };
    h.session.assign_group(a, Some(gs[0]));
    h.frame(vec![]);
    let title = h.last.group_titles.iter().find(|t| t.0 == gs[0]).unwrap().1.center();
    h.click(title);
    assert_eq!(h.session.selected_group, Some(gs[0]));
    assert_eq!((h.selected, h.selected_mod), (None, None), "the group takes the selection");
    // Selecting a dataset gives the group's selection up.
    let name = h.name(b);
    h.click(name);
    assert_eq!((h.session.selected_group, h.selected), (None, Some(b)));
    h.click(title);
    h.frame(vec![key(egui::Key::X, true)]);
    h.frame(vec![key(egui::Key::X, false)]);
    assert!(h.session.groups.iter().all(|g| g.id != gs[0]), "the group is gone");
    assert!(h.session.datasets.iter().any(|d| d.id == a) && h.session.datasets.iter().any(|d| d.id == b), "its dataset is not");
    assert_eq!(h.session.selected_group, None);
    assert_eq!(h.session.datasets.iter().find(|d| d.id == a).unwrap().group, None);
}

#[test]
fn h_hides_the_selected_dataset_and_shows_it_again() {
    let Some(paths) = files(&["sphere_scalar.ply", "torus_quads.ply"]) else { return };
    let Some((mut h, ds, _)) = Harness::with_files(paths, 0) else { return };
    let (a, b) = (ds[0], ds[1]);
    let name = h.name(a);
    h.click(name);
    let visible = |h: &Harness, id: u64| h.object(id).style.visible;
    for expect in [false, true] {
        h.frame(vec![key(egui::Key::H, true)]);
        h.frame(vec![key(egui::Key::H, false)]);
        assert_eq!(visible(&h, a), expect);
        assert!(visible(&h, b), "other datasets are untouched");
        assert!(h.session.status.starts_with(if expect { "Showed" } else { "Hid" }), "{}", h.session.status);
    }
}

#[test]
fn a_group_shows_its_modifiers_and_they_can_be_selected_switched_off_and_removed() {
    let Some(paths) = files(&["sphere_scalar.ply", "torus_quads.ply"]) else { return };
    let Some((mut h, ds, _)) = Harness::with_files(paths, 0) else { return };
    let (sphere, torus) = (ds[0], ds[1]);
    let g = h.session.new_group();
    h.session.assign_group(sphere, Some(g));
    h.session.assign_group(torus, Some(g));
    h.frame(vec![]);
    assert_eq!(h.last.group_add_buttons.len(), 1, "every group header has a + button");
    // The + menu's choice is applied like the dataset one: added, and selected at once.
    let act = ListActions { add_modifier: Some((ModOwner::Group(g), None, NewModifier::ClipPlane)), ..Default::default() };
    apply_list_actions(&mut h.session, &mut h.selected, &mut h.selected_mod, &act);
    h.frame(vec![]);
    let m = h.session.groups[0].modifiers[0].id;
    assert_eq!(h.selected_mod, Some((ModOwner::Group(g), m)));
    assert!(h.last.modifier_names.iter().any(|n| n.0 == m), "its row is listed under the group");
    assert_eq!((h.plane_count(sphere), h.plane_count(torus)), (1, 1), "the plane cuts every member");

    // Its eye switches it off and on again.
    let eye = h.last.modifier_eyes.iter().find(|e| e.0 == m).unwrap().1.center();
    h.click(eye);
    h.frame(vec![]);
    assert!(!h.session.groups[0].modifiers[0].enabled);
    assert_eq!((h.plane_count(sphere), h.plane_count(torus)), (0, 0));
    let eye = h.last.modifier_eyes.iter().find(|e| e.0 == m).unwrap().1.center();
    h.click(eye);
    h.frame(vec![]);
    assert_eq!(h.plane_count(sphere), 1);

    // Selecting a dataset leaves the group's modifier; clicking the name selects it again.
    let dataset_name = h.name(torus);
    h.click(dataset_name);
    assert_eq!(h.selected_mod, None);
    let name = h.last.modifier_names.iter().find(|n| n.0 == m).unwrap().1.center();
    h.click(name);
    assert_eq!(h.selected_mod, Some((ModOwner::Group(g), m)));

    // Pressing x removes it and its effect from every member.
    h.frame(vec![key(egui::Key::X, true)]);
    h.frame(vec![key(egui::Key::X, false)]);
    assert!(h.session.groups[0].modifiers.is_empty());
    assert_eq!((h.plane_count(sphere), h.plane_count(torus), h.selected_mod), (0, 0, None));
}

#[test]
fn a_groups_data_hangs_from_its_folder_icon_and_its_modifiers_from_the_fold_button_below_it_all() {
    let Some(paths) = files(&["sphere_scalar.ply", "torus_quads.ply"]) else { return };
    let Some((mut h, ds, _)) = Harness::with_files(paths, 0) else { return };
    let g = h.session.new_group();
    for &d in &ds {
        h.session.assign_group(d, Some(g));
    }
    let clip = h.session.add_modifier(ModOwner::Group(g), None, NewModifier::ClipPlane).unwrap();
    let thr = h.session.add_modifier(ModOwner::Group(g), Some(clip), NewModifier::Threshold).unwrap();
    let face = h.session.add_modifier(ModOwner::Group(g), None, NewModifier::FaceOrientation).unwrap();
    h.frame(vec![]);
    let a = &h.last;
    let fold = a.tree_buttons.iter().find(|t| t.0 == g).unwrap().1;
    let folder = a.group_folders.iter().find(|t| t.0 == g).unwrap().1;
    assert!(folder.center().x > fold.right(), "the folder icon sits to the right of the fold button");
    let line = |kind: &str| a.hier_lines.iter().find(|l| l.0 == kind).map(|l| (l.1, l.2));
    let (d0, d1) = line("data").expect("the data's hierarchy line");
    let (m0, m1) = line("modifiers").expect("the modifiers' hierarchy line");
    // Each line comes out of its own icon, straight down.
    assert!((d0.x - folder.center().x).abs() < 0.5 && d0.x == d1.x && (d0.y - (folder.bottom() + 1.0)).abs() < 0.5, "data: {d0:?}-{d1:?}");
    assert!((m0.x - fold.center().x).abs() < 0.5 && m0.x == m1.x && (m0.y - (fold.bottom() + 1.0)).abs() < 0.5, "modifiers: {m0:?}-{m1:?}");
    // The members are to the right of the data line (their rows start right of it) and above the modifiers.
    let rows: Vec<egui::Rect> = ds.iter().map(|d| a.row_rects.iter().find(|r| r.0 == *d).unwrap().1).collect();
    let names: Vec<egui::Rect> = [clip, thr, face].iter().map(|m| a.modifier_names.iter().find(|n| n.0 == *m).unwrap().1).collect();
    for r in &rows {
        assert!(r.center().y < m1.y, "members come first, then the group's modifiers");
    }
    assert!(d1.y >= rows.iter().map(|r| r.center().y).fold(0.0, f32::max) - 0.5, "the data line reaches the last member");
    for n in &names {
        assert!(n.left() > d0.x, "the modifier rows are laid out right of their own line, not of the data's");
        assert!(rows.iter().all(|r| r.center().y < n.center().y), "all of them below the members");
    }
    // The modifiers' elbows leave the fold button's line; the child's one leaves the first modifier's icon.
    let elbows: Vec<_> = a.hier_lines.iter().filter(|l| l.0 == "elbow").collect();
    assert_eq!(elbows.len(), 3);
    assert!(elbows.iter().filter(|e| (e.1.x - fold.center().x).abs() < 0.5).count() == 2, "the plane and face orientation hang from the fold button's line");
    assert!(m1.y <= elbows.iter().map(|e| e.1.y).fold(0.0, f32::max) + 40.0 && m1.y > rows[1].center().y, "the line runs down to the modifiers");
    // Folding the group hides the lot.
    h.session.groups[0].collapsed = true;
    h.frame(vec![]);
    assert!(h.last.modifier_names.is_empty() && h.last.hier_lines.is_empty());
}

/// A picture of a group with modifiers of its own, a subgroup and a dataset modifier (needs KF_OUT).
#[test]
fn group_pictures() {
    let (Some(paths), Some(out)) = (files(&["sphere_scalar.ply", "torus_quads.ply"]), std::env::var_os("KF_OUT")) else { return };
    let Some((mut h, ds, _)) = Harness::with_files(paths, 0) else { return };
    let g = h.session.new_group();
    let inner = h.session.new_group();
    h.session.set_group_parent(inner, Some(g));
    h.session.assign_group(ds[0], Some(g));
    h.session.assign_group(ds[1], Some(inner));
    let clip = h.session.add_modifier(ModOwner::Group(g), None, NewModifier::ClipPlane).unwrap();
    h.session.add_modifier(ModOwner::Group(g), Some(clip), NewModifier::Threshold).unwrap();
    h.session.add_modifier(ModOwner::Group(g), None, NewModifier::FaceOrientation).unwrap();
    h.session.add_modifier(ModOwner::Group(inner), None, NewModifier::Calculator).unwrap();
    h.session.add_modifier(ds[0], None, NewModifier::ClipPlane).unwrap();
    h.session.groups[0].name = "Outer".into();
    h.session.groups[1].name = "Inner".into();
    h.frame(vec![]);
    h.frame(vec![]);
    let (w, hgt) = (320 * 3, 260 * 3);
    let rgba = rasterize(&h.prims, (w, hgt), 3.0);
    let file = std::fs::File::create(PathBuf::from(out).join("group_list.png")).unwrap();
    let mut enc = png::Encoder::new(std::io::BufWriter::new(file), w as u32, hgt as u32);
    enc.set_color(png::ColorType::Rgba);
    enc.set_depth(png::BitDepth::Eight);
    enc.write_header().unwrap().write_image_data(&rgba).unwrap();
}

/// Pictures of the modifier row and of the plane widget, for a visual check (needs KF_OUT).
#[test]
fn pipeline_pictures() {
    let (Some(paths), Some(out)) = (files(&["sphere_scalar.ply", "torus_quads.ply"]), std::env::var_os("KF_OUT")) else { return };
    let Some((mut h, ds, _)) = Harness::with_files(paths, 0) else { return };
    let out = PathBuf::from(out);
    h.add_clip_plane(ds[1]);
    h.add_clip_plane(ds[1]);
    // Give the second plane a different orientation and switch it off, to see both states.
    {
        let m = &mut h.session.datasets[1].modifiers[1];
        m.enabled = false;
        let ModifierKind::ClipPlane(c) = &mut m.kind else { panic!("clip plane expected") };
        c.normal = Vec3::Z;
    }
    h.frame(vec![]);
    h.frame(vec![]);
    let save = |name: &str, rgba: Vec<u8>, w: usize, hgt: usize| {
        let file = std::fs::File::create(out.join(name)).unwrap();
        let mut enc = png::Encoder::new(std::io::BufWriter::new(file), w as u32, hgt as u32);
        enc.set_color(png::ColorType::Rgba);
        enc.set_depth(png::BitDepth::Eight);
        enc.write_header().unwrap().write_image_data(&rgba).unwrap();
    };
    save("pipeline_list.png", rasterize(&h.prims, (320 * 3, 150 * 3), 3.0), 320 * 3, 150 * 3);

    // The plane widget over a viewport, looking at the torus.
    let bounds = h.session.dataset_bounds(ds[1]).unwrap();
    let mut camera = Camera::default();
    camera.fit_aspect(&bounds, 320.0 / 240.0);
    let (plane, widget_bounds) = h.session.clip_widget(ds[1], h.session.datasets[1].modifiers[0].id).unwrap();
    let ctx = egui::Context::default();
    let input = RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(320.0, 240.0))), ..Default::default() };
    let full = ctx.run_ui_clean(input, |ui| draw_clip_widget(ui, Rect::from_min_size(Pos2::ZERO, vec2(320.0, 240.0)), &camera, &plane, &widget_bounds, false));
    let prims = ctx.tessellate(full.shapes, full.pixels_per_point);
    save("pipeline_widget.png", rasterize(&prims, (320 * 2, 240 * 2), 2.0), 320 * 2, 240 * 2);
}

#[test]
fn removing_a_dataset_takes_its_modifiers_and_selection_with_it() {
    let Some(paths) = files(&["sphere_scalar.ply"]) else { return };
    let Some((mut h, ds, _)) = Harness::with_files(paths, 0) else { return };
    h.add_clip_plane(ds[0]);
    assert!(h.selected_mod.is_some());
    h.session.remove(ds[0]);
    h.frame(vec![]);
    assert_eq!(h.selected_mod, None, "no dangling modifier selection");
}

#[test]
fn datasets_that_have_not_loaded_show_the_pending_icon() {
    let Some((h, ds, _)) = Harness::new() else { return };
    for id in ds {
        assert_eq!(dataset_icon(h.session.datasets.iter().find(|d| d.id == id).unwrap()), Icon::Pending);
    }
}

#[test]
fn the_arrow_keys_walk_the_rows_in_the_order_they_are_drawn() {
    let Some((mut h, ds, gs)) = Harness::new() else { return };
    // g1 holds a; b is in no group; g2 is empty.
    h.session.assign_group(ds[0], Some(gs[0]));
    let own = h.session.add_modifier(ModOwner::Group(gs[0]), None, NewModifier::Transform).unwrap();
    h.frame(vec![]);
    let rows = h.last.order.clone();
    assert_eq!(
        rows,
        vec![ListRow::Group(gs[0]), ListRow::Dataset(ds[0]), ListRow::Modifier(ModOwner::Group(gs[0]), own), ListRow::Group(gs[1]), ListRow::Dataset(ds[1])]
    );
    // What is folded away is passed over.
    h.session.groups.iter_mut().find(|g| g.id == gs[0]).unwrap().collapsed = true;
    h.frame(vec![]);
    assert_eq!(h.last.order, vec![ListRow::Group(gs[0]), ListRow::Group(gs[1]), ListRow::Dataset(ds[1])]);

    assert_eq!(next_row(&rows, Some(rows[1]), true), Some(rows[2]));
    assert_eq!(next_row(&rows, Some(rows[1]), false), Some(rows[0]));
    assert_eq!(next_row(&rows, Some(rows[4]), true), Some(rows[0]), "round at the end");
    assert_eq!(next_row(&rows, Some(rows[0]), false), Some(rows[4]), "round at the start");
    assert_eq!(next_row(&rows, None, true), Some(rows[0]));
    assert_eq!(next_row(&rows, Some(ListRow::Ruler(9)), false), Some(rows[4]), "a row that is not drawn");
    assert_eq!(next_row(&[], None, true), None);
}
