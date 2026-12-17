//! Volume rendering: sampling the cells of a volume mesh on a grid and giving it to the renderer.
use super::*;
use kf_core::{CellValues, VolumeGrid};
use kf_render::Representation;

/// The grid of a dataset that is shown as a volume, and what it was made from.
pub(in crate::session) struct VolumeView {
    source: Arc<Volume>,
    /// The cells that were kept, if not all.
    keep: Option<Arc<Vec<bool>>>,
    /// The attribute sampled (`None`: only where the cells are), the calculators and the resolution.
    key: (Option<String>, Vec<(String, String)>, u32),
    pub(in crate::session) grid: Option<VolumeGrid>,
    /// Why there is no grid.
    pub(in crate::session) problem: Option<String>,
    /// Tells this grid apart from every other, for what is worked out from it.
    pub(in crate::session) stamp: u64,
    /// The object, color range (as bits) and log flag of what the renderer was given.
    uploaded: Option<(u64, [u32; 2], bool)>,
}

/// The values of `name` in the cells, per point or per cell (`true`). Calculated attributes are worked out here,
/// from point data, from cell data, or (if they mix the two) from cell data averaged onto the points.
pub(in crate::session) fn cell_values(volume: &Volume, calcs: &[Calc], name: &str) -> Option<(Vec<f32>, bool)> {
    let find = |attrs: &[Attribute]| attrs.iter().find(|a| a.name == name).map(|a| a.values.clone());
    if let Some(v) = find(&volume.point_attrs) {
        return Some((v, false));
    }
    if let Some(v) = find(&volume.cell_attrs) {
        return Some((v, true));
    }
    if !calcs.iter().any(|c| c.name == name) {
        return None;
    }
    let calculate = |mut attrs: Vec<Attribute>, positions: &[Vec3]| {
        add_calcs(&mut attrs, calcs, positions);
        attrs.into_iter().find(|a| a.name == name).map(|a| a.values)
    };
    if let Some(v) = calculate(volume.point_attrs.clone(), &volume.positions) {
        return Some((v, false));
    }
    // Where each cell is, and the points it has.
    let mut cells = Vec::with_capacity(volume.cell_count());
    let mut centres = Vec::with_capacity(volume.cell_count());
    let mut at = 0;
    for &ty in volume.types.iter() {
        let n = kf_core::volume::nodes_of(ty).unwrap_or(0);
        let points = volume.nodes(at, n)?;
        at += n;
        centres.push(points.iter().map(|&p| volume.positions[p as usize]).sum::<Vec3>() / n.max(1) as f32);
        cells.push(points);
    }
    if let Some(v) = calculate(volume.cell_attrs.clone(), &centres) {
        return Some((v, true));
    }
    let mut count = vec![0u32; volume.positions.len()];
    for points in &cells {
        for &p in points.iter() {
            count[p as usize] += 1;
        }
    }
    let mut mixed = volume.point_attrs.clone();
    mixed.extend(volume.cell_attrs.iter().map(|a| {
        let mut sum = vec![0.0f32; volume.positions.len()];
        for (points, v) in cells.iter().zip(&a.values) {
            for &p in points.iter() {
                sum[p as usize] += v;
            }
        }
        for (s, n) in sum.iter_mut().zip(&count) {
            *s /= (*n).max(1) as f32;
        }
        Attribute::new(a.name.clone(), sum)
    }));
    calculate(mixed, &volume.positions).map(|v| (v, false))
}

/// Keep the grid of a dataset in step: there is one while its representation is "volume", it has cells and no
/// slice takes its place. Comes after `sync_volume`, which settles the cells a threshold keeps.
pub(in crate::session) fn sync_resample(renderer: &Renderer, d: &mut Dataset, active: &[Modifier]) {
    let style = d.object.and_then(|o| renderer.object(o)).map(|o| (o.style.representation, o.style.volume_resolution));
    // (Glyphs may ask for the data itself to be hidden.)
    let hidden = active.iter().any(|m| matches!(&m.kind, ModifierKind::Glyphs(g) if !g.show_data));
    let wanted = match (d.active_volume(), style) {
        (Some(volume), Some((Representation::Volume, resolution))) if !hidden && slice_chains(active, &d.model).is_empty() => Some((volume, resolution)),
        _ => None,
    };
    let Some((volume, resolution)) = wanted else {
        d.volume_view = None;
        return;
    };
    let keep = d.shell.as_ref().and_then(|s| s.mask.clone());
    let name = match &d.color_by {
        ColorBy::Attribute(n) => Some(n.clone()),
        _ => None,
    };
    let key = (name, d.calcs.iter().map(|c| (c.name.clone(), c.expr.clone())).collect(), resolution);
    let same_cells = |v: &VolumeView| Arc::ptr_eq(&v.source, &volume) && v.keep.as_ref().map(Arc::as_ptr) == keep.as_ref().map(Arc::as_ptr);
    if d.volume_view.as_ref().is_some_and(|v| v.key == key && same_cells(v)) {
        return;
    }

    let values = match &key.0 {
        Some(n) => cell_values(&volume, &d.calcs, n).ok_or_else(|| format!("The cells have no values of {n}")),
        None => Ok((vec![0.0; volume.cell_count()], true)),
    };
    let grid = values.and_then(|(v, per_cell)| {
        let values = if per_cell { CellValues::Cells(&v) } else { CellValues::Points(&v) };
        kf_core::resample(&volume, values, keep.as_ref().map(|k| k.as_slice()), resolution as usize).ok_or_else(|| "The cells could not be sampled".into())
    });
    let (grid, problem) = match grid {
        Ok(g) => (Some(g), None),
        Err(e) => (None, Some(e)),
    };
    if let (Some(n), Some(r)) = (&key.0, grid.as_ref().and_then(|g| g.range)) {
        d.union_range(n, r);
    }
    static STAMPS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
    let stamp = STAMPS.fetch_add(1, Ordering::Relaxed);
    d.volume_view = Some(VolumeView { source: volume, keep, key, grid, problem, stamp, uploaded: None });
}

/// Give the renderer the grid as places in the color range, when either changed, and hide the surfaces it
/// stands for. Comes last, when the range is settled and the surfaces are made.
pub(in crate::session) fn sync_upload(renderer: &mut Renderer, device: &wgpu::Device, queue: &wgpu::Queue, d: &mut Dataset) {
    let Some(parent) = d.object else { return };
    let mut shown = false;
    if let Some(view) = &mut d.volume_view
        && let Some(grid) = &view.grid
        && let Some(style) = renderer.object(parent).map(|o| o.style.clone())
    {
        let range = style.scalar_range;
        let log = style.is_log();
        let key = (parent, if view.key.0.is_some() { range.map(f32::to_bits) } else { [0; 2] }, log && view.key.0.is_some());
        if view.uploaded == Some(key) && renderer.has_volume(parent) {
            shown = true;
        } else {
            // From a value to its place in the color range.
            let colored = view.key.0.is_some();
            let (lo, hi) = if log { (range[0].ln(), range[1].ln()) } else { (range[0], range[1]) };
            let width = (hi - lo).max(1e-30);
            // (On a log scale what is not above zero lies below any range.)
            let place = move |v: f32| if !colored { 0.0 } else { ((if log { v.max(1e-38).ln() } else { v }) - lo) / width };
            let dims = grid.dims.map(|n| n as u32);
            shown = renderer.set_volume(device, queue, parent, dims, [grid.min, grid.max], (&grid.values, place));
            view.uploaded = shown.then_some(key);
            if !shown {
                view.problem = Some("The grid is too large for this GPU".into());
            }
        }
    }
    if !shown {
        renderer.clear_volume(parent);
    }
    for o in [Some(parent), d.shell.as_ref().and_then(|c| c.object), d.cap.as_ref().and_then(|c| c.object)].into_iter().flatten() {
        if let Some(o) = renderer.object_mut(o) {
            o.as_volume = shown;
        }
    }
}

impl Dataset {
    /// Whether it has cells, so that it can be shown as a volume.
    pub fn has_cells(&self) -> bool {
        self.volume.is_some()
    }

    /// About the grid of a volume rendering: its size, or why there is none.
    pub fn volume_note(&self) -> Option<Result<[usize; 3], String>> {
        let view = self.volume_view.as_ref()?;
        match (&view.problem, &view.grid) {
            (Some(p), _) => Some(Err(p.clone())),
            (None, Some(g)) => Some(Ok(g.dims)),
            _ => None,
        }
    }
}
