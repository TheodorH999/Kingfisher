//! Streaklines: following the particles from frame to frame.
use super::*;

/// The streaks of a dataset and what they were made from.
pub(in crate::session) struct StreakRun {
    pub(in crate::session) key: StreakKey,
    pub(in crate::session) state: streaks::State,
    /// A job that reads frames for the state is running.
    pub(in crate::session) building: bool,
    /// Tells that job to stop; set when the run is dropped (new settings, switched off).
    pub(in crate::session) cancel: Arc<AtomicBool>,
    pub(in crate::session) since: std::time::Instant,
    /// The frame a job could not bring the streaks to (a file that does not read), so it is not tried again and again.
    pub(in crate::session) gave_up: Option<usize>,
}

impl Drop for StreakRun {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}

impl StreakRun {
    /// Whether the streaks are as far as they will get for the frame shown (playback waits for that).
    pub(in crate::session) fn caught_up(&self, shown: Option<usize>) -> bool {
        shown.is_none() || self.state.last == shown || self.gave_up == shown
    }
}

/// The box (in the data's coordinates), streak count and length, and the attribute that comes along.
pub(in crate::session) type StreakKey = (streaks::Params, Option<String>);

/// How long settings have to stay as they are before frames are read for them (dragging the box changes them all the time).
pub(in crate::session) const STREAK_SETTLE: std::time::Duration = std::time::Duration::from_millis(200);

/// Frames read side by side for the streaks.
pub(in crate::session) const STREAK_READERS: usize = 4;

/// A job: bring the state forward through these frames (file with its number), unless told to stop.
pub(in crate::session) struct StreakJob {
    pub(in crate::session) ds: u64,
    pub(in crate::session) key: StreakKey,
    pub(in crate::session) state: streaks::State,
    pub(in crate::session) files: Vec<(usize, PathBuf)>,
    pub(in crate::session) topology: Arc<Topology>,
    pub(in crate::session) cancel: Arc<AtomicBool>,
    pub(in crate::session) select: kf_io::Select,
}

impl StreakJob {
    pub(in crate::session) fn run(mut self) -> Msg {
        let target = self.files.last().map_or(0, |f| f.0);
        for batch in self.files.chunks(STREAK_READERS) {
            if self.cancel.load(Ordering::Relaxed) {
                break;
            }
            let (topology, select) = (&self.topology, &self.select);
            let frames: Vec<(usize, Option<FrameData>)> = std::thread::scope(|scope| {
                let readers: Vec<_> = batch.iter().map(|(i, path)| (*i, scope.spawn(move || kf_io::load_frame_select(path, topology, select).ok()))).collect();
                readers.into_iter().map(|(i, r)| (i, r.join().ok().flatten())).collect()
            });
            for (i, frame) in frames {
                if let Some(f) = frame {
                    self.state.advance(i, &f.positions, attr_values(&f.attrs, self.key.1.as_deref(), f.positions.len()), &self.key.0);
                }
            }
        }
        Msg::Streaks { ds: self.ds, state: self.state, target, cancel: self.cancel }
    }
}

pub(in crate::session) fn streak_settings(active: &[Modifier]) -> Option<Streaklines> {
    active.iter().find_map(|m| match &m.kind {
        ModifierKind::Streaklines(s) => Some(s.clone()),
        _ => None,
    })
}

/// The value of attribute `name` in a frame, if it is there for every point.
pub(in crate::session) fn attr_values<'a>(attrs: &'a [Attribute], name: Option<&str>, n: usize) -> Option<&'a [f32]> {
    attrs.iter().find(|a| Some(a.name.as_str()) == name && a.values.len() == n).map(|a| &a.values[..])
}

/// Keep the streaks of a dataset up to date with the shown frame. One frame on is done at once from the cache.
/// Anything else goes to a job: it carries on from where the streaks are if that is not long ago, and else
/// (the first time, a jump, back in time, new settings) reads the frames a streak can reach back.
pub(in crate::session) fn collect_streaks(d: &mut Dataset, active: &[Modifier], allow_jobs: bool, jobs: &mut Vec<StreakJob>) {
    let Some(st) = streak_settings(active) else {
        d.streak_run = None;
        return;
    };
    let (Some(f), true) = (d.shown, d.is_animated()) else { return };
    let params = streaks::Params {
        planes: st.region.equations().into_iter().map(|e| plane_to_object(e, &d.model)).collect(),
        count: st.count as usize,
        length: st.length as usize,
    };
    let attr = if let ColorBy::Attribute(a) = &d.color_by { Some(a.clone()) } else { None };
    let key = (params, attr);
    if d.streak_run.as_ref().is_none_or(|r| r.key != key) {
        d.streak_run = Some(StreakRun {
            key: key.clone(),
            state: streaks::State::default(),
            building: false,
            cancel: Arc::new(AtomicBool::new(false)),
            since: std::time::Instant::now(),
            gave_up: None,
        });
    }
    let Some(run) = d.streak_run.as_mut() else { return };
    if run.building || run.caught_up(Some(f)) {
        return;
    }
    if f > 0
        && run.state.last == Some(f - 1)
        && let Some(c) = d.cache.get(&f)
    {
        run.state.advance(f, &c.data.positions, attr_values(&c.data.attrs, key.1.as_deref(), c.data.positions.len()), &key.0);
        return;
    }
    if !allow_jobs || (run.state.last.is_none() && run.since.elapsed() < STREAK_SETTLE) {
        return;
    }
    let Some(topology) = d.topology.clone() else { return };
    let (state, from) = match run.state.last {
        Some(g) if g < f && f - g <= key.0.length => (run.state.clone(), g + 1),
        _ => (streaks::State::default(), f.saturating_sub(key.0.length)),
    };
    run.building = true;
    jobs.push(StreakJob {
        ds: d.id,
        key,
        state,
        files: (from..=f).map(|i| (i, d.frames[i].path.clone())).collect(),
        topology,
        cancel: run.cancel.clone(),
        select: d.select.clone(),
    });
}

/// The lines of the streaks, from the state.
pub(in crate::session) fn sync_streaks(
    renderer: &mut Renderer,
    queue: &wgpu::Queue,
    device: &wgpu::Device,
    d: &mut Dataset,
    active: &[Modifier],
    hidden: bool,
) {
    let Some(parent) = d.object else { return };
    let clear = |renderer: &mut Renderer, d: &mut Dataset| {
        if let Some(c) = d.streak_lines.take()
            && let Some(o) = c.object
        {
            renderer.remove(o);
        }
        d.streak_built = None;
    };
    let settings = streak_settings(active);
    if settings.as_ref().is_some_and(|s| !s.show_particles)
        && let Some(o) = renderer.object_mut(parent)
    {
        o.masked = true;
    }
    let (Some(st), Some(run)) = (settings, d.streak_run.as_ref()) else { return clear(renderer, d) };
    if run.state.last.is_none() {
        return clear(renderer, d);
    }
    if d.streak_lines.is_none() || d.streak_built != Some(run.state.version) {
        let version = run.state.version;
        let members: Vec<&streaks::Member> = run.state.members.iter().filter(|m| m.points.len() >= 2).collect();
        let (mut positions, mut values, mut edges) = (vec![], vec![], vec![]);
        for m in &members {
            let first = positions.len() as u32;
            for (k, (p, v)) in m.points.iter().enumerate() {
                positions.push(*p);
                values.push(*v);
                if k > 0 {
                    edges.push([first + k as u32 - 1, first + k as u32, kf_core::EDGE_BOUNDARY, kf_core::EDGE_BOUNDARY]);
                }
            }
        }
        let known = !values.is_empty() && values.iter().all(|v| v.is_finite());
        let attrs = match &d.color_by {
            ColorBy::Attribute(name) if known => vec![Attribute::new(name.clone(), values)],
            _ => vec![],
        };
        clear(renderer, d);
        d.streak_built = Some(version);
        if !positions.is_empty() {
            let mesh = kf_core::TriMesh { normals: vec![Vec3::Z; positions.len()], positions, indices: vec![0, 0, 0], attrs: vec![], edges, volume: None };
            let object = renderer.add(device, &Geometry::Mesh(mesh));
            let no_key = DerivedKey { planes: vec![], crinkle: vec![], threshold: None, calcs: vec![], all: vec![], chains: vec![], source: 0 };
            d.streak_lines = Some(Derived { object: Some(object), key: no_key, attrs, scalar: None, mask: None, arrow_places: None });
        }
    }
    if let Some(lines) = d.streak_lines.as_mut() {
        mirror(renderer, queue, parent, lines, &d.color_by, true, hidden);
        let follows = match &d.color_by {
            ColorBy::Attribute(_) => lines.scalar.is_some(),
            ColorBy::Coordinate(_) => true,
            _ => false,
        };
        if let Some(o) = lines.object.and_then(|o| renderer.object_mut(o)) {
            o.style.representation = kf_render::Representation::Wireframe;
            if !follows {
                o.style.color_mode = ColorMode::Solid;
            }
            o.style.color = [st.color[0], st.color[1], st.color[2], 1.0];
            o.style.opacity = 1.0;
        }
    }
}
