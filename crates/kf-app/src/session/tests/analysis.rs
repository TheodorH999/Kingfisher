//! Curves over time, outliers, pathlines, streaklines and calculators.
use super::*;

#[test]
fn outliers_are_marked_in_the_frame_shown_and_the_first_frame_with_some_is_found() {
    let Some((dev, q)) = gpu() else { return };
    let dir = std::env::temp_dir().join(format!("kf-outliers-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    // Ten frames of a small row of points; from frame 6 on one is much too fast.
    for f in 0..10 {
        let mut text = "ply\nformat ascii 1.0\nelement vertex 20\nproperty float x\nproperty float y\nproperty float z\nproperty float vx\nproperty float vy\nproperty float vz\nend_header\n".to_string();
        for i in 0..20 {
            text.push_str(&format!("{i} 0 0 {} 0 0\n", if f >= 6 && i == 4 { 50 } else { 1 }));
        }
        std::fs::write(dir.join(format!("f_{f:04}.ply")), text).unwrap();
    }
    let ctx = egui::Context::default();
    let mut s = Session::new(&dev, &q);
    s.open(&ctx, vec![dir.join("f_0000.ply")]);
    pump(&mut s, &ctx, &dev, &q, 0.0, |s| s.datasets[0].object.is_some());
    let ds = s.datasets[0].id;
    let m = s.add_modifier(ds, None, NewModifier::Outliers).unwrap();
    let ModifierKind::Outliers(o) = &s.modifiers_of(ds.into()).unwrap()[0].kind else { panic!() };
    assert_eq!((o.attribute.as_deref(), o.above), (Some("v"), true));
    s.update(&ctx, &dev, &q, 0.0);
    let info = &s.outlier_info(Some(ds.into()))[0];
    assert_eq!((info.report.total, info.report.highest), (0, Some(1.0)));
    s.find_first_outlier(&ctx, ds);
    pump(&mut s, &ctx, &dev, &q, 0.0, |s| s.datasets[0].shown == Some(6) && s.outlier_info(None)[0].report.total == 1);
    let info = &s.outlier_info(None)[0];
    assert_eq!(info.searched.as_deref(), Some("First in frame 6: 1 point(s)"));
    assert_eq!((info.report.found[0].index, info.report.found[0].why), (4, outliers::HIGH));
    // Other rules: the old search is forgotten, and a higher limit finds nothing anywhere.
    let ModifierKind::Outliers(o) = &mut s.modifiers_of_mut(ds.into()).unwrap()[0].kind else { panic!() };
    o.ceiling = 100.0;
    s.update(&ctx, &dev, &q, 0.0);
    assert!(s.outlier_info(None)[0].searched.is_none());
    s.find_first_outlier(&ctx, ds);
    pump(&mut s, &ctx, &dev, &q, 0.0, |s| s.outlier_info(None)[0].searched.is_some());
    assert_eq!(s.outlier_info(None)[0].searched.as_deref(), Some("No outliers in any of the 10 frames"));
    s.remove_modifier(ds, m);
    s.update(&ctx, &dev, &q, 0.0);
    assert!(s.outlier_info(None).is_empty());
    std::fs::remove_dir_all(dir).ok();
}

#[test]
fn outliers_can_look_at_a_scalar_for_values_that_are_too_high_or_too_low() {
    let Some((dev, q)) = gpu() else { return };
    let dir = std::env::temp_dir().join(format!("kf-scalar-outliers-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let cloud = "ply\nformat ascii 1.0\nelement vertex 4\nproperty float x\nproperty float y\nproperty float z\nproperty float pressure\nend_header\n0 0 0 1\n1 0 0 500\n0 1 0 -500\n1 1 0 2\n";
    std::fs::write(dir.join("p.ply"), cloud).unwrap();
    let ctx = egui::Context::default();
    let mut s = Session::new(&dev, &q);
    s.open(&ctx, vec![dir.join("p.ply")]);
    pump(&mut s, &ctx, &dev, &q, 0.0, |s| s.datasets[0].object.is_some());
    let ds = s.datasets[0].id;
    s.add_modifier(ds, None, NewModifier::Outliers).unwrap();
    // Without a vector there is nothing to look at until a scalar is chosen.
    let ModifierKind::Outliers(o) = &s.modifiers_of(ds.into()).unwrap()[0].kind else { panic!() };
    assert_eq!((o.attribute.as_deref(), o.above, o.below), (None, false, false));
    let ModifierKind::Outliers(o) = &mut s.modifiers_of_mut(ds.into()).unwrap()[0].kind else { panic!() };
    (o.attribute, o.above, o.ceiling, o.below, o.floor) = (Some("pressure".into()), true, 100.0, true, -100.0);
    s.update(&ctx, &dev, &q, 0.0);
    let info = &s.outlier_info(Some(ds.into()))[0];
    assert_eq!((info.report.total, info.report.high, info.report.low), (2, 1, 1));
    assert_eq!((info.report.highest, info.report.lowest), (Some(500.0), Some(-500.0)));
    std::fs::remove_dir_all(dir).ok();
}

#[test]
fn only_modifiers_that_can_do_something_with_the_data_are_offered() {
    use NewModifier as N;
    let Some((dev, q)) = gpu() else { return };
    let dir = std::env::temp_dir().join(format!("kf-offers-{}", std::process::id()));
    std::fs::create_dir_all(dir.join("seq")).unwrap();
    let cloud = "ply\nformat ascii 1.0\nelement vertex 2\nproperty float x\nproperty float y\nproperty float z\nproperty float pressure\nend_header\n0 0 0 1\n1 1 1 2\n";
    for f in 0..2 {
        std::fs::write(dir.join(format!("seq/p_{f:04}.ply")), cloud).unwrap();
    }
    std::fs::write(dir.join("tri.stl"), "solid t\nfacet normal 0 0 1\nouter loop\nvertex 0 0 0\nvertex 1 0 0\nvertex 0 1 0\nendloop\nendfacet\nendsolid t\n")
        .unwrap();
    let ctx = egui::Context::default();
    let mut s = Session::new(&dev, &q);
    s.open(&ctx, vec![dir.join("tri.stl"), dir.join("seq/p_0000.ply")]);
    pump(&mut s, &ctx, &dev, &q, 0.0, |s| s.datasets.iter().all(|d| d.object.is_some()));
    let points = s.datasets.iter().find(|d| d.is_points()).unwrap().id;
    let mesh = s.datasets.iter().find(|d| !d.is_points()).unwrap().id;
    let offered = |s: &Session, owner: ModOwner| {
        [N::ClipPlane, N::Slice, N::Glyphs, N::FaceOrientation, N::Pathlines, N::Streaklines, N::Outliers].map(|w| s.offers(owner, w))
    };
    assert_eq!(offered(&s, mesh.into()), [true, true, true, true, false, false, false], "a single STL (and no paths on meshes, which are not particles)");
    assert_eq!(offered(&s, points.into()), [true, false, false, false, true, true, true], "a sequence of points without vectors");
    // A group offers what fits anything inside it; while it is empty, everything.
    let outer = s.new_group();
    let inner = s.new_group();
    s.set_group_parent(inner, Some(outer));
    assert_eq!(offered(&s, ModOwner::Group(outer)), [true; 7]);
    s.assign_group(mesh, Some(inner));
    assert_eq!(offered(&s, ModOwner::Group(outer)), offered(&s, mesh.into()));
    s.assign_group(points, Some(outer));
    assert_eq!(offered(&s, ModOwner::Group(outer)), [true; 7]);
    std::fs::remove_dir_all(dir).ok();
}

/// What was read for the curve added last.
fn last(p: &Plot) -> Option<&Series> {
    p.traces.last().and_then(|t| t.series.as_ref())
}

#[test]
fn curves_over_time_are_read_for_the_whole_sequence_and_for_the_probed_particle() {
    let Some((dev, q)) = gpu() else { return };
    let dir = std::env::temp_dir().join(format!("kf-plot-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    // Six frames of two particles that change places in the file every other frame; pressure grows with time.
    for f in 0..6 {
        let a = format!("0 0 0 {} 41\n", 10 + f);
        let b = format!("5 0 0 {} 42\n", 20 + 2 * f);
        let rows = if f % 2 == 0 { a + &b } else { b + &a };
        std::fs::write(dir.join(format!("f_{f:04}.ply")), format!("ply\nformat ascii 1.0\nelement vertex 2\nproperty float x\nproperty float y\nproperty float z\nproperty float pressure\nproperty uint id\nend_header\n{rows}")).unwrap();
    }
    let ctx = egui::Context::default();
    let mut s = Session::new(&dev, &q);
    s.open(&ctx, vec![dir.join("f_0000.ply")]);
    pump(&mut s, &ctx, &dev, &q, 0.0, |s| s.datasets[0].object.is_some());
    let ds = s.datasets[0].id;
    let done = |s: &Session| s.plot.as_ref().and_then(last).is_some_and(|x| x.known() == 6);
    let curve = |s: &Session, name: &str, part: usize| {
        let x = last(s.plot.as_ref().unwrap()).unwrap();
        let k = x.columns.iter().position(|c| c == name).unwrap();
        assert_eq!(x.known(), 6);
        x.line(k, part)
    };
    s.open_plot(ds, false);
    // On its own only what has been shown is there, one frame more with every new one.
    let known = |s: &Session| last(s.plot.as_ref().unwrap()).unwrap().rows.iter().map(|r| r.is_some()).collect::<Vec<_>>();
    pump(&mut s, &ctx, &dev, &q, 0.0, |s| s.plot.as_ref().and_then(last).is_some_and(|x| x.known() == 1));
    s.timeline.cur = 3;
    pump(&mut s, &ctx, &dev, &q, 0.0, |s| s.datasets[0].shown == Some(3));
    s.update(&ctx, &dev, &q, 0.0);
    assert_eq!(known(&s), [true, false, false, true, false, false]);
    s.calculate_plot(&ctx);
    pump(&mut s, &ctx, &dev, &q, 0.0, |s| done(s) && last(s.plot.as_ref().unwrap()).unwrap().reading.is_none());
    assert_eq!(s.plot.as_ref().unwrap().column, "pressure");
    assert_eq!(curve(&s, "pressure", 0), [10.0, 11.0, 12.0, 13.0, 14.0, 15.0]);
    assert_eq!(curve(&s, "pressure", 1), [15.0, 16.5, 18.0, 19.5, 21.0, 22.5]);
    assert_eq!(curve(&s, "pressure", plot::SUM), [30.0, 33.0, 36.0, 39.0, 42.0, 45.0]);
    // Quantiles are worked out when asked for; the rest of what is known stays meanwhile.
    s.plot.as_mut().unwrap().quantiles = true;
    s.update(&ctx, &dev, &q, 0.0);
    let x = last(s.plot.as_ref().unwrap()).unwrap();
    assert_eq!((x.known(), x.rows.iter().filter(|r| r.is_some()).count()), (1, 6), "the frame shown has them at once");
    s.calculate_plot(&ctx);
    pump(&mut s, &ctx, &dev, &q, 0.0, done);
    assert_eq!(curve(&s, "pressure", plot::LOW), [12.5, 13.75, 15.0, 16.25, 17.5, 18.75]);
    s.plot.as_mut().unwrap().quantile = 50;
    s.update(&ctx, &dev, &q, 0.0);
    let x = last(s.plot.as_ref().unwrap()).unwrap();
    let low = x.line(x.columns.iter().position(|c| c == "pressure").unwrap(), plot::LOW);
    assert_eq!((x.known(), low[3]), (1, 19.5), "the others wait to be measured again");
    assert!(low[0].is_nan());
    // A threshold changes what the dataset is: everything is measured anew, by what is left.
    let thr = s.add_modifier(ds, None, NewModifier::Threshold).unwrap();
    s.modifiers_of_mut(ds.into()).unwrap().iter_mut().find(|m| m.id == thr).unwrap().kind =
        ModifierKind::Threshold(Threshold { attribute: Some("id".into()), lo: 42.0, hi: 42.0, log: false, invert: false });
    s.update(&ctx, &dev, &q, 0.0);
    s.update(&ctx, &dev, &q, 0.0);
    s.calculate_plot(&ctx);
    pump(&mut s, &ctx, &dev, &q, 0.0, done);
    assert_eq!(curve(&s, "pressure", plot::MIN), [20.0, 22.0, 24.0, 26.0, 28.0, 30.0]);
    assert_eq!(curve(&s, "pressure", plot::SUM), [20.0, 22.0, 24.0, 26.0, 28.0, 30.0]);
    s.remove_modifier(ds, thr);
    s.plot.as_mut().unwrap().quantiles = false;
    assert_eq!(curve(&s, "x", 2), [5.0; 6]);
    // The probed particle, followed by its id. (Frame 3 is shown, where the file has id 42 first.)
    s.probe_particle(ds, 0);
    s.open_plot(ds, true);
    s.update(&ctx, &dev, &q, 0.0);
    assert_eq!(last(s.plot.as_ref().unwrap()).unwrap().known(), 1, "the frame shown, at once");
    s.calculate_plot(&ctx);
    pump(&mut s, &ctx, &dev, &q, 0.0, done);
    assert_eq!(curve(&s, "pressure", 1), [20.0, 22.0, 24.0, 26.0, 28.0, 30.0]);
    // Letting go of the particle keeps its curve; picking another one reads that.
    s.probe = None;
    s.update(&ctx, &dev, &q, 0.0);
    assert!(done(&s));
    s.probe_particle(ds, 1);
    s.update(&ctx, &dev, &q, 0.0);
    assert_eq!(last(s.plot.as_ref().unwrap()).unwrap().subject, plot::Subject::Particle(1, Some(41.0)));
    s.calculate_plot(&ctx);
    pump(&mut s, &ctx, &dev, &q, 0.0, done);
    assert_eq!(curve(&s, "pressure", 1), [10.0, 11.0, 12.0, 13.0, 14.0, 15.0]);
    // Calculator attributes are worked out for the frames read.
    add_calculator(&mut s, ds, "double", "pressure * 2");
    pump(&mut s, &ctx, &dev, &q, 0.0, |s| last(s.plot.as_ref().unwrap()).unwrap().columns.iter().any(|c| c == "double"));
    s.calculate_plot(&ctx);
    pump(&mut s, &ctx, &dev, &q, 0.0, done);
    assert_eq!(curve(&s, "double", 1), [20.0, 22.0, 24.0, 26.0, 28.0, 30.0]);
    s.remove(ds);
    assert!(s.plot.is_none());
    std::fs::remove_dir_all(dir).ok();
}

/// Write the frames of a sequence of particles on a lattice: `n` along each side, `spacing` apart from `shift`, with
/// the pressure `x + offset + 10 * frame`, and `extra` more particles.
fn write_lattice_frames(dir: &std::path::Path, frames: usize, n: usize, spacing: f32, shift: f32, offset: f32, extra: &[[f32; 3]]) {
    std::fs::create_dir_all(dir).unwrap();
    for f in 0..frames {
        let mut rows = String::new();
        let mut count = 0;
        for k in 0..n {
            for j in 0..n {
                for i in 0..n {
                    let x = shift + i as f32 * spacing;
                    rows += &format!("{x} {} {} {}\n", shift + j as f32 * spacing, shift + k as f32 * spacing, x + offset + 10.0 * f as f32);
                    count += 1;
                }
            }
        }
        for p in extra {
            rows += &format!("{} {} {} {}\n", p[0], p[1], p[2], p[0] + offset + 10.0 * f as f32);
            count += 1;
        }
        std::fs::write(
            dir.join(format!("f_{f:04}.ply")),
            format!("ply\nformat ascii 1.0\nelement vertex {count}\nproperty float x\nproperty float y\nproperty float z\nproperty float pressure\nend_header\n{rows}"),
        )
        .unwrap();
    }
}

#[test]
fn a_sequence_is_compared_with_another_one_that_has_other_particles() {
    let Some((dev, q)) = gpu() else { return };
    let root = std::env::temp_dir().join(format!("kf-compare-{}", std::process::id()));
    let (a, b) = (root.join("a"), root.join("b"));
    // 5 x 5 x 5 particles a unit apart, and one far away; the other has 9 x 9 x 9 half a unit apart, 0.2 off, and a pressure higher by 1.
    write_lattice_frames(&a, 3, 5, 1.0, 0.0, 0.0, &[[50.0, 50.0, 50.0]]);
    write_lattice_frames(&b, 3, 9, 0.5, -0.2, 1.0, &[]);
    let ctx = egui::Context::default();
    let mut s = Session::new(&dev, &q);
    s.open(&ctx, vec![a.join("f_0000.ply")]);
    s.open(&ctx, vec![b.join("f_0000.ply")]);
    pump(&mut s, &ctx, &dev, &q, 0.0, |s| s.datasets.len() == 2 && s.datasets.iter().all(|d| d.object.is_some()));
    let (da, db) = (s.datasets[0].id, s.datasets[1].id);
    let m = s.add_modifier(da, None, NewModifier::Compare).unwrap();
    let ModifierKind::Compare(c) = s.modifiers_of(da.into()).unwrap()[0].kind.clone() else { panic!() };
    assert_eq!((c.other, c.attribute.as_deref()), (Some(db), Some("pressure")), "the other sequence and a shared attribute at once");
    let diff = |s: &Session, frame: usize| s.datasets[0].cache.get(&frame).and_then(|c| c.data.attrs.iter().find(|x| x.name == "pressure diff").cloned());
    pump(&mut s, &ctx, &dev, &q, 0.0, |s| diff(s, 0).is_some());
    let d = diff(&s, 0).unwrap();
    let positions = s.datasets[0].cache[&0].data.positions.clone();
    // The inside of the lattice sees the other all around: this is lower by the 1 the other is higher by.
    for (p, v) in positions.iter().zip(&d.values).filter(|(p, _)| p.min_element() >= 1.0 && p.max_element() <= 3.0) {
        assert!((v + 1.0).abs() < 0.1, "{p}: {v}");
    }
    // The particle far from all of the other has no value, and is left out of the picture.
    let strays = d.values.iter().filter(|v| v.is_nan()).count();
    assert_eq!(strays, 1);
    s.update(&ctx, &dev, &q, 0.0);
    let o = s.renderer.object(s.datasets[0].object.unwrap()).unwrap();
    assert_eq!(o.active_filter.as_deref(), Some("pressure diff"));
    // The next frames follow, one at a time, and keep the difference of 1 (the pressure of both grows by 10).
    s.timeline.cur = 2;
    pump(&mut s, &ctx, &dev, &q, 0.0, |s| s.datasets[0].shown == Some(2) && diff(s, 2).is_some());
    let d2 = diff(&s, 2).unwrap();
    for (p, v) in positions.iter().zip(&d2.values).filter(|(p, _)| p.min_element() >= 1.0 && p.max_element() <= 3.0) {
        assert!((v + 1.0).abs() < 0.1, "{p}: {v}");
    }
    // The values of the other, kept, and the difference taken from them.
    if let Some(ModifierKind::Compare(c)) = s.modifiers_of_mut(da.into()).unwrap().iter_mut().find(|x| x.id == m).map(|x| &mut x.kind) {
        c.keep_other = true;
        c.method = CompareMethod::Nearest;
        c.reach = 1.0;
    }
    let other = |s: &Session| s.datasets[0].cache.get(&2).and_then(|c| c.data.attrs.iter().find(|x| x.name == "pressure diff (other)").cloned());
    pump(&mut s, &ctx, &dev, &q, 0.0, |s| other(s).is_some() && diff(s, 2).is_some() && s.datasets[0].calcs.len() == 2);
    pump(&mut s, &ctx, &dev, &q, 0.0, |s| s.datasets[0].cache.get(&2).is_some_and(|c| c.calcs_done == 2));
    let (v, dd) = (other(&s).unwrap(), diff(&s, 2).unwrap());
    let mine = s.datasets[0].cache[&2].data.attrs.iter().find(|x| x.name == "pressure").unwrap().values.clone();
    for ((mine, other), diff) in mine.iter().zip(&v.values).zip(&dd.values) {
        if other.is_finite() {
            assert_eq!(*diff, mine - other);
        } else {
            assert!(diff.is_nan());
        }
    }
    // The other is saved by its first file, and found again by it.
    let saved = s.saved_modifier(&s.modifiers_of(da.into()).unwrap()[0]);
    assert!(matches!(&saved.kind, SavedKind::Compare { file: Some(f), .. } if *f == b.join("f_0000.ply")));
    let ModifierKind::Compare(back) = saved.to_kind() else { panic!() };
    assert_eq!((back.other, back.file.clone()), (None, Some(b.join("f_0000.ply"))));
    // Taking the other away takes the difference with it.
    s.remove(db);
    s.update(&ctx, &dev, &q, 0.0);
    assert!(s.datasets[0].calcs.is_empty() && !s.datasets[0].attr_names.iter().any(|n| n.starts_with("pressure diff")));
    std::fs::remove_dir_all(root).ok();
}

/// `frames` files of a flat sheet in the z = 0 plane from 0 to `width` along x and to 1 along y, `n` x `n` quads, with
/// a temperature of 20 + 30 x + 2 frame + `offset` on its vertices.
pub(super) fn write_sheet_frames(dir: &std::path::Path, frames: usize, n: usize, width: f32, offset: f32) {
    std::fs::create_dir_all(dir).unwrap();
    for f in 0..frames {
        let mut text = format!(
            "ply\nformat ascii 1.0\nelement vertex {}\nproperty float x\nproperty float y\nproperty float z\nproperty float temperature\nelement face {}\nproperty list uchar int vertex_indices\nend_header\n",
            (n + 1) * (n + 1),
            2 * n * n
        );
        for j in 0..=n {
            for i in 0..=n {
                let x = width * i as f32 / n as f32;
                text += &format!("{x} {} 0 {}\n", j as f32 / n as f32, 20.0 + 30.0 * x + 2.0 * f as f32 + offset);
            }
        }
        for j in 0..n {
            for i in 0..n {
                let (a, b, c, d) = (j * (n + 1) + i, j * (n + 1) + i + 1, (j + 1) * (n + 1) + i + 1, (j + 1) * (n + 1) + i);
                text += &format!("3 {a} {b} {c}\n3 {a} {c} {d}\n");
            }
        }
        std::fs::write(dir.join(format!("f_{f:04}.ply")), text).unwrap();
    }
}

#[test]
fn a_surface_is_compared_with_another_one_of_other_vertices() {
    let Some((dev, q)) = gpu() else { return };
    let root = std::env::temp_dir().join(format!("kf-compare-mesh-{}", std::process::id()));
    let (a, b) = (root.join("a"), root.join("b"));
    // A fine sheet, and a coarser one that reaches to x = 0.8 only and is 1 warmer.
    write_sheet_frames(&a, 3, 8, 1.0, 0.0);
    write_sheet_frames(&b, 3, 5, 0.8, 1.0);
    let ctx = egui::Context::default();
    let mut s = Session::new(&dev, &q);
    s.open(&ctx, vec![a.join("f_0000.ply")]);
    s.open(&ctx, vec![b.join("f_0000.ply")]);
    pump(&mut s, &ctx, &dev, &q, 0.0, |s| s.datasets.len() == 2 && s.datasets.iter().all(|d| d.object.is_some()));
    assert!(!s.datasets[0].is_points() && !s.datasets[1].is_points());
    let (da, db) = (s.datasets[0].id, s.datasets[1].id);
    let m = s.add_modifier(da, None, NewModifier::Compare).unwrap();
    if let Some(ModifierKind::Compare(c)) = s.modifiers_of_mut(da.into()).unwrap().iter_mut().find(|x| x.id == m).map(|x| &mut x.kind) {
        assert_eq!((c.other, c.attribute.as_deref()), (Some(db), Some("temperature")));
        c.reach = 0.5;
    }
    let diff = |s: &Session, frame: usize| s.datasets[0].cache.get(&frame).and_then(|c| c.data.attrs.iter().find(|x| x.name == "temperature diff").cloned());
    s.timeline.cur = 1;
    pump(&mut s, &ctx, &dev, &q, 0.0, |s| s.datasets[0].shown == Some(1) && diff(s, 1).is_some());
    let d = diff(&s, 1).unwrap();
    let positions = &s.datasets[0].cache[&1].data.positions;
    let (mut inside, mut outside) = (0, 0);
    for (p, v) in positions.iter().zip(&d.values) {
        if p.x <= 0.8 + 1e-4 {
            // The field is linear, so the other sheet gives it exactly between its vertices: lower by the 1 it is warmer by.
            assert!((v + 1.0).abs() < 1e-3, "{p}: {v}");
            inside += 1;
        } else if p.x > 0.99 {
            assert!(v.is_nan(), "{p}: {v}");
            outside += 1;
        }
    }
    assert!(inside > 40 && outside >= 9);
    // What has no counterpart is left out of the picture; with a zero there it is drawn.
    s.update(&ctx, &dev, &q, 0.0);
    assert_eq!(s.renderer.object(s.datasets[0].object.unwrap()).unwrap().active_filter.as_deref(), Some("temperature diff"));
    std::fs::remove_dir_all(root).ok();
}

#[test]
fn a_single_surface_is_compared_with_another_single_one() {
    let Some((dev, q)) = gpu() else { return };
    let root = std::env::temp_dir().join(format!("kf-compare-static-{}", std::process::id()));
    let (a, b) = (root.join("a"), root.join("b"));
    write_sheet_frames(&a, 1, 8, 1.0, 0.0);
    write_sheet_frames(&b, 1, 5, 0.8, 1.0);
    let ctx = egui::Context::default();
    let mut s = Session::new(&dev, &q);
    s.open(&ctx, vec![a.join("f_0000.ply")]);
    s.open(&ctx, vec![b.join("f_0000.ply")]);
    pump(&mut s, &ctx, &dev, &q, 0.0, |s| s.datasets.len() == 2 && s.datasets.iter().all(|d| d.object.is_some()));
    assert!(!s.datasets[0].is_animated() && !s.datasets[1].is_animated());
    let (da, db) = (s.datasets[0].id, s.datasets[1].id);
    let m = s.add_modifier(da, None, NewModifier::Compare).unwrap();
    if let Some(ModifierKind::Compare(c)) = s.modifiers_of_mut(da.into()).unwrap().iter_mut().find(|x| x.id == m).map(|x| &mut x.kind) {
        assert_eq!((c.other, c.attribute.as_deref()), (Some(db), Some("temperature")));
        c.reach = 0.5;
    }
    let diff = |s: &Session| s.datasets[0].static_attrs.iter().find(|x| x.name == "temperature diff").cloned();
    pump(&mut s, &ctx, &dev, &q, 0.0, |s| diff(s).is_some());
    let d = diff(&s).unwrap();
    let positions = s.renderer.read_positions(&dev, &q, s.datasets[0].object.unwrap()).unwrap();
    assert_eq!(positions.len(), d.values.len());
    for (p, v) in positions.iter().zip(&d.values) {
        if p.x <= 0.8 + 1e-4 {
            assert!((v + 1.0).abs() < 1e-3, "{p}: {v}");
        } else if p.x > 0.99 {
            assert!(v.is_nan(), "{p}: {v}");
        }
    }
    assert!(s.datasets[0].attr_names.iter().any(|n| n == "temperature diff"));
    // What has no counterpart is left out of the picture.
    s.update(&ctx, &dev, &q, 0.0);
    assert_eq!(s.renderer.object(s.datasets[0].object.unwrap()).unwrap().active_filter.as_deref(), Some("temperature diff"));
    // Taking the other away takes the difference with it.
    s.remove(db);
    s.update(&ctx, &dev, &q, 0.0);
    assert!(s.datasets[0].calcs.is_empty() && !s.datasets[0].static_attrs.iter().any(|a| a.name == "temperature diff"));
    std::fs::remove_dir_all(root).ok();
}

#[test]
fn a_mirror_puts_an_image_on_what_a_dataset_draws() {
    let Some((dev, q)) = gpu() else { return };
    let root = std::env::temp_dir().join(format!("kf-mirror-{}", std::process::id()));
    write_sheet_frames(&root, 1, 4, 1.0, 0.0);
    let ctx = egui::Context::default();
    let mut s = Session::new(&dev, &q);
    s.open(&ctx, vec![root.join("f_0000.ply")]);
    pump(&mut s, &ctx, &dev, &q, 0.0, |s| s.datasets[0].object.is_some());
    let (ds, obj) = (s.datasets[0].id, s.datasets[0].object.unwrap());
    assert!(s.renderer.object(obj).unwrap().mirror.is_none());
    let m = s.add_modifier(ds, None, NewModifier::Mirror).unwrap();
    s.update(&ctx, &dev, &q, 0.0);
    // The default plane is the side of the data that looks along -x (x = 0), standing across the x axis.
    let r = s.renderer.object(obj).unwrap().mirror.expect("an image");
    assert!((r.transform_point3(Vec3::new(2.0, 0.5, 0.25)) - Vec3::new(-2.0, 0.5, 0.25)).length() < 1e-5);
    // A plane away from the origin and tilted: points go to the other side by the same distance.
    if let Some(ModifierKind::Mirror(c)) = s.modifiers_of_mut(ds.into()).unwrap().iter_mut().find(|x| x.id == m).map(|x| &mut x.kind) {
        (c.origin, c.normal) = (Vec3::new(1.0, 0.0, 0.0), Vec3::new(0.0, 0.0, 3.0));
    }
    s.update(&ctx, &dev, &q, 0.0);
    let r = s.renderer.object(obj).unwrap().mirror.unwrap();
    assert!((r.transform_point3(Vec3::new(0.3, 0.2, 2.0)) - Vec3::new(0.3, 0.2, -2.0)).length() < 1e-5);
    // Switched off, the image goes.
    s.modifiers_of_mut(ds.into()).unwrap()[0].enabled = false;
    s.update(&ctx, &dev, &q, 0.0);
    assert!(s.renderer.object(obj).unwrap().mirror.is_none());
    // And a saved session brings it back.
    let saved = s.saved_modifier(&s.modifiers_of(ds.into()).unwrap()[0]);
    assert!(matches!(saved.kind, SavedKind::Mirror { .. }));
    assert!(matches!(saved.to_kind(), ModifierKind::Mirror(c) if c.normal == Vec3::new(0.0, 0.0, 3.0)));
    std::fs::remove_dir_all(root).ok();
}

#[test]
fn particles_without_neighbours_are_hidden_colored_or_zero() {
    let Some((dev, q)) = gpu() else { return };
    let root = std::env::temp_dir().join(format!("kf-uncovered-{}", std::process::id()));
    let (a, b) = (root.join("a"), root.join("b"));
    write_lattice_frames(&a, 2, 5, 1.0, 0.0, 0.0, &[[50.0, 50.0, 50.0]]);
    write_lattice_frames(&b, 2, 9, 0.5, -0.2, 1.0, &[]);
    let ctx = egui::Context::default();
    let mut s = Session::new(&dev, &q);
    s.open(&ctx, vec![a.join("f_0000.ply")]);
    s.open(&ctx, vec![b.join("f_0000.ply")]);
    pump(&mut s, &ctx, &dev, &q, 0.0, |s| s.datasets.len() == 2 && s.datasets.iter().all(|d| d.object.is_some()));
    let da = s.datasets[0].id;
    let m = s.add_modifier(da, None, NewModifier::Compare).unwrap();
    let diff = |s: &Session| s.datasets[0].cache.get(&0).and_then(|c| c.data.attrs.iter().find(|x| x.name == "pressure diff").cloned());
    pump(&mut s, &ctx, &dev, &q, 0.0, |s| diff(s).is_some());
    assert_eq!(diff(&s).unwrap().values.iter().filter(|v| v.is_nan()).count(), 1, "hidden: no value");
    let set = |s: &mut Session, u: Uncovered| {
        if let Some(ModifierKind::Compare(c)) = s.modifiers_of_mut(da.into()).unwrap().iter_mut().find(|x| x.id == m).map(|x| &mut x.kind) {
            c.uncovered = u;
        }
    };
    // Colored: still no value, nothing is cut, and the object knows the color.
    set(&mut s, Uncovered::Color([0, 255, 0]));
    s.update(&ctx, &dev, &q, 0.0);
    let o = s.renderer.object(s.datasets[0].object.unwrap()).unwrap();
    assert!(o.active_filter.is_none(), "nothing is cut");
    assert!(o.missing_color.is_some_and(|c| c[1] > 0.9 && c[0] < 0.1));
    // Zero: a difference of 0 where there is no neighbour.
    set(&mut s, Uncovered::Zero);
    pump(&mut s, &ctx, &dev, &q, 0.0, |s| diff(s).is_some_and(|d| d.values.iter().all(|v| v.is_finite())));
    assert!(diff(&s).unwrap().values.contains(&0.0));
    std::fs::remove_dir_all(root).ok();
}

#[test]
fn a_dataset_can_read_another_folder_and_forgets_the_old_one() {
    let Some((dev, q)) = gpu() else { return };
    let root = std::env::temp_dir().join(format!("kf-switch-{}", std::process::id()));
    let (a, b) = (root.join("a"), root.join("b"));
    write_lattice_frames(&a, 3, 3, 1.0, 0.0, 0.0, &[]);
    write_lattice_frames(&b, 5, 4, 1.0, 0.0, 7.0, &[]);
    let ctx = egui::Context::default();
    let mut s = Session::new(&dev, &q);
    s.open(&ctx, vec![a.join("f_0000.ply")]);
    pump(&mut s, &ctx, &dev, &q, 0.0, |s| s.datasets[0].object.is_some());
    let ds = s.datasets[0].id;
    s.add_modifier(ds, None, NewModifier::Threshold).unwrap();
    s.timeline.cur = 1;
    pump(&mut s, &ctx, &dev, &q, 0.0, |s| s.datasets[0].cache.contains_key(&1));
    assert_eq!(s.datasets[0].frames.len(), 3);
    // Nothing to read there: nothing changes.
    s.change_source(&ctx, ds, root.join("nowhere"));
    assert_eq!(s.datasets[0].frames.len(), 3);
    s.change_source(&ctx, ds, b.clone());
    pump(&mut s, &ctx, &dev, &q, 0.0, |s| s.datasets[0].frames.len() == 5 && s.datasets[0].object.is_some());
    let d = &s.datasets[0];
    assert!(d.frames.iter().all(|f| f.path.starts_with(&b)));
    assert!(d.cache.keys().all(|&i| i < 5) && d.cache.values().all(|c| c.data.positions.len() == 64), "only what the new files hold");
    assert_eq!(s.modifiers_of(ds.into()).unwrap().len(), 1, "the modifiers stay");
    std::fs::remove_dir_all(root).ok();
}

#[test]
fn several_datasets_share_one_plot_and_are_read_one_after_the_other() {
    let Some((dev, q)) = gpu() else { return };
    let root = std::env::temp_dir().join(format!("kf-plot-many-{}", std::process::id()));
    let (a, b) = (root.join("a"), root.join("b"));
    std::fs::create_dir_all(&a).unwrap();
    std::fs::create_dir_all(&b).unwrap();
    let write = |dir: &std::path::Path, number: usize, pressure: usize| {
        std::fs::write(
            dir.join(format!("f_{number:04}.ply")),
            format!("ply\nformat ascii 1.0\nelement vertex 1\nproperty float x\nproperty float y\nproperty float z\nproperty float pressure\nend_header\n0 0 0 {pressure}\n"),
        )
        .unwrap();
    };
    // Frames 0 to 5, and frames 3 to 8 of a second sequence.
    for f in 0..6 {
        write(&a, f, 10 + f);
        write(&b, f + 3, 100 + f);
    }
    let ctx = egui::Context::default();
    let mut s = Session::new(&dev, &q);
    s.open(&ctx, vec![a.join("f_0000.ply")]);
    s.open(&ctx, vec![b.join("f_0003.ply")]);
    pump(&mut s, &ctx, &dev, &q, 0.0, |s| s.datasets.len() == 2 && s.datasets.iter().all(|d| d.object.is_some()));
    let (da, db) = (s.datasets[0].id, s.datasets[1].id);
    s.open_plot(da, false);
    s.open_plot(db, false);
    s.open_plot(db, false);
    {
        let p = s.plot.as_ref().unwrap();
        assert_eq!(p.traces.len(), 2, "a dataset is in the plot once");
        assert_ne!(p.traces[0].slot, p.traces[1].slot, "and has a color of its own");
    }
    s.update(&ctx, &dev, &q, 0.0);
    s.calculate_plot(&ctx);
    let reading = |s: &Session| s.plot.as_ref().unwrap().traces.iter().filter(|t| t.series.as_ref().is_some_and(|x| x.reading.is_some())).count();
    assert_eq!(reading(&s), 1, "one after the other");
    pump(&mut s, &ctx, &dev, &q, 0.0, |s| {
        s.plot.as_ref().is_some_and(|p| !p.calculating && p.traces.iter().all(|t| t.series.as_ref().is_some_and(|x| x.known() == 6)))
    });
    let p = s.plot.as_ref().unwrap();
    assert_eq!(p.column, "pressure");
    let mean = |i: usize| {
        let x = p.traces[i].series.as_ref().unwrap();
        (x.numbers.clone(), x.line(x.columns.iter().position(|c| c == "pressure").unwrap(), plot::MEAN))
    };
    assert_eq!(mean(0), (vec![0, 1, 2, 3, 4, 5], vec![10.0, 11.0, 12.0, 13.0, 14.0, 15.0]));
    assert_eq!(mean(1), (vec![3, 4, 5, 6, 7, 8], vec![100.0, 101.0, 102.0, 103.0, 104.0, 105.0]), "each has the numbers of its own frames");
    // The probed particle of one of them joins the whole of both.
    s.probe_particle(db, 0);
    s.open_plot(db, true);
    s.update(&ctx, &dev, &q, 0.0);
    assert_eq!(s.plot.as_ref().unwrap().traces.len(), 3);
    assert!(s.plot.as_ref().unwrap().traces[2].series.as_ref().is_some_and(|x| x.subject == plot::Subject::Particle(0, None)));
    // Taking a dataset out leaves the others.
    s.remove(da);
    assert_eq!(s.plot.as_ref().unwrap().traces.iter().map(|t| t.ds).collect::<Vec<_>>(), [db, db]);
    s.remove(db);
    assert!(s.plot.is_none());
    std::fs::remove_dir_all(root).ok();
}

#[test]
fn calculator_modifiers_make_attributes_that_follow_their_settings() {
    let Some((dev, q)) = gpu() else { return };
    let dir = std::env::temp_dir().join(format!("kf-calc-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("p.ply");
    std::fs::write(&path, "ply\nformat ascii 1.0\nelement vertex 3\nproperty float x\nproperty float y\nproperty float z\nproperty float speed\nend_header\n1 0 0 2\n2 0 0 4\n3 0 0 6\n").unwrap();
    let ctx = egui::Context::default();
    let mut s = Session::new(&dev, &q);
    s.open(&ctx, vec![path]);
    pump(&mut s, &ctx, &dev, &q, 0.0, |s| s.datasets[0].object.is_some());
    let ds = s.datasets[0].id;
    // A new one works at once: free name, first attribute as the expression.
    let fresh = s.add_modifier(ds, None, NewModifier::Calculator).unwrap();
    s.update(&ctx, &dev, &q, 0.0);
    assert_eq!(s.datasets[0].attr_names, vec!["speed", "calc"]);
    assert_eq!(s.datasets[0].shown_attr("calc").unwrap().values, vec![2.0, 4.0, 6.0]);
    s.remove_modifier(ds, fresh);

    let half = add_calculator(&mut s, ds, "half", "speed / 2");
    let shifted = add_calculator(&mut s, ds, "shifted", "x * 10 + speed"); // coordinates are variables too
    let taken = add_calculator(&mut s, ds, "speed", "1");
    let bad = add_calculator(&mut s, ds, "bad", "1 +");
    let ghost = add_calculator(&mut s, ds, "ghost", "nothing + 1");
    s.update(&ctx, &dev, &q, 0.0);
    let d = &s.datasets[0];
    assert_eq!(d.attr_names, vec!["speed", "half", "shifted"], "the ones that cannot be computed add nothing");
    assert_eq!(d.shown_attr("half").unwrap().values, vec![1.0, 2.0, 3.0]);
    assert_eq!(d.shown_attr("shifted").unwrap().values, vec![12.0, 24.0, 36.0]);
    assert_eq!(d.attr_ranges.get("half"), Some(&(1.0, 3.0)));
    let error = |m: u64| s.calc_errors(m).first().map(|e| e.1.clone());
    assert!(error(taken).is_some_and(|e| e.contains("already exists")), "name taken by a file attribute");
    assert!(error(bad).is_some(), "unparsable");
    assert!(error(ghost).is_some_and(|e| e.contains("unknown name nothing")));
    assert_eq!((error(half), error(shifted)), (None, None));

    // Changing the expression of what colours the dataset keeps the colouring, with the new values.
    s.datasets[0].color_by = ColorBy::Attribute("half".into());
    s.update(&ctx, &dev, &q, 0.0);
    if let ModifierKind::Calculator(c) = &mut s.modifiers_of_mut(ds.into()).unwrap().iter_mut().find(|m| m.id == half).unwrap().kind {
        c.expr = "speed / 4".into();
    }
    s.update(&ctx, &dev, &q, 0.0);
    assert_eq!(s.datasets[0].color_by, ColorBy::Attribute("half".into()));
    assert_eq!(s.datasets[0].shown_attr("half").unwrap().values, vec![0.5, 1.0, 1.5]);
    assert_eq!(s.datasets[0].shown_attr("shifted").unwrap().values, vec![12.0, 24.0, 36.0], "the others are untouched");

    // Switching a calculator off, or removing it, takes its attribute away again.
    s.modifiers_of_mut(ds.into()).unwrap().iter_mut().find(|m| m.id == shifted).unwrap().enabled = false;
    s.update(&ctx, &dev, &q, 0.0);
    assert_eq!(s.datasets[0].attr_names, vec!["speed", "half"]);
    s.remove_modifier(ds, half);
    s.update(&ctx, &dev, &q, 0.0);
    assert_eq!(s.datasets[0].attr_names, vec!["speed"]);
    assert_eq!(s.datasets[0].color_by, ColorBy::Solid, "colouring by an attribute that is gone falls back");
    assert!(s.datasets[0].shown_attr("half").is_none());
    std::fs::remove_dir_all(dir).ok();
}

#[test]
fn a_group_calculator_adds_its_attribute_to_every_member_and_old_sessions_convert() {
    let Some((dev, q)) = gpu() else { return };
    let (dir, files) = four_clouds("groupcalc");
    let ctx = egui::Context::default();
    let mut s = Session::new(&dev, &q);
    s.open(&ctx, files);
    pump(&mut s, &ctx, &dev, &q, 0.0, |s| s.datasets.len() == 4 && s.datasets.iter().all(|d| d.object.is_some()));
    let g = s.new_group();
    let ids: Vec<u64> = s.datasets.iter().map(|d| d.id).collect();
    s.assign_group(ids[0], Some(g));
    s.assign_group(ids[1], Some(g));
    let m = add_calculator(&mut s, ModOwner::Group(g), "twice", "speed * 2");
    s.update(&ctx, &dev, &q, 0.0);
    let has = |s: &Session, i: usize| s.datasets[i].attr_names.contains(&"twice".to_string());
    assert_eq!([has(&s, 0), has(&s, 1), has(&s, 2), has(&s, 3)], [true, true, false, false]);
    assert_eq!(s.datasets[1].shown_attr("twice").unwrap().values, vec![2.0, 6.0]);
    // The group's attributes list it too (for thresholds and arrows of the group).
    assert!(s.owner_attributes(ModOwner::Group(g)).iter().any(|a| a.0 == "twice"));
    // Taking a dataset out of the group takes the attribute with it.
    s.assign_group(ids[1], None);
    s.update(&ctx, &dev, &q, 0.0);
    assert_eq!([has(&s, 0), has(&s, 1)], [true, false]);
    s.remove_modifier(ModOwner::Group(g), m);
    s.update(&ctx, &dev, &q, 0.0);
    assert!(!has(&s, 0));

    // A session saved when the calculator was a dataset setting: it comes back as a modifier.
    let mut saved = s.capture();
    saved.datasets[3].calcs = vec![crate::persist::SavedCalc { name: "old".into(), expr: "speed + 1".into() }];
    s.restore(&ctx, &saved);
    pump(&mut s, &ctx, &dev, &q, 0.0, |s| s.datasets.len() == 4 && s.datasets.iter().all(|d| d.object.is_some()) && !s.restoring());
    s.update(&ctx, &dev, &q, 0.0);
    let d = s
        .datasets
        .iter()
        .find(|d| d.modifiers.iter().any(|m| matches!(&m.kind, ModifierKind::Calculator(c) if c.name == "old")))
        .expect("converted to a modifier");
    assert_eq!(d.shown_attr("old").unwrap().values, vec![2.0, 4.0]);
    assert!(!serde_json::to_string(&s.capture()).unwrap().contains("\"calcs\""), "not written any more");
    std::fs::remove_dir_all(dir).ok();
}

#[test]
fn calculator_attributes_follow_every_frame_of_a_sequence() {
    let Some((dir, dev, q)) = setup() else { return };
    let ctx = egui::Context::default();
    let mut s = Session::new(&dev, &q);
    s.open(&ctx, vec![dir.join("particles")]);
    pump(&mut s, &ctx, &dev, &q, 0.0, |s| s.datasets[0].object.is_some());
    let ds = s.datasets[0].id;
    add_calculator(&mut s, ds, "total", "speed + age");
    // Includes frame 6, which has no points at all.
    for f in [0usize, 3, 5, 7] {
        s.timeline.cur = f;
        pump(&mut s, &ctx, &dev, &q, 0.0, |s| s.datasets[0].shown_frame() == Some(f));
        s.update(&ctx, &dev, &q, 0.0);
        let d = &s.datasets[0];
        let (sp, ag, tot) = (d.shown_attr("speed").unwrap(), d.shown_attr("age").unwrap(), d.shown_attr("total").unwrap());
        assert_eq!(tot.values.len(), d.shown_count, "frame {f}");
        assert!(tot.values.iter().zip(sp.values.iter().zip(&ag.values)).all(|(t, (a, b))| *t == a + b), "frame {f}");
    }
    assert!(s.datasets[0].attr_names.contains(&"total".to_string()));
    assert!(s.datasets[0].calcs[0].error.is_none());
}

#[test]
fn pathlines_follow_a_set_number_of_particles_back_over_a_set_number_of_frames() {
    let Some((dir, dev, q)) = setup() else { return };
    let ctx = egui::Context::default();
    let mut s = Session::new(&dev, &q);
    s.open(&ctx, vec![dir.join("wave")]);
    pump(&mut s, &ctx, &dev, &q, 0.0, |s| s.datasets[0].object.is_some());
    let ds = s.datasets[0].id;
    let id = s.add_modifier(ds, None, NewModifier::Pathlines).unwrap();
    let ModifierKind::Pathlines(p) = &mut s.datasets[0].modifiers.iter_mut().find(|m| m.id == id).unwrap().kind else { panic!() };
    *p = Pathlines { count: 50, length: 10, ..Pathlines::default() };
    // Jump into the sequence: the frames before have to be read for the paths.
    s.timeline.cur = 20;
    pump(&mut s, &ctx, &dev, &q, 0.0, |s| s.datasets[0].paths_key.is_some_and(|k| k.1 == 11));
    let d = &s.datasets[0];
    let n = d.shown_count;
    assert_eq!(d.paths_key, Some((20, 11, 50, n)), "50 particles over the shown frame and 10 before it");
    let o = s.renderer.object(d.paths.as_ref().unwrap().object.unwrap()).unwrap();
    assert!(o.wanted(), "the lines are drawn");
    // The first particle moved between the frames the line passes through.
    assert_ne!(d.tracks[&19].pos[0], d.tracks[&20].pos[0]);
    // Moving on one frame moves the window; fewer frames than asked for near the start.
    s.timeline.cur = 3;
    pump(&mut s, &ctx, &dev, &q, 0.0, |s| s.datasets[0].paths_key.is_some_and(|k| k.0 == 3 && k.1 == 4));
    // What a clip cuts away is cut from the lines too.
    let clip = s.add_modifier(ds, None, NewModifier::ClipPlane).unwrap();
    s.update(&ctx, &dev, &q, 0.0);
    let lines = s.datasets[0].paths.as_ref().unwrap().object.unwrap();
    assert_eq!(s.renderer.object(lines).unwrap().clip_planes.len(), 1, "the lines are clipped like the particles");
    s.remove_modifier(ModOwner::Dataset(ds), clip);
    s.update(&ctx, &dev, &q, 0.0);
    assert!(s.renderer.object(lines).unwrap().clip_planes.is_empty());
    // The particles can step aside, and the lines take the color chosen.
    let parent = s.datasets[0].object.unwrap();
    assert!(!s.renderer.object(parent).unwrap().masked, "the particles are drawn by default");
    let ModifierKind::Pathlines(p) = &mut s.datasets[0].modifiers[0].kind else { panic!() };
    (p.show_particles, p.color) = (false, [1.0, 0.0, 0.5]);
    s.update(&ctx, &dev, &q, 0.0);
    assert!(s.renderer.object(parent).unwrap().masked, "only the lines are drawn");
    assert_eq!(s.renderer.object(s.datasets[0].paths.as_ref().unwrap().object.unwrap()).unwrap().style.color[..3], [1.0, 0.0, 0.5]);
    // Switched off, the lines go.
    s.datasets[0].modifiers[0].enabled = false;
    pump(&mut s, &ctx, &dev, &q, 0.0, |s| s.datasets[0].paths.is_none());
    assert!(s.datasets[0].tracks.is_empty());
}

#[test]
fn pathlines_are_colored_like_the_dataset_with_the_values_the_particles_had() {
    let Some((dev, q)) = gpu() else { return };
    let dir = std::env::temp_dir().join(format!("kf-path-color-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    for f in 0..6 {
        let mut text =
            String::from("ply\nformat ascii 1.0\nelement vertex 4\nproperty float x\nproperty float y\nproperty float z\nproperty float speed\nend_header\n");
        for k in 0..4 {
            text += &format!("{} {} 0 {}\n", f as f32 * 0.5, k, f * 10 + k);
        }
        std::fs::write(dir.join(format!("p_{f:04}.ply")), text).unwrap();
    }
    let ctx = egui::Context::default();
    let mut s = Session::new(&dev, &q);
    s.open(&ctx, vec![dir.clone()]);
    pump(&mut s, &ctx, &dev, &q, 0.0, |s| s.datasets.len() == 1 && s.datasets[0].object.is_some() && s.datasets[0].shown_frame().is_some());
    let ds = s.datasets[0].id;
    s.add_modifier(ds, None, NewModifier::Pathlines).unwrap();
    s.datasets[0].color_by = ColorBy::Attribute("speed".into());
    s.timeline.cur = 4;
    pump(&mut s, &ctx, &dev, &q, 0.0, |s| {
        s.datasets[0].paths_key.is_some_and(|k| k.0 == 4 && k.1 == 5) && s.datasets[0].paths.as_ref().is_some_and(|p| p.scalar.as_deref() == Some("speed"))
    });
    let lines = s.datasets[0].paths.as_ref().unwrap();
    // 4 particles x 5 frames, and the value of the last particle at the oldest frame is 3, at the newest 43.
    let values = &lines.attrs[0].values;
    assert_eq!(values.len(), 20);
    assert_eq!((values[15], values[19]), (3.0, 43.0), "the values the particle had at those times");
    let o = s.renderer.object(lines.object.unwrap()).unwrap();
    assert_eq!(o.style.color_mode, ColorMode::Scalar);
    assert_eq!(o.style.scalar_range, s.renderer.object(s.datasets[0].object.unwrap()).unwrap().style.scalar_range, "the same range as the particles");
    // A threshold of the dataset limits the lines to where the values were inside it, whatever the coloring.
    s.datasets[0].color_by = ColorBy::Solid;
    let th = s.add_modifier(ds, None, NewModifier::Threshold).unwrap();
    let ModifierKind::Threshold(t) = &mut s.datasets[0].modifiers.iter_mut().find(|m| m.id == th).unwrap().kind else { panic!() };
    (t.attribute, t.lo, t.hi) = (Some("speed".into()), 10.0, 30.0);
    pump(&mut s, &ctx, &dev, &q, 0.0, |s| {
        s.datasets[0].paths.as_ref().is_some_and(|p| s.renderer.object(p.object.unwrap()).unwrap().active_filter.as_deref() == Some("speed"))
    });
    let o = s.renderer.object(s.datasets[0].paths.as_ref().unwrap().object.unwrap()).unwrap();
    assert_eq!(o.threshold, Some([10.0, 30.0]));
    // Moving the range does not need the lines made again.
    let ModifierKind::Threshold(t) = &mut s.datasets[0].modifiers.iter_mut().find(|m| m.id == th).unwrap().kind else { panic!() };
    t.hi = 20.0;
    s.update(&ctx, &dev, &q, 0.0);
    let o = s.renderer.object(s.datasets[0].paths.as_ref().unwrap().object.unwrap()).unwrap();
    assert_eq!((o.active_filter.as_deref(), o.threshold), (Some("speed"), Some([10.0, 20.0])));
    // Without the threshold the lines are whole again.
    s.remove_modifier(ModOwner::Dataset(ds), th);
    s.update(&ctx, &dev, &q, 0.0);
    assert_eq!(s.renderer.object(s.datasets[0].paths.as_ref().unwrap().object.unwrap()).unwrap().threshold, None);
    // Colored by position, they follow too; a plain color is the one chosen for the lines.
    s.datasets[0].color_by = ColorBy::Coordinate(Axis::Y);
    pump(&mut s, &ctx, &dev, &q, 0.0, |s| {
        s.datasets[0].paths.is_some()
            && s.renderer.object(s.datasets[0].paths.as_ref().unwrap().object.unwrap()).unwrap().style.color_mode == ColorMode::Coordinate
    });
    s.datasets[0].color_by = ColorBy::Solid;
    pump(&mut s, &ctx, &dev, &q, 0.0, |s| {
        s.datasets[0].paths.is_some() && s.renderer.object(s.datasets[0].paths.as_ref().unwrap().object.unwrap()).unwrap().style.color_mode == ColorMode::Solid
    });
    std::fs::remove_dir_all(dir).ok();
}

#[test]
fn streaklines_follow_the_particles_that_pass_through_a_box() {
    let Some((dev, q)) = gpu() else { return };
    let dir = std::env::temp_dir().join(format!("kf-streaks-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    // 30 particles in a row along x, everything drifting one unit per frame; 12 frames.
    for f in 0..12 {
        let mut text = String::from("ply\nformat ascii 1.0\nelement vertex 30\nproperty float x\nproperty float y\nproperty float z\nend_header\n");
        for i in 0..30 {
            text += &format!("{} 0 0\n", i + f);
        }
        std::fs::write(dir.join(format!("s_{f:04}.ply")), text).unwrap();
    }
    let ctx = egui::Context::default();
    let mut s = Session::new(&dev, &q);
    s.open(&ctx, vec![dir.clone()]);
    pump(&mut s, &ctx, &dev, &q, 0.0, |s| s.datasets.len() == 1 && s.datasets[0].shown_frame().is_some());
    let ds = s.datasets[0].id;
    let id = s.add_modifier(ds, None, NewModifier::Streaklines).unwrap();
    let ModifierKind::Streaklines(st) = &mut s.datasets[0].modifiers.iter_mut().find(|m| m.id == id).unwrap().kind else { panic!() };
    // The box covers x = 10 .. 12.
    st.region.shape = ClipShape::Box { center: Vec3::new(11.0, 0.0, 0.0), size: Vec3::new(2.0, 2.0, 2.0) };
    (st.count, st.length) = (50, 4);
    // Jump in: the streaks are made from the frames before.
    s.timeline.cur = 8;
    pump(&mut s, &ctx, &dev, &q, 0.0, |s| s.datasets[0].streak_run.as_ref().is_some_and(|r| r.state.last == Some(8)) && s.datasets[0].streak_lines.is_some());
    let run = s.datasets[0].streak_run.as_ref().unwrap();
    // A particle that was in the box at frame 4 (x = 10 .. 12 -> i = 6 ..= 8) has its streak from there on.
    let m = run.state.members.iter().find(|m| m.index == 6).expect("particle 6 passed through");
    assert_eq!((m.entered, m.points.len()), (4, 5));
    assert!(run.state.members.iter().all(|m| 8 - m.entered <= 4), "streaks stay for 4 frames");
    assert!(s.renderer.object(s.datasets[0].streak_lines.as_ref().unwrap().object.unwrap()).unwrap().wanted());
    // One frame on is taken in at once from what is loaded.
    let before = run.state.version;
    s.timeline.cur = 9;
    pump(&mut s, &ctx, &dev, &q, 0.0, |s| s.datasets[0].streak_run.as_ref().is_some_and(|r| r.state.last == Some(9)));
    assert_ne!(s.datasets[0].streak_run.as_ref().unwrap().state.version, before);
    let members = &s.datasets[0].streak_run.as_ref().unwrap().state.members;
    assert!(members.iter().any(|m| m.index == 1 && m.entered == 9), "the particle that has just reached the box");
    assert!(members.iter().all(|m| m.index != 6), "and the one whose streak ran out is gone");
    // Playing, the streaks stay in step: the playhead does not run ahead of them.
    s.timeline.cur = 0;
    pump(&mut s, &ctx, &dev, &q, 0.0, |s| s.datasets[0].shown_frame() == Some(0) && s.datasets[0].streak_run.as_ref().is_some_and(|r| r.state.last == Some(0)));
    (s.timeline.playing, s.timeline.looping) = (true, false);
    let start = Instant::now();
    while s.timeline.playing {
        assert!(start.elapsed() < Duration::from_secs(30), "stalled at {}", s.timeline.cur);
        s.update(&ctx, &dev, &q, 0.1);
        let d = &s.datasets[0];
        assert!(d.streak_run.as_ref().unwrap().caught_up(d.shown_frame()), "behind at frame {:?}", d.shown_frame());
        std::thread::sleep(Duration::from_millis(1));
    }
    assert_eq!(s.datasets[0].streak_run.as_ref().unwrap().state.last, Some(11));
    // New settings stop what was reading for the old ones.
    let old = s.datasets[0].streak_run.as_ref().unwrap().cancel.clone();
    let ModifierKind::Streaklines(st) = &mut s.datasets[0].modifiers[0].kind else { panic!() };
    st.length = 6;
    s.update(&ctx, &dev, &q, 0.0);
    assert!(old.load(Ordering::Relaxed), "the old run is told to stop");
    assert!(!s.datasets[0].streak_run.as_ref().unwrap().building, "nothing is read until the settings settle");
    pump(&mut s, &ctx, &dev, &q, 0.0, |s| s.datasets[0].streak_run.as_ref().is_some_and(|r| r.state.last == Some(11)));
    // The particles can step aside.
    let parent = s.datasets[0].object.unwrap();
    assert!(!s.renderer.object(parent).unwrap().masked);
    let ModifierKind::Streaklines(st) = &mut s.datasets[0].modifiers[0].kind else { panic!() };
    st.show_particles = false;
    s.update(&ctx, &dev, &q, 0.0);
    assert!(s.renderer.object(parent).unwrap().masked);
    // Switched off, the lines go.
    s.datasets[0].modifiers[0].enabled = false;
    s.update(&ctx, &dev, &q, 0.0);
    assert!(s.datasets[0].streak_lines.is_none() && s.datasets[0].streak_run.is_none());
    std::fs::remove_dir_all(dir).ok();
}

#[test]
fn a_groups_modifiers_act_only_on_the_members_that_can_use_them() {
    let Some((dev, q)) = gpu() else { return };
    let dir = std::env::temp_dir().join(format!("kf-mixed-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    // A sequence of particles with a pressure, and a sequence of a triangle with a stress.
    for f in 0..3 {
        std::fs::write(dir.join(format!("p_{f:04}.ply")), format!("ply\nformat ascii 1.0\nelement vertex 2\nproperty float x\nproperty float y\nproperty float z\nproperty float pressure\nend_header\n0 0 {f} 1\n1 1 {f} 2\n")).unwrap();
        std::fs::write(dir.join(format!("m_{f:04}.ply")), format!("ply\nformat ascii 1.0\nelement vertex 3\nproperty float x\nproperty float y\nproperty float z\nproperty float stress\nelement face 1\nproperty list uchar int vertex_indices\nend_header\n0 0 {f} 1\n1 0 {f} 2\n0 1 {f} 3\n3 0 1 2\n")).unwrap();
    }
    let ctx = egui::Context::default();
    let mut s = Session::new(&dev, &q);
    s.open(&ctx, vec![dir.join("p_0000.ply"), dir.join("m_0000.ply")]);
    pump(&mut s, &ctx, &dev, &q, 0.0, |s| s.datasets.len() == 2 && s.datasets.iter().all(|d| d.object.is_some() && d.shown.is_some()));
    let points = s.datasets.iter().find(|d| d.is_points()).unwrap().id;
    let mesh = s.datasets.iter().find(|d| !d.is_points()).unwrap().id;
    let g = s.new_group();
    for d in [points, mesh] {
        s.assign_group(d, Some(g));
    }
    for which in [NewModifier::Pathlines, NewModifier::Streaklines] {
        s.add_modifier(ModOwner::Group(g), None, which).unwrap();
    }
    s.update(&ctx, &dev, &q, 0.0);
    let get = |s: &Session, id: u64| {
        let d = s.datasets.iter().find(|d| d.id == id).unwrap();
        let o = s.renderer.object(d.object.unwrap()).unwrap();
        (d.tracks_key.is_some(), d.streak_run.is_some(), o.active_filter.clone())
    };
    assert_eq!(get(&s, points), (true, true, None), "the particles get paths");
    assert_eq!(get(&s, mesh), (false, false, None), "the mesh does not");
    // A group's threshold on what only the particles have leaves the mesh's own threshold in charge of the mesh.
    let t = s.add_modifier(ModOwner::Group(g), None, NewModifier::Threshold).unwrap();
    let Some(Modifier { kind: ModifierKind::Threshold(x), .. }) = s.modifiers_of_mut(ModOwner::Group(g)).unwrap().iter_mut().find(|m| m.id == t) else {
        panic!()
    };
    x.attribute = Some("pressure".into());
    let own = s.add_modifier(mesh, None, NewModifier::Threshold).unwrap();
    s.update(&ctx, &dev, &q, 0.0);
    assert!(s.modifiers_of(mesh.into()).unwrap().iter().any(|m| m.id == own));
    assert_eq!(get(&s, points).2.as_deref(), Some("pressure"));
    assert_eq!(get(&s, mesh).2.as_deref(), Some("stress"));
    std::fs::remove_dir_all(dir).ok();
}

#[test]
fn a_calculator_computes_von_mises_and_q_from_tensors_in_a_file() {
    let Some((dev, q)) = gpu() else { return };
    let dir = std::env::temp_dir().join(format!("kf-tensor-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    // A stress as VTK writes a symmetric one (xx yy zz xy yz xz), and the gradient of a turning flow.
    let vtk = "# vtk DataFile Version 3.0\nt\nASCII\nDATASET POLYDATA\nPOINTS 2 float\n0 0 0 1 0 0\nVERTICES 2 4\n1 0\n1 1\nPOINT_DATA 2\nFIELD f 1\nstress 6 2 float\n7 0 0 0 0 0\n0 0 0 2 0 0\nTENSORS gradu float\n0 -2 0 2 0 0 0 0 0\n1 0 0 0 -1 0 0 0 0\n";
    std::fs::write(dir.join("t.vtk"), vtk).unwrap();
    let ctx = egui::Context::default();
    let mut s = Session::new(&dev, &q);
    s.open(&ctx, vec![dir.join("t.vtk")]);
    pump(&mut s, &ctx, &dev, &q, 0.0, |s| s.datasets[0].object.is_some());
    let ds = s.datasets[0].id;
    for (name, expr) in [("vm", "von_mises(stress)"), ("qc", "q_criterion(gradu)"), ("bad", "q_criterion(stress)"), ("none", "von_mises(strain)")] {
        let m = s.add_modifier(ds, None, NewModifier::Calculator).unwrap();
        let Some(Modifier { kind: ModifierKind::Calculator(c), .. }) = s.modifiers_of_mut(ds.into()).unwrap().iter_mut().find(|x| x.id == m) else { panic!() };
        (c.name, c.expr) = (name.into(), expr.into());
    }
    s.update(&ctx, &dev, &q, 0.0);
    s.update(&ctx, &dev, &q, 0.0);
    let values = |name: &str| s.datasets[0].shown_attr(name).map(|a| a.values.clone());
    let vm = values("vm").expect("computed");
    assert!(vm[0] == 7.0 && (vm[1] - 2.0 * 3f32.sqrt()).abs() < 1e-6, "{vm:?}");
    assert_eq!(values("qc"), Some(vec![4.0, -1.0]));
    assert_eq!((values("bad"), values("none")), (None, None));
    let errors: Vec<&str> = s.datasets[0].calcs.iter().filter_map(|c| c.error.as_deref()).collect();
    assert!(errors.len() == 2 && errors[0].contains("all 9") && errors[1].contains("no tensor called strain"), "{errors:?}");
    std::fs::remove_dir_all(dir).ok();
}
