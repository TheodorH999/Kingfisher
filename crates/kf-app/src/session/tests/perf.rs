//! Timings of the whole session on a big volume (a structured grid, say): reading it, showing it, and the modifiers that cut
//! through it. Not a test of anything: it is run by hand and prints a table.
//!
//! `KF_PERF_FILE=/path/to/grid.vtk cargo test -p kf-app --release perf_ -- --ignored --nocapture`
use super::*;

/// The memory the process has taken at most, in MB.
fn peak_mb() -> f64 {
    let out = std::process::Command::new("ps").args(["-o", "rss=", "-p", &std::process::id().to_string()]).output().ok();
    out.and_then(|o| String::from_utf8_lossy(&o.stdout).trim().parse::<f64>().ok()).map_or(f64::NAN, |kb| kb / 1024.0)
}

#[test]
#[ignore]
fn perf_a_big_volume_in_the_session() {
    let Some(file) = std::env::var_os("KF_PERF_FILE") else { return };
    let Some((dev, q)) = gpu() else { return };
    let ctx = egui::Context::default();
    let mut s = Session::new(&dev, &q);
    println!("start                            {:7.0} MB", peak_mb());
    let t = Instant::now();
    s.open(&ctx, vec![PathBuf::from(file)]);
    pump(&mut s, &ctx, &dev, &q, 0.0, |s| s.datasets.first().is_some_and(|d| d.object.is_some()));
    println!("open, until it is shown          {:7.0} ms   {:7.0} MB", t.elapsed().as_secs_f64() * 1000.0, peak_mb());
    let ds = s.datasets[0].id;
    let (cells, points) = s.datasets[0].active_volume().map_or((0, 0), |v| (v.cell_count(), v.positions.len()));
    println!("{cells} cells, {points} points, attributes {:?}", s.datasets[0].attr_names);
    let attr = s.datasets[0].attr_names.first().cloned();
    // A frame with nothing changed: what showing the scene costs.
    let steady = |s: &mut Session, label: &str| {
        s.update(&ctx, &dev, &q, 0.0);
        let t = Instant::now();
        for _ in 0..5 {
            s.update(&ctx, &dev, &q, 0.0);
        }
        println!("  {label:30} a frame later {:7.1} ms", t.elapsed().as_secs_f64() * 200.0);
    };
    steady(&mut s, "no modifier");
    let step = |s: &mut Session, label: &str, kind: NewModifier, setup: &dyn Fn(&mut Modifier)| {
        let t = Instant::now();
        let m = s.add_modifier(ds, None, kind).expect("added");
        if let Some(x) = s.modifiers_of_mut(ds.into()).unwrap().iter_mut().find(|x| x.id == m) {
            setup(x);
        }
        s.update(&ctx, &dev, &q, 0.0);
        println!("{label:32} first update {:7.0} ms   {:7.0} MB", t.elapsed().as_secs_f64() * 1000.0, peak_mb());
        steady(s, label);
        s.remove_modifier(ds, m);
        s.update(&ctx, &dev, &q, 0.0);
    };
    step(&mut s, "slice", NewModifier::Slice, &|_| {});
    step(&mut s, "clip plane", NewModifier::ClipPlane, &|_| {});
    if let Some(a) = attr.clone() {
        step(&mut s, "isosurface (middle value)", NewModifier::Isosurface, &|m| {
            if let ModifierKind::Isosurface(x) = &mut m.kind {
                x.attribute = Some(a.clone());
                x.levels = vec![IsoLevel { value: 0.5, opacity: 1.0 }];
            }
        });
        step(&mut s, "gradient", NewModifier::Gradient, &|m| {
            if let ModifierKind::Gradient(g) = &mut m.kind {
                g.attribute = Some(a.clone());
            }
        });
    }
    step(&mut s, "quality", NewModifier::Quality, &|_| {});
    step(&mut s, "size", NewModifier::Size, &|_| {});
    if let Some(a) = attr {
        let range = s.datasets[0].attribute_ranges().into_iter().find(|r| r.0 == a).map(|r| r.1).unwrap_or((0.0, 1.0));
        let middle = (range.0 + range.1) * 0.5;
        step(&mut s, "threshold (upper half)", NewModifier::Threshold, &|m| {
            if let ModifierKind::Threshold(t) = &mut m.kind {
                (t.attribute, t.lo, t.hi) = (Some(a.clone()), middle, range.1);
            }
        });
        step(&mut s, "integral over the cells", NewModifier::Integrate, &|m| {
            if let ModifierKind::Integrate(x) = &mut m.kind {
                x.attribute = Some(a.clone());
            }
        });
        step(&mut s, "integral over a plane", NewModifier::Integrate, &|m| {
            if let ModifierKind::Integrate(x) = &mut m.kind {
                x.attribute = Some(a.clone());
                x.over = IntegrateOver::Plane { origin: Vec3::splat(0.5), normal: Vec3::X };
            }
        });
        step(&mut s, "integral over an iso-surface", NewModifier::Integrate, &|m| {
            if let ModifierKind::Integrate(x) = &mut m.kind {
                x.attribute = Some(a.clone());
                x.over = IntegrateOver::Iso { attribute: Some(a.clone()), level: middle };
            }
        });
    }
}

/// What stepping through the frames of a sequence costs the main thread with each modifier on: the time of the `update`
/// calls from asking for a frame until it is shown. The frames are all loaded first, so this is the work on the
/// modifiers and the upload, not reading the files.
///
/// `KF_PERF_SEQ=/path/to/folder cargo test -p kf-app --release perf_playback -- --ignored --nocapture`
#[test]
#[ignore]
fn perf_playback_of_a_sequence() {
    let Some(folder) = std::env::var_os("KF_PERF_SEQ") else { return };
    let Some((dev, q)) = gpu() else { return };
    let ctx = egui::Context::default();
    let mut s = Session::new(&dev, &q);
    s.open(&ctx, vec![PathBuf::from(folder)]);
    pump(&mut s, &ctx, &dev, &q, 0.0, |s| s.datasets.first().is_some_and(|d| d.object.is_some()));
    let frames = s.timeline.times.len();
    let ds = s.datasets[0].id;
    println!("{frames} frames; attributes {:?}", s.datasets[0].attr_names);
    // Ask for frame `i` and wait for it: the time the main thread spent, in milliseconds.
    let show = |s: &mut Session, i: usize| -> f64 {
        s.timeline.cur = i;
        let mut spent = Duration::ZERO;
        let start = Instant::now();
        loop {
            let t = Instant::now();
            s.update(&ctx, &dev, &q, 0.0);
            spent += t.elapsed();
            let d = &s.datasets[0];
            if d.shown_frame() == Some(i) && !s.timeline.buffering {
                break;
            }
            assert!(start.elapsed() < Duration::from_secs(120), "frame {i} never came");
            std::thread::sleep(Duration::from_millis(1));
        }
        spent.as_secs_f64() * 1000.0
    };
    // Every frame once, so that they are all in memory.
    for i in 0..frames {
        show(&mut s, i);
    }
    let cycle = |s: &mut Session, label: &str| {
        for i in 0..frames {
            show(s, i); // (the modifier's own first run, and what it keeps from frame to frame)
        }
        let times: Vec<f64> = (0..frames).map(|i| show(s, (i + 1) % frames)).collect();
        let (mean, worst) = (times.iter().sum::<f64>() / times.len() as f64, times.iter().copied().fold(0.0, f64::max));
        println!("{label:34} {mean:8.1} ms a frame   worst {worst:8.1} ms   {:6.1} fps at best", 1000.0 / mean.max(0.01));
    };
    cycle(&mut s, "no modifier");
    let attrs = s.datasets[0].attr_names.clone();
    let scalar = attrs.iter().find(|n| !n.starts_with('v') && !n.ends_with("magnitude")).cloned();
    let range = scalar.as_ref().and_then(|a| s.datasets[0].attribute_ranges().into_iter().find(|r| r.0 == *a)).map_or((0.0, 1.0), |r| r.1);
    let middle = (range.0 + range.1) * 0.5;
    let kinds = [
        NewModifier::Slice,
        NewModifier::ClipPlane,
        NewModifier::Quality,
        NewModifier::Size,
        NewModifier::Threshold,
        NewModifier::Integrate,
        NewModifier::Gradient,
        NewModifier::Isosurface,
        NewModifier::Glyphs,
        NewModifier::Streamlines,
        NewModifier::Displace,
        NewModifier::Pathlines,
        NewModifier::Outliers,
        NewModifier::FaceOrientation,
        NewModifier::Calculator,
    ];
    for kind in kinds {
        if !dataset_fits(&s.datasets[0], kind) {
            continue;
        }
        let Some(m) = s.add_modifier(ds, None, kind) else { continue };
        if let Some(x) = s.modifiers_of_mut(ds.into()).unwrap().iter_mut().find(|x| x.id == m) {
            match &mut x.kind {
                ModifierKind::Threshold(t) => (t.attribute, t.lo, t.hi) = (scalar.clone(), middle, range.1),
                ModifierKind::Isosurface(i) => {
                    i.attribute = scalar.clone();
                    i.levels = vec![IsoLevel { value: middle, opacity: 1.0 }];
                }
                ModifierKind::Integrate(i) => i.over = IntegrateOver::Data,
                _ => {}
            }
        }
        cycle(&mut s, &format!("{:?}", kind));
        s.remove_modifier(ds, m);
        s.update(&ctx, &dev, &q, 0.0);
    }
}
