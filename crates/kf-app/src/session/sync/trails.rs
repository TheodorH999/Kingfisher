//! Pathlines.
use super::*;

/// Most positions a set of paths may hold (particles times frames).
pub(in crate::session) const MAX_PATH_POSITIONS: usize = 30_000_000;

/// Most frames read just for the paths at the same time.
pub(in crate::session) const MAX_TRACK_LOADERS: usize = 2;

/// The first active pathlines of what acts on a dataset.
pub(in crate::session) fn paths_settings(active: &[Modifier]) -> Option<Pathlines> {
    active.iter().find_map(|m| match &m.kind {
        ModifierKind::Pathlines(p) => Some(p.clone()),
        _ => None,
    })
}

/// The tracked particles: `count` of the `n`, spread evenly through the index range.
pub(in crate::session) fn extract_track(all: &[Vec3], attrs: &[Attribute], wanted: &[String], count: usize) -> TrackFrame {
    let n = all.len();
    let c = count.min(n);
    let pick = |k: usize| k * n / c;
    let vals = wanted
        .iter()
        .filter_map(|name| {
            let a = attrs.iter().find(|a| a.name == *name).filter(|a| a.values.len() == n)?;
            Some((name.clone(), (0..c).map(|k| a.values[pick(k)]).collect()))
        })
        .collect();
    TrackFrame { pos: (0..c).map(|k| all[pick(k)]).collect(), vals }
}

/// The tracked particles in one frame: where they were, and the values of the attributes that color the lines
/// and that a threshold judges them by.
pub struct TrackFrame {
    pub(in crate::session) pos: Vec<Vec3>,
    pub(in crate::session) vals: HashMap<String, Vec<f32>>,
}

/// The attribute a threshold of the dataset judges by, if it is a real attribute (not a coordinate).
pub(in crate::session) fn threshold_attribute(active: &[Modifier]) -> Option<&Threshold> {
    active.iter().find_map(|m| match &m.kind {
        ModifierKind::Threshold(t) if t.attribute.is_some() => Some(t),
        _ => None,
    })
}

/// What the paths of a dataset need next: the settings turned into (tracked particles, frames back), and the
/// positions of the tracked particles in the frames that are known, and reads of the ones that are not. Jobs
/// are added to `jobs` (dataset, frame, key, file, topology).
pub(in crate::session) fn collect_tracks(d: &mut Dataset, active: &[Modifier], allow_jobs: bool, jobs: &mut Vec<TrackJob>) {
    let Some(p) = paths_settings(active) else {
        d.tracks.clear();
        d.track_loading.clear();
        d.track_failed.clear();
        d.tracks_key = None;
        return;
    };
    let (Some(f), true) = (d.shown, d.is_animated()) else { return };
    let n = d.shown_count;
    if n == 0 {
        return;
    }
    let count = (p.count as usize).min(n);
    let length = (p.length as usize).min(MAX_PATH_POSITIONS / count).max(1);
    // The attributes the dataset is colored by and a threshold judges by come along, so the lines can follow both.
    let mut wanted: Vec<String> = vec![];
    if let ColorBy::Attribute(a) = &d.color_by {
        wanted.push(a.clone());
    }
    if let Some(a) = threshold_attribute(active).and_then(|t| t.attribute.clone())
        && !COORDINATES.contains(&a.as_str())
        && !wanted.contains(&a)
    {
        wanted.push(a);
    }
    let key = (count, n, wanted);
    if d.tracks_key.as_ref() != Some(&key) {
        d.tracks.clear();
        d.track_loading.clear();
        d.track_failed.clear();
        d.tracks_key = Some(key.clone());
    }
    let lo = f.saturating_sub(length);
    d.tracks.retain(|i, _| *i >= lo && *i <= f + length);
    for i in (lo..=f).rev() {
        if d.tracks.contains_key(&i) || d.track_failed.contains(&i) {
            continue;
        }
        if let Some(c) = d.cache.get(&i) {
            if c.data.positions.len() == n {
                d.tracks.insert(i, extract_track(&c.data.positions, &c.data.attrs, &key.2, count));
            } else {
                d.track_failed.insert(i);
            }
        } else if allow_jobs
            && d.track_loading.len() < MAX_TRACK_LOADERS
            && !d.track_loading.contains(&i)
            && !d.loading.contains(&i)
            && let Some(topo) = d.topology.clone()
        {
            d.track_loading.insert(i);
            jobs.push((d.id, i, key.clone(), d.frames[i].path.clone(), topo));
        }
    }
}

/// A frame to read for the paths: dataset, frame, (tracked particles, point count), file, topology.
pub(in crate::session) type TrackJob = (u64, usize, TrackKey, PathBuf, Arc<Topology>);

/// What tracked positions were taken for: tracked particles, point count, the attributes that come along.
pub(in crate::session) type TrackKey = (usize, usize, Vec<String>);

/// The lines of the paths: one chain per tracked particle through its positions in the frames up to the shown one.
pub(in crate::session) fn sync_paths(renderer: &mut Renderer, device: &wgpu::Device, queue: &wgpu::Queue, d: &mut Dataset, active: &[Modifier], hidden: bool) {
    let Some(parent) = d.object else { return };
    let clear = |renderer: &mut Renderer, d: &mut Dataset| {
        if let Some(c) = d.paths.take()
            && let Some(o) = c.object
        {
            renderer.remove(o);
        }
        d.paths_key = None;
    };
    let settings = paths_settings(active);
    // The particles step aside if asked to, whether or not the lines are ready (so nothing flashes).
    if settings.as_ref().is_some_and(|p| !p.show_particles)
        && let Some(o) = renderer.object_mut(parent)
    {
        o.masked = true;
    }
    let (Some(p), Some(f), Some((count, n, _))) = (settings, d.shown, d.tracks_key.clone()) else { return clear(renderer, d) };
    let length = (p.length as usize).min(MAX_PATH_POSITIONS / count.max(1)).max(1);
    // The frames from the shown one back, as far as every one of them is known.
    let mut frames: Vec<usize> = vec![];
    for i in (f.saturating_sub(length)..=f).rev() {
        if d.tracks.contains_key(&i) {
            frames.push(i);
        } else {
            break;
        }
    }
    frames.reverse();
    if frames.len() < 2 {
        return clear(renderer, d);
    }
    let key = (f, frames.len(), count, n);
    if d.paths.is_none() || d.paths_key != Some(key) {
        clear(renderer, d);
        let m = frames.len();
        // One line after the other, each from the oldest frame to the newest.
        let positions: Vec<Vec3> = (0..count).flat_map(|k| frames.iter().map(move |i| (i, k))).map(|(i, k)| d.tracks[i].pos[k]).collect();
        let edges = (0..count as u32)
            .flat_map(|k| (0..m as u32 - 1).map(move |j| [k * m as u32 + j, k * m as u32 + j + 1, kf_core::EDGE_BOUNDARY, kf_core::EDGE_BOUNDARY]))
            .collect();
        let positions_of_lines = positions.clone();
        let mesh = kf_core::TriMesh { normals: vec![Vec3::Z; positions.len()], positions, indices: vec![0, 0, 0], attrs: vec![], edges, volume: None };
        let object = renderer.add(device, &Geometry::Mesh(mesh));
        // The attributes that color the lines and that a threshold judges them by, as they were at every point of
        // the lines (when every frame knows them); a coordinate is read off the positions.
        let along = |name: &str| -> Option<Vec<f32>> {
            if let Some(k) = COORDINATES.iter().position(|c| *c == name) {
                return Some(positions_of_lines.iter().map(|v| v[k]).collect());
            }
            let mut values = Vec::with_capacity(count * m);
            for k in 0..count {
                for i in &frames {
                    values.push(d.tracks[i].vals.get(name)?[k]);
                }
            }
            Some(values)
        };
        let mut attrs: Vec<Attribute> = vec![];
        if let ColorBy::Attribute(name) = &d.color_by
            && let Some(v) = along(name)
        {
            attrs.push(Attribute::new(name.clone(), v));
        }
        if let Some(name) = threshold_attribute(active).and_then(|t| t.attribute.as_deref())
            && !attrs.iter().any(|a| a.name == name)
            && let Some(v) = along(name)
        {
            attrs.push(Attribute::new(name.to_string(), v));
        }
        let no_key = DerivedKey { planes: vec![], crinkle: vec![], threshold: None, calcs: vec![], all: vec![], chains: vec![], source: 0 };
        d.paths = Some(Derived { object: Some(object), key: no_key, attrs, scalar: None, mask: None, arrow_places: None });
        d.paths_key = Some(key);
    }
    if let Some(paths) = d.paths.as_mut() {
        let filtered_by = paths.object.and_then(|o| renderer.object(o)).and_then(|o| o.active_filter.clone());
        mirror(renderer, queue, parent, paths, &d.color_by, true, hidden);
        // A threshold of the dataset takes away the parts of the lines where the particle's value was outside it.
        if let (Some(obj), Some(t)) = (paths.object, threshold_attribute(active)) {
            let name = t.attribute.as_deref().unwrap_or_default();
            let range = [t.lo.min(t.hi), t.lo.max(t.hi)];
            if filtered_by.as_deref() == Some(name) {
                // Mirroring dropped the filter but its values are still on the GPU.
                if let Some(o) = renderer.object_mut(obj) {
                    o.active_filter = filtered_by;
                    o.threshold = Some(range);
                }
            } else if let Some(a) = paths.attrs.iter().find(|a| a.name == name) {
                renderer.set_filter(queue, obj, name, &a.values, range);
            }
            if let Some(o) = renderer.object_mut(obj) {
                o.threshold_invert = t.invert && o.threshold.is_some();
            }
        }
        // Colored like the dataset (by an attribute as it was along the path, or by position); a plain
        // colored dataset, or one whose values are not known along the path, gets the color chosen.
        let follows = match &d.color_by {
            ColorBy::Attribute(_) => paths.scalar.is_some(),
            ColorBy::Coordinate(_) => true,
            _ => false,
        };
        if let Some(o) = paths.object.and_then(|o| renderer.object_mut(o)) {
            o.style.representation = kf_render::Representation::Wireframe;
            if !follows {
                o.style.color_mode = ColorMode::Solid;
            }
            o.style.color = [p.color[0], p.color[1], p.color[2], 1.0];
            o.style.opacity = 1.0;
        }
    }
}
