//! Picking particles, cells and triangles.
use super::*;

#[test]
fn a_click_on_a_volume_mesh_tells_about_the_cell_that_is_seen() {
    let Some((dev, q)) = gpu() else { return };
    let dir = std::env::temp_dir().join(format!("kf-cell-probe-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("two.vtk");
    // Two unit cubes along x, with the x of every point and a value per cell.
    let mut vtk = String::from("# vtk DataFile Version 3.0\ntwo\nASCII\nDATASET UNSTRUCTURED_GRID\nPOINTS 12 float\n");
    for x in 0..3 {
        for (y, z) in [(0, 0), (1, 0), (1, 1), (0, 1)] {
            vtk += &format!("{x} {y} {z}\n");
        }
    }
    vtk += "CELLS 2 18\n8 0 1 2 3 4 5 6 7\n8 4 5 6 7 8 9 10 11\nCELL_TYPES 2\n12\n12\nPOINT_DATA 12\nSCALARS along float\nLOOKUP_TABLE default\n";
    for x in 0..3 {
        for _ in 0..4 {
            vtk += &format!("{x}\n");
        }
    }
    vtk += "CELL_DATA 2\nSCALARS stress float\nLOOKUP_TABLE default\n10\n20\n";
    std::fs::write(&path, vtk).unwrap();
    let ctx = egui::Context::default();
    let mut s = Session::new(&dev, &q);
    s.open(&ctx, vec![path]);
    pump(&mut s, &ctx, &dev, &q, 0.0, |s| s.datasets[0].object.is_some());
    s.update(&ctx, &dev, &q, 0.0);
    let ds = s.datasets[0].id;
    // Looking straight down on the cubes, with z toward the eye.
    let mut camera = kf_render::Camera { distance: 10.0, target: Vec3::new(1.0, 0.5, 0.5), ..Default::default() };
    camera.view_axis(Vec3::Z);
    let pixel = |p: Vec3| {
        let n = camera.project(p, 1.0).unwrap();
        [(n.x + 1.0) * 200.0, (1.0 - n.y) * 200.0]
    };
    let click = |s: &mut Session, p: Vec3| {
        s.update(&ctx, &dev, &q, 0.0);
        let hit = s.probe_at(&dev, &q, ds, &camera, [400, 400], pixel(p), 6.0);
        hit.then(|| s.probe_info(&dev, &q).unwrap())
    };
    let info = click(&mut s, Vec3::new(1.8, 0.2, 1.0)).expect("the second cube");
    let cell = info.cell.as_ref().unwrap();
    assert_eq!((info.index, cell.kind, cell.corners, cell.edges.len()), (1, "hexahedron", 8, 12));
    assert_eq!(cell.data, [("stress".to_string(), 20.0)]);
    assert_eq!(cell.mean.iter().find(|a| a.0 == "along").unwrap().1, 1.5);
    assert_eq!(cell.center, Vec3::new(1.5, 0.5, 0.5));
    // The nearest corner to the click is at x = 2, on top.
    let v = info.values.as_ref().unwrap();
    assert_eq!(v.position, Vec3::new(2.0, 0.0, 1.0));
    assert_eq!(v.attributes.iter().find(|a| a.0 == "along").unwrap().1, 2.0);
    assert!(!s.probes_particle(ds));
    // The view to go to is centred on the cell, with room around it.
    let b = s.probe_focus(&dev, &q).unwrap();
    assert!((b.center() - Vec3::new(1.5, 0.5, 0.5)).length() < 1e-5, "{b:?}");
    assert!((b.radius() - 3.0 * 3f32.sqrt() * 0.5).abs() < 1e-5, "{b:?}");
    assert_eq!(click(&mut s, Vec3::new(0.3, 0.5, 1.0)).unwrap().index, 0);
    assert!(click(&mut s, Vec3::new(3.5, 0.5, 1.0)).is_none() && s.probe.is_none(), "beside the mesh");
    // Cut away above z = 0.5: the click goes through to the cut face.
    let clip = s.add_clip_plane(ds).unwrap();
    let m = s.modifiers_of_mut(ds.into()).unwrap().iter_mut().find(|m| m.id == clip).unwrap();
    let ModifierKind::ClipPlane(c) = &mut m.kind else { panic!() };
    (c.origin, c.normal) = (Vec3::new(1.0, 0.5, 0.7), -Vec3::Z);
    let info = click(&mut s, Vec3::new(1.8, 0.2, 0.7)).unwrap();
    assert_eq!((info.index, info.values.unwrap().position.z), (1, 0.0), "the nearer corner above is cut away");
    s.remove_modifier(ds, clip);
    // A threshold that hides the first cube: nothing to click there.
    let threshold = s.add_modifier(ds, None, NewModifier::Threshold).unwrap();
    let m = s.modifiers_of_mut(ds.into()).unwrap().iter_mut().find(|m| m.id == threshold).unwrap();
    let ModifierKind::Threshold(t) = &mut m.kind else { panic!() };
    (t.attribute, t.lo, t.hi) = (Some("stress".into()), 15.0, 25.0);
    assert!(click(&mut s, Vec3::new(0.3, 0.5, 1.0)).is_none());
    assert_eq!(click(&mut s, Vec3::new(1.7, 0.5, 1.0)).unwrap().index, 1);
    s.remove_modifier(ds, threshold);
    // A slice leaves only its face: the cell there.
    let slice = s.add_modifier(ds, None, NewModifier::Slice).unwrap();
    let m = s.modifiers_of_mut(ds.into()).unwrap().iter_mut().find(|m| m.id == slice).unwrap();
    let ModifierKind::Slice(c) = &mut m.kind else { panic!() };
    (c.origin, c.normal) = (Vec3::new(1.0, 0.5, 0.25), Vec3::Z);
    assert_eq!(click(&mut s, Vec3::new(1.6, 0.4, 0.25)).unwrap().index, 1);
    std::fs::remove_dir_all(dir).ok();
}

#[test]
fn a_click_on_a_surface_tells_about_the_triangle_and_a_threshold_on_a_coordinate_has_a_histogram() {
    let Some((dev, q)) = gpu() else { return };
    let dir = std::env::temp_dir().join(format!("kf-triangle-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    // A square in the z = 0 plane made of two triangles, with a value per corner.
    let path = dir.join("square.ply");
    std::fs::write(&path, "ply\nformat ascii 1.0\nelement vertex 4\nproperty float x\nproperty float y\nproperty float z\nproperty float heat\nelement face 2\nproperty list uchar int vertex_indices\nend_header\n0 0 0 1\n2 0 0 2\n2 2 0 3\n0 2 0 4\n3 0 1 2\n3 0 2 3\n").unwrap();
    let ctx = egui::Context::default();
    let mut s = Session::new(&dev, &q);
    let ds = s.open(&ctx, vec![path]).unwrap();
    pump(&mut s, &ctx, &dev, &q, 0.0, |s| s.datasets[0].object.is_some());
    s.update(&ctx, &dev, &q, 0.0);
    let mut camera = kf_render::Camera { distance: 10.0, target: Vec3::new(1.0, 1.0, 0.0), ..Default::default() };
    camera.view_axis(Vec3::Z);
    let pixel = |p: Vec3| {
        let n = camera.project(p, 1.0).unwrap();
        [(n.x + 1.0) * 200.0, (1.0 - n.y) * 200.0]
    };
    assert!(s.probe_at(&dev, &q, ds, &camera, [400, 400], pixel(Vec3::new(1.8, 0.3, 0.0)), 6.0));
    let info = s.probe_info(&dev, &q).unwrap();
    let c = info.cell.as_ref().unwrap();
    assert_eq!((info.index, c.kind, c.point, c.edges.len(), c.remeshed), (0, "triangle", 1, 3, false));
    assert_eq!(c.data[0], ("area".to_string(), 2.0));
    assert_eq!(c.data[5], ("normal z".to_string(), 1.0));
    assert_eq!(c.mean, [("heat".to_string(), 2.0)]);
    assert_eq!(info.values.unwrap().position, Vec3::new(2.0, 0.0, 0.0));
    assert!(!s.probes_particle(ds));
    assert!(s.probe_focus(&dev, &q).is_some());
    assert!(s.probe_at(&dev, &q, ds, &camera, [400, 400], pixel(Vec3::new(0.3, 1.8, 0.0)), 6.0));
    assert_eq!(s.probe_info(&dev, &q).unwrap().index, 1);
    assert!(!s.probe_at(&dev, &q, ds, &camera, [400, 400], pixel(Vec3::new(3.0, 1.0, 0.0)), 6.0), "beside it");

    // A threshold on a coordinate: a histogram of where the vertices are, and clicks go by it.
    let threshold = s.add_modifier(ds, None, NewModifier::Threshold).unwrap();
    let m = s.modifiers_of_mut(ds.into()).unwrap().iter_mut().find(|m| m.id == threshold).unwrap();
    m.kind = ModifierKind::Threshold(Threshold { attribute: Some("x".into()), lo: 0.0, hi: 1.0, log: false, invert: false });
    s.update(&ctx, &dev, &q, 0.0);
    let h = s.threshold_histogram(&dev, &q, ds, "x", [0.0, 2.0], false).unwrap();
    assert_eq!((h.counts.iter().sum::<u32>(), h.counts[0], h.counts[h.counts.len() - 1]), (4, 2, 2));
    let h = s.threshold_histogram(&dev, &q, ds, "y", [0.0, 2.0], true).unwrap();
    assert_eq!((h.log, h.axis, h.below), (true, [2.0, 2.0], 2));
    assert!(s.probe_at(&dev, &q, ds, &camera, [400, 400], pixel(Vec3::new(0.3, 0.2, 0.0)), 6.0));
    assert!(!s.probe_at(&dev, &q, ds, &camera, [400, 400], pixel(Vec3::new(1.7, 0.2, 0.0)), 6.0), "cut off by the threshold");
    std::fs::remove_dir_all(dir).ok();
}

#[test]
fn a_probed_particle_is_followed_by_its_id_and_cut_away_ones_cannot_be_picked() {
    let Some((dev, q)) = gpu() else { return };
    let dir = std::env::temp_dir().join(format!("kf-probe-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    // Two particles that move in x and swap places in the file in the second frame.
    let ply = |rows: &str| {
        format!(
            "ply\nformat ascii 1.0\nelement vertex 2\nproperty float x\nproperty float y\nproperty float z\nproperty float pressure\nproperty uint id\nend_header\n{rows}"
        )
    };
    std::fs::write(dir.join("f_0000.ply"), ply("0 0 0 10 41\n3 0 0 20 42\n")).unwrap();
    std::fs::write(dir.join("f_0001.ply"), ply("4 0 0 25 42\n1 0 0 15 41\n")).unwrap();
    let ctx = egui::Context::default();
    let mut s = Session::new(&dev, &q);
    s.open(&ctx, vec![dir.join("f_0000.ply")]);
    pump(&mut s, &ctx, &dev, &q, 0.0, |s| s.datasets[0].object.is_some() && s.datasets[0].cache.len() == 2);
    let ds = s.datasets[0].id;
    let camera = kf_render::Camera { target: Vec3::new(1.5, 0.0, 0.0), distance: 12.0, ..kf_render::Camera::default() };
    let pixel = |p: Vec3| {
        let n = camera.project(p, 1.0).unwrap();
        [(n.x + 1.0) * 200.0, (1.0 - n.y) * 200.0]
    };
    assert!(s.probe_at(&dev, &q, ds, &camera, [400, 400], pixel(Vec3::new(3.0, 0.0, 0.0)), 6.0));
    let info = s.probe_info(&dev, &q).unwrap();
    assert_eq!((info.index, info.id), (1, Some(42.0)));
    let v = info.values.unwrap();
    assert_eq!(v.position, Vec3::new(3.0, 0.0, 0.0));
    assert!(v.attributes.contains(&("pressure".to_string(), 20.0)));
    s.timeline.cur = 1;
    pump(&mut s, &ctx, &dev, &q, 0.0, |s| s.datasets[0].shown == Some(1));
    let info = s.probe_info(&dev, &q).unwrap();
    assert_eq!(info.index, 0, "found by its id where the file now has it");
    assert_eq!(info.values.unwrap().position, Vec3::new(4.0, 0.0, 0.0));
    // The view to go to is centred on it and reaches its neighbour (the other particle, 3 away).
    let b = s.probe_focus(&dev, &q).unwrap();
    assert!((b.center() - Vec3::new(4.0, 0.0, 0.0)).length() < 1e-5 && (b.radius() - 3.0).abs() < 1e-5, "{b:?}");
    // A threshold that leaves it out: a click there finds nothing.
    let thr = s.add_modifier(ds, None, NewModifier::Threshold).unwrap();
    s.modifiers_of_mut(ds.into()).unwrap().iter_mut().find(|m| m.id == thr).unwrap().kind =
        ModifierKind::Threshold(Threshold { attribute: Some("pressure".into()), lo: 0.0, hi: 18.0, log: false, invert: false });
    s.update(&ctx, &dev, &q, 0.0);
    assert!(!s.probe_at(&dev, &q, ds, &camera, [400, 400], pixel(Vec3::new(4.0, 0.0, 0.0)), 6.0));
    assert!(s.probe.is_none() && s.probe_focus(&dev, &q).is_none(), "nothing picked, nowhere to go");
    assert!(s.probe_at(&dev, &q, ds, &camera, [400, 400], pixel(Vec3::new(1.0, 0.0, 0.0)), 6.0));
    s.remove(ds);
    assert!(s.probe.is_none());
    std::fs::remove_dir_all(dir).ok();
}
