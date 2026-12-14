//! Streamlines: lines that follow a vector attribute through a volume mesh.
use super::*;
use kf_core::streamline::{Line, Locator, StreamOptions, box_grid, cells_to_points, jittered, streamlines};
use std::time::Instant;

/// Most points all the lines of one modifier have together.
const MAX_STREAM_POINTS: usize = 2_000_000;

/// The vector at every point of the mesh: the three components of the group `vector`, where the cells' data is averaged to the points.
fn field_of(volume: &Volume, calcs: &[Calc], vector: &str) -> Option<Vec<Vec3>> {
    let names: Vec<String> = volume.point_attrs.iter().chain(&volume.cell_attrs).map(|a| a.name.clone()).collect();
    let (_, [x, y, z]) = kf_core::vector_groups(&names).into_iter().find(|g| g.0 == vector)?;
    let at_points = |name: &str| -> Option<Vec<f32>> {
        let (values, per_cell) = cell_values(volume, calcs, name)?;
        Some(if per_cell { cells_to_points(volume, &values) } else { values })
    };
    let (x, y, z) = (at_points(&names[x])?, at_points(&names[y])?, at_points(&names[z])?);
    let finite = |v: f32| if v.is_finite() { v } else { 0.0 };
    Some((0..volume.positions.len()).map(|i| Vec3::new(finite(x[i]), finite(y[i]), finite(z[i]))).collect())
}

impl Session {
    /// Lines for the statistics box about the last time streamlines and iso-surfaces were made (empty when there are none).
    pub fn modifier_stats(&self) -> String {
        let mut out = String::new();
        // (Only when something is made from the data: that is where the time goes.)
        if self.datasets.iter().any(|d| d.streams.is_some() || !d.iso.is_empty()) {
            out += &format!("\nframe sync {:.1} ms", self.sync_ms);
        }
        if let Some(t) = self.datasets.iter().filter(|d| d.streams.is_some()).find_map(|d| d.stream_timing) {
            let grid = if t.reused { "reused".to_string() } else { format!("{:.0}", t.grid) };
            out += &format!("\nstreamlines {:.0} ms: grid {grid}, field {:.0}, lines {:.0}, upload {:.0}", t.total, t.field, t.lines, t.upload);
        }
        if let Some(t) = self.datasets.iter().filter(|d| !d.iso.is_empty()).find_map(|d| d.iso_timing) {
            out += &format!("\niso {:.0} ms: values {:.0}, {} level(s) {:.0}, upload {:.0}", t.total, t.values, t.levels, t.surfaces, t.upload);
        }
        out
    }
}

/// The length of a step: about half the size of a cell.
fn step_of(volume: &Volume) -> f32 {
    let (mut lo, mut hi) = (Vec3::splat(f32::INFINITY), Vec3::splat(f32::NEG_INFINITY));
    for p in volume.positions.iter().filter(|p| p.is_finite()) {
        lo = lo.min(*p);
        hi = hi.max(*p);
    }
    let size = hi - lo;
    let cells = volume.cell_count().max(1) as f32;
    // A flat mesh has no volume to share out: its area is.
    let flat = size.min_element() < size.max_element() * 1e-3;
    let edge = if flat {
        let mut s = [size.x, size.y, size.z];
        s.sort_by(f32::total_cmp);
        (s[1] * s[2] / cells).sqrt()
    } else {
        (size.x * size.y * size.z / cells).cbrt()
    };
    edge * 0.5
}

/// Keep the lines of a streamlines modifier in step with it: made again when it, the mesh or the data coloured by changes.
pub(in crate::session) fn sync_streams(
    renderer: &mut Renderer,
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    d: &mut Dataset,
    active: &[Modifier],
    hidden: bool,
) {
    let Some(parent) = d.object else { return };
    let settings = active.iter().find_map(|m| match &m.kind {
        ModifierKind::Streamlines(s) => Some(s.clone()),
        _ => None,
    });
    // The mesh steps aside if asked to, whether or not the lines are ready (every frame, so that removing the modifier brings it back).
    if settings.as_ref().is_some_and(|s| !s.show_data) {
        for o in [Some(parent), d.shell.as_ref().and_then(|c| c.object), d.cap.as_ref().and_then(|c| c.object)].into_iter().flatten() {
            if let Some(o) = renderer.object_mut(o) {
                o.masked = true;
            }
        }
    }
    let wanted = settings.and_then(|s| s.vector.clone().map(|v| (v, s)));
    let (Some((vector, s)), Some(volume)) = (wanted, d.active_volume()) else {
        for o in [d.streams.take(), d.stream_seeds.take()].into_iter().flatten().filter_map(|c| c.object) {
            renderer.remove(o);
        }
        (d.stream_locator, d.stream_timing) = (None, None);
        return;
    };
    let ClipShape::Box { center, size } = s.region.shape else { return };
    let keep = d.shell.as_ref().and_then(|s| s.mask.clone());
    let colored = match &d.color_by {
        ColorBy::Attribute(n) => n.clone(),
        _ => String::new(),
    };
    let source = (Arc::as_ptr(&volume) as usize as u64) ^ keep.as_ref().map_or(0, |k| (Arc::as_ptr(k) as usize as u64).rotate_left(21));
    let model = d.model;
    let mut calcs: Vec<(String, String)> = d.calcs.iter().map(|c| (c.name.clone(), c.expr.clone())).collect();
    // Everything that decides the lines, as text.
    calcs.push((
        "<streamlines>".into(),
        format!(
            "{vector}|{}|{:?}|{}|{}|{}|{:?}|{}|{center:?}|{size:?}|{colored}|{:?}",
            s.jittered,
            s.grid,
            s.seeds,
            s.jitter_seed,
            s.both,
            s.cutoff,
            s.show_seeds,
            model.to_cols_array().map(f32::to_bits)
        ),
    ));
    let key = DerivedKey { planes: vec![], crinkle: vec![], threshold: None, calcs, all: vec![], chains: vec![], source };
    if d.streams.as_ref().map(|c| &c.key) != Some(&key) {
        for o in [d.streams.take(), d.stream_seeds.take()].into_iter().flatten().filter_map(|c| c.object) {
            renderer.remove(o);
        }
        let mut made = Derived { object: None, key, attrs: vec![], scalar: None, mask: None, arrow_places: None };
        let started = Instant::now();
        let mut timing = StreamTiming { total: 0.0, grid: 0.0, reused: false, field: 0.0, lines: 0.0, upload: 0.0 };
        let ms = |t: Instant| t.elapsed().as_secs_f32() * 1000.0;
        let field = field_of(&volume, &d.calcs, &vector);
        timing.field = ms(started);
        if let Some(field) = field {
            // The box is given where the data is shown; the mesh is in its own space.
            let to_object = model.inverse();
            let places = if s.jittered { jittered(center, size, s.seeds as usize, s.jitter_seed) } else { box_grid(center, size, s.grid.map(|n| n as usize)) };
            let seeds: Vec<Vec3> = places.into_iter().take(s.seed_count()).map(|p| to_object.transform_point3(p)).filter(|p| p.is_finite()).collect();
            let step = step_of(&volume);
            let sides = if s.both { 2 } else { 1 };
            let mut max_steps = (MAX_STREAM_POINTS / (seeds.len().max(1) * sides)).clamp(2, 4000);
            // The cutoff is a length where the data is shown; the mesh is in its own space, which may be scaled.
            let scale = model.transform_vector3(Vec3::X).length().max(1e-12);
            if let Some(cutoff) = s.cutoff {
                max_steps = max_steps.min(((cutoff / scale / step).ceil() as usize).max(1));
            }
            if s.show_seeds && !seeds.is_empty() {
                let cloud = kf_core::PointCloud { positions: seeds.clone(), colors: None, attrs: vec![] };
                let key = DerivedKey { planes: vec![], crinkle: vec![], threshold: None, calcs: vec![], all: vec![], chains: vec![], source: 0 };
                d.stream_seeds = Some(Derived {
                    object: Some(renderer.add(device, &Geometry::Points(cloud))),
                    key,
                    attrs: vec![],
                    scalar: None,
                    mask: None,
                    arrow_places: None,
                });
            }
            let opts = StreamOptions { step, max_steps, forward: true, backward: s.both };
            // The grid made for an earlier frame does for this one if the mesh has not moved.
            let keep = keep.as_ref().map(|k| k.as_slice());
            let t = Instant::now();
            timing.reused = d.stream_locator.as_ref().is_some_and(|l| l.fits(&volume, keep));
            if !timing.reused {
                d.stream_locator = Locator::new(&volume, keep).map(Arc::new);
            }
            timing.grid = if timing.reused { 0.0 } else { ms(t) };
            let t = Instant::now();
            let lines: Vec<Line> = d.stream_locator.as_ref().map(|loc| streamlines(loc, &field, &seeds, opts)).unwrap_or_default();
            timing.lines = ms(t);
            let t = Instant::now();
            let lines: Vec<&Line> = lines.iter().filter(|l| l.positions.len() >= 2).collect();
            if !lines.is_empty() {
                let positions: Vec<Vec3> = lines.iter().flat_map(|l| l.positions.iter().copied()).collect();
                let mut edges = vec![];
                let mut start = 0u32;
                for l in &lines {
                    let n = l.positions.len() as u32;
                    edges.extend((0..n - 1).map(|j| [start + j, start + j + 1, kf_core::EDGE_BOUNDARY, kf_core::EDGE_BOUNDARY]));
                    start += n;
                }
                // The data the lines are coloured by, read where each point of a line lies in the mesh.
                if !colored.is_empty() {
                    let values: Option<Vec<f32>> = if colored == kf_core::magnitude_name(&vector) {
                        Some(lines.iter().flat_map(|l| l.hits.iter().map(|h| h.vector_at(&field).length())).collect())
                    } else if let Some(k) = COORDINATES.iter().position(|c| *c == colored) {
                        Some(positions.iter().map(|p| p[k]).collect())
                    } else {
                        cell_values(&volume, &d.calcs, &colored).map(|(v, per_cell)| {
                            let at_points = if per_cell { cells_to_points(&volume, &v) } else { v };
                            lines.iter().flat_map(|l| l.hits.iter().map(|h| h.at(&at_points)).collect::<Vec<_>>()).collect()
                        })
                    };
                    if let Some(v) = values {
                        made.attrs.push(Attribute::new(colored.clone(), v));
                    }
                }
                let mesh = kf_core::TriMesh { normals: vec![Vec3::Z; positions.len()], positions, indices: vec![0, 0, 0], attrs: vec![], edges, volume: None };
                made.object = Some(renderer.add(device, &Geometry::Mesh(mesh)));
            }
            timing.upload = ms(t);
        }
        timing.total = ms(started);
        d.stream_timing = Some(timing);
        d.streams = Some(made);
    }
    if let Some(marks) = d.stream_seeds.as_mut() {
        mirror(renderer, queue, parent, marks, &d.color_by, false, hidden);
        if let Some(o) = marks.object.and_then(|o| renderer.object_mut(o)) {
            o.style.color_mode = ColorMode::Solid;
            o.style.color = [1.0, 0.85, 0.1, 1.0];
            o.style.point_size = 7.0;
            o.style.opacity = 1.0;
        }
    }
    if let Some(lines) = d.streams.as_mut() {
        mirror(renderer, queue, parent, lines, &d.color_by, true, hidden);
        // Lines, whatever the mesh is drawn as (a surface look would draw nothing of them).
        if let Some(o) = lines.object.and_then(|o| renderer.object_mut(o)) {
            o.style.representation = kf_render::Representation::Wireframe;
            o.style.opacity = 1.0;
        }
    }
}
