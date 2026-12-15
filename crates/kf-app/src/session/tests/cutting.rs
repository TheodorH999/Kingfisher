//! Clips, slices, thresholds, sizes and transforms.
use super::*;

#[test]
fn a_threshold_on_a_volume_mesh_shows_the_surface_of_the_cells_it_keeps() {
    let Some((dev, q)) = gpu() else { return };
    let dir = std::env::temp_dir().join(format!("kf-shell-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("two.vtk");
    // Two cubes side by side: 12 points, cell data 1 and 2.
    let mut vtk = String::from("# vtk DataFile Version 3.0\ntwo\nASCII\nDATASET UNSTRUCTURED_GRID\nPOINTS 12 float\n");
    for x in 0..3 {
        for (y, z) in [(0, 0), (1, 0), (1, 1), (0, 1)] {
            vtk += &format!("{x} {y} {z}\n");
        }
    }
    vtk += "CELLS 2 18\n8 0 1 2 3 4 5 6 7\n8 4 5 6 7 8 9 10 11\nCELL_TYPES 2\n12\n12\nCELL_DATA 2\nSCALARS id float 1\nLOOKUP_TABLE default\n1 2\n";
    std::fs::write(&path, vtk).unwrap();
    let ctx = egui::Context::default();
    let mut s = Session::new(&dev, &q);
    s.open(&ctx, vec![path]);
    pump(&mut s, &ctx, &dev, &q, 0.0, |s| s.datasets[0].object.is_some());
    let (ds, parent) = (s.datasets[0].id, s.datasets[0].object.unwrap());
    let before = s.renderer.objects().len();
    let thr = s.add_modifier(ds, None, NewModifier::Threshold).unwrap();
    s.modifiers_of_mut(ds.into()).unwrap().iter_mut().find(|m| m.id == thr).unwrap().kind =
        ModifierKind::Threshold(Threshold { attribute: Some("id".into()), lo: 2.0, hi: 2.0, log: false, invert: false });
    s.update(&ctx, &dev, &q, 0.0);
    let shell = s.shown_object(ds).unwrap();
    assert_ne!(shell, parent, "the kept cell has a surface of its own");
    assert_eq!(s.renderer.objects().len(), before + 1);
    assert!(!s.renderer.object(parent).unwrap().is_visible() && s.renderer.object(shell).unwrap().is_visible());
    assert_eq!(s.dataset_of_object(shell), Some(ds));
    // One cube: its six sides, not the shell of both.
    let b = s.renderer.object(shell).unwrap().bounds;
    assert_eq!((b.min.x, b.max.x), (1.0, 2.0));
    // A clip plane then cuts only the kept cell.
    s.add_clip_plane(ds).unwrap();
    s.update(&ctx, &dev, &q, 0.0);
    assert!(s.datasets[0].cap.as_ref().is_some_and(|c| c.object.is_some()));
    // Without the threshold the loaded surface is back.
    s.remove_modifier(ds, thr);
    s.update(&ctx, &dev, &q, 0.0);
    assert_eq!(s.shown_object(ds), Some(parent));
    assert!(s.renderer.object(parent).unwrap().is_visible());
    // A range that keeps nothing leaves nothing on screen.
    let thr = s.add_modifier(ds, None, NewModifier::Threshold).unwrap();
    s.modifiers_of_mut(ds.into()).unwrap().iter_mut().find(|m| m.id == thr).unwrap().kind =
        ModifierKind::Threshold(Threshold { attribute: Some("id".into()), lo: 5.0, hi: 6.0, log: false, invert: false });
    s.update(&ctx, &dev, &q, 0.0);
    assert!(!s.renderer.object(parent).unwrap().is_visible());
    assert_eq!(s.shown_object(ds), None);
    // Inverted, it keeps what the range leaves out: the first cell, not the second.
    s.modifiers_of_mut(ds.into()).unwrap().iter_mut().find(|m| m.id == thr).unwrap().kind =
        ModifierKind::Threshold(Threshold { attribute: Some("id".into()), lo: 2.0, hi: 2.0, log: false, invert: true });
    s.update(&ctx, &dev, &q, 0.0);
    let kept = s.shown_object(ds).expect("the first cell is left");
    let b = s.renderer.object(kept).unwrap().bounds;
    assert_eq!((b.min.x, b.max.x), (0.0, 1.0));
    std::fs::remove_dir_all(dir).ok();
}

#[test]
fn a_crinkle_clip_keeps_the_cells_the_plane_touches_whole() {
    let Some((dev, q)) = gpu() else { return };
    let dir = std::env::temp_dir().join(format!("kf-crinkle-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("two.vtk");
    let mut vtk = String::from("# vtk DataFile Version 3.0\ntwo\nASCII\nDATASET UNSTRUCTURED_GRID\nPOINTS 12 float\n");
    for x in 0..3 {
        for (y, z) in [(0, 0), (1, 0), (1, 1), (0, 1)] {
            vtk += &format!("{x} {y} {z}\n");
        }
    }
    vtk += "CELLS 2 18\n8 0 1 2 3 4 5 6 7\n8 4 5 6 7 8 9 10 11\nCELL_TYPES 2\n12\n12\n";
    std::fs::write(&path, vtk).unwrap();
    let ctx = egui::Context::default();
    let mut s = Session::new(&dev, &q);
    s.open(&ctx, vec![path]);
    pump(&mut s, &ctx, &dev, &q, 0.0, |s| s.datasets[0].object.is_some());
    let (ds, parent) = (s.datasets[0].id, s.datasets[0].object.unwrap());
    let clip = s.add_clip_plane(ds).unwrap();
    let set = |s: &mut Session, origin_x: f32, crinkle: bool| {
        let m = s.modifiers_of_mut(ds.into()).unwrap().iter_mut().find(|m| m.id == clip).unwrap();
        let ModifierKind::ClipPlane(c) = &mut m.kind else { panic!() };
        c.origin = Vec3::new(origin_x, 0.5, 0.5);
        c.normal = Vec3::X;
        c.crinkle = crinkle;
    };
    // A smooth clip at x = 1.5 cuts the second cube in half.
    set(&mut s, 1.5, false);
    s.update(&ctx, &dev, &q, 0.0);
    assert_eq!(s.shown_object(ds), Some(parent));
    assert!(s.datasets[0].cap.as_ref().is_some_and(|c| c.object.is_some()));
    // A crinkle clip keeps the second cube whole, with no cut face.
    set(&mut s, 1.5, true);
    s.update(&ctx, &dev, &q, 0.0);
    let shell = s.shown_object(ds).unwrap();
    assert_ne!(shell, parent);
    let b = s.renderer.object(shell).unwrap().bounds;
    assert_eq!((b.min.x, b.max.x), (1.0, 2.0), "the whole cell stays");
    assert!(s.datasets[0].cap.as_ref().is_none_or(|c| c.object.is_none()));
    assert!(s.renderer.object(shell).unwrap().clip_planes.is_empty(), "nothing is cut by the shader");
    let mid = s.datasets[0].modifiers[0].id;
    assert!(s.clip_widget(ds, mid).is_some(), "the plane stays in the viewport");
    // A plane that only touches the first cube's far corner points keeps both.
    set(&mut s, 0.5, true);
    s.update(&ctx, &dev, &q, 0.0);
    let b = s.renderer.object(s.shown_object(ds).unwrap()).unwrap().bounds;
    assert_eq!((b.min.x, b.max.x), (0.0, 2.0));
    // Off again: the loaded surface is back.
    set(&mut s, 1.5, false);
    s.update(&ctx, &dev, &q, 0.0);
    assert_eq!(s.shown_object(ds), Some(parent));
    std::fs::remove_dir_all(dir).ok();
}

#[test]
fn the_shown_range_follows_clips_and_slices() {
    let Some((dev, q)) = gpu() else { return };
    let dir = std::env::temp_dir().join(format!("kf-shown-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("cube.vtk");
    let pts = [[0, 0, 0], [1, 0, 0], [1, 1, 0], [0, 1, 0], [0, 0, 1], [1, 0, 1], [1, 1, 1], [0, 1, 1]];
    let mut vtk = String::from("# vtk DataFile Version 3.0\ncube\nASCII\nDATASET UNSTRUCTURED_GRID\nPOINTS 8 float\n");
    for p in pts {
        vtk += &format!("{} {} {}\n", p[0], p[1], p[2]);
    }
    vtk += "CELLS 1 9\n8 0 1 2 3 4 5 6 7\nCELL_TYPES 1\n12\nPOINT_DATA 8\nSCALARS height float 1\nLOOKUP_TABLE default\n0 0 0 0 1 1 1 1\n";
    std::fs::write(&path, vtk).unwrap();
    let ctx = egui::Context::default();
    let mut s = Session::new(&dev, &q);
    s.open(&ctx, vec![path]);
    pump(&mut s, &ctx, &dev, &q, 0.0, |s| s.datasets[0].object.is_some());
    let ds = s.datasets[0].id;
    s.datasets[0].color_by = ColorBy::Attribute("height".into());
    s.update(&ctx, &dev, &q, 0.0);
    let range = |s: &Session| s.datasets[0].shown_range();
    assert_eq!(range(&s), None, "nothing cut away: the whole data");
    // Keeping z >= 0.5: the top of the cube (1) and the cut face (0.5).
    let clip = s.add_clip_plane(ds).unwrap();
    for m in s.modifiers_of_mut(ds.into()).unwrap() {
        if let ModifierKind::ClipPlane(c) = &mut m.kind {
            c.normal = Vec3::Z;
        }
        let _ = clip;
    }
    s.update(&ctx, &dev, &q, 0.0);
    let r = range(&s).unwrap();
    assert!((r[0] - 0.5).abs() < 1e-3 && r[1] == 1.0, "{r:?}");
    // The colours follow at once, and so does the histogram.
    let parent = s.datasets[0].object.unwrap();
    let sr = s.renderer.object(parent).unwrap().style.scalar_range;
    assert!((sr[0] - 0.5).abs() < 1e-3 && sr[1] == 1.0, "colour range {sr:?}");
    let shown = s.datasets[0].histogram("height", [0.0, 1.0], false, true).unwrap();
    let whole = s.datasets[0].histogram("height", [0.0, 1.0], false, false).unwrap();
    assert!(shown.iter().sum::<u32>() != whole.iter().sum::<u32>() || shown != whole, "the shown values are fewer or different");
    assert_eq!(shown.iter().take(crate::hist::BINS / 2 - 2).sum::<u32>(), 0, "nothing below the cut");
    // A manual range wins over what is shown, and Auto brings it back.
    s.datasets[0].manual_range = Some([0.0, 3.0]);
    s.update(&ctx, &dev, &q, 0.0);
    assert_eq!(s.renderer.object(parent).unwrap().style.scalar_range, [0.0, 3.0]);
    s.datasets[0].manual_range = None;
    s.update(&ctx, &dev, &q, 0.0);
    // Only a slice (the clip off): just the cut face.
    for m in s.modifiers_of_mut(ds.into()).unwrap() {
        m.enabled = false;
    }
    let slice = s.add_modifier(ds, None, NewModifier::Slice).unwrap();
    for m in s.modifiers_of_mut(ds.into()).unwrap() {
        if m.id == slice
            && let ModifierKind::Slice(c) = &mut m.kind
        {
            c.normal = Vec3::Z;
            c.origin = Vec3::new(0.5, 0.5, 0.25);
        }
    }
    s.update(&ctx, &dev, &q, 0.0);
    let r = range(&s);
    assert_eq!(r.map(|r| (r[0] * 100.0).round() / 100.0), Some(0.25), "{r:?}");
    std::fs::remove_dir_all(dir).ok();
}

#[test]
fn a_transform_moves_the_dataset_and_planes_still_work_in_the_world() {
    let Some((dev, q)) = gpu() else { return };
    let dir = std::env::temp_dir().join(format!("kf-transform-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("cube.vtk");
    let pts = [[0, 0, 0], [1, 0, 0], [1, 1, 0], [0, 1, 0], [0, 0, 1], [1, 0, 1], [1, 1, 1], [0, 1, 1]];
    let mut vtk = String::from("# vtk DataFile Version 3.0\ncube\nASCII\nDATASET UNSTRUCTURED_GRID\nPOINTS 8 float\n");
    for p in pts {
        vtk += &format!("{} {} {}\n", p[0], p[1], p[2]);
    }
    vtk += "CELLS 1 9\n8 0 1 2 3 4 5 6 7\nCELL_TYPES 1\n12\nPOINT_DATA 8\nSCALARS height float 1\nLOOKUP_TABLE default\n0 0 0 0 1 1 1 1\n";
    std::fs::write(&path, vtk).unwrap();
    let ctx = egui::Context::default();
    let mut s = Session::new(&dev, &q);
    s.open(&ctx, vec![path]);
    pump(&mut s, &ctx, &dev, &q, 0.0, |s| s.datasets[0].object.is_some());
    let ds = s.datasets[0].id;
    let parent = s.datasets[0].object.unwrap();
    let tr = s.add_modifier(ds, None, NewModifier::Transform).unwrap();
    // Pivot at the middle of the cube; moved 10 along X and doubled.
    s.edit_transform(ds, tr, |t| {
        t.translate = Vec3::new(10.0, 0.0, 0.0);
        t.scale = Vec3::splat(2.0);
    });
    s.update(&ctx, &dev, &q, 0.0);
    let b = s.renderer.object(parent).unwrap().display_bounds();
    assert!((b.min.x - 9.5).abs() < 1e-4 && (b.max.x - 11.5).abs() < 1e-4 && (b.min.y + 0.5).abs() < 1e-4, "{b:?}");
    assert_eq!(s.owner_bounds(ModOwner::Dataset(ds)).map(|b| b.center().x), Some(10.5), "the bounds the panels use follow too");
    // A slice plane in the world, through the middle of the moved cube, cuts it there.
    let slice = s.add_modifier(ds, None, NewModifier::Slice).unwrap();
    for m in s.modifiers_of_mut(ds.into()).unwrap() {
        if m.id == slice
            && let ModifierKind::Slice(c) = &mut m.kind
        {
            c.normal = Vec3::X;
            c.origin = Vec3::new(10.5, 0.5, 0.5);
        }
    }
    s.update(&ctx, &dev, &q, 0.0);
    let face = s.datasets[0].slice_cap.as_ref().and_then(|c| c.object).expect("the plane meets the moved cube");
    let fb = s.renderer.object(face).unwrap().display_bounds();
    assert!((fb.min.x - 10.5).abs() < 1e-2 && (fb.max.y - 1.5).abs() < 1e-3 && (fb.min.z + 0.5).abs() < 1e-3, "{fb:?}");
    // Where the unmoved cube was, the slice finds nothing.
    for m in s.modifiers_of_mut(ds.into()).unwrap() {
        if m.id == slice
            && let ModifierKind::Slice(c) = &mut m.kind
        {
            c.origin = Vec3::new(0.5, 0.5, 0.5);
        }
    }
    s.update(&ctx, &dev, &q, 0.0);
    assert!(s.datasets[0].slice_cap.is_none(), "nothing there any more");
    // Switched off, the cube is back where it was loaded.
    for m in s.modifiers_of_mut(ds.into()).unwrap() {
        if m.id == tr {
            m.enabled = false;
        }
    }
    s.update(&ctx, &dev, &q, 0.0);
    let b = s.renderer.object(parent).unwrap().display_bounds();
    assert!((b.min.x).abs() < 1e-5 && (b.max.x - 1.0).abs() < 1e-5, "{b:?}");
    std::fs::remove_dir_all(dir).ok();
}

#[test]
fn a_slice_of_a_slice_cuts_what_the_first_one_left() {
    let Some((dev, q)) = gpu() else { return };
    let dir = std::env::temp_dir().join(format!("kf-slice2-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("cube.vtk");
    let pts = [[0, 0, 0], [1, 0, 0], [1, 1, 0], [0, 1, 0], [0, 0, 1], [1, 0, 1], [1, 1, 1], [0, 1, 1]];
    let mut vtk = String::from("# vtk DataFile Version 3.0\ncube\nASCII\nDATASET UNSTRUCTURED_GRID\nPOINTS 8 float\n");
    for p in pts {
        vtk += &format!("{} {} {}\n", p[0], p[1], p[2]);
    }
    vtk += "CELLS 1 9\n8 0 1 2 3 4 5 6 7\nCELL_TYPES 1\n12\nPOINT_DATA 8\nSCALARS height float 1\nLOOKUP_TABLE default\n0 0 0 0 1 1 1 1\n";
    std::fs::write(&path, vtk).unwrap();
    let ctx = egui::Context::default();
    let mut s = Session::new(&dev, &q);
    s.open(&ctx, vec![path]);
    pump(&mut s, &ctx, &dev, &q, 0.0, |s| s.datasets[0].object.is_some());
    let ds = s.datasets[0].id;
    let a = s.add_modifier(ds, None, NewModifier::Slice).unwrap();
    let b = s.add_modifier(ds, Some(a), NewModifier::Slice).unwrap();
    let set = |s: &mut Session, id: u64, normal: Vec3, at: Vec3| {
        for m in s.modifiers_of_mut(ds.into()).unwrap() {
            if m.id == id
                && let ModifierKind::Slice(c) = &mut m.kind
            {
                c.normal = normal;
                c.origin = at;
            }
        }
    };
    set(&mut s, a, Vec3::X, Vec3::new(0.5, 0.5, 0.5));
    set(&mut s, b, Vec3::Y, Vec3::new(0.5, 0.25, 0.5));
    s.update(&ctx, &dev, &q, 0.0);
    // The first plane's face is only the stage before the second: what shows is the line where both meet.
    assert!(s.datasets[0].slice_cap.is_none(), "the face of the first slice is not shown any more");
    let line = s.datasets[0].slice.as_ref().and_then(|c| c.object).expect("the line where the two planes cut the cube");
    let b = s.renderer.object(line).unwrap().display_bounds();
    assert!((b.min.x - 0.5).abs() < 1e-2 && (b.max.x - 0.5).abs() < 1e-2 && (b.min.y - 0.25).abs() < 1e-3 && (b.max.y - 0.25).abs() < 1e-3, "{b:?}");
    assert!(b.min.z.abs() < 1e-3 && (b.max.z - 1.0).abs() < 1e-3, "all the way through the cube: {b:?}");
    std::fs::remove_dir_all(dir).ok();
}

#[test]
fn slices_of_a_surface_are_lines_and_slices_of_those_are_points() {
    // A square in the XY plane.
    let pos = [Vec3::new(0.0, 0.0, 0.0), Vec3::new(2.0, 0.0, 0.0), Vec3::new(2.0, 2.0, 0.0), Vec3::new(0.0, 2.0, 0.0)];
    let idx = [0, 1, 2, 0, 2, 3];
    let x1 = [1.0, 0.0, 0.0, -1.0];
    let y1 = [0.0, 1.0, 0.0, -1.0];
    let one = slice_output(None, (&pos, &idx), &[vec![x1]], &[]);
    assert!(!one.lines.is_empty() && one.points.is_empty() && one.section.is_none());
    let two = slice_output(None, (&pos, &idx), &[vec![x1, y1]], &[]);
    assert!(two.lines.is_empty());
    assert_eq!(two.points.first().map(|p| (p.x, p.y)), Some((1.0, 1.0)));
    // Independent slices side by side keep their own results.
    let both = slice_output(None, (&pos, &idx), &[vec![x1], vec![y1]], &[]);
    assert!(both.lines.len() >= 2);
}

#[test]
fn a_size_modifier_measures_the_data_and_gives_cells_their_sizes_as_data() {
    let Some((dev, q)) = gpu() else { return };
    let dir = std::env::temp_dir().join(format!("kf-size-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("two.vtk");
    // A unit cube next to a box that is two long: 1 and 2 in volume, 3 together.
    let mut vtk = String::from("# vtk DataFile Version 3.0\ntwo\nASCII\nDATASET UNSTRUCTURED_GRID\nPOINTS 12 float\n");
    for x in [0, 1, 3] {
        for (y, z) in [(0, 0), (1, 0), (1, 1), (0, 1)] {
            vtk += &format!("{x} {y} {z}\n");
        }
    }
    vtk += "CELLS 2 18\n8 0 1 2 3 4 5 6 7\n8 4 5 6 7 8 9 10 11\nCELL_TYPES 2\n12\n12\n";
    std::fs::write(&path, vtk).unwrap();
    let ctx = egui::Context::default();
    let mut s = Session::new(&dev, &q);
    s.open(&ctx, vec![path]);
    pump(&mut s, &ctx, &dev, &q, 0.0, |s| s.datasets[0].object.is_some());
    let ds = s.datasets[0].id;
    assert!(s.datasets[0].size_report().is_none() && s.datasets[0].size_attr_names().is_empty(), "nothing is measured until asked for");
    let size = s.add_modifier(ds, None, NewModifier::Size).unwrap();
    s.update(&ctx, &dev, &q, 0.0);
    let r = s.datasets[0].size_report().expect("measured");
    assert_eq!((r.kind, r.count), (kf_core::SizeKind::Cells, 2));
    assert!((r.volume.unwrap() - 3.0).abs() < 1e-4, "{r:?}");
    assert!((r.area - 14.0).abs() < 1e-3, "the outside of a box of 3 x 1 x 1: {}", r.area);
    let v = r.cell_volume.unwrap();
    assert!((v.min - 1.0).abs() < 1e-5 && (v.max - 2.0).abs() < 1e-5 && (v.mean - 1.5).abs() < 1e-5);
    assert!((r.shortest_edge.unwrap() - 1.0).abs() < 1e-5 && (r.longest_edge.unwrap() - 2.0).abs() < 1e-5);
    assert_eq!(s.datasets[0].size_attr_names(), vec!["cell volume", "cell min edge", "cell max edge"]);
    assert!(s.datasets[0].attribute_ranges().iter().any(|(n, r)| n == "cell volume" && *r == (1.0, 2.0)), "they can be chosen for a threshold");
    let counts = s.datasets[0].histogram("cell volume", [1.0, 2.0], false, false).expect("and have a histogram there");
    assert_eq!((counts.iter().sum::<u32>(), counts[0], counts[counts.len() - 1]), (2, 1, 1));
    let h = s.threshold_histogram(&dev, &q, ds, "cell volume", [0.0, 2.0], true).unwrap();
    assert_eq!((h.log, h.axis, h.below, h.counts.iter().sum::<u32>()), (true, [1.0, 2.0], 0, 2), "a log axis starts at the smallest value");
    // Colouring by the size of the cells: the surface made from the cells shows it, with its range.
    s.datasets[0].color_by = ColorBy::Attribute("cell volume".into());
    s.update(&ctx, &dev, &q, 0.0);
    s.update(&ctx, &dev, &q, 0.0);
    let shell = s.shown_object(ds).unwrap();
    assert_ne!(Some(shell), s.datasets[0].object, "the surface of the cells is shown");
    let o = s.renderer.object(shell).unwrap();
    assert_eq!(o.style.color_mode, ColorMode::Scalar);
    assert_eq!(o.style.scalar_range, [1.0, 2.0]);
    // Only the big cell passes a threshold on its volume.
    let thr = s.add_modifier(ds, None, NewModifier::Threshold).unwrap();
    for m in s.modifiers_of_mut(ds.into()).unwrap() {
        if m.id == thr
            && let ModifierKind::Threshold(t) = &mut m.kind
        {
            t.attribute = Some("cell volume".into());
            t.lo = 1.5;
            t.hi = 2.5;
        }
    }
    s.update(&ctx, &dev, &q, 0.0);
    let b = s.renderer.object(s.shown_object(ds).unwrap()).unwrap().bounds;
    assert_eq!((b.min.x, b.max.x), (1.0, 3.0), "{b:?}");
    // A transform shows the sizes as they are seen: twice as big is eight times the volume.
    let tr = s.add_modifier(ds, None, NewModifier::Transform).unwrap();
    s.edit_transform(ds, tr, |t| t.scale = Vec3::splat(2.0));
    s.update(&ctx, &dev, &q, 0.0);
    let r = s.datasets[0].size_report().unwrap();
    assert!((r.volume.unwrap() - 24.0).abs() < 1e-3 && (r.area - 56.0).abs() < 1e-2 && (r.extent.x - 6.0).abs() < 1e-4, "{r:?}");
    assert_eq!(s.datasets[0].attribute_ranges().iter().find(|(n, _)| n == "cell volume").map(|a| a.1), Some((8.0, 16.0)), "the cells too");
    // One axis alone: the volume follows the product, the area what the faces become.
    s.edit_transform(ds, tr, |t| {
        t.uniform = false;
        t.scale = Vec3::new(1.0, 2.0, 3.0);
    });
    s.update(&ctx, &dev, &q, 0.0);
    s.update(&ctx, &dev, &q, 0.0);
    let r = s.datasets[0].size_report().unwrap();
    assert!((r.volume.unwrap() - 18.0).abs() < 1e-3, "3 x 1 x 1 scaled by 1, 2 and 3: {r:?}");
    assert!((r.area - 2.0 * (3.0 * 2.0 + 3.0 * 3.0 + 2.0 * 3.0)).abs() < 1e-2, "{}", r.area);
    assert!((r.extent.x - 3.0).abs() < 1e-4 && (r.extent.y - 2.0).abs() < 1e-4 && (r.extent.z - 3.0).abs() < 1e-4, "{r:?}");
    // Without the modifier the data goes back to what it was.
    for m in s.modifiers_of_mut(ds.into()).unwrap() {
        if m.id == size {
            m.enabled = false;
        }
    }
    s.update(&ctx, &dev, &q, 0.0);
    assert!(s.datasets[0].size_report().is_none() && s.datasets[0].size_attr_names().is_empty());
    assert_eq!(s.datasets[0].color_by, ColorBy::Solid, "colouring by what is gone");
    std::fs::remove_dir_all(dir).ok();
}

#[test]
fn a_slice_draws_the_line_where_its_plane_cuts_the_surface() {
    let Some((dev, q)) = gpu() else { return };
    let dir = std::env::temp_dir().join(format!("kf-slice-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("two.vtk");
    let mut vtk = String::from("# vtk DataFile Version 3.0\ntwo\nASCII\nDATASET UNSTRUCTURED_GRID\nPOINTS 12 float\n");
    for x in 0..3 {
        for (y, z) in [(0, 0), (1, 0), (1, 1), (0, 1)] {
            vtk += &format!("{x} {y} {z}\n");
        }
    }
    vtk += "CELLS 2 18\n8 0 1 2 3 4 5 6 7\n8 4 5 6 7 8 9 10 11\nCELL_TYPES 2\n12\n12\n";
    std::fs::write(&path, vtk).unwrap();
    let ctx = egui::Context::default();
    let mut s = Session::new(&dev, &q);
    s.open(&ctx, vec![path]);
    pump(&mut s, &ctx, &dev, &q, 0.0, |s| s.datasets[0].object.is_some());
    let ds = s.datasets[0].id;
    s.add_modifier(ds, None, NewModifier::Slice).unwrap();
    let clip = s.add_clip_plane(ds).unwrap();
    // The slice is moved to x; the clip plane is only there to be switched on (crinkle) or off.
    let set = |s: &mut Session, x: f32, outline: bool, crinkle: bool| {
        for m in s.modifiers_of_mut(ds.into()).unwrap() {
            match &mut m.kind {
                ModifierKind::Slice(c) => {
                    c.origin = Vec3::new(x, 0.5, 0.5);
                    c.normal = Vec3::X;
                    m.enabled = outline;
                }
                ModifierKind::ClipPlane(c) if m.id == clip => {
                    c.origin = Vec3::new(x, 0.5, 0.5);
                    c.normal = Vec3::X;
                    c.crinkle = crinkle;
                    m.enabled = crinkle;
                }
                _ => {}
            }
        }
    };
    let line = |s: &Session| s.datasets[0].slice.as_ref().and_then(|c| c.object).map(|o| s.renderer.object(o).unwrap().bounds);
    set(&mut s, 0.5, false, false);
    s.update(&ctx, &dev, &q, 0.0);
    assert!(line(&s).is_none(), "no line unless asked for");
    // The plane x = 0.5 cuts the first cube: a square ring around it.
    set(&mut s, 0.5, true, false);
    s.update(&ctx, &dev, &q, 0.0);
    let b = line(&s).expect("a line where the plane cuts the surface");
    assert_eq!((b.min.x, b.max.x, b.min.y, b.max.y, b.min.z, b.max.z), (0.5, 0.5, 0.0, 1.0, 0.0, 1.0));
    // Only what lies in the plane is shown: the line and the cut face, not the cubes themselves.
    let parent = s.datasets[0].object.unwrap();
    assert!(!s.renderer.object(parent).unwrap().is_visible(), "the rest of the dataset steps aside");
    let face = s.datasets[0].slice_cap.as_ref().and_then(|c| c.object).expect("the cut face of a volume mesh");
    assert!(s.renderer.object(face).unwrap().is_visible());
    let fb = s.renderer.object(face).unwrap().bounds;
    assert!((fb.min.x - 0.5).abs() < 1e-3 && (fb.max.x - 0.5).abs() < 1e-3, "{fb:?}");
    let slice_id = s.datasets[0].modifiers.iter().find(|m| matches!(m.kind, ModifierKind::Slice(_))).unwrap().id;
    assert!(s.clip_widget(ds, slice_id).is_some(), "the plane stays in the viewport");
    // Moving the plane moves the line.
    set(&mut s, 1.5, true, false);
    s.update(&ctx, &dev, &q, 0.0);
    assert_eq!(line(&s).unwrap().min.x, 1.5);
    // The same for a crinkle clip, which cuts the stepped surface of the kept cells.
    set(&mut s, 1.5, true, true);
    s.update(&ctx, &dev, &q, 0.0);
    assert!(s.datasets[0].shell.is_some());
    // Switched off: the line goes and the dataset is back.
    set(&mut s, 1.5, false, false);
    s.update(&ctx, &dev, &q, 0.0);
    assert!(line(&s).is_none() && s.datasets[0].slice_cap.is_none());
    assert!(s.renderer.object(s.datasets[0].object.unwrap()).unwrap().is_visible());
    std::fs::remove_dir_all(dir).ok();
}

#[test]
fn a_clip_plane_through_a_volume_mesh_shows_the_cut_face() {
    let Some((dev, q)) = gpu() else { return };
    let dir = std::env::temp_dir().join(format!("kf-cap-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("cube.vtk");
    let pts = [[0, 0, 0], [1, 0, 0], [1, 1, 0], [0, 1, 0], [0, 0, 1], [1, 0, 1], [1, 1, 1], [0, 1, 1]];
    let mut vtk = String::from("# vtk DataFile Version 3.0\ncube\nASCII\nDATASET UNSTRUCTURED_GRID\nPOINTS 8 float\n");
    for p in pts {
        vtk += &format!("{} {} {}\n", p[0], p[1], p[2]);
    }
    vtk += "CELLS 1 9\n8 0 1 2 3 4 5 6 7\nCELL_TYPES 1\n12\nPOINT_DATA 8\nSCALARS height float 1\nLOOKUP_TABLE default\n0 0 0 0 1 1 1 1\n";
    std::fs::write(&path, vtk).unwrap();
    let ctx = egui::Context::default();
    let mut s = Session::new(&dev, &q);
    s.open(&ctx, vec![path]);
    pump(&mut s, &ctx, &dev, &q, 0.0, |s| s.datasets[0].object.is_some());
    let ds = s.datasets[0].id;
    let before = s.renderer.objects().len();
    s.update(&ctx, &dev, &q, 0.0);
    assert_eq!(s.renderer.objects().len(), before, "nothing is cut without a clip plane");
    let clip = s.add_clip_plane(ds).unwrap();
    s.update(&ctx, &dev, &q, 0.0);
    let cap = s.datasets[0].cap.as_ref().and_then(|c| c.object).expect("the plane cuts through the cube");
    assert_eq!(s.renderer.objects().len(), before + 1);
    assert_eq!(s.dataset_of_object(cap), Some(ds), "clicking the cut face selects the dataset");
    // It is coloured like the dataset.
    s.datasets[0].color_by = ColorBy::Attribute("height".into());
    s.update(&ctx, &dev, &q, 0.0);
    s.update(&ctx, &dev, &q, 0.0);
    assert_eq!(s.renderer.object(cap).unwrap().style.color_mode, ColorMode::Scalar);
    assert_eq!(s.datasets[0].cap.as_ref().unwrap().scalar.as_deref(), Some("height"));
    // Switching the modifier off, or removing it, takes the face away.
    s.datasets[0].modifiers[0].enabled = false;
    s.update(&ctx, &dev, &q, 0.0);
    assert_eq!(s.renderer.objects().len(), before);
    s.datasets[0].modifiers[0].enabled = true;
    s.update(&ctx, &dev, &q, 0.0);
    assert_eq!(s.renderer.objects().len(), before + 1);
    s.remove_modifier(ds, clip);
    s.update(&ctx, &dev, &q, 0.0);
    assert_eq!(s.renderer.objects().len(), before);
    s.remove(ds);
    assert!(s.renderer.objects().is_empty());
    std::fs::remove_dir_all(dir).ok();
}

#[test]
fn a_threshold_on_a_mesh_without_attributes_filters_by_a_coordinate() {
    let Some((dev, q)) = gpu() else { return };
    let dir = std::env::temp_dir().join(format!("kf-coord-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let tri = dir.join("tri.stl");
    std::fs::write(&tri, "solid t\nfacet normal 0 0 1\nouter loop\nvertex 0 0 0\nvertex 4 0 0\nvertex 0 2 0\nendloop\nendfacet\nendsolid t\n").unwrap();
    let ctx = egui::Context::default();
    let mut s = Session::new(&dev, &q);
    s.open(&ctx, vec![tri]);
    pump(&mut s, &ctx, &dev, &q, 0.0, |s| s.datasets[0].object.is_some());
    let ds = s.datasets[0].id;
    assert!(s.datasets[0].attr_names.is_empty());
    let ranges = s.datasets[0].attribute_ranges();
    assert_eq!(ranges, vec![("x".to_string(), (0.0, 4.0)), ("y".to_string(), (0.0, 2.0)), ("z".to_string(), (0.0, 0.0))]);
    s.add_modifier(ds, None, NewModifier::Threshold).unwrap();
    let ModifierKind::Threshold(t) = &mut s.datasets[0].modifiers[0].kind else { panic!() };
    assert_eq!(t.attribute.as_deref(), Some("x"), "the first one is chosen");
    (t.lo, t.hi) = (0.0, 1.0);
    s.update(&ctx, &dev, &q, 0.0);
    let o = s.renderer.object(s.datasets[0].object.unwrap()).unwrap();
    assert_eq!((o.active_filter.as_deref(), o.threshold), (Some("x"), Some([0.0, 1.0])));
    std::fs::remove_dir_all(dir).ok();
}

#[test]
fn a_clip_by_a_mesh_samples_that_mesh_and_follows_it() {
    let Some((dev, q)) = gpu() else { return };
    let dir = std::env::temp_dir().join(format!("kf-meshclip-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    // A cube from 0 to 2 as an ASCII STL, and a big sheet to cut.
    let mut cube = String::from("solid c\n");
    let corner = |i: u32| [(i & 1) as f32 * 2.0, (i >> 1 & 1) as f32 * 2.0, (i >> 2 & 1) as f32 * 2.0];
    for q in [[0u32, 1, 3, 2], [4, 6, 7, 5], [0, 2, 6, 4], [1, 5, 7, 3], [0, 4, 5, 1], [2, 3, 7, 6]] {
        for t in [[q[0], q[1], q[2]], [q[0], q[2], q[3]]] {
            cube += "facet normal 0 0 1\nouter loop\n";
            for v in t {
                let c = corner(v);
                cube += &format!("vertex {} {} {}\n", c[0], c[1], c[2]);
            }
            cube += "endloop\nendfacet\n";
        }
    }
    cube += "endsolid c\n";
    std::fs::write(dir.join("cube.stl"), cube).unwrap();
    std::fs::write(dir.join("sheet.stl"), "solid s\nfacet normal 0 0 1\nouter loop\nvertex -5 -5 1\nvertex 5 -5 1\nvertex 5 5 1\nendloop\nendfacet\nfacet normal 0 0 1\nouter loop\nvertex -5 -5 1\nvertex 5 5 1\nvertex -5 5 1\nendloop\nendfacet\nendsolid s\n").unwrap();
    let ctx = egui::Context::default();
    let mut s = Session::new(&dev, &q);
    s.open(&ctx, vec![dir.join("cube.stl"), dir.join("sheet.stl")]);
    pump(&mut s, &ctx, &dev, &q, 0.0, |s| s.datasets.len() == 2 && s.datasets.iter().all(|d| d.object.is_some()));
    let find = |s: &Session, name: &str| s.datasets.iter().position(|d| d.frames[0].path.ends_with(name)).unwrap();
    let (ci, si) = (find(&s, "cube.stl"), find(&s, "sheet.stl"));
    let (cube_id, sheet_id) = (s.datasets[ci].id, s.datasets[si].id);
    let sheet_obj = s.datasets[si].object.unwrap();
    let clip = s.add_modifier(sheet_id, None, NewModifier::ClipPlane).unwrap();
    let set = |s: &mut Session, shape: ClipShape, invert: bool| {
        let m = s.datasets[si].modifiers.iter_mut().find(|m| m.id == clip).unwrap();
        let ModifierKind::ClipPlane(c) = &mut m.kind else { panic!() };
        c.shape = shape;
        c.invert = invert;
    };
    set(&mut s, ClipShape::Mesh { dataset: Some(cube_id), file: None }, false);
    s.update(&ctx, &dev, &q, 0.0);
    let v = s.renderer.object(sheet_obj).unwrap().clip_volume.expect("the sheet is cut by the cube");
    assert!(v.keep_inside && v.slot == 0);
    // The sheet's z = 1 plane lies inside the cube's box over x, y in 0..2 and is a quarter of the grid box there.
    let inside = v.from_world.transform_point3(Vec3::new(1.0, 1.0, 1.0));
    assert!(inside.cmpge(Vec3::ZERO).all() && inside.cmple(Vec3::ONE).all());
    assert!(s.renderer.object(s.datasets[ci].object.unwrap()).unwrap().clip_volume.is_none(), "the cube itself is not cut");
    // Flip, and a mesh that is not there (or the dataset itself): no clip volume.
    set(&mut s, ClipShape::Mesh { dataset: Some(cube_id), file: None }, true);
    s.update(&ctx, &dev, &q, 0.0);
    assert!(!s.renderer.object(sheet_obj).unwrap().clip_volume.unwrap().keep_inside);
    set(&mut s, ClipShape::Mesh { dataset: Some(sheet_id), file: None }, false);
    s.update(&ctx, &dev, &q, 0.0);
    assert!(s.renderer.object(sheet_obj).unwrap().clip_volume.is_none(), "a dataset cannot cut itself");
    // Named by its file (as after a restored session) it is found again.
    set(&mut s, ClipShape::Mesh { dataset: None, file: Some(dir.join("cube.stl")) }, false);
    s.update(&ctx, &dev, &q, 0.0);
    assert!(s.renderer.object(sheet_obj).unwrap().clip_volume.is_some());
    // Moving the cube re-samples it: the grid's key changes with the transform.
    let key = s.clip_grids[0].unwrap().key;
    let t = s.add_modifier(cube_id, None, NewModifier::Transform).unwrap();
    let ModifierKind::Transform(tr) = &mut s.datasets[ci].modifiers.iter_mut().find(|m| m.id == t).unwrap().kind else { panic!() };
    tr.translate = Vec3::new(10.0, 0.0, 0.0);
    s.update(&ctx, &dev, &q, 0.0);
    assert_ne!(s.clip_grids[0].unwrap().key, key);
    // Without the source dataset the clip does nothing.
    s.remove(cube_id);
    s.update(&ctx, &dev, &q, 0.0);
    let si = s.datasets.iter().position(|d| d.id == sheet_id).unwrap();
    assert!(s.renderer.object(s.datasets[si].object.unwrap()).unwrap().clip_volume.is_none());
    std::fs::remove_dir_all(dir).ok();
}
