//! Opening, reloading, saved sessions, undo and copied settings.
use super::*;

#[test]
fn reload_reads_a_single_file_again_and_keeps_how_it_is_shown() {
    let Some((dev, q)) = gpu() else { return };
    let dir = std::env::temp_dir().join(format!("kf-reload-one-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("one.ply");
    let cloud = |rows: &[&str]| {
        format!(
            "ply\nformat ascii 1.0\nelement vertex {}\nproperty float x\nproperty float y\nproperty float z\nproperty float heat\nend_header\n{}\n",
            rows.len(),
            rows.join("\n")
        )
    };
    std::fs::write(&path, cloud(&["0 0 0 1", "1 1 1 5"])).unwrap();
    let ctx = egui::Context::default();
    let mut s = Session::new(&dev, &q);
    let ds = s.open(&ctx, vec![path.clone()]).unwrap();
    pump(&mut s, &ctx, &dev, &q, 0.0, |s| s.datasets[0].object.is_some());
    let threshold = s.add_modifier(ds, None, NewModifier::Threshold).unwrap();
    s.datasets[0].color_by = ColorBy::Attribute("heat".into());
    s.datasets[0].name = "mine".into();
    let obj = s.datasets[0].object.unwrap();
    s.renderer.object_mut(obj).unwrap().style.opacity = 0.5;
    s.renderer.object_mut(obj).unwrap().style.visible = false;
    s.update(&ctx, &dev, &q, 0.0);
    s.need_fit = false;

    std::fs::write(&path, cloud(&["0 0 0 1", "1 1 1 5", "2 2 2 9"])).unwrap();
    s.reload(&ctx, ds);
    pump(&mut s, &ctx, &dev, &q, 0.0, |s| s.datasets[0].shown_count == 3);
    s.update(&ctx, &dev, &q, 0.0);
    let d = &s.datasets[0];
    assert_eq!((d.id, d.name.as_str(), d.color_by.clone()), (ds, "mine", ColorBy::Attribute("heat".into())));
    assert_eq!(d.modifiers.iter().map(|m| m.id).collect::<Vec<_>>(), [threshold]);
    assert_eq!(d.attribute_ranges()[0].1, (1.0, 9.0));
    let style = &s.renderer.object(d.object.unwrap()).unwrap().style;
    assert_eq!((style.opacity, style.visible), (0.5, false));
    assert_eq!(s.renderer.objects().len(), 1, "the old object is gone");
    assert!(!s.need_fit, "the view stays where it is");

    // A file that is only half written changes nothing.
    std::fs::write(&path, "ply\nformat ascii 1.0\nelement vertex 3\n").unwrap();
    s.reload(&ctx, ds);
    pump(&mut s, &ctx, &dev, &q, 0.0, |s| s.status.starts_with("Could not reload"));
    assert!(s.datasets[0].object.is_some() && s.datasets[0].load_error.is_none() && s.datasets[0].shown_count == 3);

    // One that failed to open can be tried again.
    let late = dir.join("late.ply");
    let other = s.open(&ctx, vec![late.clone()]).unwrap();
    pump(&mut s, &ctx, &dev, &q, 0.0, |s| s.datasets[1].load_error.is_some());
    std::fs::write(&late, cloud(&["0 0 0 1"])).unwrap();
    s.reload(&ctx, other);
    pump(&mut s, &ctx, &dev, &q, 0.0, |s| s.datasets[1].object.is_some() && s.datasets[1].load_error.is_none());
    std::fs::remove_dir_all(dir).ok();
}

#[test]
fn opening_names_the_new_dataset_to_select() {
    let Some((dev, q)) = gpu() else { return };
    let ctx = egui::Context::default();
    let mut s = Session::new(&dev, &q);
    let first = s.open(&ctx, vec!["/nonexistent/a.ply".into()]);
    assert_eq!(first, Some(s.datasets[0].id));
    let second = s.open(&ctx, vec!["/nonexistent/b.ply".into(), "/nonexistent/c.ply".into()]);
    assert_eq!(second, s.datasets.last().map(|d| d.id), "of several, the last one");
    assert_ne!(second, first);
    assert_eq!(s.open(&ctx, vec!["/nonexistent/notes.txt".into()]), None, "nothing added, the selection stays");
}

#[test]
fn display_settings_are_copied_from_one_dataset_to_another() {
    let Some((dev, q)) = gpu() else { return };
    let dir = std::env::temp_dir().join(format!("kf-copy-display-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let cloud = |attr: &str| {
        format!(
            "ply\nformat ascii 1.0\nelement vertex 2\nproperty float x\nproperty float y\nproperty float z\nproperty float {attr}\nend_header\n0 0 0 1\n1 1 1 5\n"
        )
    };
    for (name, attr) in [("a.ply", "heat"), ("b.ply", "heat"), ("c.ply", "other")] {
        std::fs::write(dir.join(name), cloud(attr)).unwrap();
    }
    std::fs::write(dir.join("m.ply"), "ply\nformat ascii 1.0\nelement vertex 3\nproperty float x\nproperty float y\nproperty float z\nproperty float heat\nelement face 1\nproperty list uchar int vertex_indices\nend_header\n0 0 0 1\n1 0 0 2\n0 1 0 3\n3 0 1 2\n").unwrap();
    let ctx = egui::Context::default();
    let mut s = Session::new(&dev, &q);
    s.open(&ctx, ["a.ply", "b.ply", "c.ply", "m.ply"].map(|n| dir.join(n)).to_vec());
    pump(&mut s, &ctx, &dev, &q, 0.0, |s| s.datasets.len() == 4 && s.datasets.iter().all(|d| d.object.is_some()));
    let of = |s: &Session, name: &str| {
        let d = s.datasets.iter().find(|d| d.default_name == name).unwrap();
        (d.id, d.object.unwrap())
    };
    let ((a, ao), (b, bo), (c, co), (m, mo)) = (of(&s, "a.ply"), of(&s, "b.ply"), of(&s, "c.ply"), of(&s, "m.ply"));
    let d = s.datasets.iter_mut().find(|d| d.id == a).unwrap();
    d.color_by = ColorBy::Attribute("heat".into());
    s.update(&ctx, &dev, &q, 0.0);
    let d = s.datasets.iter_mut().find(|d| d.id == a).unwrap();
    (d.manual_range, d.notation) = (Some([-2.0, 8.0]), Notation::Scientific);
    let style = &mut s.renderer.object_mut(ao).unwrap().style;
    (style.colormap, style.point_size, style.reverse_map, style.opacity) = (Colormap::Viridis, 7.0, true, 0.5);
    s.update(&ctx, &dev, &q, 0.0);
    s.copy_display(a);
    let hidden = &mut s.renderer.object_mut(bo).unwrap().style;
    hidden.visible = false;
    let mesh_before = s.renderer.object(mo).unwrap().style.clone();
    let other_before = s.datasets.iter().find(|d| d.id == c).unwrap().color_by.clone();
    for ds in [b, c, m] {
        s.paste_display(ds);
    }
    s.update(&ctx, &dev, &q, 0.0);
    let style = |o: u64| s.renderer.object(o).unwrap().style.clone();
    let data = |ds: u64| s.datasets.iter().find(|d| d.id == ds).unwrap();
    assert_eq!((style(bo).colormap, style(bo).point_size, style(bo).reverse_map, style(bo).opacity), (Colormap::Viridis, 7.0, true, 0.5));
    assert_eq!(
        (data(b).color_by.clone(), data(b).manual_range, data(b).notation),
        (ColorBy::Attribute("heat".into()), Some([-2.0, 8.0]), Notation::Scientific)
    );
    assert_eq!(style(bo).scalar_range, [-2.0, 8.0]);
    assert!(!style(bo).visible, "what is hidden stays hidden");
    // Without that attribute the coloring stays; the rest is taken over.
    assert_eq!((data(c).color_by.clone(), style(co).colormap), (other_before, Colormap::Viridis));
    // A mesh takes the coloring but keeps its own mesh and point settings.
    assert_eq!((data(m).color_by.clone(), style(mo).opacity), (ColorBy::Attribute("heat".into()), 0.5));
    assert_eq!((style(mo).point_size, style(mo).representation), (mesh_before.point_size, mesh_before.representation));
    std::fs::remove_dir_all(dir).ok();
}

#[test]
fn the_view_mode_and_floor_grid_are_saved_and_restored() {
    let Some((dev, q)) = gpu() else { return };
    let ctx = egui::Context::default();
    let mut s = Session::new(&dev, &q);
    s.renderer.view_mode = kf_render::ViewMode::Wireframe;
    s.renderer.grid = kf_render::GridSettings { show: true, scale: 2.5, subdivisions: 4 };
    s.renderer.cavity = kf_render::Cavity { on: true, ridge: 0.5, valley: 2.0 };
    s.renderer.object_colors = kf_render::ObjectColors::Random;
    let saved = s.capture();
    let mut t = Session::new(&dev, &q);
    t.restore(&ctx, &saved);
    assert_eq!(t.renderer.view_mode, kf_render::ViewMode::Wireframe);
    assert_eq!((t.renderer.cavity, t.renderer.object_colors), (kf_render::Cavity { on: true, ridge: 0.5, valley: 2.0 }, kf_render::ObjectColors::Random));
    assert_eq!(t.renderer.grid, kf_render::GridSettings { show: true, scale: 2.5, subdivisions: 4 });
    // Sessions from before the view bar leave the settings as they are.
    let mut old = saved.clone();
    old.view = None;
    t.restore(&ctx, &old);
    assert_eq!(t.renderer.view_mode, kf_render::ViewMode::Wireframe);
}

#[test]
fn rulers_have_a_length_and_are_saved_with_the_session() {
    let Some((dev, q)) = gpu() else { return };
    let ctx = egui::Context::default();
    let mut s = Session::new(&dev, &q);
    let a = s.add_ruler(Vec3::new(0.0, 0.0, 0.0), Vec3::new(3.0, 4.0, 0.0));
    s.add_ruler(Vec3::new(1.0, 1.0, 1.0), Vec3::new(1.0, 1.0, 3.0));
    assert_eq!(s.rulers.iter().find(|r| r.id == a).unwrap().length(), 5.0, "the L2 distance");
    s.rulers[1].name = "height".into();
    s.rulers[1].visible = false;
    let saved = s.capture();
    let mut t = Session::new(&dev, &q);
    t.add_ruler(Vec3::ZERO, Vec3::X); // what was there before is replaced
    t.restore(&ctx, &saved);
    assert_eq!(t.rulers.len(), 2);
    assert_eq!((t.rulers[0].a, t.rulers[0].b, t.rulers[0].visible), (Vec3::ZERO, Vec3::new(3.0, 4.0, 0.0), true));
    assert_eq!((t.rulers[1].name.as_str(), t.rulers[1].visible, t.rulers[1].length()), ("height", false, 2.0));
    let c = t.add_ruler(Vec3::ZERO, Vec3::Y);
    assert!(t.rulers.iter().filter(|r| r.id == c).count() == 1, "new ids do not repeat");
    t.remove_ruler(c);
    assert_eq!(t.rulers.len(), 2);
    let second = t.rulers[1].id;
    t.remove_ruler(second);
    assert_eq!(t.rulers.len(), 1);
    // Sessions from before there were rulers have none.
    let mut old = saved.clone();
    old.rulers.clear();
    t.restore(&ctx, &old);
    assert!(t.rulers.is_empty());
}

#[test]
fn a_line_is_a_ruler_that_shows_no_length_and_is_what_a_plot_over_a_line_runs_along() {
    let Some((dev, q)) = gpu() else { return };
    let ctx = egui::Context::default();
    let mut s = Session::new(&dev, &q);
    let ruler = s.add_ruler(Vec3::ZERO, Vec3::X);
    let line = s.add_line(Vec3::ZERO, Vec3::Y);
    let name = |s: &Session, id: u64| s.rulers.iter().find(|r| r.id == id).unwrap().name.clone();
    assert_eq!((name(&s, ruler), name(&s, line)), (format!("Ruler {ruler}"), format!("Line {line}")));
    assert!(s.line_of(ruler).is_none() && s.line_of(line).is_some(), "only a line is plotted along");
    // A ruler becomes a line, and its default name goes along; a name that was chosen stays.
    s.rulers[0].set_line(true);
    assert_eq!((name(&s, ruler), s.line_of(ruler).is_some()), (format!("Line {ruler}"), true));
    s.rulers[0].name = "inlet".into();
    s.rulers[0].set_line(false);
    assert_eq!((name(&s, ruler), s.line_of(ruler).is_some()), ("inlet".to_string(), false));
    s.rulers[0].set_line(true);
    // Saved with the session, and a protractor never becomes one.
    let saved = s.capture();
    let mut t = Session::new(&dev, &q);
    t.restore(&ctx, &saved);
    assert_eq!(t.rulers.iter().map(|r| (r.kind(), r.line)).collect::<Vec<_>>(), [("Line", true), ("Line", true)]);
    // A plot over the second line is kept with the session, on the line the restored session has.
    let mut with_plot = saved.clone();
    let plot = crate::line_plot::LinePlot::new(line, crate::line_plot::Spec { attributes: vec!["p".into()], ..Default::default() });
    with_plot.line_plots = vec![plot.saved(3, 1)];
    let mut u = Session::new(&dev, &q);
    u.add_line(Vec3::ZERO, Vec3::Z); // replaced by what the session has
    u.restore(&ctx, &with_plot);
    assert_eq!(u.restored_line_plots.len(), 1);
    assert_eq!((u.restored_line_plots[0].0, u.restored_line_plots[0].1.ruler), (3, u.rulers[1].id));
    let p = t.add_protractor(Vec3::ZERO, Vec3::X, Vec3::Y);
    t.rulers.iter_mut().find(|r| r.id == p).unwrap().set_line(true);
    assert_eq!(t.rulers.iter().find(|r| r.id == p).unwrap().kind(), "Protractor");
}

#[test]
fn edit_states_can_be_put_back_exactly_and_ignore_what_is_only_ui() {
    let Some((dev, q)) = gpu() else { return };
    let dir = std::env::temp_dir().join(format!("kf-undo-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("p.ply");
    std::fs::write(&path, "ply\nformat ascii 1.0\nelement vertex 3\nproperty float x\nproperty float y\nproperty float z\nproperty float speed\nend_header\n1 0 0 2\n2 0 0 4\n3 0 0 6\n").unwrap();
    let ctx = egui::Context::default();
    let mut s = Session::new(&dev, &q);
    s.open(&ctx, vec![path]);
    pump(&mut s, &ctx, &dev, &q, 0.0, |s| s.datasets[0].object.is_some());
    let ds = s.datasets[0].id;
    let before = s.edit_state();
    let key = s.shape_key();

    // A pile of edits of every kind.
    let g = s.new_group();
    s.datasets[0].group = Some(g);
    s.groups.iter_mut().find(|x| x.id == g).unwrap().visible = false;
    s.datasets[0].name = "renamed".into();
    let calc = add_calculator(&mut s, ds, "double", "speed * 2");
    s.update(&ctx, &dev, &q, 0.0);
    s.datasets[0].color_by = ColorBy::Attribute("double".into());
    s.update(&ctx, &dev, &q, 0.0); // applying a new colour source resets the range, so set the range after
    s.datasets[0].manual_range = Some([1.0, 9.0]);
    let clip = s.add_modifier(ds, None, NewModifier::ClipPlane).unwrap();
    let thr = s.add_modifier(ds, Some(clip), NewModifier::Threshold).unwrap();
    s.move_clip_plane(ds, clip, Vec3::new(0.5, 0.0, 0.0));
    let obj = s.datasets[0].object.unwrap();
    s.renderer.object_mut(obj).unwrap().style.point_size = 7.0;
    s.renderer.object_mut(obj).unwrap().style.opacity = 0.3;
    s.update(&ctx, &dev, &q, 0.0);
    let after = s.edit_state();
    assert_ne!(before, after);
    assert_eq!(s.shape_key(), key, "edits do not change which datasets exist");

    // Folding a group is only about the UI and is not an edit.
    s.groups.iter_mut().find(|x| x.id == g).unwrap().collapsed = true;
    assert_eq!(s.edit_state(), after);

    // Back to the start: the same state again, and the extras are really gone.
    s.apply_edit_state(&before);
    s.update(&ctx, &dev, &q, 0.0);
    assert_eq!(s.edit_state(), before);
    assert!(s.groups.is_empty() && s.datasets[0].modifiers.is_empty() && s.datasets[0].calcs.is_empty());
    assert!(s.datasets[0].shown_attr("double").is_none(), "the calculated attribute is removed again");
    assert_eq!(s.datasets[0].group, None);
    assert_ne!(s.datasets[0].name, "renamed");
    // And forward again, with the modifier ids as they were.
    s.apply_edit_state(&after);
    s.update(&ctx, &dev, &q, 0.0);
    assert_eq!(s.edit_state(), after);
    assert_eq!(s.datasets[0].modifiers.iter().map(|m| (m.id, m.parent)).collect::<Vec<_>>(), vec![(calc, None), (clip, None), (thr, Some(clip))]);
    assert!(s.datasets[0].shown_attr("double").is_some(), "the calculated attribute is back");
    assert_eq!(s.datasets[0].manual_range, Some([1.0, 9.0]));
    assert!(!s.groups[0].visible);
    std::fs::remove_dir_all(dir).ok();
}

#[test]
fn sessions_saved_with_glyphs_as_a_dataset_setting_open_with_a_glyphs_modifier() {
    let Some((dev, q)) = gpu() else { return };
    let dir = std::env::temp_dir().join(format!("kf-oldglyph-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("flow.ply");
    std::fs::write(&path, "ply\nformat ascii 1.0\nelement vertex 2\nproperty float x\nproperty float y\nproperty float z\nproperty float vx\nproperty float vy\nproperty float vz\nend_header\n0 0 0 1 0 0\n1 0 0 0 2 0\n").unwrap();
    let ctx = egui::Context::default();
    let mut s = Session::new(&dev, &q);
    s.open(&ctx, vec![path]);
    pump(&mut s, &ctx, &dev, &q, 0.0, |s| s.datasets[0].object.is_some());
    let mut saved = s.capture();
    assert!(!serde_json::to_string(&saved).unwrap().contains("\"glyphs\""), "new sessions do not write the old setting");
    saved.datasets[0].glyphs = Some(crate::persist::SavedGlyphs { enabled: true, vector: Some("v".into()), scale: f32::NAN, normalize: false, max_count: 0 });
    s.restore(&ctx, &saved);
    pump(&mut s, &ctx, &dev, &q, 0.0, |s| s.datasets[0].object.is_some() && !s.restoring());
    s.update(&ctx, &dev, &q, 0.0);
    let ModifierKind::Glyphs(g) = &s.datasets[0].modifiers[0].kind else { panic!("{:?}", s.datasets[0].modifiers) };
    assert_eq!((g.vector.as_deref(), g.scale, g.max_count), (Some("v"), 0.05, 1), "nonsense numbers are made sane");
    assert!(s.renderer.has_glyphs(s.datasets[0].object.unwrap()));
    std::fs::remove_dir_all(dir).ok();
}

#[test]
fn face_orientation_is_a_modifier_per_dataset_and_old_sessions_switch_it_on_for_meshes() {
    let Some((dev, q)) = gpu() else { return };
    let dir = std::env::temp_dir().join(format!("kf-faces-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let tri = dir.join("tri.ply");
    std::fs::write(&tri, "ply\nformat ascii 1.0\nelement vertex 3\nproperty float x\nproperty float y\nproperty float z\nelement face 1\nproperty list uchar int vertex_indices\nend_header\n0 0 0\n1 0 0\n0 1 0\n3 0 1 2\n").unwrap();
    let pts = dir.join("pts.ply");
    std::fs::write(&pts, "ply\nformat ascii 1.0\nelement vertex 2\nproperty float x\nproperty float y\nproperty float z\nend_header\n0 0 0\n1 1 1\n").unwrap();
    let ctx = egui::Context::default();
    let mut s = Session::new(&dev, &q);
    s.open(&ctx, vec![tri.clone(), pts.clone()]);
    pump(&mut s, &ctx, &dev, &q, 0.0, |s| s.datasets.len() == 2 && s.datasets.iter().all(|d| d.object.is_some()));
    let flag = |s: &Session, i: usize| s.renderer.object(s.datasets[i].object.unwrap()).unwrap().style.face_orientation;
    let mesh = s.datasets.iter().position(|d| !d.is_points()).unwrap();
    let ds = s.datasets[mesh].id;
    assert!(!flag(&s, mesh));
    let m = s.add_modifier(ds, None, NewModifier::FaceOrientation).unwrap();
    s.update(&ctx, &dev, &q, 0.0);
    assert!(flag(&s, mesh), "the modifier colours that dataset");
    assert!(!flag(&s, 1 - mesh), "and only that dataset");
    s.datasets[mesh].modifiers.iter_mut().find(|x| x.id == m).unwrap().enabled = false;
    s.update(&ctx, &dev, &q, 0.0);
    assert!(!flag(&s, mesh), "switched off");
    s.remove_modifier(ds, m);

    // A session saved when it was a viewport switch: every mesh gets the modifier, point clouds do not.
    let mut saved = s.capture();
    saved.face_orientation = true;
    s.restore(&ctx, &saved);
    pump(&mut s, &ctx, &dev, &q, 0.0, |s| s.datasets.len() == 2 && s.datasets.iter().all(|d| d.object.is_some()) && !s.restoring());
    s.update(&ctx, &dev, &q, 0.0);
    for (i, d) in s.datasets.iter().enumerate() {
        let has = d.modifiers.iter().any(|m| m.kind == ModifierKind::FaceOrientation);
        assert_eq!(has, !d.is_points(), "{}", d.name);
        assert_eq!(flag(&s, i), has);
    }
    assert!(!serde_json::to_string(&s.capture()).unwrap().contains("face_orientation"), "not written any more");
    std::fs::remove_dir_all(dir).ok();
}

#[test]
fn folder_becomes_one_sequence_and_plays_in_order() {
    let Some((dir, dev, q)) = setup() else {
        eprintln!("skipped: no GPU or KF_TESTDATA");
        return;
    };
    let ctx = egui::Context::default();
    let mut s = Session::new(&dev, &q);
    s.open(&ctx, vec![dir.join("wave")]);
    assert_eq!(s.datasets.len(), 1, "60 numbered files should form one dataset");
    assert_eq!(s.datasets[0].frames.len(), 60);
    assert_eq!(s.timeline.times.len(), 60);
    pump(&mut s, &ctx, &dev, &q, 0.0, |s| s.datasets[0].object.is_some());

    // Play a full loop at 10 fps with dt = 0.1 s: one step per update when data is ready.
    s.timeline.playing = true;
    s.timeline.looping = true;
    s.timeline.fps = 10.0; // dt = 0.1 s below => exactly one step per update
    let (mut wrapped, mut prev) = (false, s.timeline.cur);
    let mut steps = 0;
    let start = Instant::now();
    while !wrapped {
        assert!(start.elapsed() < Duration::from_secs(60), "playback stalled at {}", s.timeline.cur);
        s.update(&ctx, &dev, &q, 0.1);
        let cur = s.timeline.cur;
        if cur != prev {
            assert!(cur == prev + 1 || (prev == 59 && cur == 0), "skipped from {prev} to {cur}");
            wrapped = prev == 59 && cur == 0;
            steps += 1;
            prev = cur;
        }
        std::thread::sleep(Duration::from_millis(1));
    }
    assert_eq!(steps, 60);
    // Once settled, the displayed frame equals the requested one.
    s.timeline.playing = false;
    s.timeline.cur = 37;
    pump(&mut s, &ctx, &dev, &q, 0.0, |s| s.datasets[0].shown_frame() == Some(37));
}

#[test]
fn reload_finds_the_frames_that_were_written_after_opening() {
    let Some((dir, dev, q)) = setup() else { return };
    let mut files: Vec<PathBuf> =
        std::fs::read_dir(dir.join("wave")).unwrap().filter_map(|e| e.ok().map(|e| e.path())).filter(|p| kf_io::is_supported(p)).collect();
    files.sort();
    assert!(files.len() >= 6);
    let tmp = std::env::temp_dir().join(format!("kf_reload_{}", std::process::id()));
    std::fs::create_dir_all(&tmp).unwrap();
    let copy = |f: &PathBuf| {
        std::fs::copy(f, tmp.join(f.file_name().unwrap())).unwrap();
    };
    files[..4].iter().for_each(copy);
    let ctx = egui::Context::default();
    let mut s = Session::new(&dev, &q);
    s.open(&ctx, vec![tmp.clone()]);
    pump(&mut s, &ctx, &dev, &q, 0.0, |s| s.datasets[0].shown_frame().is_some());
    assert_eq!(s.timeline.times.len(), 4);
    let id = s.datasets[0].id;
    s.reload(&ctx, id);
    assert!(s.status.contains("no new frames"), "{}", s.status);
    copy(&files[4]);
    copy(&files[5]);
    s.reload(&ctx, id);
    assert_eq!(s.datasets[0].frames.len(), 6, "{}", s.status);
    s.update(&ctx, &dev, &q, 0.0);
    assert_eq!(s.timeline.times.len(), 6, "the timeline grows with it");
    assert!(s.datasets[0].shown_frame().is_some(), "what was shown stays");
    std::fs::remove_dir_all(&tmp).ok();
}

#[test]
fn a_saved_session_reopens_the_same_datasets_looking_the_same() {
    let Some((dir, dev, q)) = setup() else { return };
    let ctx = egui::Context::default();
    let mut s = Session::new(&dev, &q);
    s.open(&ctx, vec![dir.join("sphere_scalar.ply"), dir.join("torus_quads.ply"), dir.join("particles")]);
    pump(&mut s, &ctx, &dev, &q, 0.0, |s| s.datasets.len() == 3 && s.datasets.iter().all(|d| d.object.is_some()));
    let (a, b) = (s.datasets[0].id, s.datasets[1].id);
    let g = s.new_group();
    let g2 = s.new_group();
    s.set_group_parent(g2, Some(g));
    s.assign_group(b, Some(g2));
    s.groups.iter_mut().find(|x| x.id == g).unwrap().collapsed = true;
    s.datasets[0].name = "My sphere".into();
    s.datasets[0].color_by = ColorBy::Attribute(s.datasets[0].attr_names[0].clone());
    s.datasets[0].manual_range = Some([0.1, 0.9]);
    let clip = s.add_clip_plane(a).unwrap();
    let thr = s.add_modifier(a, Some(clip), NewModifier::Threshold).unwrap();
    s.datasets[0].modifiers.iter_mut().find(|m| m.id == thr).unwrap().enabled = false;
    let o = s.datasets[1].object.unwrap();
    {
        let st = &mut s.renderer.object_mut(o).unwrap().style;
        st.representation = kf_render::Representation::SurfaceFeatureEdges;
        st.edge_color = [1.0, 0.0, 0.0];
        st.visible = false;
        st.flat_shading = false;
    }
    s.timeline.fps = 12.0;
    s.timeline.cur = 3;
    pump(&mut s, &ctx, &dev, &q, 0.0, |_| true);
    let saved = s.capture();
    assert_eq!(saved.datasets.len(), 3);

    // Through the file and into a fresh session.
    let path = std::env::temp_dir().join(format!("kf-restore-test-{}.json", std::process::id()));
    crate::persist::save(&path, &saved).unwrap();
    let loaded = crate::persist::load(&path).unwrap();
    let _ = std::fs::remove_file(&path);
    let mut r = Session::new(&dev, &q);
    assert_eq!(r.restore(&ctx, &loaded), 0);
    assert!(r.restoring());
    pump(&mut r, &ctx, &dev, &q, 0.0, |r| r.datasets.len() == 3 && r.datasets.iter().all(|d| d.object.is_some()) && !r.restoring());
    pump(&mut r, &ctx, &dev, &q, 0.0, |_| true);

    let again = r.capture();
    // Ids are new but the structure and every setting are the same.
    assert_eq!(again.datasets.len(), 3);
    for (x, y) in saved.datasets.iter().zip(&again.datasets) {
        assert_eq!(x.files, y.files);
        assert_eq!((&x.name, &x.color_by, x.manual_range, x.lock_range, &x.style), (&y.name, &y.color_by, y.manual_range, y.lock_range, &y.style));
        assert_eq!(x.modifiers.len(), y.modifiers.len());
        for (m, n) in x.modifiers.iter().zip(&y.modifiers) {
            assert_eq!((m.enabled, &m.kind), (n.enabled, &n.kind));
            assert_eq!(m.parent.is_some(), n.parent.is_some());
        }
    }
    let d = &r.datasets[0];
    let tree: Vec<usize> = d.modifier_tree().iter().map(|t| t.1).collect();
    assert_eq!(tree, vec![0, 1], "the threshold still works on the clip plane");
    assert_eq!(again.groups.len(), 2);
    let (outer, inner) = (&again.groups[0], &again.groups[1]);
    assert!(outer.collapsed && inner.parent == Some(outer.id), "nesting survives");
    assert_eq!(r.datasets[1].group, Some(inner.id), "membership survives under the new ids");
    assert_eq!((again.fps, again.frame_number), (saved.fps, saved.frame_number));

    // A file that went away is skipped, not fatal.
    let mut gone = loaded.clone();
    gone.datasets[0].files = vec!["/definitely/not/here.ply".into()];
    assert_eq!(r.restore(&ctx, &gone), 1);
    assert_eq!(r.datasets.len(), 2);
}

#[test]
fn every_step_of_the_history_gets_a_name_that_says_what_was_done() {
    let Some((dev, q)) = gpu() else { return };
    let (dir, files) = four_clouds("steps");
    let ctx = egui::Context::default();
    let mut s = Session::new(&dev, &q);
    s.open(&ctx, files[..2].to_vec());
    pump(&mut s, &ctx, &dev, &q, 0.0, |s| s.datasets.iter().all(|d| d.object.is_some()));
    s.update(&ctx, &dev, &q, 0.0);
    let ds = s.datasets[0].id;
    s.datasets[0].name = "alpha".into();
    s.datasets[1].name = "bravo".into();
    let mut last = s.edit_state();
    let mut step = |s: &mut Session| {
        s.update(&ctx, &dev, &q, 0.0);
        let now = s.edit_state();
        let name = s.describe_step(&last, &now);
        last = now;
        name
    };

    let clip = s.add_modifier(ds, None, NewModifier::ClipPlane).unwrap();
    assert_eq!(step(&mut s), "Added Clip to alpha");
    s.move_clip_plane(ds, clip, Vec3::new(0.5, 0.0, 0.0));
    assert_eq!(step(&mut s), "alpha: Clip position");
    s.modifiers_of_mut(ModOwner::Dataset(ds)).unwrap()[0].enabled = false;
    assert_eq!(step(&mut s), "alpha: Clip off");
    s.remove_modifier(ds, clip);
    assert_eq!(step(&mut s), "Removed Clip from alpha");

    let obj = s.datasets[0].object.unwrap();
    s.renderer.object_mut(obj).unwrap().style.opacity = 0.3;
    assert_eq!(step(&mut s), "alpha: opacity");
    s.renderer.object_mut(obj).unwrap().style.visible = false;
    assert_eq!(step(&mut s), "Hid alpha");
    s.datasets[0].color_by = ColorBy::Attribute("speed".into());
    assert!(step(&mut s).starts_with("alpha: color by"));

    s.datasets[0].name = "water".into();
    assert_eq!(step(&mut s), "Renamed to water");
    s.datasets.swap(0, 1);
    assert_eq!(step(&mut s), "Reordered the list");

    let g = s.new_group();
    let group = s.groups[0].name.clone();
    assert_eq!(step(&mut s), format!("Added {group}"));
    s.datasets[1].group = Some(g);
    assert_eq!(step(&mut s), format!("Moved water into {group}"));
    s.datasets[0].group = Some(g);
    s.datasets[1].group = None;
    assert!(step(&mut s).ends_with("(+1 more)"));
    s.groups.clear();
    s.datasets[0].group = None;
    assert_eq!(step(&mut s), format!("Removed {group}"));
    std::fs::remove_dir_all(dir).ok();
}
