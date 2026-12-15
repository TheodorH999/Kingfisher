//! Groups and what is put on them.
use super::*;

#[test]
fn a_group_modifier_acts_on_everything_in_the_group_and_the_groups_inside_it() {
    let Some((dev, q)) = gpu() else { return };
    let (dir, files) = four_clouds("groupmod");
    let ctx = egui::Context::default();
    let mut s = Session::new(&dev, &q);
    s.open(&ctx, files);
    pump(&mut s, &ctx, &dev, &q, 0.0, |s| s.datasets.len() == 4 && s.datasets.iter().all(|d| d.object.is_some()));
    let ids: Vec<u64> = s.datasets.iter().map(|d| d.id).collect();
    let (outer, inner) = (s.new_group(), s.new_group());
    s.set_group_parent(inner, Some(outer));
    s.assign_group(ids[0], Some(outer));
    s.assign_group(ids[1], Some(outer));
    s.assign_group(ids[2], Some(inner));
    // ids[3] stays outside.
    let planes = |s: &Session, i: usize| s.renderer.object(s.datasets[i].object.unwrap()).unwrap().clip_planes.len();
    let faces = |s: &Session, i: usize| s.renderer.object(s.datasets[i].object.unwrap()).unwrap().style.face_orientation;

    let clip = s.add_modifier(ModOwner::Group(outer), None, NewModifier::ClipPlane).expect("groups take modifiers");
    let own = s.add_modifier(ids[1], None, NewModifier::ClipPlane).unwrap();
    let face = s.add_modifier(ModOwner::Group(inner), None, NewModifier::FaceOrientation).unwrap();
    s.update(&ctx, &dev, &q, 0.0);
    assert_eq!(
        [planes(&s, 0), planes(&s, 1), planes(&s, 2), planes(&s, 3)],
        [1, 2, 1, 0],
        "the plane reaches the group, its subgroup, and adds to a member's own"
    );
    assert_eq!(
        [faces(&s, 0), faces(&s, 1), faces(&s, 2), faces(&s, 3)],
        [false, false, true, false],
        "the inner group's modifier reaches only the inner group"
    );

    // Switching a modifier off, or the one it works on, silences it.
    let child = s.add_modifier(ModOwner::Group(outer), Some(clip), NewModifier::ClipPlane).unwrap();
    s.update(&ctx, &dev, &q, 0.0);
    assert_eq!(planes(&s, 0), 2);
    s.groups.iter_mut().find(|g| g.id == outer).unwrap().modifiers.iter_mut().find(|m| m.id == clip).unwrap().enabled = false;
    s.update(&ctx, &dev, &q, 0.0);
    assert_eq!([planes(&s, 0), planes(&s, 1)], [0, 1], "a disabled parent silences the one working on it too; own planes stay");
    // Removing a modifier takes what works on it along.
    s.remove_modifier(ModOwner::Group(outer), clip);
    assert!(s.modifiers_of(ModOwner::Group(outer)).unwrap().is_empty(), "child {child} went too");
    s.remove_modifier(ids[1], own);
    s.remove_modifier(ModOwner::Group(inner), face);
    s.update(&ctx, &dev, &q, 0.0);
    assert_eq!((planes(&s, 1), faces(&s, 2)), (0, false));
    // Unknown groups and parents are refused.
    assert_eq!(s.add_modifier(ModOwner::Group(999), None, NewModifier::ClipPlane), None);
    assert_eq!(s.add_modifier(ModOwner::Group(outer), Some(12345), NewModifier::ClipPlane), None);

    // Clicking an object in the view finds its dataset, and unfolds the groups it sits in.
    let obj = s.datasets.iter().find(|d| d.id == ids[2]).unwrap().object.unwrap();
    assert_eq!(s.dataset_of_object(obj), Some(ids[2]));
    assert_eq!(s.dataset_of_object(u64::MAX), None);
    for g in &mut s.groups {
        g.collapsed = true;
    }
    s.reveal_dataset(ids[2]);
    assert!(s.groups.iter().all(|g| !g.collapsed), "the inner group and the one around it are unfolded");
    std::fs::remove_dir_all(dir).ok();
}

#[test]
fn group_thresholds_glyphs_and_widgets_use_the_whole_group() {
    let Some((dev, q)) = gpu() else { return };
    let (dir, files) = four_clouds("groupmod2");
    let ctx = egui::Context::default();
    let mut s = Session::new(&dev, &q);
    s.open(&ctx, files);
    pump(&mut s, &ctx, &dev, &q, 0.0, |s| s.datasets.len() == 4 && s.datasets.iter().all(|d| d.object.is_some()));
    let g = s.new_group();
    let ids: Vec<u64> = s.datasets.iter().map(|d| d.id).collect();
    for &id in &ids[..3] {
        s.assign_group(id, Some(g));
    }
    // The group's attributes are the datasets' put together.
    let attrs = s.owner_attributes(ModOwner::Group(g));
    assert!(attrs.iter().any(|a| a.0 == "speed" && a.1 == (1.0, 3.0)), "{attrs:?}");
    let thr = s.add_modifier(ModOwner::Group(g), None, NewModifier::Threshold).unwrap();
    let gly = s.add_modifier(ModOwner::Group(g), None, NewModifier::Glyphs).unwrap();
    let ModifierKind::Glyphs(gl) = &s.groups[0].modifiers[1].kind else { panic!() };
    assert_eq!(gl.vector.as_deref(), Some("v"));
    s.update(&ctx, &dev, &q, 0.0);
    for (i, d) in s.datasets.iter().enumerate() {
        let o = s.renderer.object(d.object.unwrap()).unwrap();
        assert_eq!(o.threshold.is_some(), i < 3, "threshold on the members only ({i})");
        assert_eq!(s.renderer.has_glyphs(d.object.unwrap()), i < 3, "arrows on the members only ({i})");
    }
    // The plane widget belongs to the group and sits over the group's extent.
    let clip = s.add_modifier(ModOwner::Group(g), None, NewModifier::ClipPlane).unwrap();
    let (_, bounds) = s.clip_widget(ModOwner::Group(g), clip).expect("visible group");
    assert_eq!((bounds.min.x, bounds.max.x), (0.0, 2.0), "the three members span x 0..2");
    s.move_clip_plane(ModOwner::Group(g), clip, Vec3::new(0.0, 0.0, 5.0));
    let ModifierKind::ClipPlane(p) = &s.groups[0].modifiers.iter().find(|m| m.id == clip).unwrap().kind else { panic!() };
    assert_eq!(p.origin.z, 5.0);
    s.groups[0].visible = false;
    assert!(s.clip_widget(ModOwner::Group(g), clip).is_none(), "no widget for a hidden group");
    s.groups[0].visible = true;
    for &id in &ids {
        s.renderer.object_mut(s.datasets.iter().find(|d| d.id == id).unwrap().object.unwrap()).unwrap().style.visible = false;
    }
    assert!(s.clip_widget(ModOwner::Group(g), clip).is_none(), "nor when every member is hidden");
    let _ = (thr, gly);
    std::fs::remove_dir_all(dir).ok();
}

#[test]
fn group_modifiers_survive_saving_restoring_and_undo() {
    let Some((dev, q)) = gpu() else { return };
    let (dir, files) = four_clouds("groupmod3");
    let ctx = egui::Context::default();
    let mut s = Session::new(&dev, &q);
    s.open(&ctx, files);
    pump(&mut s, &ctx, &dev, &q, 0.0, |s| s.datasets.len() == 4 && s.datasets.iter().all(|d| d.object.is_some()));
    let g = s.new_group();
    let first = s.datasets[0].id;
    s.assign_group(first, Some(g));
    let clip = s.add_modifier(ModOwner::Group(g), None, NewModifier::ClipPlane).unwrap();
    let thr = s.add_modifier(ModOwner::Group(g), Some(clip), NewModifier::Threshold).unwrap();
    s.update(&ctx, &dev, &q, 0.0);

    // Undo and redo: exact, with the same ids.
    let with = s.edit_state();
    s.remove_modifier(ModOwner::Group(g), clip);
    let without = s.edit_state();
    assert_ne!(with, without);
    s.apply_edit_state(&with);
    assert_eq!(s.edit_state(), with);
    assert_eq!(s.groups[0].modifiers.iter().map(|m| (m.id, m.parent)).collect::<Vec<_>>(), vec![(clip, None), (thr, Some(clip))]);
    s.apply_edit_state(&without);
    assert!(s.groups[0].modifiers.is_empty());
    s.apply_edit_state(&with);

    // Through a saved session into a fresh one: same structure, new ids.
    let saved = s.capture();
    let json = serde_json::to_string(&saved).unwrap();
    let loaded: crate::persist::SavedSession = serde_json::from_str(&json).unwrap();
    let mut r = Session::new(&dev, &q);
    r.restore(&ctx, &loaded);
    pump(&mut r, &ctx, &dev, &q, 0.0, |r| r.datasets.len() == 4 && r.datasets.iter().all(|d| d.object.is_some()) && !r.restoring());
    let mods = &r.groups[0].modifiers;
    assert_eq!(mods.len(), 2);
    assert!(matches!(mods[0].kind, ModifierKind::ClipPlane(_)) && matches!(mods[1].kind, ModifierKind::Threshold(_)));
    assert_eq!(mods[1].parent, Some(mods[0].id), "the threshold still works on the plane under the new ids");
    r.update(&ctx, &dev, &q, 0.0);
    let o = r.renderer.object(r.datasets.iter().find(|d| d.group.is_some()).unwrap().object.unwrap()).unwrap();
    assert_eq!(o.clip_planes.len(), 1, "and it acts on the restored member");
    std::fs::remove_dir_all(dir).ok();
}

#[test]
fn groups_inside_groups_hide_move_and_delete_with_their_parents() {
    let Some((dir, dev, q)) = setup() else { return };
    let ctx = egui::Context::default();
    let mut s = Session::new(&dev, &q);
    s.open(&ctx, vec![dir.join("sphere_scalar.ply"), dir.join("torus_quads.ply")]);
    pump(&mut s, &ctx, &dev, &q, 0.0, |s| s.datasets.len() == 2 && s.datasets.iter().all(|d| d.object.is_some()));
    let (a, b) = (s.datasets[0].id, s.datasets[1].id);
    let (outer, inner, other) = (s.new_group(), s.new_group(), s.new_group());
    s.set_group_parent(inner, Some(outer));
    s.assign_group(a, Some(inner));
    s.assign_group(b, Some(other));
    assert_eq!(s.group_descendants(outer), vec![inner]);

    // No cycles, no unknown parents.
    s.set_group_parent(outer, Some(inner));
    s.set_group_parent(outer, Some(outer));
    s.set_group_parent(outer, Some(999));
    assert_eq!(s.groups.iter().find(|g| g.id == outer).unwrap().parent, None);

    // Hiding the outer group hides what is in the inner one, which keeps its own switch on.
    let shown = |s: &mut Session, id: u64| {
        s.update(&ctx, &dev, &q, 0.0);
        s.renderer.object(s.datasets.iter().find(|d| d.id == id).unwrap().object.unwrap()).unwrap().is_visible()
    };
    assert!(shown(&mut s, a));
    s.groups.iter_mut().find(|g| g.id == outer).unwrap().visible = false;
    assert!(!shown(&mut s, a), "hidden through the group around its group");
    assert!(shown(&mut s, b), "other groups are unaffected");
    assert!(s.groups.iter().find(|g| g.id == inner).unwrap().visible);
    s.groups.iter_mut().find(|g| g.id == outer).unwrap().visible = true;
    assert!(shown(&mut s, a));

    // Framing the outer group covers the datasets inside the inner one.
    let oa = s.datasets.iter().find(|d| d.id == a).unwrap().object.unwrap();
    let ba = s.renderer.object(oa).unwrap().bounds;
    let gb = s.group_bounds(outer);
    assert_eq!((gb.min, gb.max), (ba.min, ba.max));

    // Deleting the outer group keeps its contents and hands them to whatever was around it.
    s.set_group_parent(outer, Some(other));
    s.delete_group(outer, false);
    assert!(s.groups.iter().all(|g| g.id != outer));
    assert_eq!(s.groups.iter().find(|g| g.id == inner).unwrap().parent, Some(other), "the inner group moved up");
    assert_eq!(s.datasets.iter().find(|d| d.id == a).unwrap().group, Some(inner));
    // Deleting with contents takes the inner groups' datasets too.
    s.delete_group(other, true);
    assert!(s.datasets.is_empty() && s.groups.is_empty());
}

#[test]
fn groups_hide_members_without_losing_their_own_visibility() {
    let Some((dir, dev, q)) = setup() else { return };
    let ctx = egui::Context::default();
    let mut s = Session::new(&dev, &q);
    s.open(&ctx, vec![dir.join("sphere_scalar.ply"), dir.join("torus_quads.ply")]);
    pump(&mut s, &ctx, &dev, &q, 0.0, |s| s.datasets.len() == 2 && s.datasets.iter().all(|d| d.object.is_some()));
    let (a, b) = (s.datasets[0].id, s.datasets[1].id);
    s.datasets[0].color_by = ColorBy::Coordinate(Axis::Z); // a colorbar to hide with the group
    let obj = |s: &Session, id: u64| s.renderer.object(s.datasets.iter().find(|d| d.id == id).unwrap().object.unwrap()).unwrap().is_visible();
    let all_visible_bounds = s.renderer.scene_bounds();
    assert!(!all_visible_bounds.is_empty());

    // New groups start empty and visible; datasets start ungrouped.
    let g = s.new_group();
    assert!(s.datasets.iter().all(|d| d.group.is_none()));
    s.assign_group(a, Some(g));
    s.assign_group(b, Some(g));
    s.assign_group(a, Some(9999)); // unknown group: ignored
    assert_eq!(s.datasets.iter().filter(|d| d.group == Some(g)).count(), 2);

    // group_bounds is the union of the members' bounds.
    let gb = s.group_bounds(g);
    assert_eq!((gb.min, gb.max), (all_visible_bounds.min, all_visible_bounds.max));
    assert!(s.group_bounds(12345).is_empty());

    // Hiding the group hides every member, drops the colorbar and the scene bounds.
    s.update(&ctx, &dev, &q, 0.0);
    assert!(obj(&s, a) && obj(&s, b));
    assert!(s.colorbar(a).is_some());
    s.groups.iter_mut().find(|x| x.id == g).unwrap().visible = false;
    s.update(&ctx, &dev, &q, 0.0);
    assert!(!obj(&s, a) && !obj(&s, b));
    assert!(s.colorbar(a).is_none());
    assert!(s.renderer.scene_bounds().is_empty());

    // An individually hidden dataset stays hidden when the group is shown again.
    let oa = s.datasets.iter().find(|d| d.id == a).unwrap().object.unwrap();
    s.renderer.object_mut(oa).unwrap().style.visible = false;
    s.groups.iter_mut().find(|x| x.id == g).unwrap().visible = true;
    s.update(&ctx, &dev, &q, 0.0);
    assert!(!obj(&s, a), "own checkbox still off");
    assert!(obj(&s, b));
    s.renderer.object_mut(oa).unwrap().style.visible = true;

    // Datasets can move between groups; deleting a group keeps its datasets by default.
    let g2 = s.new_group();
    s.assign_group(a, Some(g2));
    assert_eq!(s.datasets.iter().find(|d| d.id == a).unwrap().group, Some(g2));
    s.groups.iter_mut().find(|x| x.id == g2).unwrap().visible = false;
    s.update(&ctx, &dev, &q, 0.0);
    assert!(!obj(&s, a) && obj(&s, b));
    s.delete_group(g2, false);
    s.update(&ctx, &dev, &q, 0.0);
    assert_eq!(s.groups.len(), 1);
    assert_eq!(s.datasets.iter().find(|d| d.id == a).unwrap().group, None);
    assert!(obj(&s, a), "ungrouped dataset is visible again");

    // Deleting with datasets removes them too.
    s.delete_group(g, true);
    assert!(s.groups.is_empty());
    assert_eq!(s.datasets.iter().map(|d| d.id).collect::<Vec<_>>(), vec![a], "only the ungrouped dataset remains");
}

#[test]
fn a_copied_modifier_goes_on_another_dataset_with_its_settings() {
    let Some((dev, q)) = gpu() else { return };
    let (dir, files) = four_clouds("paste");
    let ctx = egui::Context::default();
    let mut s = Session::new(&dev, &q);
    s.open(&ctx, files[..2].to_vec());
    pump(&mut s, &ctx, &dev, &q, 0.0, |s| s.datasets.iter().all(|d| d.object.is_some()));
    s.update(&ctx, &dev, &q, 0.0);
    let (a, b) = (s.datasets[0].id, s.datasets[1].id);
    let (on_a, on_b) = (ModOwner::Dataset(a), ModOwner::Dataset(b));
    assert!(s.paste_modifier(on_b).is_none(), "nothing copied yet");

    let thr = s.add_modifier(a, None, NewModifier::Threshold).unwrap();
    s.modifiers_of_mut(on_a).unwrap()[0].kind =
        ModifierKind::Threshold(Threshold { attribute: Some("speed".into()), lo: 1.5, hi: 2.5, log: true, invert: false });
    assert!(s.copy_modifier(on_a, thr));
    // Changing the original afterwards does not change the copy.
    s.modifiers_of_mut(on_a).unwrap()[0].enabled = false;
    let new = s.paste_modifier(on_b).unwrap();
    assert_ne!(new, thr);
    let m = &s.modifiers_of(on_b).unwrap()[0];
    assert!(m.enabled && matches!(&m.kind, ModifierKind::Threshold(t) if t.lo == 1.5 && t.hi == 2.5 && t.log && t.attribute.as_deref() == Some("speed")));
    assert!(s.status.starts_with("Pasted Threshold on "), "{}", s.status);

    // A plane that would miss the other data is moved to its middle; one that cuts it stays.
    let clip = s.add_modifier(a, None, NewModifier::ClipPlane).unwrap();
    s.copy_modifier(on_a, clip);
    let origin = |s: &Session, owner, id| match &s.modifiers_of(owner).unwrap().iter().find(|m| m.id == id).unwrap().kind {
        ModifierKind::ClipPlane(c) => c.origin,
        _ => unreachable!(),
    };
    // (The clouds lie at x = 0 and x = 1, so a plane across x at 0 misses the second.)
    let pasted = s.paste_modifier(on_b).unwrap();
    assert_eq!((origin(&s, on_a, clip).x, origin(&s, on_b, pasted).x), (0.0, 1.0));
    let again = s.paste_modifier(on_a).unwrap();
    assert_eq!(origin(&s, on_a, again), origin(&s, on_a, clip));

    // A second calculator gets a name of its own.
    let calc = add_calculator(&mut s, a, "double", "speed * 2");
    s.copy_modifier(on_a, calc);
    let twin = s.paste_modifier(on_a).unwrap();
    assert!(s.modifiers_of(on_a).unwrap().iter().any(|m| m.id == twin && matches!(&m.kind, ModifierKind::Calculator(c) if c.name == "double2")));

    // What cannot work there is not added, and onto a group it can be.
    let g = s.new_group();
    s.datasets[1].group = Some(g);
    assert!(s.paste_modifier(ModOwner::Group(g)).is_some());
    s.copied_modifier = None;
    let size = s.add_modifier(a, None, NewModifier::Size).unwrap();
    s.copy_modifier(on_a, size);
    s.modifiers_of_mut(on_a).unwrap().iter_mut().find(|m| m.id == size).unwrap().kind = ModifierKind::FaceOrientation;
    s.copy_modifier(on_a, size);
    let before = s.modifiers_of(on_b).unwrap().len();
    assert!(s.paste_modifier(on_b).is_none(), "points have no faces");
    assert_eq!(s.modifiers_of(on_b).unwrap().len(), before);
    assert!(s.status.contains("does not work"), "{}", s.status);

    // What "." looks at.
    assert_eq!(s.selection_bounds(Some(b), None, None).map(|x| x.center().x), Some(1.0));
    let middle = |x: Option<Bounds>| x.map(|x| x.center());
    assert_eq!(middle(s.selection_bounds(Some(b), Some((on_a, clip)), None)), middle(s.owner_bounds(on_a)));
    assert!(s.selection_bounds(None, None, None).is_none());
    s.selected_group = Some(g);
    assert_eq!(middle(s.selection_bounds(None, None, None)), middle(s.owner_bounds(ModOwner::Group(g))));
    std::fs::remove_dir_all(dir).ok();
}

#[test]
fn an_axes_modifier_boxes_its_data_while_it_is_on_and_shown() {
    let Some((dev, q)) = gpu() else { return };
    let (dir, files) = four_clouds("axes");
    let ctx = egui::Context::default();
    let mut s = Session::new(&dev, &q);
    s.open(&ctx, files[..2].to_vec());
    pump(&mut s, &ctx, &dev, &q, 0.0, |s| s.datasets.iter().all(|d| d.object.is_some()));
    s.update(&ctx, &dev, &q, 0.0);
    let (a, b) = (s.datasets[0].id, s.datasets[1].id);
    assert!(s.axes_widgets().is_empty());
    let m = s.add_modifier(a, None, NewModifier::Axes).unwrap();
    let boxes = s.axes_widgets();
    assert_eq!((boxes.len(), boxes[0].1.min.x, boxes[0].1.max.x), (1, 0.0, 0.0));
    // On a group it goes around all of it.
    let g = s.new_group();
    s.datasets[0].group = Some(g);
    s.datasets[1].group = Some(g);
    s.add_modifier(ModOwner::Group(g), None, NewModifier::Axes).unwrap();
    s.update(&ctx, &dev, &q, 0.0);
    assert!(s.axes_widgets().iter().any(|w| (w.1.min.x, w.1.max.x) == (0.0, 1.0)));
    // Switched off, or with its data hidden, nothing is drawn.
    s.modifiers_of_mut(ModOwner::Dataset(a)).unwrap().iter_mut().find(|x| x.id == m).unwrap().enabled = false;
    assert_eq!(s.axes_widgets().len(), 1);
    for id in [a, b] {
        let o = s.datasets.iter().find(|d| d.id == id).unwrap().object.unwrap();
        s.renderer.object_mut(o).unwrap().style.visible = false;
    }
    s.update(&ctx, &dev, &q, 0.0);
    assert!(s.axes_widgets().is_empty());
    std::fs::remove_dir_all(dir).ok();
}

#[test]
fn rulers_are_part_of_undo_made_moved_and_removed() {
    let Some((dev, q)) = gpu() else { return };
    let mut s = Session::new(&dev, &q);
    let start = s.edit_state();
    let r = s.add_ruler(Vec3::ZERO, Vec3::X);
    let made = s.edit_state();
    assert_eq!(s.describe_step(&start, &made), "Added Ruler 1");
    s.rulers[0].b = Vec3::new(2.0, 1.0, 0.0);
    let moved = s.edit_state();
    assert_eq!(s.describe_step(&made, &moved), "Moved the points of Ruler 1");
    s.remove_ruler(r);
    let removed = s.edit_state();
    assert_eq!(s.describe_step(&moved, &removed), "Removed Ruler 1");
    // Back through the steps, and forward again.
    s.apply_edit_state(&moved);
    assert_eq!((s.rulers.len(), s.rulers[0].b), (1, Vec3::new(2.0, 1.0, 0.0)));
    s.apply_edit_state(&made);
    assert_eq!(s.rulers[0].b, Vec3::X);
    s.apply_edit_state(&start);
    assert!(s.rulers.is_empty());
    s.apply_edit_state(&moved);
    assert_eq!(s.rulers[0].id, r);
    assert_eq!(s.add_ruler(Vec3::ZERO, Vec3::Y), r + 1, "a ruler made after undo gets a new id");
}
