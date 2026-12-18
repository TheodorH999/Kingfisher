//! Sequences: the timeline, which frames are loaded, kept and shown.
use super::*;

/// Maximum number of frame files loading at the same time.
pub(in crate::session) const MAX_LOADERS: usize = 3;

/// Maximum number of time steps prefetched ahead of the current one.
pub(in crate::session) const MAX_LOOKAHEAD: usize = 8;

/// Bounds and per-attribute value ranges of one scanned frame.
pub(in crate::session) type ScanResult = Result<(Bounds, Vec<(String, (f32, f32))>), String>;

pub struct Timeline {
    /// Sorted union of the frame numbers of all animated datasets.
    pub times: Vec<i64>,
    pub cur: usize,
    pub playing: bool,
    pub fps: f32,
    pub looping: bool,
    pub budget_gb: f32,
    /// The range that plays (frame numbers, both included); `None`: from the first or to the last frame. Like
    /// Blender's Start and End: playing, looping and the jumps with Shift+arrow stay within it.
    pub start: Option<i64>,
    pub end: Option<i64>,
    /// True while the displayed frame lags behind the requested time.
    pub buffering: bool,
    pub(in crate::session) acc: f32,
}

impl Timeline {
    pub fn new() -> Self {
        Timeline { times: vec![], cur: 0, playing: false, fps: 30.0, looping: true, budget_gb: 2.0, start: None, end: None, buffering: false, acc: 0.0 }
    }
    /// The first and last frame (as positions in `times`) of the range that plays.
    pub fn range(&self) -> (usize, usize) {
        let n = self.times.len();
        if n == 0 {
            return (0, 0);
        }
        let lo = self.start.map_or(0, |s| self.times.partition_point(|&t| t < s).min(n - 1));
        let hi = self.end.map_or(n - 1, |e| self.times.partition_point(|&t| t <= e).saturating_sub(1));
        (lo, hi.max(lo))
    }

    /// Where stepping and playing stay: the range, or the whole sequence while the current frame lies outside it.
    pub fn bounds(&self) -> (usize, usize) {
        let (lo, hi) = self.range();
        if (lo..=hi).contains(&self.cur) { (lo, hi) } else { (0, self.times.len().saturating_sub(1)) }
    }

    /// The frame `x` positions into the sequence, wrapped round within the bounds when looping; `None` when it lies outside.
    pub fn index_at(&self, x: isize) -> Option<usize> {
        let (lo, hi) = self.bounds();
        if self.times.is_empty() {
            return None;
        }
        if self.looping {
            let len = (hi - lo + 1) as isize;
            Some((lo as isize + (x - lo as isize).rem_euclid(len)) as usize)
        } else {
            (lo as isize..=hi as isize).contains(&x).then_some(x as usize)
        }
    }

    pub fn step(&mut self, delta: isize) {
        if self.times.is_empty() {
            return;
        }
        let (lo, hi) = self.bounds();
        let x = self.cur as isize + delta;
        self.cur = if self.looping { self.index_at(x).unwrap_or(lo) } else { x.clamp(lo as isize, hi as isize) as usize };
        self.acc = 0.0;
    }

    /// The position in `times` of the frame nearest to the frame number `number`.
    pub fn nearest(&self, number: i64) -> usize {
        let n = self.times.len();
        let after = self.times.partition_point(|&t| t < number).min(n.saturating_sub(1));
        match after.checked_sub(1) {
            Some(before) if number - self.times[before] < self.times[after] - number => before,
            _ => after,
        }
    }
    pub fn acc_reset(&mut self) {
        self.acc = 0.0;
    }

    /// Go to the first frame of the range.
    pub fn go_first(&mut self) {
        self.cur = self.range().0;
        self.acc = 0.0;
    }

    /// Go to the last frame of the range.
    pub fn go_last(&mut self) {
        self.cur = self.range().1;
        self.acc = 0.0;
    }
    pub fn current_time(&self) -> Option<i64> {
        self.times.get(self.cur).copied()
    }
    pub(in crate::session) fn budget_bytes(&self) -> usize {
        (self.budget_gb as f64 * 1024.0 * 1024.0 * 1024.0) as usize
    }
}

/// How loading sequence frames is going: what reading and decoding a frame costs, how many come in per second, what putting
/// one on the GPU costs, and how often the picture had to wait for data. Shown with the viewport statistics.
#[derive(Default)]
pub struct LoadStats {
    /// Reading and decoding one frame (a smoothed average, in ms), per loader thread.
    pub decode_ms: f32,
    /// Copying a frame to the GPU (smoothed, ms).
    pub upload_ms: f32,
    /// How often, of the recent frames drawn, the frame wanted was not there yet (0 to 1, smoothed).
    pub waiting: f32,
    /// When the latest frames arrived and how large their files are.
    pub(in crate::session) recent: std::collections::VecDeque<(std::time::Instant, u64)>,
    /// When loading started after a pause: the rates are spread over the time since then (at most the last few seconds).
    pub(in crate::session) since: Option<std::time::Instant>,
}

impl LoadStats {
    pub(in crate::session) fn smooth(old: f32, new: f32) -> f32 {
        if old == 0.0 { new } else { old * 0.8 + new * 0.2 }
    }

    pub fn loaded(&mut self, secs: f32, bytes: u64) {
        self.decode_ms = Self::smooth(self.decode_ms, secs * 1000.0);
        self.prune();
        let now = std::time::Instant::now();
        if self.recent.is_empty() {
            self.since = Some(now);
        }
        self.recent.push_back((now, bytes));
    }

    pub fn uploaded(&mut self, ms: f32) {
        self.upload_ms = Self::smooth(self.upload_ms, ms);
    }

    pub fn waited(&mut self, waiting: bool) {
        self.waiting = self.waiting * 0.95 + if waiting { 0.05 } else { 0.0 };
    }

    pub(in crate::session) fn prune(&mut self) {
        let now = std::time::Instant::now();
        while self.recent.front().is_some_and(|(t, _)| now.duration_since(*t).as_secs_f32() > 3.0) {
            self.recent.pop_front();
        }
    }

    /// Frames and bytes that came in per second over the last few seconds (0 when nothing did).
    pub fn rates(&self) -> (f32, f32) {
        let now = std::time::Instant::now();
        let recent: Vec<&(std::time::Instant, u64)> = self.recent.iter().filter(|(t, _)| now.duration_since(*t).as_secs_f32() <= 3.0).collect();
        let Some(since) = self.since.filter(|_| !recent.is_empty()) else { return (0.0, 0.0) };
        // Over the last three seconds (or since loading began, if that is shorter, but at least a second so that one
        // frame does not read as a huge rate). A fixed window keeps the numbers from jumping about as frames arrive.
        let span = now.duration_since(since).as_secs_f32().clamp(1.0, 3.0);
        (recent.len() as f32 / span, recent.iter().map(|r| r.1).sum::<u64>() as f32 / span)
    }

    /// The lines for the statistics box; empty before any frame was loaded.
    pub fn lines(&self, in_flight: usize) -> String {
        if self.decode_ms == 0.0 {
            return String::new();
        }
        let (frames, bytes) = self.rates();
        // Always the same three lines, so that the box does not change its size and jump about.
        format!(
            "\nloading {frames:.1} frames/s ({:.0} MB/s)\nread + decode {:.0} ms, upload {:.1} ms\n{in_flight} in flight, waiting for data {:.0}%",
            bytes / 1e6,
            self.decode_ms,
            self.upload_ms,
            self.waiting * 100.0
        )
    }
}

impl Session {
    /// The sequences the timeline counts: the ones that are shown (or have not loaded yet, so that one cannot
    /// tell). A sequence that is hidden, by its eye or its group's, does not stretch the timeline.
    pub(in crate::session) fn timeline_sources(&self) -> Vec<(u64, bool)> {
        self.datasets.iter().filter(|d| d.is_animated()).map(|d| (d.id, d.object.and_then(|o| self.renderer.object(o)).is_none_or(|o| o.wanted()))).collect()
    }

    pub(in crate::session) fn rebuild_times(&mut self) {
        let prev = self.timeline.current_time();
        let shown = self.timeline_sources();
        // Sequences that are hidden still count while none is shown, so the timeline does not come and go.
        let any_shown = shown.iter().any(|s| s.1);
        let set: BTreeSet<i64> =
            self.datasets.iter().filter(|d| shown.iter().any(|s| s.0 == d.id && (s.1 || !any_shown))).flat_map(|d| d.frames.iter().map(|f| f.number)).collect();
        self.times_key = shown;
        self.timeline.times = set.into_iter().collect();
        let n = self.timeline.times.len();
        self.timeline.cur = match prev {
            Some(p) => self.timeline.times.partition_point(|&t| t < p).min(n.saturating_sub(1)),
            None => 0,
        };
        if n < 2 {
            self.timeline.playing = false;
        }
    }

    /// Load every frame in the background just to learn the overall bounds.
    pub fn start_scan(&mut self, ctx: &egui::Context, ds: u64) {
        let Some(d) = self.datasets.iter_mut().find(|d| d.id == ds) else { return };
        if matches!(d.scan, Scan::Running { .. }) {
            return;
        }
        d.scan = Scan::Running { done: 0 };
        let paths: Vec<PathBuf> = d.frames.iter().map(|f| f.path.clone()).collect();
        let (tx, ctx, cancel, select) = (self.tx.clone(), ctx.clone(), d.cancel.clone(), d.select.clone());
        std::thread::spawn(move || {
            for p in paths {
                if cancel.load(Ordering::Relaxed) {
                    return;
                }
                let res = kf_io::load_lite_select(&p, &select)
                    .map(|g| (g.bounds(), g.attrs().iter().map(|a| (a.name.clone(), a.range)).collect()))
                    .map_err(|e| e.to_string());
                let _ = tx.send(Msg::ScanBounds { ds, res });
                ctx.request_repaint();
            }
            let _ = tx.send(Msg::ScanDone { ds });
            ctx.request_repaint();
        });
    }

    pub(in crate::session) fn advance_time(&mut self, dt: f32) {
        let n = self.timeline.times.len();
        if !self.timeline.playing || n < 2 {
            return;
        }
        let tl = &mut self.timeline;
        tl.acc += dt.min(0.25) * tl.fps;
        // One frame at a time, however long this step took: a hitch (a big frame going to the GPU) must not make the
        // playback jump over frames, which the view shows as a stutter and the plot as frames it never saw.
        if tl.acc < 1.0 {
            return;
        }
        let (lo, hi) = tl.bounds();
        let next = if tl.cur < hi {
            tl.cur + 1
        } else if tl.looping {
            lo
        } else {
            tl.playing = false;
            tl.acc = 0.0;
            return;
        };
        // Wait for data instead of skipping frames.
        let t = tl.times[next];
        let ready = self.datasets.iter().filter(|d| d.animated_ready()).all(|d| {
            let i = d.target_frame(t);
            // Streaklines are made frame by frame: do not run ahead of them.
            d.streak_run.as_ref().is_none_or(|r| r.caught_up(d.shown)) && (d.shown == Some(i) || d.cache.contains_key(&i) || d.failed.contains_key(&i))
        });
        if !ready {
            // Buffering: drop the accumulated time so playback resumes at normal pace
            // instead of skipping frames to catch up.
            tl.acc = 0.0;
            return;
        }
        tl.cur = next;
        // (What is left over is at most one more frame, shown at the next step: no burst to catch up.)
        tl.acc = (tl.acc - 1.0).min(1.0);
        // Streaklines take every frame in turn: one step at a time while there are some.
        if self.datasets.iter().any(|d| d.animated_ready() && d.streak_run.is_some()) {
            tl.acc = 0.0;
        }
    }

    pub(in crate::session) fn show_frames(&mut self, ctx: &egui::Context, device: &wgpu::Device, queue: &wgpu::Queue) {
        let t = self.timeline.current_time();
        let mut lagging = false;
        let mut track_jobs: Vec<TrackJob> = vec![];
        let mut streak_jobs: Vec<StreakJob> = vec![];
        for d in &mut self.datasets {
            let Some(obj) = d.object else { continue };
            // What acts on this dataset: the modifiers of its groups, then its own.
            let mut active = active_modifiers(&self.groups, d);
            // (A group's modifiers reach members they mean nothing to.)
            active.retain(|m| applies(d, &m.kind));
            d.model = active.iter().fold(Mat4::IDENTITY, |m, x| match &x.kind {
                ModifierKind::Transform(t) => m * t.matrix(),
                _ => m,
            });
            if let Some(o) = self.renderer.object_mut(obj) {
                o.locked_bounds = d.lock_range.then_some(d.bounds_union);
                o.model = d.model;
                o.suppressed = d.group.is_some_and(|g| !group_shown(&self.groups, g));
                o.masked = false;
                o.missing_color = active.iter().find_map(|m| match &m.kind {
                    ModifierKind::Compare(c) => match c.uncovered {
                        Uncovered::Color(rgb) => Some(rgb.map(|v| v as f32 / 255.0)),
                        _ => None,
                    },
                    _ => None,
                });
                o.style.face_orientation = active.iter().any(|m| m.kind == ModifierKind::FaceOrientation);
                o.clip_planes = active
                    .iter()
                    .flat_map(|m| match &m.kind {
                        // A crinkle clip of a volume mesh keeps whole cells instead (see `sync_volume`).
                        ModifierKind::ClipPlane(c) if !(c.crinkle && d.volume.is_some()) => c.equations(),
                        ModifierKind::Axes(_)
                        | ModifierKind::ClipPlane(_)
                        | ModifierKind::Transform(_)
                        | ModifierKind::Slice(_)
                        | ModifierKind::Mirror(_)
                        | ModifierKind::Isosurface(_)
                        | ModifierKind::Streamlines(_)
                        | ModifierKind::Quality
                        | ModifierKind::Threshold(_)
                        | ModifierKind::Glyphs(_)
                        | ModifierKind::Calculator(_)
                        | ModifierKind::FaceOrientation
                        | ModifierKind::Size
                        | ModifierKind::Pathlines(_)
                        | ModifierKind::Streaklines(_)
                        | ModifierKind::Outliers(_)
                        | ModifierKind::Compare(_)
                        | ModifierKind::Gradient(_)
                        | ModifierKind::Integrate(_)
                        | ModifierKind::Displace(_) => vec![],
                    })
                    .take(kf_render::MAX_CLIP_PLANES)
                    .collect();
            }
            sync_threshold(&mut self.renderer, device, queue, obj, d, &active);
            if let (true, Some(t)) = (d.is_animated(), t) {
                let i = d.target_frame(t);
                let (mut replaced, mut volume_changed) = (false, false);
                // (A comparison with another sequence has to be done first, or the frame would show without it.)
                let compares = d.calcs.iter().any(|c| c.compare.is_some());
                let calcs = d.calcs.len();
                if d.shown != Some(i)
                    && let Some(c) = d.cache.get_mut(&i).filter(|c| !compares || c.calcs_done >= calcs)
                {
                    let started = std::time::Instant::now();
                    // A frame with a mesh of its own that differs from the one shown takes its place.
                    let new_mesh = c.data.mesh.as_ref().filter(|m| d.topology.as_ref().is_none_or(|t| t.indices.as_ref() != Some(&m.indices)));
                    let uploaded = match new_mesh {
                        Some(m) => {
                            let ok = self.renderer.replace_mesh(device, queue, obj, &c.data);
                            if ok {
                                d.topology = Some(Arc::new(Topology { vertex_count: c.data.positions.len(), indices: Some(m.indices.clone()) }));
                            }
                            replaced = ok;
                            ok
                        }
                        None => self.renderer.update_frame(device, queue, obj, &c.data),
                    };
                    self.load_stats.uploaded(started.elapsed().as_secs_f32() * 1000.0);
                    if uploaded {
                        d.shown = Some(i);
                        d.displaced = None;
                        // The cells behind the surface of this frame.
                        if let Some(m) = &c.data.mesh {
                            volume_changed = m.volume.is_some() || d.volume.is_some();
                            d.volume = m.volume.clone();
                            d.sized_volume = None;
                        }
                        d.shown_count = c.data.positions.len();
                        // The first frame may have been empty or a single point: re-fit once, the first
                        // time real extent shows up. Never again, so looping doesn't move the camera.
                        if !d.has_extent && has_extent(&c.data.bounds) {
                            d.has_extent = true;
                            self.need_fit = true;
                        }
                    } else {
                        d.failed.insert(i, "frame does not match the dataset topology".into());
                    }
                    c.last_used = self.tick;
                }
                // What was worked out from the old mesh is of no use for the new one.
                if replaced || volume_changed {
                    d.forget_geometry(&mut self.renderer);
                }
                if d.shown != Some(i) && !d.failed.contains_key(&i) {
                    lagging = true;
                }
                if let Some(c) = d.shown.and_then(|s| d.cache.get_mut(&s)) {
                    c.last_used = self.tick;
                }
            }
            if sync_displace(&mut self.renderer, device, queue, d, &active)
                && let Some(probe) = self.probe.as_mut().filter(|p| p.ds == d.id)
            {
                probe.positions = None;
            }
            sync_size(&self.renderer, device, queue, d, &active);
            sync_quality(&self.renderer, device, queue, d, &active);
            sync_integral(&self.renderer, device, queue, d, &active);
            sync_color(&mut self.renderer, queue, obj, d);
            let hidden = self.renderer.object(obj).is_some_and(|o| o.suppressed);
            sync_volume(&mut self.renderer, device, queue, d, &active);
            sync_resample(&self.renderer, d, &active);
            sync_slice(&mut self.renderer, device, queue, d, &active, hidden);
            sync_iso(&mut self.renderer, device, queue, d, &active, hidden);
            sync_streams(&mut self.renderer, device, queue, d, &active, hidden);
            collect_tracks(d, &active, !self.memory_pressure, &mut track_jobs);
            sync_paths(&mut self.renderer, device, queue, d, &active, hidden);
            collect_streaks(d, &active, !self.memory_pressure, &mut streak_jobs);
            sync_streaks(&mut self.renderer, queue, device, d, &active, hidden);
            sync_outliers(&self.renderer, device, queue, d, &active);
            // What is shown changed: colour it by the new range, and let the derived surfaces follow.
            if sync_shown(&self.renderer, device, queue, d) {
                sync_color(&mut self.renderer, queue, obj, d);
                sync_volume(&mut self.renderer, device, queue, d, &active);
                sync_slice(&mut self.renderer, device, queue, d, &active, hidden);
                sync_iso(&mut self.renderer, device, queue, d, &active, hidden);
                sync_streams(&mut self.renderer, device, queue, d, &active, hidden);
            }
            // Arrows sit on what is drawn, so they come after the surfaces are made.
            sync_glyphs(&mut self.renderer, device, queue, d, &active);
            sync_mirror(&mut self.renderer, d, &active);
            sync_upload(&mut self.renderer, device, queue, d);
        }
        self.timeline.buffering = lagging;
        if self.timeline.times.len() > 1 {
            self.load_stats.waited(lagging);
        }
        for job in streak_jobs {
            if job.files.len() > 1 {
                self.status = format!("Streaklines: reading {} frames…", job.files.len());
            }
            self.spawn(ctx, move || job.run());
        }
        // Settings that have not settled yet are looked at again shortly.
        if self.datasets.iter().any(|d| d.streak_run.as_ref().is_some_and(|r| !r.building && !r.caught_up(d.shown))) {
            ctx.request_repaint_after(STREAK_SETTLE);
        }
        for (ds, idx, key, path, topo) in track_jobs {
            let select = self.datasets.iter().find(|d| d.id == ds).map(|d| d.select.clone()).unwrap_or_default();
            self.spawn(ctx, move || {
                let res = kf_io::load_frame_select(&path, &topo, &select)
                    .ok()
                    .filter(|f| f.positions.len() == key.1)
                    .map(|f| extract_track(&f.positions, &f.attrs, &key.2, key.0));
                Msg::Track { ds, idx, key, res }
            });
        }
    }

    pub(in crate::session) fn prefetch(&mut self, ctx: &egui::Context) {
        let n = self.timeline.times.len();
        if n < 2 {
            return;
        }
        let tl = &self.timeline;
        let step_bytes: usize =
            self.datasets.iter().filter(|d| d.animated_ready()).filter_map(|d| d.topology.as_ref()).map(|t| t.frame_bytes()).sum::<usize>().max(1);
        let look = (tl.budget_bytes() / step_bytes).saturating_sub(1).clamp(1, MAX_LOOKAHEAD) as isize;
        let offsets: Vec<isize> = if tl.playing { (0..=look).collect() } else { (0..=look).map(|k| if k % 2 == 1 { (k + 1) / 2 } else { -(k / 2) }).collect() };
        let in_flight: usize = self.datasets.iter().map(|d| d.loading.len()).sum();
        let mut slots = MAX_LOADERS.saturating_sub(in_flight);
        let mut jobs: Vec<(u64, usize, PathBuf, Arc<Topology>, kf_io::Select)> = vec![];
        for off in offsets {
            let x = tl.cur as isize + off;
            let Some(ti) = tl.index_at(x) else { continue };
            let t = tl.times[ti];
            for d in self.datasets.iter_mut().filter(|d| d.animated_ready()) {
                let i = d.target_frame(t);
                if let Some(c) = d.cache.get_mut(&i) {
                    c.last_used = self.tick; // keep wanted frames alive
                } else if slots > 0 && !d.loading.contains(&i) && !d.failed.contains_key(&i) {
                    d.loading.insert(i);
                    slots -= 1;
                    jobs.push((d.id, i, d.frames[i].path.clone(), d.topology.clone().unwrap(), d.select.clone()));
                }
            }
        }
        for (ds, idx, path, topo, select) in jobs {
            self.spawn(ctx, move || {
                let started = std::time::Instant::now();
                let res = kf_io::load_frame_select(&path, &topo, &select).map_err(|e| e.to_string());
                let bytes = std::fs::metadata(&path).map_or(0, |m| m.len());
                Msg::Frame { ds, idx, res, secs: started.elapsed().as_secs_f32(), bytes }
            });
        }
    }

    /// Drop every cached frame except the ones on screen.
    pub(in crate::session) fn evict_all_but_shown(&mut self) {
        for d in &mut self.datasets {
            let shown = d.shown;
            d.cache.retain(|i, _| Some(*i) == shown);
        }
    }

    /// Drop least-recently-used frames beyond the memory budget.
    pub(in crate::session) fn evict(&mut self) {
        let budget = self.timeline.budget_bytes();
        while self.cached_bytes() > budget {
            let mut best: Option<(u64, usize, usize)> = None;
            for (di, d) in self.datasets.iter().enumerate() {
                for (&i, c) in &d.cache {
                    if c.last_used < self.tick && d.shown != Some(i) && best.is_none_or(|b| c.last_used < b.0) {
                        best = Some((c.last_used, di, i));
                    }
                }
            }
            let Some((_, di, i)) = best else { break };
            self.datasets[di].cache.remove(&i);
        }
    }

    pub fn loading_count(&self) -> usize {
        self.datasets.iter().map(|d| d.loading.len()).sum()
    }

    pub fn cached_bytes(&self) -> usize {
        kf_core::total_byte_size(self.datasets.iter().flat_map(|d| d.cache.values()).map(|c| &c.data))
    }
}
