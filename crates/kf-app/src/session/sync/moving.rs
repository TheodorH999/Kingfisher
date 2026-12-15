//! Moving the points as displace modifiers say.
use super::*;

/// Move the points of a dataset as its displace modifiers say (or back, when they no longer do). Everything that
/// works with the geometry sees it moved. Returns whether the points moved.
pub(in crate::session) fn sync_displace(renderer: &mut Renderer, device: &wgpu::Device, queue: &wgpu::Queue, d: &mut Dataset, active: &[Modifier]) -> bool {
    let Some(obj) = d.object else { return false };
    let wanted: displace::Steps = active
        .iter()
        .filter_map(|m| match &m.kind {
            ModifierKind::Displace(x) => x.vector.clone().map(|v| (v, x.factor)),
            _ => None,
        })
        .collect();
    let frame = d.shown.and_then(|s| d.cache.get(&s)).map(|c| &c.data);
    if d.is_animated() && frame.is_none() {
        return false;
    }
    // Only vectors that are there count; a volume mesh needs them at its points, which its cells share.
    let attrs: &[Attribute] = match (frame, d.rest.as_ref().and_then(|r| r.1.as_ref()).or(d.volume.as_ref())) {
        (Some(f), _) => &f.attrs,
        (None, volume) => volume.map_or(&d.static_attrs, |v| &v.point_attrs),
    };
    let count = attrs.first().map_or(0, |a| a.values.len());
    let steps: displace::Steps = wanted.into_iter().filter(|(v, _)| displace::components(attrs, v, count).is_some()).collect();
    if steps.is_empty() {
        let Some(_) = d.displaced.take() else { return false };
        let (positions, volume) = match frame {
            Some(f) => (f.positions.clone(), f.mesh.as_ref().and_then(|m| m.volume.clone())),
            None => match d.rest.take() {
                Some((p, v)) => (p.as_ref().clone(), v),
                None => return false,
            },
        };
        upload_positions(renderer, device, queue, d, obj, positions);
        if volume.is_some() {
            d.volume = volume;
        }
        d.forget_geometry(renderer);
        return true;
    }
    let key = (steps, d.calcs.iter().map(|c| (c.name.clone(), c.expr.clone())).collect::<Vec<_>>());
    if d.displaced.as_ref().is_some_and(|x| x.key == key) {
        return false;
    }
    let positions = match frame {
        Some(f) => {
            // The cells of the frame move with their own points.
            if let Some(v) = f.mesh.as_ref().and_then(|m| m.volume.as_ref()) {
                let mut moved = Volume::clone(v);
                moved.positions = displace::apply(&v.positions, &v.point_attrs, &key.0).into();
                d.volume = Some(Arc::new(moved));
            }
            displace::apply(&f.positions, &f.attrs, &key.0)
        }
        None => {
            if d.rest.is_none() {
                let Some(p) = renderer.read_positions(device, queue, obj) else { return false };
                d.rest = Some((Arc::new(p), d.volume.clone()));
            }
            let Some((rest, cells)) = &d.rest else { return false };
            // The cells move with their own points.
            if let Some(v) = cells {
                let mut moved = Volume::clone(v);
                moved.positions = displace::apply(&v.positions, &v.point_attrs, &key.0).into();
                d.volume = Some(Arc::new(moved));
            }
            displace::apply(rest, &d.static_attrs, &key.0)
        }
    };
    let normals = upload_positions(renderer, device, queue, d, obj, positions.clone());
    d.forget_geometry(renderer);
    d.displaced = Some(Displaced { key, positions: Arc::new(positions), normals: normals.map(Arc::new) });
    true
}

/// Give the dataset's own object new positions (and the normals that go with them, which are returned).
pub(in crate::session) fn upload_positions(
    renderer: &mut Renderer,
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    d: &mut Dataset,
    obj: u64,
    positions: Vec<Vec3>,
) -> Option<Vec<Vec3>> {
    let bounds = displace::bounds(&positions);
    let (positions, normals) = match d.topology.as_ref().and_then(|t| t.indices.clone()) {
        Some(indices) => {
            let indices = indices.to_vec();
            let mut mesh = kf_core::TriMesh { positions, indices, ..Default::default() };
            mesh.compute_normals();
            (mesh.positions, Some(mesh.normals))
        }
        None => (positions, None),
    };
    let data = FrameData { positions, normals, attrs: vec![], bounds, mesh: None };
    renderer.update_frame(device, queue, obj, &data);
    // The box of a sequence grows with what has been shown; a single dataset's is the one it has now.
    d.bounds_union = if d.is_animated() { d.bounds_union.union(&bounds) } else { bounds };
    data.normals
}

/// The reflection in the plane through `origin` that `normal` (a unit vector) stands on.
pub(in crate::session) fn reflection(origin: Vec3, normal: Vec3) -> Mat4 {
    let (n, k) = (normal, 2.0 * origin.dot(normal));
    Mat4::from_cols(
        glam::Vec4::new(1.0 - 2.0 * n.x * n.x, -2.0 * n.x * n.y, -2.0 * n.x * n.z, 0.0),
        glam::Vec4::new(-2.0 * n.x * n.y, 1.0 - 2.0 * n.y * n.y, -2.0 * n.y * n.z, 0.0),
        glam::Vec4::new(-2.0 * n.x * n.z, -2.0 * n.y * n.z, 1.0 - 2.0 * n.z * n.z, 0.0),
        glam::Vec4::new(k * n.x, k * n.y, k * n.z, 1.0),
    )
}

/// A mirror image of everything the dataset draws, in the plane of the first mirror modifier that is on (the renderer draws
/// one image of each object).
pub(in crate::session) fn sync_mirror(renderer: &mut Renderer, d: &Dataset, active: &[Modifier]) {
    let matrix = active
        .iter()
        .find_map(|m| match &m.kind {
            ModifierKind::Mirror(c) => c.normal.try_normalize().map(|n| reflection(c.origin, n)),
            _ => None,
        })
        .filter(|m| m.is_finite());
    let derived = [&d.shell, &d.cap, &d.slice, &d.slice_cap, &d.slice_points, &d.paths, &d.streak_lines]
        .into_iter()
        .flatten()
        .chain(d.iso.iter())
        .filter_map(|c| c.object);
    for o in d.object.into_iter().chain(derived) {
        if let Some(o) = renderer.object_mut(o) {
            o.mirror = matrix;
        }
    }
}
