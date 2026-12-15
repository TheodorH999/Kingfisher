//! Glyphs and displacement.
use super::*;

#[test]
fn glyphs_follow_their_settings_and_vector_attributes_get_a_magnitude_to_colour_by() {
    let Some((dev, q)) = gpu() else { return };
    let dir = std::env::temp_dir().join(format!("kf-glyph-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("flow.ply");
    let mut ply = String::from(
        "ply\nformat ascii 1.0\nelement vertex 4\nproperty float x\nproperty float y\nproperty float z\nproperty float vx\nproperty float vy\nproperty float vz\nend_header\n",
    );
    for i in 0..4 {
        ply += &format!("{i} 0 0 {} 0 0\n", i + 1);
    }
    std::fs::write(&path, ply).unwrap();
    let ctx = egui::Context::default();
    let mut s = Session::new(&dev, &q);
    s.open(&ctx, vec![path]);
    pump(&mut s, &ctx, &dev, &q, 0.0, |s| s.datasets[0].object.is_some());
    let obj = s.datasets[0].object.unwrap();
    assert!(s.datasets[0].attr_names.contains(&"v magnitude".to_string()), "{:?}", s.datasets[0].attr_names);
    assert!(!s.renderer.has_glyphs(obj));
    let ds = s.datasets[0].id;
    let m = s.add_modifier(ds, None, NewModifier::Glyphs).unwrap();
    let ModifierKind::Glyphs(g) = &s.datasets[0].modifiers[0].kind else { panic!() };
    assert_eq!(g.vector.as_deref(), Some("v"), "the first vector is picked for a new glyphs modifier");
    s.update(&ctx, &dev, &q, 0.0);
    assert!(s.renderer.has_glyphs(obj), "arrows appear with the modifier");
    // Switching the modifier off removes them again, and on brings them back.
    s.datasets[0].modifiers[0].enabled = false;
    s.update(&ctx, &dev, &q, 0.0);
    assert!(!s.renderer.has_glyphs(obj));
    s.datasets[0].modifiers[0].enabled = true;
    s.update(&ctx, &dev, &q, 0.0);
    assert!(s.renderer.has_glyphs(obj));
    // A vector that does not exist draws nothing.
    if let ModifierKind::Glyphs(g) = &mut s.datasets[0].modifiers[0].kind {
        g.vector = Some("nope".into());
    }
    s.update(&ctx, &dev, &q, 0.0);
    assert!(!s.renderer.has_glyphs(obj));
    // Removing the modifier removes the arrows for good.
    if let ModifierKind::Glyphs(g) = &mut s.datasets[0].modifiers[0].kind {
        g.vector = Some("v".into());
    }
    s.update(&ctx, &dev, &q, 0.0);
    assert!(s.renderer.has_glyphs(obj));
    s.remove_modifier(ds, m);
    s.update(&ctx, &dev, &q, 0.0);
    assert!(!s.renderer.has_glyphs(obj));
    std::fs::remove_dir_all(dir).ok();
}

#[test]
fn arrows_on_a_volume_mesh_sit_on_what_is_drawn() {
    let Some((dev, q)) = gpu() else { return };
    let dir = std::env::temp_dir().join(format!("kf-volglyph-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("two.vtk");
    // Two unit cubes side by side along x, each with its own cell value, and a velocity along z.
    let mut vtk = String::from("# vtk DataFile Version 3.0\ntwo\nASCII\nDATASET UNSTRUCTURED_GRID\nPOINTS 12 float\n");
    for x in 0..3 {
        for (y, z) in [(0, 0), (1, 0), (1, 1), (0, 1)] {
            vtk += &format!("{x} {y} {z}\n");
        }
    }
    vtk += "CELLS 2 18\n8 0 1 2 3 4 5 6 7\n8 4 5 6 7 8 9 10 11\nCELL_TYPES 2\n12\n12\nPOINT_DATA 12\nVECTORS v float\n";
    for _ in 0..12 {
        vtk += "0 0 1\n";
    }
    vtk += "CELL_DATA 2\nSCALARS id int 1\nLOOKUP_TABLE default\n0 1\n";
    std::fs::write(&path, vtk).unwrap();
    let ctx = egui::Context::default();
    let mut s = Session::new(&dev, &q);
    s.open(&ctx, vec![path]);
    pump(&mut s, &ctx, &dev, &q, 0.0, |s| s.datasets[0].object.is_some());
    let (ds, own) = (s.datasets[0].id, s.datasets[0].object.unwrap());
    let glyphs = s.add_modifier(ds, None, NewModifier::Glyphs).unwrap();
    // The places of all arrows there are, and the objects that hold them.
    let arrows = |s: &mut Session| -> (Vec<u64>, Vec<Vec3>) {
        s.update(&ctx, &dev, &q, 0.0);
        let objects: Vec<u64> = s.datasets[0].glyph_key.as_ref().map_or_else(Vec::new, |k| k.5.iter().map(|t| t.0).collect());
        let at = objects.iter().filter_map(|o| s.renderer.read_glyphs(&dev, &q, *o)).flatten().map(|g| Vec3::from(g.pos)).collect();
        (objects, at)
    };
    let (objects, at) = arrows(&mut s);
    assert_eq!(objects, [own]);
    assert_eq!(at.len(), 12, "one arrow per point, though the cells have copies of the shared ones");
    // A clip through the second cube: arrows on the cut face too (the loaded ones are cut by the shader).
    let clip = s.add_clip_plane(ds).unwrap();
    let set = |s: &mut Session, crinkle: bool| {
        let m = s.modifiers_of_mut(ds.into()).unwrap().iter_mut().find(|m| m.id == clip).unwrap();
        let ModifierKind::ClipPlane(c) = &mut m.kind else { panic!() };
        (c.origin, c.normal, c.crinkle) = (Vec3::new(1.5, 0.5, 0.5), -Vec3::X, crinkle);
    };
    set(&mut s, false);
    let (objects, at) = arrows(&mut s);
    let cap = s.datasets[0].cap.as_ref().and_then(|c| c.object).expect("a cut face");
    assert_eq!(objects, [own, cap]);
    assert!(at.iter().filter(|p| (p.x - 1.5).abs() < 1e-3).count() >= 4, "{at:?}");
    // A crinkle clip draws another surface: the arrows move to it.
    set(&mut s, true);
    let (objects, at) = arrows(&mut s);
    let shell = s.shown_object(ds).unwrap();
    assert!(objects == [shell] && shell != own);
    assert_eq!(at.len(), 12, "both cells are kept whole");
    assert!(s.renderer.has_glyphs(shell) && !s.renderer.has_glyphs(own));
    // No more arrows than asked for, over all objects together.
    set(&mut s, false);
    let m = s.modifiers_of_mut(ds.into()).unwrap().iter_mut().find(|m| m.id == glyphs).unwrap();
    let ModifierKind::Glyphs(g) = &mut m.kind else { panic!() };
    g.max_count = 5;
    let (_, at) = arrows(&mut s);
    assert!(!at.is_empty() && at.len() <= 5, "{}", at.len());
    // A slice shows its cut face only, with arrows on it.
    s.remove_modifier(ds, clip);
    let slice = s.add_modifier(ds, None, NewModifier::Slice).unwrap();
    let m = s.modifiers_of_mut(ds.into()).unwrap().iter_mut().find(|m| m.id == slice).unwrap();
    let ModifierKind::Slice(c) = &mut m.kind else { panic!() };
    (c.origin, c.normal) = (Vec3::new(0.5, 0.5, 0.5), Vec3::X);
    let (objects, at) = arrows(&mut s);
    assert_eq!(objects, [s.datasets[0].slice_cap.as_ref().and_then(|c| c.object).unwrap()]);
    assert!(!at.is_empty() && at.iter().all(|p| (p.x - 0.5).abs() < 1e-3), "{at:?}");
    // With the mesh hidden only the arrows are drawn, and the dataset still counts as shown.
    let hide = |s: &mut Session, show: bool| {
        let m = s.modifiers_of_mut(ds.into()).unwrap().iter_mut().find(|m| m.id == glyphs).unwrap();
        let ModifierKind::Glyphs(g) = &mut m.kind else { panic!() };
        g.show_data = show;
    };
    let camera = kf_render::Camera { target: Vec3::new(0.5, 0.5, 0.5), distance: 4.0, ..kf_render::Camera::default() };
    let picture = |s: &Session| s.renderer.render_to_rgba(&dev, &q, &camera, [64, 64], false);
    let covered = |a: &[u8], b: &[u8]| a.chunks(4).zip(b.chunks(4)).filter(|(a, b)| a != b).count();
    arrows(&mut s);
    let with = picture(&s);
    hide(&mut s, false);
    arrows(&mut s);
    let face_object = s.renderer.object(objects[0]).unwrap();
    assert!(face_object.is_visible() && !face_object.draws_geometry() && s.renderer.has_glyphs(objects[0]));
    let without = picture(&s);
    assert!(covered(&with, &without) > 20, "the face is gone from the picture");
    s.renderer.clear_glyphs(objects[0]);
    assert!(covered(&without, &picture(&s)) > 0, "while the arrows were in it");
    s.datasets[0].glyph_key = None;
    // A clip beside the slice changes what is drawn; whatever that is stays hidden.
    s.remove_modifier(ds, slice);
    let clip = s.add_clip_plane(ds).unwrap();
    let (objects, _) = arrows(&mut s);
    assert!(objects.len() == 2 && objects.iter().all(|o| !s.renderer.object(*o).unwrap().draws_geometry()));
    // Switching the glyphs off brings the mesh back.
    s.modifiers_of_mut(ds.into()).unwrap().iter_mut().find(|m| m.id == glyphs).unwrap().enabled = false;
    s.update(&ctx, &dev, &q, 0.0);
    assert!(objects.iter().all(|o| s.renderer.object(*o).unwrap().draws_geometry()));
    s.modifiers_of_mut(ds.into()).unwrap().iter_mut().find(|m| m.id == glyphs).unwrap().enabled = true;
    hide(&mut s, true);
    s.remove_modifier(ds, clip);
    let slice = s.add_modifier(ds, None, NewModifier::Slice).unwrap();
    let m = s.modifiers_of_mut(ds.into()).unwrap().iter_mut().find(|m| m.id == slice).unwrap();
    let ModifierKind::Slice(c) = &mut m.kind else { panic!() };
    (c.origin, c.normal) = (Vec3::new(0.5, 0.5, 0.5), Vec3::X);
    let (objects, _) = arrows(&mut s);
    assert!(s.renderer.object(objects[0]).unwrap().draws_geometry());
    // Without the modifier no arrows are left anywhere.
    s.remove_modifier(ds, glyphs);
    let face = objects[0];
    assert!(arrows(&mut s).0.is_empty() && !s.renderer.has_glyphs(face) && !s.renderer.has_glyphs(own));
    std::fs::remove_dir_all(dir).ok();
}

#[test]
fn a_displaced_mesh_is_moved_for_everything_and_comes_back_as_it_was() {
    let Some((dev, q)) = gpu() else { return };
    let dir = std::env::temp_dir().join(format!("kf-displace-{}", std::process::id()));
    std::fs::create_dir_all(dir.join("seq")).unwrap();
    // Two unit cubes along x; every point moves up by a tenth of its x (times `k`).
    let cubes = |k: f32| {
        let mut vtk = String::from("# vtk DataFile Version 3.0\ntwo\nASCII\nDATASET UNSTRUCTURED_GRID\nPOINTS 12 float\n");
        for x in 0..3 {
            for (y, z) in [(0, 0), (1, 0), (1, 1), (0, 1)] {
                vtk += &format!("{x} {y} {z}\n");
            }
        }
        vtk += "CELLS 2 18\n8 0 1 2 3 4 5 6 7\n8 4 5 6 7 8 9 10 11\nCELL_TYPES 2\n12\n12\nPOINT_DATA 12\nVECTORS disp float\n";
        for x in 0..3 {
            for _ in 0..4 {
                vtk += &format!("0 0 {}\n", 0.1 * k * x as f32);
            }
        }
        vtk
    };
    std::fs::write(dir.join("two.vtk"), cubes(1.0)).unwrap();
    for i in 0..2 {
        std::fs::write(dir.join(format!("seq/s_{i}.vtk")), cubes((i + 1) as f32)).unwrap();
    }
    let ctx = egui::Context::default();
    let mut s = Session::new(&dev, &q);
    s.open(&ctx, vec![dir.join("two.vtk")]);
    pump(&mut s, &ctx, &dev, &q, 0.0, |s| s.datasets[0].object.is_some());
    s.update(&ctx, &dev, &q, 0.0);
    let (ds, obj) = (s.datasets[0].id, s.datasets[0].object.unwrap());
    let loaded = s.renderer.read_positions(&dev, &q, obj).unwrap();
    let normals = s.renderer.read_normals(&dev, &q, obj).unwrap();
    assert!(s.offers(ModOwner::Dataset(ds), NewModifier::Displace));
    let m = s.add_modifier(ds, None, NewModifier::Displace).unwrap();
    let factor = |s: &mut Session, f: f32| {
        let m = s.modifiers_of_mut(ds.into()).unwrap().iter_mut().find(|x| x.id == m).unwrap();
        let ModifierKind::Displace(x) = &mut m.kind else { panic!() };
        assert_eq!(x.vector.as_deref(), Some("disp"));
        x.factor = f;
    };
    factor(&mut s, 5.0);
    s.update(&ctx, &dev, &q, 0.0);
    let moved = s.renderer.read_positions(&dev, &q, obj).unwrap();
    assert!(moved.iter().zip(&loaded).all(|(a, b)| (*a - (*b + Vec3::Z * 0.5 * b.x)).length() < 1e-5), "{moved:?}");
    assert_eq!(s.renderer.object(obj).unwrap().bounds.max, Vec3::new(2.0, 1.0, 2.0));
    assert_eq!(s.datasets[0].bounds_union.max.z, 2.0);
    assert!(s.renderer.read_normals(&dev, &q, obj).unwrap() != normals, "the faces tilted");
    // The cells moved with it: a cut at x = 1.5 reaches from the moved bottom to the moved top.
    let clip = s.add_clip_plane(ds).unwrap();
    let mm = s.modifiers_of_mut(ds.into()).unwrap().iter_mut().find(|x| x.id == clip).unwrap();
    let ModifierKind::ClipPlane(c) = &mut mm.kind else { panic!() };
    (c.origin, c.normal) = (Vec3::new(1.5, 0.5, 0.5), -Vec3::X);
    s.update(&ctx, &dev, &q, 0.0);
    let cut = |s: &Session| s.renderer.object(s.datasets[0].cap.as_ref().and_then(|c| c.object).expect("a cut face")).unwrap().bounds;
    assert!((cut(&s).min.z - 0.75).abs() < 1e-3 && (cut(&s).max.z - 1.75).abs() < 1e-3, "{:?}", cut(&s));
    // Another factor starts from the points as loaded, and the cut follows.
    factor(&mut s, 10.0);
    s.update(&ctx, &dev, &q, 0.0);
    assert!((cut(&s).min.z - 1.5).abs() < 1e-3, "{:?}", cut(&s));
    // Off: exactly as loaded.
    s.modifiers_of_mut(ds.into()).unwrap().iter_mut().find(|x| x.id == m).unwrap().enabled = false;
    s.update(&ctx, &dev, &q, 0.0);
    assert_eq!(s.renderer.read_positions(&dev, &q, obj).unwrap(), loaded);
    assert_eq!(s.renderer.read_normals(&dev, &q, obj).unwrap(), normals);
    assert!((cut(&s).min.z - 0.0).abs() < 1e-3 && s.datasets[0].bounds_union.max.z == 1.0);
    // A sequence: every frame is moved by its own vectors, and so are the curves over time.
    let mut s = Session::new(&dev, &q);
    s.open(&ctx, vec![dir.join("seq")]);
    pump(&mut s, &ctx, &dev, &q, 0.0, |s| s.datasets[0].object.is_some());
    let (ds, obj) = (s.datasets[0].id, s.datasets[0].object.unwrap());
    let m = s.add_modifier(ds, None, NewModifier::Displace).unwrap();
    let top = |s: &Session| s.renderer.read_positions(&dev, &q, obj).unwrap().iter().map(|p| p.z).fold(0.0, f32::max);
    s.update(&ctx, &dev, &q, 0.0);
    assert!((top(&s) - 1.2).abs() < 1e-5, "{}", top(&s));
    s.timeline.cur = 1;
    pump(&mut s, &ctx, &dev, &q, 0.0, |s| s.datasets[0].shown == Some(1));
    s.update(&ctx, &dev, &q, 0.0);
    assert!((top(&s) - 1.4).abs() < 1e-5, "{}", top(&s));
    s.open_plot(ds, false);
    s.plot.as_mut().unwrap().column = "z".into();
    s.update(&ctx, &dev, &q, 0.0);
    s.calculate_plot(&ctx);
    pump(&mut s, &ctx, &dev, &q, 0.0, |s| s.plot.as_ref().and_then(|p| p.traces[0].series.as_ref()).is_some_and(|w| w.known() == 2));
    let z = s.plot.as_ref().unwrap().traces[0].series.as_ref().unwrap();
    let column = z.columns.iter().position(|c| c == "z").unwrap();
    let highest = z.line(column, plot::MAX);
    assert!((highest[0] - 1.2).abs() < 1e-5 && (highest[1] - 1.4).abs() < 1e-5, "{highest:?}");
    s.remove_modifier(ds, m);
    s.update(&ctx, &dev, &q, 0.0);
    assert!((top(&s) - 1.0).abs() < 1e-5);
    std::fs::remove_dir_all(dir).ok();
}

#[test]
fn glyph_instances_follow_the_settings_for_attribute_vectors_and_normals() {
    let positions = [Vec3::ZERO, Vec3::X, Vec3::Y, Vec3::Z];
    let (x, y, z) = ([3.0, 0.0, 0.0, 1.0], [4.0, 2.0, 0.0, 0.0], [0.0; 4]);
    let settings = Glyphs { vector: Some("v".into()), scale: 0.1, normalize: false, max_count: 100, show_data: true };
    let shade = |t: f32| [(t * 255.0) as u8, 0, 0];
    let comps = GlyphVectors::Components(&x, &y, &z);
    let a = glyph_instances(&positions, &comps, &settings, 10.0, None, None, &shade).unwrap();
    // The zero-length vector gets no arrow; the longest (5) is one unit long, the others shorter.
    assert_eq!(a.len(), 3);
    assert!((Vec3::from(a[0].dir).length() - 1.0).abs() < 1e-5 && (Vec3::from(a[0].dir) - Vec3::new(0.6, 0.8, 0.0)).length() < 1e-5);
    assert!((Vec3::from(a[1].dir).length() - 0.4).abs() < 1e-5, "2 of 5");
    assert_eq!((a[0].color[0], a[1].color[0]), (1.0, 102.0 / 255.0), "coloured by relative length");
    // The same length for all, and thinned to a maximum.
    let same = glyph_instances(&positions, &comps, &Glyphs { normalize: true, ..settings.clone() }, 10.0, None, None, &shade).unwrap();
    assert!(same.iter().all(|g| (Vec3::from(g.dir).length() - 1.0).abs() < 1e-5));
    let thinned = glyph_instances(&positions, &comps, &Glyphs { max_count: 2, ..settings.clone() }, 10.0, None, None, &shade).unwrap();
    assert_eq!(
        thinned.iter().map(|g| g.pos).collect::<Vec<_>>(),
        vec![positions[0].to_array(), positions[2].to_array()].into_iter().filter(|p| *p != positions[2].to_array()).collect::<Vec<_>>(),
        "every second one, and the zero vector is skipped"
    );
    // A given longest length (e.g. of the whole sequence) scales every arrow.
    let fixed = glyph_instances(&positions, &comps, &settings, 10.0, Some(10.0), None, &shade).unwrap();
    assert!((Vec3::from(fixed[0].dir).length() - 0.5).abs() < 1e-5);
    // Surface normals: unit arrows, shaded by how far up they point.
    let normals = [Vec3::Z, -Vec3::Z, Vec3::X, Vec3::ZERO];
    let n = glyph_instances(&positions, &GlyphVectors::Normals(&normals), &settings, 10.0, None, None, &shade).unwrap();
    assert_eq!(n.len(), 3);
    assert!(n.iter().all(|g| (Vec3::from(g.dir).length() - 1.0).abs() < 1e-5), "every normal has the same length");
    assert_eq!([n[0].color[0], n[1].color[0], n[2].color[0]], [1.0, 0.0, 127.0 / 255.0], "up is the top colour, down the bottom");
    assert_eq!(Vec3::from(n[2].dir), Vec3::X);
    // Each arrow carries the value a threshold judges it by.
    let values = [1.0, 2.0, 3.0, 4.0];
    let with = glyph_instances(&positions, &comps, &settings, 10.0, None, Some(&values), &shade).unwrap();
    assert_eq!(with.iter().map(|g| g.filt).collect::<Vec<_>>(), vec![1.0, 2.0, 4.0], "that of the point it sits at; the zero vector had no arrow");
    // Data that does not line up with the positions is refused.
    assert!(glyph_instances(&positions, &GlyphVectors::Normals(&normals[..2]), &settings, 10.0, None, None, &shade).is_none());
}

#[test]
fn meshes_can_show_their_surface_normals_as_glyphs_and_point_clouds_cannot() {
    let Some((dev, q)) = gpu() else { return };
    let dir = std::env::temp_dir().join(format!("kf-normals-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let tri = dir.join("tri.stl");
    // An ASCII STL: one triangle in the XY plane, normal +Z.
    std::fs::write(&tri, "solid t\nfacet normal 0 0 1\nouter loop\nvertex 0 0 0\nvertex 1 0 0\nvertex 0 1 0\nendloop\nendfacet\nendsolid t\n").unwrap();
    let pts = dir.join("pts.ply");
    std::fs::write(&pts, "ply\nformat ascii 1.0\nelement vertex 2\nproperty float x\nproperty float y\nproperty float z\nend_header\n0 0 0\n1 1 1\n").unwrap();
    let ctx = egui::Context::default();
    let mut s = Session::new(&dev, &q);
    s.open(&ctx, vec![tri, pts]);
    pump(&mut s, &ctx, &dev, &q, 0.0, |s| s.datasets.len() == 2 && s.datasets.iter().all(|d| d.object.is_some()));
    let mesh = s.datasets.iter().position(|d| !d.is_points()).unwrap();
    let cloud = 1 - mesh;
    let (mid, cid) = (s.datasets[mesh].id, s.datasets[cloud].id);
    assert!(s.datasets[mesh].attr_names.is_empty(), "the STL has no attributes at all");
    assert!(s.owner_has_mesh(ModOwner::Dataset(mid)) && !s.owner_has_mesh(ModOwner::Dataset(cid)));
    // A new glyphs modifier on a mesh without vector attributes shows the normals right away.
    let m = s.add_modifier(mid, None, NewModifier::Glyphs).unwrap();
    let ModifierKind::Glyphs(g) = &s.datasets[mesh].modifiers[0].kind else { panic!() };
    assert_eq!(g.vector.as_deref(), Some(SURFACE_NORMAL));
    s.update(&ctx, &dev, &q, 0.0);
    let (mobj, cobj) = (s.datasets[mesh].object.unwrap(), s.datasets[cloud].object.unwrap());
    assert!(s.renderer.has_glyphs(mobj), "an arrow on each vertex");
    // On a point cloud there is nothing to show: no vector attribute, no normals.
    s.add_modifier(cid, None, NewModifier::Glyphs).unwrap();
    let ModifierKind::Glyphs(g) = &mut s.datasets[cloud].modifiers[0].kind else { panic!() };
    assert_eq!(g.vector, None);
    g.vector = Some(SURFACE_NORMAL.into());
    s.update(&ctx, &dev, &q, 0.0);
    assert!(!s.renderer.has_glyphs(cobj));
    // A group with a mesh in it offers the normals too, for all its members.
    let grp = s.new_group();
    s.assign_group(mid, Some(grp));
    s.assign_group(cid, Some(grp));
    s.remove_modifier(mid, m);
    s.update(&ctx, &dev, &q, 0.0);
    assert!(!s.renderer.has_glyphs(mobj));
    s.add_modifier(ModOwner::Group(grp), None, NewModifier::Glyphs).unwrap();
    s.datasets[cloud].modifiers.clear();
    s.update(&ctx, &dev, &q, 0.0);
    assert!(s.renderer.has_glyphs(mobj) && !s.renderer.has_glyphs(cobj), "the mesh gets arrows, the cloud next to it none");
    std::fs::remove_dir_all(dir).ok();
}

#[test]
fn arrows_follow_a_threshold_by_carrying_the_value_it_judges_by() {
    let Some((dev, q)) = gpu() else { return };
    let dir = std::env::temp_dir().join(format!("kf-glyph-thr-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let f = dir.join("p.ply");
    std::fs::write(&f, "ply\nformat ascii 1.0\nelement vertex 3\nproperty float x\nproperty float y\nproperty float z\nproperty float vx\nproperty float vy\nproperty float vz\nproperty float speed\nend_header\n0 0 0 1 0 0 1\n1 0 0 1 0 0 5\n2 0 0 1 0 0 9\n").unwrap();
    let ctx = egui::Context::default();
    let mut s = Session::new(&dev, &q);
    s.open(&ctx, vec![f]);
    pump(&mut s, &ctx, &dev, &q, 0.0, |s| s.datasets[0].object.is_some());
    let ds = s.datasets[0].id;
    let g = s.add_modifier(ds, None, NewModifier::Glyphs).unwrap();
    let ModifierKind::Glyphs(gl) = &mut s.datasets[0].modifiers.iter_mut().find(|m| m.id == g).unwrap().kind else { panic!() };
    gl.vector = Some("v".into());
    s.update(&ctx, &dev, &q, 0.0);
    assert_eq!(s.datasets[0].glyph_key.as_ref().map(|k| k.5[0].1.clone()), Some(None), "without a threshold nothing is judged");
    // A threshold on speed: the arrows are made again, carrying the speeds.
    let t = s.add_modifier(ds, None, NewModifier::Threshold).unwrap();
    let ModifierKind::Threshold(th) = &mut s.datasets[0].modifiers.iter_mut().find(|m| m.id == t).unwrap().kind else { panic!() };
    *th = Threshold { attribute: Some("speed".into()), lo: 4.0, hi: 10.0, log: false, invert: false };
    s.update(&ctx, &dev, &q, 0.0);
    assert_eq!(s.datasets[0].glyph_key.as_ref().map(|k| k.5[0].1.clone()), Some(Some("speed".to_string())));
    let o = s.renderer.object(s.datasets[0].object.unwrap()).unwrap();
    assert_eq!(o.threshold, Some([4.0, 10.0]), "the range reaches the shader, which hides the arrow of the slow point");
    std::fs::remove_dir_all(dir).ok();
}

#[test]
fn arrows_of_a_sequence_carry_the_threshold_values_of_the_shown_frame() {
    let Some((dev, q)) = gpu() else { return };
    let dir = std::env::temp_dir().join(format!("kf-glyph-seq-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    for f in 1..=3 {
        let mut ply = String::from(
            "ply\nformat ascii 1.0\nelement vertex 3\nproperty float x\nproperty float y\nproperty float z\nproperty float vx\nproperty float vy\nproperty float vz\nend_header\n",
        );
        for p in 0..3 {
            ply += &format!("{p} 0 0 {} 0 0\n", (p + 1) * f);
        }
        std::fs::write(dir.join(format!("fr_{f:04}.ply")), ply).unwrap();
    }
    let ctx = egui::Context::default();
    let mut s = Session::new(&dev, &q);
    s.open(&ctx, vec![dir.clone()]);
    pump(&mut s, &ctx, &dev, &q, 0.0, |s| s.datasets.first().is_some_and(|d| d.object.is_some() && d.cache.len() == 3));
    let ds = s.datasets[0].id;
    assert!(s.datasets[0].attr_names.contains(&"v magnitude".to_string()), "{:?}", s.datasets[0].attr_names);
    let t = s.add_modifier(ds, None, NewModifier::Threshold).unwrap();
    let ModifierKind::Threshold(th) = &mut s.datasets[0].modifiers.iter_mut().find(|m| m.id == t).unwrap().kind else { panic!() };
    *th = Threshold { attribute: Some("v magnitude".into()), lo: 0.0, hi: 4.0, log: false, invert: false };
    let g = s.add_modifier(ds, None, NewModifier::Glyphs).unwrap();
    let ModifierKind::Glyphs(gl) = &mut s.datasets[0].modifiers.iter_mut().find(|m| m.id == g).unwrap().kind else { panic!() };
    gl.vector = Some("v".into());
    for _ in 0..3 {
        s.update(&ctx, &dev, &q, 0.0);
    }
    let obj = s.datasets[0].object.unwrap();
    assert_eq!(s.renderer.object(obj).unwrap().active_filter.as_deref(), Some("v magnitude"));
    let arrows = s.renderer.read_glyphs(&dev, &q, obj).expect("arrows");
    let mut speeds: Vec<f32> = arrows.iter().map(|a| a.filt).collect();
    speeds.sort_by(|a, b| a.total_cmp(b));
    assert_eq!(
        speeds,
        vec![1.0, 2.0, 3.0],
        "each arrow carries the speed of its point in the first frame ({:?})",
        s.datasets[0].glyph_key.as_ref().map(|k| (k.0, k.5.clone()))
    );
    // Switched off and on again, and with the threshold changed meanwhile.
    s.datasets[0].modifiers.iter_mut().find(|m| m.id == g).unwrap().enabled = false;
    s.update(&ctx, &dev, &q, 0.0);
    assert!(!s.renderer.has_glyphs(obj));
    let ModifierKind::Threshold(th) = &mut s.datasets[0].modifiers.iter_mut().find(|m| m.id == t).unwrap().kind else { panic!() };
    th.hi = 2.5;
    s.datasets[0].modifiers.iter_mut().find(|m| m.id == g).unwrap().enabled = true;
    for _ in 0..3 {
        s.update(&ctx, &dev, &q, 0.0);
    }
    let o = s.renderer.object(obj).unwrap();
    assert_eq!((o.active_filter.as_deref(), o.threshold), (Some("v magnitude"), Some([0.0, 2.5])));
    let mut speeds: Vec<f32> = s.renderer.read_glyphs(&dev, &q, obj).unwrap().iter().map(|a| a.filt).collect();
    speeds.sort_by(|a, b| a.total_cmp(b));
    assert_eq!(speeds, vec![1.0, 2.0, 3.0], "arrows made again carry the values too");
    // The next frame: speeds double.
    s.timeline.cur = 1;
    for _ in 0..3 {
        s.update(&ctx, &dev, &q, 0.0);
    }
    let mut speeds: Vec<f32> = s.renderer.read_glyphs(&dev, &q, obj).unwrap().iter().map(|a| a.filt).collect();
    speeds.sort_by(|a, b| a.total_cmp(b));
    assert_eq!(speeds, vec![2.0, 4.0, 6.0], "and those of the frame shown after it");
    std::fs::remove_dir_all(dir).ok();
}
