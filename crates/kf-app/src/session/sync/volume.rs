//! What volume meshes are drawn with, slices and thresholds.
use super::*;

/// Keep what a volume mesh is drawn with in step with its modifiers: with a threshold, the outer
/// surface of the cells it keeps; with clip planes, the cut face through those cells.
pub(in crate::session) fn sync_volume(renderer: &mut Renderer, device: &wgpu::Device, queue: &wgpu::Queue, d: &mut Dataset, active: &[Modifier]) {
    let (Some(volume), Some(parent)) = (d.active_volume(), d.object) else { return };
    // Whether the dataset's group hides it: the derived objects follow that, not the parent's own flag.
    let hidden = renderer.object(parent).is_some_and(|o| o.suppressed);
    let mut calcs: Vec<(String, String)> = d.calcs.iter().map(|c| (c.name.clone(), c.expr.clone())).collect();
    // A size modifier gives the cells new data: the surface is made from the cells to show it.
    let sized = d.sized_volume.is_some();
    if sized {
        calcs.push(("<size>".into(), String::new()));
    }
    // The threshold counts only if it is on something the cells have (calculated values are not).
    let threshold = active
        .iter()
        .find_map(|m| match &m.kind {
            ModifierKind::Threshold(t) => t.attribute.clone().map(|n| (n, t.lo.min(t.hi), t.lo.max(t.hi), t.invert)),
            _ => None,
        })
        .filter(|(n, ..)| volume.point_attrs.iter().chain(&volume.cell_attrs).any(|a| a.name == *n));
    let equation = |crinkle: bool| -> Vec<[f32; 4]> {
        active
            .iter()
            .flat_map(|m| match &m.kind {
                ModifierKind::ClipPlane(c) if c.crinkle == crinkle => c.equations().into_iter().map(|p| plane_to_object(p, &d.model)).collect(),
                _ => vec![],
            })
            .take(kf_render::MAX_CLIP_PLANES)
            .collect()
    };
    let (planes, crinkle) = (equation(false), equation(true));

    // The surface of the kept cells.
    let source = Arc::as_ptr(&volume) as usize as u64;
    let shell_key =
        DerivedKey { planes: vec![], crinkle: crinkle.clone(), threshold: threshold.clone(), calcs: calcs.clone(), all: vec![], chains: vec![], source };
    if d.shell.as_ref().map(|c| &c.key) != Some(&shell_key) {
        if let Some(o) = d.shell.take().and_then(|c| c.object) {
            renderer.remove(o);
        }
        if threshold.is_some() || !crinkle.is_empty() || sized {
            // The cells that pass the threshold, and that a crinkle clip keeps.
            let mut mask = threshold
                .as_ref()
                .and_then(|(name, lo, hi, invert)| volume.cell_mask(name, *lo, *hi, *invert))
                .unwrap_or_else(|| vec![true; volume.cell_count()]);
            if !crinkle.is_empty() {
                for (m, k) in mask.iter_mut().zip(volume.crinkle_mask(&crinkle)) {
                    *m &= k;
                }
            }
            let mask = Some(Arc::new(mask));
            let mut shell = Derived { object: None, key: shell_key, attrs: vec![], scalar: None, mask, arrow_places: None };
            if let Some(m) = &shell.mask {
                // (The faces on the outside depend on which cells are kept, not on their data: a frame with the same cells has them.)
                let kept = m.iter().fold(m.len() as u64, |h, &k| (h.rotate_left(3) ^ u64::from(k)).wrapping_mul(0x9E37_79B9_7F4A_7C15));
                let faces = match d.outer_cache.as_ref().filter(|c| {
                    Arc::ptr_eq(&c.positions, &volume.positions)
                        && Arc::ptr_eq(&c.types, &volume.types)
                        && Arc::ptr_eq(&c.conn, &volume.conn)
                        && c.grid == volume.grid
                        && c.kept == kept
                }) {
                    Some(c) => c.faces.clone(),
                    None => {
                        let faces = Arc::new(volume.outer_faces(Some(m)));
                        d.outer_cache = Some(OuterCache {
                            positions: volume.positions.clone(),
                            types: volume.types.clone(),
                            conn: volume.conn.clone(),
                            grid: volume.grid,
                            kept,
                            faces: faces.clone(),
                        });
                        faces
                    }
                };
                let mut mesh = volume.surface_of(&faces);
                if !mesh.indices.is_empty() {
                    let mut attrs = std::mem::take(&mut mesh.attrs);
                    add_calcs(&mut attrs, &d.calcs, &mesh.positions);
                    shell.object = Some(renderer.add(device, &Geometry::Mesh(mesh)));
                    shell.attrs = attrs;
                }
            }
            d.shell = Some(shell);
        }
    }
    let shell_mask = d.shell.as_ref().and_then(|s| s.mask.clone());
    // The loaded surface gives way to it.
    if d.shell.is_some()
        && let Some(o) = renderer.object_mut(parent)
    {
        o.masked = true;
    }
    if let Some(shell) = d.shell.as_mut() {
        mirror(renderer, queue, parent, shell, &d.color_by, true, hidden);
    }

    // The cut face.
    let cap_key = DerivedKey { planes, crinkle, threshold: threshold.filter(|_| shell_mask.is_some()), calcs, all: vec![], chains: vec![], source };
    if d.cap.as_ref().map(|c| &c.key) != Some(&cap_key) {
        if let Some(o) = d.cap.take().and_then(|c| c.object) {
            renderer.remove(o);
        }
        if cap_key.planes.is_empty() {
            return;
        }
        let section = volume.section(&cap_key.planes, shell_mask.as_ref().map(|m| m.as_slice()));
        let mut cap = Derived { object: None, key: cap_key, attrs: vec![], scalar: None, mask: None, arrow_places: Some(section.on_cell_edges) };
        if !section.indices.is_empty() {
            let mut attrs = section.attrs;
            add_calcs(&mut attrs, &d.calcs, &section.positions);
            let mesh = kf_core::TriMesh {
                positions: section.positions,
                normals: section.normals,
                indices: section.indices,
                attrs: vec![],
                edges: section.edges,
                volume: None,
            };
            cap.object = Some(renderer.add(device, &Geometry::Mesh(mesh)));
            cap.attrs = attrs;
        }
        d.cap = Some(cap);
    }
    if let Some(cap) = d.cap.as_mut() {
        mirror(renderer, queue, parent, cap, &d.color_by, false, hidden);
    }
    // Without a kept-cells surface the cut face is thresholded by value like the loaded surface.
    if shell_mask.is_none()
        && let Some(cap) = &d.cap
        && let Some(obj) = cap.object
    {
        let t = active.iter().find_map(|m| match &m.kind {
            ModifierKind::Threshold(t) if t.attribute.is_some() => Some(t),
            _ => None,
        });
        match t {
            Some(t) => {
                let name = t.attribute.as_deref().unwrap_or_default();
                let range = [t.lo.min(t.hi), t.lo.max(t.hi)];
                if renderer.object(obj).is_some_and(|o| o.active_filter.as_deref() == Some(name)) {
                    if let Some(o) = renderer.object_mut(obj) {
                        o.threshold = Some(range);
                    }
                } else if let Some(a) = cap.attrs.iter().find(|a| a.name == name) {
                    renderer.set_filter(queue, obj, name, &a.values, range);
                } else {
                    renderer.clear_filter(obj);
                }
                if let Some(o) = renderer.object_mut(obj) {
                    o.threshold_invert = t.invert && o.threshold.is_some();
                }
            }
            None => renderer.clear_filter(obj),
        }
    }
}

/// A slice shows only what lies in its plane: the line where it cuts the surface and, for a volume
/// mesh, the cut face. The rest of the dataset is masked while a slice is on.
pub(in crate::session) fn sync_slice(renderer: &mut Renderer, device: &wgpu::Device, queue: &wgpu::Queue, d: &mut Dataset, active: &[Modifier], hidden: bool) {
    let Some(parent) = d.object else { return };
    let all: Vec<[f32; 4]> = active
        .iter()
        .flat_map(|m| match &m.kind {
            ModifierKind::ClipPlane(c) if !(c.crinkle && d.volume.is_some()) => c.equations().into_iter().map(|p| plane_to_object(p, &d.model)).collect(),
            _ => vec![],
        })
        .take(kf_render::MAX_CLIP_PLANES)
        .collect();
    let chains = slice_chains(active, &d.model);
    let sliced = !chains.is_empty() && !d.is_points();
    // The rest of the dataset steps aside (every frame, so that removing the slice brings it back).
    if let Some(o) = renderer.object_mut(parent) {
        o.masked |= sliced;
    }
    for o in [d.shell.as_ref().and_then(|c| c.object), d.cap.as_ref().and_then(|c| c.object)].into_iter().flatten() {
        if let Some(o) = renderer.object_mut(o) {
            o.masked = sliced;
        }
    }
    let clear = |renderer: &mut Renderer, d: &mut Dataset| {
        for c in [d.slice.take(), d.slice_cap.take(), d.slice_points.take()].into_iter().flatten() {
            if let Some(o) = c.object {
                renderer.remove(o);
            }
        }
        d.slice_positions = None;
    };
    if !sliced || d.shell.as_ref().is_some_and(|s| s.object.is_none()) {
        return clear(renderer, d);
    }
    // What was cut: the shell of a volume mesh, else the loaded surface (this frame's, if animated).
    let source = d.shown().map_or(0, |o| o ^ ((d.shown.map_or(0, |f| f as u64 + 1)) << 40));
    let calcs: Vec<(String, String)> = d.calcs.iter().map(|c| (c.name.clone(), c.expr.clone())).collect();
    let key = DerivedKey { planes: vec![], crinkle: vec![], threshold: None, calcs, all, chains, source };
    if d.slice.as_ref().map(|c| &c.key) != Some(&key) {
        clear(renderer, d);
        let keep = d.shell.as_ref().and_then(|s| s.mask.clone());
        let (positions, indices): (Arc<Vec<Vec3>>, Vec<u32>) = if let (Some(volume), Some(shell)) = (&d.active_volume(), &d.shell) {
            let mesh = volume.surface(shell.mask.as_ref().map(|m| m.as_slice()));
            (Arc::new(mesh.positions), mesh.indices)
        } else {
            let Some(indices) = d.topology.as_ref().and_then(|t| t.indices.as_deref().cloned()) else { return };
            if d.is_animated() {
                let Some(pos) = d.frame_positions() else { return };
                (Arc::new(pos.clone()), indices)
            } else {
                if d.slice_positions.is_none() {
                    d.slice_positions = renderer.read_positions(device, queue, parent).map(Arc::new);
                }
                let Some(pos) = d.slice_positions.clone() else { return };
                (pos, indices)
            }
        };
        let volume = d.active_volume();
        let out = slice_output(volume.as_deref().map(|v| (v, keep.as_ref().map(|k| k.as_slice()))), (&positions, &indices), &key.chains, &key.all);
        let mut line = Derived { object: None, key: key.clone(), attrs: vec![], scalar: None, mask: None, arrow_places: None };
        if !out.lines.is_empty() {
            let positions: Vec<Vec3> = out.lines.iter().flatten().copied().collect();
            let edges = (0..out.lines.len() as u32).map(|i| [2 * i, 2 * i + 1, kf_core::EDGE_BOUNDARY, kf_core::EDGE_BOUNDARY]).collect();
            let mesh = kf_core::TriMesh { normals: vec![Vec3::Z; positions.len()], positions, indices: vec![0, 0, 0], attrs: vec![], edges, volume: None };
            line.object = Some(renderer.add(device, &Geometry::Mesh(mesh)));
        }
        d.slice = Some(line);
        // Where a slice of a slice of a surface cuts: points.
        if !out.points.is_empty() {
            let cloud = kf_core::PointCloud { positions: out.points, colors: None, attrs: vec![] };
            d.slice_points = Some(Derived {
                object: Some(renderer.add(device, &Geometry::Points(cloud))),
                key: key.clone(),
                attrs: vec![],
                scalar: None,
                mask: None,
                arrow_places: None,
            });
        }
        // The cut face of a volume mesh.
        if let Some(section) = out.section.filter(|s| !s.indices.is_empty()) {
            let mut attrs = section.attrs;
            add_calcs(&mut attrs, &d.calcs, &section.positions);
            let mesh = kf_core::TriMesh {
                positions: section.positions,
                normals: section.normals,
                indices: section.indices,
                attrs: vec![],
                edges: section.edges,
                volume: None,
            };
            d.slice_cap = Some(Derived {
                object: Some(renderer.add(device, &Geometry::Mesh(mesh))),
                key,
                attrs,
                scalar: None,
                mask: None,
                arrow_places: Some(section.on_cell_edges),
            });
        }
    }
    if let Some(face) = d.slice_cap.as_mut() {
        mirror(renderer, queue, parent, face, &d.color_by, false, hidden);
    }
    if let Some(line) = d.slice.as_mut() {
        mirror(renderer, queue, parent, line, &d.color_by, false, hidden);
        if let Some(o) = line.object.and_then(|o| renderer.object_mut(o)) {
            o.style.representation = kf_render::Representation::Wireframe;
            o.style.color_mode = ColorMode::Solid;
            o.style.color = [1.0, 0.85, 0.1, 1.0];
            o.style.opacity = 1.0;
        }
    }
    if let Some(points) = d.slice_points.as_mut() {
        mirror(renderer, queue, parent, points, &d.color_by, false, hidden);
        if let Some(o) = points.object.and_then(|o| renderer.object_mut(o)) {
            o.style.color_mode = ColorMode::Solid;
            o.style.color = [1.0, 0.85, 0.1, 1.0];
            o.style.point_size = 7.0;
        }
    }
}

/// The values of data on the cells at the points: the average over the cells that meet there.
fn cells_to_points(volume: &Volume, per_cell: &[f32]) -> Vec<f32> {
    let (mut sum, mut count) = (vec![0.0f32; volume.positions.len()], vec![0u32; volume.positions.len()]);
    let mut at = 0;
    for (cell, &ty) in volume.types.iter().enumerate() {
        let n = kf_core::volume::nodes_of(ty).unwrap_or(0);
        for &p in volume.nodes(at, n).as_deref().unwrap_or(&[]) {
            sum[p as usize] += per_cell.get(cell).copied().unwrap_or(f32::NAN);
            count[p as usize] += 1;
        }
        at += n;
    }
    sum.iter().zip(&count).map(|(s, c)| if *c > 0 { s / *c as f32 } else { f32::NAN }).collect()
}

/// The surfaces where an attribute has each of some values inside a volume mesh, in the cells that are kept.
pub(in crate::session) fn sync_iso(renderer: &mut Renderer, device: &wgpu::Device, queue: &wgpu::Queue, d: &mut Dataset, active: &[Modifier], hidden: bool) {
    let Some(parent) = d.object else { return };
    let wanted = active.iter().find_map(|m| match &m.kind {
        ModifierKind::Isosurface(i) => i.attribute.clone().map(|a| (a, i.levels.clone(), i.hide_data, i.smooth)),
        _ => None,
    });
    let (Some((name, levels, hide, smooth)), Some(volume)) = (wanted, d.active_volume()) else {
        for o in d.iso.drain(..).filter_map(|c| c.object) {
            renderer.remove(o);
        }
        d.iso_timing = None;
        return;
    };
    // The surface of the data steps aside (every frame, so that removing the modifier brings it back).
    if hide {
        for o in [Some(parent), d.shell.as_ref().and_then(|c| c.object), d.cap.as_ref().and_then(|c| c.object)].into_iter().flatten() {
            if let Some(o) = renderer.object_mut(o) {
                o.masked = true;
            }
        }
    }
    let keep = d.shell.as_ref().and_then(|s| s.mask.clone());
    let mut calcs: Vec<(String, String)> = d.calcs.iter().map(|c| (c.name.clone(), c.expr.clone())).collect();
    // What the surface is coloured by, if that is data on the cells: it is averaged to the points to be carried onto the surface.
    let colored = match &d.color_by {
        ColorBy::Attribute(n) if !volume.point_attrs.iter().any(|a| a.name == *n) && volume.cell_attrs.iter().any(|a| a.name == *n) => Some(n.clone()),
        _ => None,
    };
    if let Some(n) = &colored {
        calcs.push(("<iso colour>".into(), n.clone()));
    }
    let source = (Arc::as_ptr(&volume) as usize as u64) ^ keep.as_ref().map_or(0, |k| (Arc::as_ptr(k) as usize as u64).rotate_left(21));
    while d.iso.len() > levels.len() {
        if let Some(o) = d.iso.pop().and_then(|c| c.object) {
            renderer.remove(o);
        }
    }
    // The levels that have to be made again: the surface of one that is as it was stays.
    let key_of = |level: f32| DerivedKey {
        planes: vec![],
        crinkle: vec![],
        threshold: Some((name.clone(), level, 0.0, false)),
        calcs: calcs.clone(),
        all: vec![],
        chains: vec![],
        source,
    };
    let todo: Vec<usize> = (0..levels.len()).filter(|&i| d.iso.get(i).map(|c| &c.key) != Some(&key_of(levels[i].value))).collect();
    if !todo.is_empty() {
        let started = std::time::Instant::now();
        let ms = |t: std::time::Instant| t.elapsed().as_secs_f32() * 1000.0;
        for &i in &todo {
            if let Some(o) = d.iso.get_mut(i).and_then(|c| c.object.take()) {
                renderer.remove(o);
            }
        }
        // The values of the attribute, and the data that is carried onto the surfaces, are worked out once for all the levels.
        let points = cell_values(&volume, &d.calcs, &name).map(|(v, per_cell)| if per_cell { cells_to_points(&volume, &v) } else { v });
        let extra: Vec<Attribute> = colored
            .as_ref()
            .and_then(|n| volume.cell_attrs.iter().find(|a| a.name == *n))
            .map(|a| vec![Attribute::new(a.name.clone(), cells_to_points(&volume, &a.values))])
            .unwrap_or_default();
        let values_ms = ms(started);
        // The levels are worked out side by side.
        let t = std::time::Instant::now();
        let wanted: Vec<f32> = todo.iter().map(|&i| levels[i].value).collect();
        let sections = match &points {
            Some(points) => volume.iso_surfaces(points, &wanted, keep.as_ref().map(|k| k.as_slice()), &extra),
            None => vec![],
        };
        let surfaces_ms = ms(t);
        let t = std::time::Instant::now();
        let mut sections = sections.into_iter();
        for &i in &todo {
            let mut iso = Derived { object: None, key: key_of(levels[i].value), attrs: vec![], scalar: None, mask: None, arrow_places: None };
            if let Some(section) = sections.next().filter(|s| !s.indices.is_empty()) {
                let mut attrs = section.attrs;
                add_calcs(&mut attrs, &d.calcs, &section.positions);
                let mesh = kf_core::TriMesh {
                    positions: section.positions,
                    normals: section.normals,
                    indices: section.indices,
                    attrs: vec![],
                    edges: vec![],
                    volume: None,
                };
                iso.object = Some(renderer.add(device, &Geometry::Mesh(mesh)));
                iso.attrs = attrs;
            }
            if i < d.iso.len() {
                d.iso[i] = iso;
            } else {
                d.iso.push(iso);
            }
        }
        d.iso_timing = Some(IsoTiming { total: ms(started), values: values_ms, surfaces: surfaces_ms, upload: ms(t), levels: todo.len() });
    }
    for (iso, level) in d.iso.iter_mut().zip(&levels) {
        mirror(renderer, queue, parent, iso, &d.color_by, false, hidden);
        // (Each takes the look of the data, except for how it is shaded and how opaque it is.)
        if let Some(o) = iso.object.and_then(|o| renderer.object_mut(o)) {
            o.style.flat_shading = !smooth;
            o.style.opacity = level.opacity;
        }
    }
}

/// The chains of slices: a slice made a child of another slice cuts what that one left, so only the last
/// slice of each chain is shown. Each chain lists its planes (in object space), first cut first.
pub(in crate::session) fn slice_chains(active: &[Modifier], model: &Mat4) -> Vec<Vec<[f32; 4]>> {
    let planes: Vec<(u64, [f32; 4])> = active
        .iter()
        .filter_map(|m| match &m.kind {
            ModifierKind::Slice(c) => kf_render::clip_plane_equation(c.origin, c.normal, false).map(|p| (m.id, plane_to_object(p, model))),
            _ => None,
        })
        .collect();
    let parent_of = |id: u64| active.iter().find(|m| m.id == id).and_then(|m| m.parent);
    // The slices above `id`, nearest first.
    let above = |id: u64| {
        let mut out = vec![];
        let mut cur = parent_of(id);
        for _ in 0..64 {
            let Some(p) = cur else { break };
            if planes.iter().any(|(i, _)| *i == p) {
                out.push(p);
            }
            cur = parent_of(p);
        }
        out
    };
    let covered: HashSet<u64> = planes.iter().flat_map(|(id, _)| above(*id)).collect();
    planes
        .iter()
        .filter(|(id, _)| !covered.contains(id))
        .map(|(id, plane)| {
            let mut chain: Vec<[f32; 4]> = above(*id).into_iter().rev().filter_map(|a| planes.iter().find(|(i, _)| *i == a).map(|(_, p)| *p)).collect();
            chain.push(*plane);
            chain
        })
        .collect()
}

/// What the slices leave: a cut face (volume meshes), lines and points.
#[derive(Default)]
pub(in crate::session) struct SliceOutput {
    pub(in crate::session) section: Option<kf_core::Section>,
    pub(in crate::session) lines: Vec<[Vec3; 2]>,
    pub(in crate::session) points: Vec<Vec3>,
}

/// Cut the data with the chains of slices. `volume` is the cells with the ones to keep, `surface` what shows
/// of the data (positions and triangles); `limits` are the clip planes, which every result stays inside.
/// A slice of a volume is a face, of that face a line, of that line a point; of a surface a line, then a point.
pub(in crate::session) fn slice_output(
    volume: Option<(&Volume, Option<&[bool]>)>,
    surface: (&[Vec3], &[u32]),
    chains: &[Vec<[f32; 4]>],
    limits: &[[f32; 4]],
) -> SliceOutput {
    let mut out = SliceOutput::default();
    let mut roots = vec![];
    for chain in chains {
        match (volume, chain.len()) {
            (Some(_), 1) => roots.push(chain[0]),
            (Some((v, keep)), k) => {
                let face = v.slice(&chain[..1], limits, keep);
                let lines = kf_core::slice_segments(&face.positions, &face.indices, chain[1], limits);
                if k == 2 {
                    out.lines.extend(lines);
                } else if k == 3 {
                    out.points.extend(kf_core::slice_points(&lines, chain[2], limits));
                }
            }
            (None, 1) => out.lines.extend(kf_core::slice_segments(surface.0, surface.1, chain[0], limits)),
            (None, 2) => {
                let lines = kf_core::slice_segments(surface.0, surface.1, chain[0], limits);
                out.points.extend(kf_core::slice_points(&lines, chain[1], limits));
            }
            _ => {}
        }
    }
    if let (Some((v, keep)), false) = (volume, roots.is_empty()) {
        out.section = Some(v.slice(&roots, limits, keep));
        for plane in &roots {
            out.lines.extend(kf_core::slice_segments(surface.0, surface.1, *plane, limits));
        }
    }
    out
}

/// Make `derived` look like its `parent`: the same style, visibility and colouring. A shell is clipped
/// by the shader like its parent was; a cap was cut by the planes already.
pub(in crate::session) fn mirror(
    renderer: &mut Renderer,
    queue: &wgpu::Queue,
    parent: u64,
    derived: &mut Derived,
    color_by: &ColorBy,
    clip: bool,
    hidden: bool,
) {
    let Some(obj) = derived.object else { return };
    let Some(p) = renderer.object(parent) else { return };
    let (style, planes, bounds, model, seed) = (p.style.clone(), p.clip_planes.clone(), p.locked_bounds, p.model, p.color_seed);
    let Some(o) = renderer.object_mut(obj) else { return };
    o.style = style;
    o.suppressed = hidden;
    o.locked_bounds = bounds;
    o.model = model;
    o.color_seed = seed;
    o.clip_planes = if clip { planes } else { vec![] };
    if !clip {
        o.style.face_orientation = false;
    }
    o.threshold = None;
    if let ColorBy::Attribute(n) = color_by {
        if derived.scalar.as_deref() != Some(n) {
            match derived.attrs.iter().find(|a| a.name == *n) {
                Some(a) if renderer.set_scalar(queue, obj, n, &a.values) => derived.scalar = Some(n.clone()),
                _ => derived.scalar = None,
            }
        }
        if let Some(o) = renderer.object_mut(obj) {
            o.style.color_mode = if derived.scalar.is_some() { ColorMode::Scalar } else { ColorMode::Solid };
        }
    } else {
        derived.scalar = None;
    }
    renderer.clear_filter(obj);
}

pub(in crate::session) fn sync_threshold(renderer: &mut Renderer, device: &wgpu::Device, queue: &wgpu::Queue, obj: u64, d: &Dataset, active: &[Modifier]) {
    let own = active.iter().find_map(|m| match &m.kind {
        ModifierKind::Threshold(t) if t.attribute.is_some() => Some(t.clone()),
        _ => None,
    });
    // Without a threshold, a comparison leaves out the particles it has no value for (NaN is in no range).
    let implicit = || {
        active.iter().find_map(|m| match &m.kind {
            ModifierKind::Compare(c) if c.uncovered == Uncovered::Hide && c.attribute.is_some() => {
                Some(Threshold { attribute: Some(c.difference_name()), lo: f32::MIN, hi: f32::MAX, log: false, invert: false })
            }
            _ => None,
        })
    };
    let Some(t) = own.or_else(implicit) else { return renderer.clear_filter(obj) };
    let t = &t;
    let name = t.attribute.as_deref().unwrap_or_default();
    let range = [t.lo.min(t.hi), t.lo.max(t.hi)];
    if renderer.object(obj).is_some_and(|o| o.active_filter.as_deref() == Some(name)) {
        if let Some(o) = renderer.object_mut(obj) {
            o.threshold = Some(range);
        }
    } else if let Some(a) = d.shown_attr(name) {
        renderer.set_filter(queue, obj, name, &a.values, range);
    } else if let Some(k) = COORDINATES.iter().position(|c| *c == name) {
        // A coordinate of the vertices (see `attribute_ranges`); the renderer refreshes it with every frame.
        let positions = if d.is_animated() { d.frame_positions().cloned() } else { renderer.read_positions(device, queue, obj) };
        match positions {
            Some(p) => {
                renderer.set_filter(queue, obj, name, &p.iter().map(|v| v[k]).collect::<Vec<_>>(), range);
            }
            None => renderer.clear_filter(obj),
        }
    } else {
        renderer.clear_filter(obj); // the attribute isn't there (yet): show everything
    }
    if let Some(o) = renderer.object_mut(obj) {
        o.threshold_invert = t.invert && o.threshold.is_some();
    }
}
