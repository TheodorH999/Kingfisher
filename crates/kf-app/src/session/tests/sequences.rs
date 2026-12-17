//! Frames, the timeline, the cache and how frames are colored.
use super::*;

#[test]
fn a_sequence_whose_mesh_changes_shows_each_frames_own_mesh() {
    let Some((dev, q)) = gpu() else { return };
    let dir = std::env::temp_dir().join(format!("kf-remesh-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    // Frame 1: two tetrahedra with a shared face (5 points). Frame 2: one tetrahedron (4 points). Frame 3: as frame 1, higher up.
    let vtu = |points: &[[f32; 3]], tets: &[[usize; 4]], lift: f32| {
        let list = |v: Vec<String>| v.join(" ");
        let coords = list(points.iter().flat_map(|p| [p[0], p[1], p[2] + lift]).map(|v| v.to_string()).collect());
        let conn = list(tets.iter().flatten().map(|v| v.to_string()).collect());
        let ends = list((1..=tets.len()).map(|k| (4 * k).to_string()).collect());
        let types = list(tets.iter().map(|_| "10".to_string()).collect());
        let pressure = list(points.iter().enumerate().map(|(i, _)| i.to_string()).collect());
        format!(
            "<?xml version=\"1.0\"?><VTKFile type=\"UnstructuredGrid\" version=\"0.1\"><UnstructuredGrid><Piece NumberOfPoints=\"{}\" NumberOfCells=\"{}\">\
            <PointData><DataArray type=\"Float32\" Name=\"pressure\" format=\"ascii\">{pressure}</DataArray></PointData>\
            <Points><DataArray type=\"Float32\" NumberOfComponents=\"3\" format=\"ascii\">{coords}</DataArray></Points>\
            <Cells><DataArray type=\"Int32\" Name=\"connectivity\" format=\"ascii\">{conn}</DataArray><DataArray type=\"Int32\" Name=\"offsets\" format=\"ascii\">{ends}</DataArray><DataArray type=\"UInt8\" Name=\"types\" format=\"ascii\">{types}</DataArray></Cells>\
            </Piece></UnstructuredGrid></VTKFile>",
            points.len(),
            tets.len()
        )
    };
    let five = [[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0], [1.0, 1.0, 1.0]];
    std::fs::write(dir.join("step_0001.vtu"), vtu(&five, &[[0, 1, 2, 3], [1, 2, 3, 4]], 0.0)).unwrap();
    std::fs::write(dir.join("step_0002.vtu"), vtu(&five[..4], &[[0, 1, 2, 3]], 0.0)).unwrap();
    std::fs::write(dir.join("step_0003.vtu"), vtu(&five, &[[0, 1, 2, 3], [1, 2, 3, 4]], 5.0)).unwrap();
    let ctx = egui::Context::default();
    let mut s = Session::new(&dev, &q);
    s.open(&ctx, vec![dir.clone()]);
    pump(&mut s, &ctx, &dev, &q, 0.0, |s| s.datasets[0].object.is_some());
    let obj = s.datasets[0].object.unwrap();
    let shown = |s: &mut Session, frame: usize| {
        s.timeline.cur = frame;
        pump(s, &ctx, &dev, &q, 0.0, |s| s.datasets[0].shown == Some(frame));
        s.update(&ctx, &dev, &q, 0.0);
        let indices = s.datasets[0].topology.as_ref().and_then(|t| t.indices.clone()).unwrap();
        (s.renderer.read_positions(&dev, &q, obj).unwrap(), indices.len() / 3, s.renderer.object(obj).unwrap().bounds.max.z)
    };
    let (p, tris, _) = shown(&mut s, 0);
    assert_eq!((p.len(), tris), (5, 6));
    // The next frame has another number of points and faces, and none is skipped.
    let (p, tris, _) = shown(&mut s, 1);
    assert_eq!((p.len(), tris), (4, 4));
    assert!(s.datasets[0].failed.is_empty(), "{:?}", s.datasets[0].failed);
    // Back to the first mesh, and on to one that has the same connectivity but is elsewhere.
    assert_eq!(shown(&mut s, 0).1, 6);
    let (p, tris, top) = shown(&mut s, 2);
    assert_eq!((p.len(), tris), (5, 6));
    assert!((top - 6.0).abs() < 1e-5, "{top}");
    // A clip cuts through the cells of the frame shown, not those of another.
    let ds = s.datasets[0].id;
    let clip = s.add_clip_plane(ds).unwrap();
    let m = s.modifiers_of_mut(ds.into()).unwrap().iter_mut().find(|m| m.id == clip).unwrap();
    let ModifierKind::ClipPlane(c) = &mut m.kind else { panic!() };
    (c.origin, c.normal) = (Vec3::new(0.3, 0.3, 0.3), Vec3::X);
    let cut = |s: &mut Session, frame: usize| {
        shown(s, frame);
        s.update(&ctx, &dev, &q, 0.0);
        let cap = s.datasets[0].cap.as_ref().and_then(|c| c.object).expect("a cut face");
        s.renderer.object(cap).unwrap().bounds
    };
    let (first, second, lifted) = (cut(&mut s, 0), cut(&mut s, 1), cut(&mut s, 2));
    assert!(first.max.z > 0.0 && (first.min, first.max) != (second.min, second.max), "{first:?} {second:?}");
    assert!(lifted.min.z >= 5.0, "{lifted:?}");
    // It can be drawn after all that.
    let image = s.renderer.render_to_rgba(&dev, &q, &kf_render::Camera::default(), [64, 64], false);
    assert_eq!(image.len(), 64 * 64 * 4);
    std::fs::remove_dir_all(dir).ok();
}

#[test]
fn memory_pressure_stops_loading_drops_the_cache_and_pauses_playback() {
    let Some((dir, dev, q)) = setup() else { return };
    let ctx = egui::Context::default();
    let mut s = Session::new(&dev, &q);
    s.open(&ctx, vec![dir.join("particles")]);
    pump(&mut s, &ctx, &dev, &q, 0.0, |s| s.datasets[0].object.is_some());
    // Let the neighbours of the first frame arrive.
    pump(&mut s, &ctx, &dev, &q, 0.0, |s| s.datasets[0].cache.len() >= 4);
    s.timeline.playing = true;
    s.memory_pressure = true;
    s.update(&ctx, &dev, &q, 0.0);
    assert!(!s.timeline.playing, "playback pauses");
    assert_eq!(s.datasets[0].cache.len(), 1, "only the frame on screen is kept");
    // Nothing new is requested while the pressure lasts.
    for _ in 0..50 {
        s.update(&ctx, &dev, &q, 0.0);
        std::thread::sleep(Duration::from_millis(2));
    }
    assert_eq!((s.loading_count(), s.datasets[0].cache.len()), (0, 1));
    // When it passes, loading picks up again.
    s.memory_pressure = false;
    pump(&mut s, &ctx, &dev, &q, 0.0, |s| s.datasets[0].cache.len() >= 3);
}

#[test]
fn a_long_step_does_not_make_the_playback_jump_over_frames() {
    let Some((_, dev, q)) = setup() else { return };
    let mut s = Session::new(&dev, &q);
    s.timeline.times = (0..20).collect();
    s.timeline.playing = true;
    s.timeline.fps = 30.0;
    // A hitch of a quarter of a second is seven frames of time, but every frame is shown in turn.
    s.advance_time(0.25);
    assert_eq!(s.timeline.cur, 1);
    s.advance_time(0.0);
    assert_eq!(s.timeline.cur, 2, "what is left over is played at the next step");
    s.advance_time(0.0);
    assert_eq!(s.timeline.cur, 2, "and no more than one frame of it");
}

#[test]
fn a_removed_dataset_comes_back_with_undo_as_it_was() {
    let Some((dir, dev, q)) = setup() else { return };
    let ctx = egui::Context::default();
    let mut s = Session::new(&dev, &q);
    s.open(&ctx, vec![dir.join("particles")]);
    pump(&mut s, &ctx, &dev, &q, 0.0, |s| s.datasets[0].object.is_some());
    let (id, with) = (s.datasets[0].id, s.edit_state());
    s.datasets[0].name = "mine".into();
    let named = s.edit_state();
    s.remove(id);
    assert!(s.datasets.is_empty() && s.removed == [id]);
    let without = s.edit_state();
    assert!(without.datasets.is_empty());
    // Undo: it is there again at once, under its own id, and shows as loaded once it has.
    s.apply_edit_state(&named);
    assert_eq!(s.datasets.iter().map(|d| d.id).collect::<Vec<_>>(), [id]);
    assert_eq!(s.shape_key(), vec![(id, true)], "not a change of the history while it loads");
    assert_eq!(s.edit_state(), named, "and the state is the same while it loads");
    pump(&mut s, &ctx, &dev, &q, 0.0, |s| s.datasets[0].object.is_some());
    assert_eq!((s.datasets[0].name.as_str(), s.shape_key()), ("mine", vec![(id, true)]));
    assert_eq!(s.edit_state(), named, "and when it has");
    assert_ne!(with, named);
    // Redo: gone again.
    s.apply_edit_state(&without);
    assert!(s.datasets.is_empty());
    let _ = dir; // (the shared test data stays)
}

#[test]
fn start_and_end_limit_where_the_timeline_plays_and_jumps() {
    let mut tl = Timeline::new();
    tl.times = vec![10, 20, 30, 40, 50, 60];
    assert_eq!(tl.range(), (0, 5), "the whole sequence by default");
    tl.start = Some(20);
    tl.end = Some(45); // between two frames: the last one at or before it
    assert_eq!(tl.range(), (1, 3));
    tl.cur = 3;
    tl.step(1);
    assert_eq!(tl.cur, 1, "looping wraps within the range");
    tl.looping = false;
    tl.cur = 3;
    tl.step(1);
    assert_eq!(tl.cur, 3, "and stepping stops at its end");
    tl.go_last();
    assert_eq!(tl.cur, 3);
    tl.go_first();
    assert_eq!(tl.cur, 1);
    // Outside the range (scrubbed there) stepping works on the whole sequence.
    tl.cur = 5;
    tl.step(-1);
    assert_eq!(tl.cur, 4);
    assert_eq!(tl.index_at(-1), None, "no wrapping while not looping");
    tl.looping = true;
    tl.cur = 2;
    assert_eq!((tl.index_at(4), tl.index_at(0)), (Some(1), Some(3)), "one past the end of 1..=3 is the start; one before the start is the end");
    // A start after the end is made into a single frame.
    tl.start = Some(50);
    tl.end = Some(20);
    assert_eq!(tl.range(), (4, 4));
    // The frame field picks the nearest frame.
    assert_eq!((tl.nearest(5), tl.nearest(24), tl.nearest(26), tl.nearest(1000)), (0, 1, 2, 5));
}

#[test]
fn the_timeline_can_jump_to_either_end() {
    let mut tl = Timeline::new();
    tl.go_last();
    assert_eq!(tl.cur, 0, "no frames: nothing to go to");
    tl.times = vec![10, 20, 30, 40];
    tl.cur = 2;
    tl.acc = 0.7;
    tl.go_last();
    assert_eq!((tl.cur, tl.acc), (3, 0.0));
    tl.go_first();
    assert_eq!(tl.cur, 0);
    tl.looping = false;
    tl.step(-1);
    assert_eq!(tl.cur, 0, "stepping stays within the sequence when not looping");
}

#[test]
fn the_timeline_counts_only_the_sequences_that_are_shown() {
    let Some((dev, q)) = gpu() else { return };
    let dir = std::env::temp_dir().join(format!("kf-times-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let ply = "ply\nformat ascii 1.0\nelement vertex 1\nproperty float x\nproperty float y\nproperty float z\nend_header\n0 0 0\n";
    let mut files = vec![];
    for (name, n) in [("short", 3), ("long", 8)] {
        for i in 1..=n {
            let f = dir.join(format!("{name}_{i:04}.ply"));
            std::fs::write(&f, ply).unwrap();
            files.push(f);
        }
    }
    let ctx = egui::Context::default();
    let mut s = Session::new(&dev, &q);
    s.open(&ctx, files);
    pump(&mut s, &ctx, &dev, &q, 0.0, |s| s.datasets.len() == 2 && s.datasets.iter().all(|d| d.object.is_some()));
    assert_eq!(s.timeline.times.len(), 8, "both together: the longest sets the length");
    let long = s.datasets.iter().find(|d| d.frames.len() == 8).unwrap().object.unwrap();
    s.timeline.cur = 1;
    // Hide the long one: the timeline is as long as the short one, and stays on the same frame number.
    s.renderer.object_mut(long).unwrap().style.visible = false;
    s.update(&ctx, &dev, &q, 0.0);
    assert_eq!(s.timeline.times.len(), 3);
    assert_eq!(s.timeline.current_time(), Some(s.timeline.times[1]));
    // Show it again.
    s.renderer.object_mut(long).unwrap().style.visible = true;
    s.update(&ctx, &dev, &q, 0.0);
    assert_eq!(s.timeline.times.len(), 8);
    // A hidden group hides its sequences from the timeline too.
    let g = s.new_group();
    let long_id = s.datasets.iter().find(|d| d.frames.len() == 8).unwrap().id;
    s.assign_group(long_id, Some(g));
    s.groups.iter_mut().find(|x| x.id == g).unwrap().visible = false;
    s.update(&ctx, &dev, &q, 0.0);
    s.update(&ctx, &dev, &q, 0.0);
    assert_eq!(s.timeline.times.len(), 3, "a hidden group's sequences do not count");
    // With nothing shown at all the timeline stays (no flicker when toggling): hidden sequences count then.
    let short = s.datasets.iter().find(|d| d.frames.len() == 3).unwrap().object.unwrap();
    s.renderer.object_mut(short).unwrap().style.visible = false;
    s.update(&ctx, &dev, &q, 0.0);
    s.update(&ctx, &dev, &q, 0.0);
    assert_eq!(s.timeline.times.len(), 8, "nothing shown: the timeline does not vanish");
    s.renderer.object_mut(short).unwrap().style.visible = true;
    s.update(&ctx, &dev, &q, 0.0);
    assert_eq!(s.timeline.times.len(), 3);
    let _ = dir; // (the shared test data stays)
}

#[test]
fn load_stats_report_what_loading_costs_and_how_fast_frames_come_in() {
    let mut st = LoadStats::default();
    assert_eq!(st.lines(0), "", "nothing to say before the first frame");
    assert_eq!(st.rates(), (0.0, 0.0));
    for _ in 0..4 {
        st.loaded(0.080, 25_000_000);
    }
    st.uploaded(4.0);
    assert!((st.decode_ms - 80.0).abs() < 1e-3 && (st.upload_ms - 4.0).abs() < 1e-3);
    let (frames, bytes) = st.rates();
    assert!((frames - 4.0).abs() < 0.01 && (bytes - 100e6).abs() < 1e3, "four frames of 25 MB within the last second: {frames} {bytes}");
    let text = st.lines(3);
    assert!(text.contains("4.0 frames/s") && text.contains("100 MB/s") && text.contains("80 ms") && text.contains("3 in flight"), "{text}");
    assert!(text.contains("waiting for data 0%"), "nothing waited yet: {text}");
    for _ in 0..60 {
        st.waited(true);
    }
    assert!(st.waiting > 0.9 && st.lines(0).contains("waiting for data 9"), "{}", st.waiting);
    for _ in 0..200 {
        st.waited(false);
    }
    assert!(st.lines(0).contains("waiting for data 0%"), "and it fades again");
    assert_eq!(st.lines(0).lines().count(), st.lines(5).lines().count(), "the same number of lines whatever is going on");
}

#[test]
fn cache_respects_budget_and_never_drops_shown_frame() {
    let Some((dir, dev, q)) = setup() else { return };
    let ctx = egui::Context::default();
    let mut s = Session::new(&dev, &q);
    s.timeline.budget_gb = 0.006; // ~6 MB; a wave frame is 200k points * 12 B = 2.4 MB
    s.open(&ctx, vec![dir.join("wave")]);
    pump(&mut s, &ctx, &dev, &q, 0.0, |s| s.datasets[0].object.is_some());
    s.timeline.playing = true;
    let start = Instant::now();
    let mut max_cached = 0;
    while s.timeline.cur < 40 {
        assert!(start.elapsed() < Duration::from_secs(60), "stalled");
        s.update(&ctx, &dev, &q, 0.1);
        max_cached = max_cached.max(s.cached_bytes());
        std::thread::sleep(Duration::from_millis(1));
    }
    // Budget plus the frames currently in flight / protected.
    assert!(max_cached <= 6 * 1024 * 1024 + 4 * 2_400_000, "cache grew to {max_cached} bytes");
}

#[test]
fn mesh_sequence_updates_in_place_and_scan_gives_union_bounds() {
    let Some((dir, dev, q)) = setup() else { return };
    let ctx = egui::Context::default();
    let mut s = Session::new(&dev, &q);
    s.open(&ctx, vec![dir.join("twist/twist_017.stl")]); // single file -> siblings auto-detected
    assert_eq!(s.datasets[0].frames.len(), 40);
    pump(&mut s, &ctx, &dev, &q, 0.0, |s| s.datasets[0].object.is_some());
    let first = s.datasets[0].bounds_union;
    s.start_scan(&ctx, s.datasets[0].id);
    pump(&mut s, &ctx, &dev, &q, 0.0, |s| matches!(s.datasets[0].scan, Scan::Done));
    let all = s.datasets[0].bounds_union;
    assert!(all.max.x >= first.max.x && all.min.z <= first.min.z);
    assert!(s.datasets[0].failed.is_empty(), "{:?}", s.datasets[0].failed);
    s.timeline.cur = 20;
    pump(&mut s, &ctx, &dev, &q, 0.0, |s| s.datasets[0].shown_frame() == Some(20));
}

#[test]
fn big_sequence_playback_and_upload_cost() {
    let Some((dir, dev, q)) = setup() else { return };
    if !dir.join("big").exists() {
        eprintln!("skipped: generate with --big");
        return;
    }
    let ctx = egui::Context::default();
    let mut s = Session::new(&dev, &q);
    s.timeline.budget_gb = 0.5; // room for ~4 frames of 120 MB
    s.open(&ctx, vec![dir.join("big")]);
    pump(&mut s, &ctx, &dev, &q, 0.0, |s| s.datasets[0].object.is_some());
    s.timeline.playing = true;
    s.timeline.fps = 5.0;
    let (mut worst, mut buffering_ticks, mut ticks) = (Duration::ZERO, 0, 0);
    let (mut max_cached, mut wrapped, mut prev) = (0, false, s.timeline.cur);
    let start = Instant::now();
    while !wrapped {
        assert!(start.elapsed() < Duration::from_secs(120), "stalled");
        let t = Instant::now();
        s.update(&ctx, &dev, &q, 0.05);
        worst = worst.max(t.elapsed());
        ticks += 1;
        buffering_ticks += s.timeline.buffering as u32;
        max_cached = max_cached.max(s.cached_bytes());
        wrapped = prev == 5 && s.timeline.cur == 0;
        prev = s.timeline.cur;
        std::thread::sleep(Duration::from_millis(5));
    }
    eprintln!(
        "big: {} ticks in {:.1?}, worst update() {:.1?}, buffering ticks {}, max cache {} MB",
        ticks,
        start.elapsed(),
        worst,
        buffering_ticks,
        max_cached >> 20
    );
    assert!(max_cached < (0.5 * 1024.0 * 1024.0 * 1024.0) as usize + 3 * 120_000_000);
}

/// Renders frames to PNGs when KF_OUT is set, for visual inspection.
#[test]
fn render_sequence_frames_to_png() {
    let (Some((dir, dev, q)), Some(out)) = (setup(), std::env::var_os("KF_OUT")) else { return };
    let out = PathBuf::from(out);
    let ctx = egui::Context::default();
    let mut s = Session::new(&dev, &q);
    let vp = kf_render::Viewport::new(&dev, [640, 480]);
    s.open(&ctx, vec![dir.join("twist"), dir.join("wave")]);
    assert_eq!(s.datasets.len(), 2);
    pump(&mut s, &ctx, &dev, &q, 0.0, |s| s.datasets.iter().all(|d| d.object.is_some()));
    // Show only one dataset at a time.
    for (name, ds_idx, frames) in [("twist", 0usize, [0usize, 10, 20]), ("wave", 1, [0, 15, 30])] {
        let other = s.datasets[1 - ds_idx].object.unwrap();
        s.renderer.object_mut(other).unwrap().style.visible = false;
        let me = s.datasets[ds_idx].object.unwrap();
        s.renderer.object_mut(me).unwrap().style.visible = true;
        let mut cam = kf_render::Camera::default();
        cam.fit(&s.renderer.scene_bounds());
        for f in frames {
            // Time index of that frame number.
            s.timeline.cur = s.timeline.times.partition_point(|&t| t < s.datasets[ds_idx].frames[f].number);
            pump(&mut s, &ctx, &dev, &q, 0.0, |s| s.datasets[ds_idx].shown_frame() == Some(f));
            s.renderer.render(&dev, &q, &vp, &cam);
            save_png(&dev, &q, &vp, &out.join(format!("{name}_{f:03}.png")));
        }
    }
}

#[test]
fn point_count_may_change_between_frames() {
    let Some((dir, dev, q)) = setup() else { return };
    let ctx = egui::Context::default();
    let mut s = Session::new(&dev, &q);
    s.open(&ctx, vec![dir.join("particles")]);
    assert_eq!(s.datasets[0].frames.len(), 10);
    pump(&mut s, &ctx, &dev, &q, 0.0, |s| s.datasets[0].object.is_some());
    s.need_fit = false;
    let expect = |f: usize| match f {
        1 => 1,
        6 => 0,
        _ => 1000 * (f - 1) + 11,
    };
    for f in 1..=10usize {
        s.timeline.cur = f - 1;
        pump(&mut s, &ctx, &dev, &q, 0.0, |s| s.datasets[0].shown_frame() == Some(f - 1));
        assert_eq!(s.datasets[0].shown_count, expect(f), "frame {f}");
        if f == 2 {
            assert!(s.need_fit, "should refit once the cloud has real extent");
        }
        if f == 2 {
            s.need_fit = false;
        }
    }
    assert!(s.datasets[0].failed.is_empty(), "{:?}", s.datasets[0].failed);
    // And back down to the single-point frame (buffers shrink logically, no realloc needed).
    s.timeline.cur = 0;
    pump(&mut s, &ctx, &dev, &q, 0.0, |s| s.datasets[0].shown_frame() == Some(0));
    assert_eq!(s.datasets[0].shown_count, 1);
    // Looping back through the degenerate first frame must not move the camera again.
    s.need_fit = false;
    for f in [1usize, 2, 7, 0, 1, 2] {
        s.timeline.cur = f;
        pump(&mut s, &ctx, &dev, &q, 0.0, |s| s.datasets[0].shown_frame() == Some(f));
    }
    assert!(!s.need_fit, "camera refit on loop");
}

#[test]
fn scalar_coloring_follows_frames_and_range_modes() {
    let Some((dir, dev, q)) = setup() else { return };
    let ctx = egui::Context::default();
    let mut s = Session::new(&dev, &q);
    s.open(&ctx, vec![dir.join("particles"), dir.join("sphere_scalar.ply")]);
    pump(&mut s, &ctx, &dev, &q, 0.0, |s| s.datasets.len() == 2 && s.datasets.iter().all(|d| d.object.is_some()));
    let (pi, si) = (s.datasets.iter().position(|d| d.is_animated()).unwrap(), s.datasets.iter().position(|d| !d.is_animated()).unwrap());
    assert_eq!(s.datasets[pi].attr_names, vec!["speed", "age"]);
    assert_eq!(s.datasets[si].attr_names, vec!["temperature"]);

    // Static dataset: attribute values come from the kept copy.
    s.datasets[si].color_by = ColorBy::Attribute("temperature".into());
    pump(&mut s, &ctx, &dev, &q, 0.0, |s| s.datasets[si].applied == Some(ColorBy::Attribute("temperature".into())));
    let o = s.renderer.object(s.datasets[si].object.unwrap()).unwrap();
    assert_eq!(o.style.color_mode, ColorMode::Scalar);
    assert_eq!(o.active_scalar.as_deref(), Some("temperature"));
    let (lo, hi) = s.datasets[si].attr_ranges["temperature"];
    assert_eq!(o.style.scalar_range, [lo, hi]);
    assert!((hi - lo) > 40.0, "temperature spans z*10 over about -3..3: {lo}..{hi}");
    let bar = s.colorbar(s.datasets[si].id).expect("colorbar for scalar mode");
    assert_eq!((bar.title.as_str(), bar.lo, bar.hi), ("temperature", lo, hi));

    // Animated dataset: the range follows the frame being shown ...
    let pid = s.datasets[pi].id;
    s.datasets[pi].color_by = ColorBy::Attribute("speed".into());
    let range_at = |s: &mut Session, f: usize| {
        s.timeline.cur = f;
        pump(s, &ctx, &dev, &q, 0.0, |s| s.datasets[pi].shown_frame() == Some(f));
        pump(s, &ctx, &dev, &q, 0.0, |s| s.datasets[pi].applied == Some(ColorBy::Attribute("speed".into())));
        s.update(&ctx, &dev, &q, 0.0);
        s.renderer.object(s.datasets[pi].object.unwrap()).unwrap().style.scalar_range
    };
    let r1 = range_at(&mut s, 1);
    let r8 = range_at(&mut s, 8);
    assert!(r8[1] > r1[1] * 2.0, "frame 9 is more spread out than frame 2: {r1:?} vs {r8:?}");
    // ... and each equals that frame's own min/max.
    assert!(r1[0] >= 0.0 && r1[0] < r1[1]);

    // ... the locked range is the union after a scan ...
    s.datasets[pi].lock_range = true;
    s.start_scan(&ctx, pid);
    pump(&mut s, &ctx, &dev, &q, 0.0, |s| matches!(s.datasets[pi].scan, Scan::Done));
    let (ulo, uhi) = s.datasets[pi].attr_ranges["speed"];
    let locked = range_at(&mut s, 1);
    assert_eq!(locked, [ulo, uhi]);
    assert!(uhi >= r8[1] && ulo <= r1[0]);
    assert_eq!(range_at(&mut s, 8), [ulo, uhi], "locked range must not change between frames");

    // ... and a manual range wins over both.
    s.datasets[pi].manual_range = Some([0.0, 5.0]);
    assert_eq!(range_at(&mut s, 3), [0.0, 5.0]);

    // Switching away and back re-uploads the attribute.
    s.datasets[pi].color_by = ColorBy::Coordinate(Axis::X);
    pump(&mut s, &ctx, &dev, &q, 0.0, |s| s.datasets[pi].applied == Some(ColorBy::Coordinate(Axis::X)));
    let o = s.renderer.object(s.datasets[pi].object.unwrap()).unwrap();
    assert_eq!((o.style.color_mode, o.style.axis), (ColorMode::Coordinate, Axis::X));
    let bar = s.colorbar(pid).expect("coordinate colorbar");
    assert_eq!(bar.title, "X coordinate");
    let b = o.display_bounds();
    assert_eq!((bar.lo, bar.hi), (b.min.x, b.max.x), "range comes from the X extent, not Z");
    // Switching axis changes the range with it.
    s.datasets[pi].color_by = ColorBy::Coordinate(Axis::Y);
    pump(&mut s, &ctx, &dev, &q, 0.0, |s| s.datasets[pi].applied == Some(ColorBy::Coordinate(Axis::Y)));
    let bar = s.colorbar(pid).unwrap();
    assert_eq!(bar.title, "Y coordinate");
    let b = s.renderer.object(s.datasets[pi].object.unwrap()).map(|o| o.display_bounds()).unwrap();
    assert_eq!((bar.lo, bar.hi), (b.min.y, b.max.y));
    // A manual range works for coordinates too, and is dropped when the color source changes.
    s.datasets[pi].manual_range = Some([-1.0, 2.0]);
    s.update(&ctx, &dev, &q, 0.0);
    let bar = s.colorbar(pid).unwrap();
    assert_eq!((bar.lo, bar.hi), (-1.0, 2.0));
    s.datasets[pi].color_by = ColorBy::Coordinate(Axis::X);
    pump(&mut s, &ctx, &dev, &q, 0.0, |s| s.datasets[pi].applied == Some(ColorBy::Coordinate(Axis::X)));
    assert_eq!(s.datasets[pi].manual_range, None, "switching what is colored resets the manual range");
    let b = s.renderer.object(s.datasets[pi].object.unwrap()).map(|o| o.display_bounds()).unwrap();
    let bar = s.colorbar(pid).unwrap();
    assert_eq!((bar.lo, bar.hi), (b.min.x, b.max.x));
    s.datasets[pi].color_by = ColorBy::Solid;
    pump(&mut s, &ctx, &dev, &q, 0.0, |s| s.datasets[pi].applied == Some(ColorBy::Solid));
    assert!(s.colorbar(pid).is_none());
}

#[test]
fn reloading_everything_reads_what_changed_and_opens_what_is_new() {
    let Some((dev, q)) = gpu() else { return };
    let dir = std::env::temp_dir().join(format!("kf-reload-all-{}", std::process::id()));
    std::fs::remove_dir_all(&dir).ok();
    std::fs::create_dir_all(&dir).unwrap();
    let write = |name: &str, points: usize| {
        let body: String = (0..points).map(|i| format!("{i} 0 0\n")).collect();
        std::fs::write(
            dir.join(name),
            format!("ply\nformat ascii 1.0\nelement vertex {points}\nproperty float x\nproperty float y\nproperty float z\nend_header\n{body}"),
        )
        .unwrap();
    };
    write("body.ply", 3);
    write("run_1.ply", 2);
    let ctx = egui::Context::default();
    let mut s = Session::new(&dev, &q);
    s.open(&ctx, vec![dir.clone()]);
    let loaded = |s: &Session| s.datasets.iter().all(|d| d.object.is_some());
    pump(&mut s, &ctx, &dev, &q, 0.0, loaded);
    assert_eq!(s.datasets.len(), 2);
    let named = |s: &Session, n: &str| s.datasets.iter().position(|d| d.default_name.starts_with(n)).unwrap();
    let (body, run) = (s.datasets[named(&s, "body")].id, s.datasets[named(&s, "run")].id);
    s.reload_all(&ctx);
    assert_eq!(s.status, "Reload: nothing has changed");
    s.need_fit = false;

    // The single numbered file gets a second frame: it becomes a sequence, not a dataset of its own.
    write("run_2.ply", 4);
    s.reload_all(&ctx);
    pump(&mut s, &ctx, &dev, &q, 0.0, |s| s.status.starts_with("Reloaded"));
    assert_eq!(s.datasets.len(), 2);
    assert_eq!(s.datasets[named(&s, "run")].frames.len(), 2);

    // A file written again, another frame, and a file that is new in the folder.
    write("body.ply", 7);
    write("run_3.ply", 5);
    write("extra.ply", 6);
    s.add_modifier(body, None, NewModifier::ClipPlane).unwrap();
    s.reload_all(&ctx);
    assert!(s.status.contains("1 changed file(s)") && s.status.contains("1 new frame(s)") && s.status.contains("1 new dataset(s)"), "{}", s.status);
    pump(&mut s, &ctx, &dev, &q, 0.0, |s| {
        s.datasets.len() == 3 && s.datasets.iter().all(|d| d.object.is_some()) && s.datasets.iter().any(|d| d.id == body && d.shown_count == 7)
    });
    assert_eq!(s.datasets.iter().find(|d| d.id == body).unwrap().modifiers.len(), 1, "it keeps what was done to it");
    assert_eq!(s.datasets.iter().find(|d| d.id == run).unwrap().frames.len(), 3);
    assert!(!s.need_fit, "the view stays");

    // A later frame written again is dropped from memory and read anew.
    s.timeline.cur = s.timeline.times.len() - 1;
    pump(&mut s, &ctx, &dev, &q, 0.0, |s| s.datasets.iter().any(|d| d.id == run && d.shown_count == 5));
    write("run_3.ply", 9);
    s.reload_all(&ctx);
    pump(&mut s, &ctx, &dev, &q, 0.0, |s| s.datasets.iter().any(|d| d.id == run && d.shown_count == 9));

    // What was removed does not come back, also not after saving and restoring.
    let extra = s.datasets[named(&s, "extra")].id;
    s.remove(extra);
    s.reload_all(&ctx);
    assert_eq!(s.datasets.len(), 2);
    let saved = s.capture();
    s.restore(&ctx, &saved);
    pump(&mut s, &ctx, &dev, &q, 0.0, |s| !s.restoring() && s.datasets.iter().all(|d| d.object.is_some()));
    write("later.ply", 2);
    s.reload_all(&ctx);
    assert_eq!(s.datasets.len(), 3, "{}", s.status);
    assert!(s.datasets.iter().any(|d| d.default_name == "later.ply") && !s.datasets.iter().any(|d| d.default_name == "extra.ply"));
    std::fs::remove_dir_all(dir).ok();
}

#[test]
fn a_plot_over_a_line_keeps_what_the_line_had_at_the_times_before() {
    let Some((dev, q)) = gpu() else { return };
    let dir = std::env::temp_dir().join(format!("kf-linetime-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    // One tetrahedron whose pressure is the same everywhere and rises by 10 with each frame.
    for frame in 1..=3 {
        let p = frame * 10;
        let text = format!(
            "<?xml version=\"1.0\"?><VTKFile type=\"UnstructuredGrid\" version=\"0.1\"><UnstructuredGrid><Piece NumberOfPoints=\"4\" NumberOfCells=\"1\">\
            <PointData><DataArray type=\"Float32\" Name=\"pressure\" format=\"ascii\">{p} {p} {p} {p}</DataArray></PointData>\
            <Points><DataArray type=\"Float32\" NumberOfComponents=\"3\" format=\"ascii\">0 0 0 1 0 0 0 1 0 0 0 1</DataArray></Points>\
            <Cells><DataArray type=\"Int32\" Name=\"connectivity\" format=\"ascii\">0 1 2 3</DataArray><DataArray type=\"Int32\" Name=\"offsets\" format=\"ascii\">4</DataArray><DataArray type=\"UInt8\" Name=\"types\" format=\"ascii\">10</DataArray></Cells>\
            </Piece></UnstructuredGrid></VTKFile>"
        );
        std::fs::write(dir.join(format!("step_{frame:04}.vtu")), text).unwrap();
    }
    let ctx = egui::Context::default();
    let mut s = Session::new(&dev, &q);
    s.open(&ctx, vec![dir.clone()]);
    pump(&mut s, &ctx, &dev, &q, 0.0, |s| s.datasets[0].object.is_some());
    let ds = s.datasets[0].id;
    let ruler = s.add_line(Vec3::new(0.1, 0.1, 0.1), Vec3::new(0.3, 0.1, 0.1));
    let spec = crate::line_plot::Spec { count: 4, datasets: vec![ds], attributes: vec!["pressure".into()], ..Default::default() };
    let mut plot = crate::line_plot::LinePlot::new(ruler, spec);
    let at = |s: &mut Session, frame: usize, plot: &mut crate::line_plot::LinePlot| {
        s.timeline.cur = frame;
        pump(s, &ctx, &dev, &q, 0.0, |s| s.datasets[0].shown == Some(frame));
        s.update_line_plot(plot, &dev, &q);
    };
    at(&mut s, 0, &mut plot);
    assert_eq!((plot.time, plot.history.len()), (Some(1), 0));
    at(&mut s, 1, &mut plot);
    at(&mut s, 2, &mut plot);
    assert_eq!(plot.time, Some(3));
    assert_eq!(plot.history.iter().map(|p| (p.time, p.samples.curves[0].values[0])).collect::<Vec<_>>(), vec![(1, 10.0), (2, 20.0)]);
    assert_eq!(plot.samples.curves[0].values[0], 30.0);
    // Going back shows what was before that time; the times after it stay for when the timeline comes back.
    at(&mut s, 1, &mut plot);
    assert_eq!(plot.past().iter().map(|(p, _)| p.time).collect::<Vec<_>>(), vec![1]);
    assert_eq!(plot.history.len(), 2, "3 was remembered, 2 is the present");
    // Sampling all the frames steps the timeline through them and puts it back.
    plot.history.clear();
    s.start_line_sweep(&mut plot);
    assert!(plot.sweep.is_some());
    for _ in 0..200 {
        s.update(&ctx, &dev, &q, 0.0);
        s.update_line_plot(&mut plot, &dev, &q);
        if plot.sweep.is_none() {
            break;
        }
    }
    assert!(plot.sweep.is_none(), "the sweep ends");
    assert_eq!(s.timeline.cur, 1, "the timeline is where it was");
    pump(&mut s, &ctx, &dev, &q, 0.0, |s| s.datasets[0].shown == Some(1));
    s.update_line_plot(&mut plot, &dev, &q);
    assert_eq!(plot.time, Some(2));
    assert_eq!(plot.history.iter().map(|p| (p.time, p.samples.curves[0].values[0])).collect::<Vec<_>>(), vec![(1, 10.0), (3, 30.0)]);
    // The 3D view has the times on both sides of the present, oldest first.
    assert_eq!(plot.around().iter().map(|(p, _)| p.time).collect::<Vec<_>>(), vec![1, 3]);
    // A different line is another plot: what was kept does not belong to it.
    s.rulers[0].b = Vec3::new(0.2, 0.1, 0.1);
    s.update_line_plot(&mut plot, &dev, &q);
    assert!(plot.history.is_empty());
    std::fs::remove_dir_all(&dir).ok();
}
