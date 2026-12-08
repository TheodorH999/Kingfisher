//! Calculator attributes and the measures of a size modifier.
use super::*;

/// Apply the first active threshold acting on the dataset (its own or a group's) to its renderer object (later ones are ignored: the
/// renderer filters by one attribute at a time).
/// Measure what a size modifier is on, and give the cells of a volume mesh their sizes as data.
pub(in crate::session) fn sync_size(renderer: &Renderer, device: &wgpu::Device, queue: &wgpu::Queue, d: &mut Dataset, active: &[Modifier]) {
    let Some(parent) = d.object else { return };
    if !active.iter().any(|m| m.kind == ModifierKind::Size) {
        d.size_report = None;
        if d.sized_volume.take().is_some()
            && let ColorBy::Attribute(n) = &d.color_by
            && SIZE_NAMES.contains(&n.as_str())
        {
            d.color_by = ColorBy::Solid;
            d.applied = None;
        }
        return;
    }
    if d.sized_volume.is_none()
        && let Some(v) = &d.volume
    {
        d.sized_volume = Some(Arc::new(v.with_sizes()));
    }
    let key = d.shown.map_or(0, |f| f as u64 + 1);
    if d.size_report.as_ref().is_some_and(|(k, _)| *k == key) {
        return;
    }
    let positions: Option<Vec<Vec3>> = if d.is_animated() { d.frame_positions().cloned() } else { renderer.read_positions(device, queue, parent) };
    let Some(positions) = positions else { return };
    let indices = d.topology.as_ref().and_then(|t| t.indices.clone());
    let report = match (&d.volume, &indices) {
        (Some(v), Some(i)) => v.report((&positions, i)),
        (None, Some(i)) => kf_core::surface_report(&positions, i),
        _ => kf_core::points_report(&positions),
    };
    d.size_report = Some((key, Arc::new(report)));
}

/// The dataset's calculator attributes for a derived surface.
pub(in crate::session) fn add_calcs(attrs: &mut Vec<Attribute>, calcs: &[Calc], positions: &[Vec3]) {
    for c in calcs {
        if let Some(a) = compute_calc(&mut c.clone(), attrs, Some(positions)) {
            attrs.push(a);
        }
    }
}

impl Session {
    /// Make each dataset's calculator attributes match its active calculator modifiers, its groups'
    /// included. When one changed, it and the ones after it (which may use it) are dropped and
    /// computed again.
    pub(in crate::session) fn sync_calcs(&mut self) {
        for d in &mut self.datasets {
            if d.object.is_none() {
                continue;
            }
            let want: Vec<(u64, String, String)> = active_modifiers(&self.groups, d)
                .into_iter()
                .filter_map(|m| match m.kind {
                    ModifierKind::Calculator(c) => Some((m.id, c.name, c.expr)),
                    _ => None,
                })
                .collect();
            let have: Vec<(u64, String, String)> = d.calcs.iter().map(|c| (c.id, c.name.clone(), c.expr.clone())).collect();
            if want == have {
                continue;
            }
            let keep = want.iter().zip(&have).take_while(|(a, b)| a == b).count();
            let coloured = d.color_by.clone();
            while d.calcs.len() > keep {
                d.remove_calc(d.calcs.len() - 1);
            }
            for (id, name, expr) in want.into_iter().skip(keep) {
                d.calcs.push(Calc { id, name, expr, error: None, produced: false });
            }
            // Colouring by a recomputed attribute carries on, with the new values (and the chosen range).
            if let ColorBy::Attribute(n) = &coloured
                && d.calcs.iter().any(|c| c.name == *n)
            {
                d.color_by = coloured;
                d.applied = None;
                d.keep_range = d.manual_range.is_some();
            }
        }
    }

    /// Why calculator modifier `modifier` could not be computed, as (dataset name, message) for each
    /// dataset it acts on.
    pub fn calc_errors(&self, modifier: u64) -> Vec<(String, String)> {
        self.datasets.iter().flat_map(|d| d.calcs.iter().filter(|c| c.id == modifier).filter_map(|c| c.error.clone().map(|e| (d.name.clone(), e)))).collect()
    }

    /// Compute calculator attributes that are missing from the data on hand: static data, and every
    /// cached frame (frames that arrive later are caught up on the next update).
    pub(in crate::session) fn run_calcs(&mut self, device: &wgpu::Device, queue: &wgpu::Queue) {
        for d in &mut self.datasets {
            let Some(obj) = d.object else { continue };
            if d.calcs.is_empty() {
                continue;
            }
            let mut fresh: Vec<(String, (f32, f32))> = vec![];
            if !d.is_animated() {
                if d.static_calc_done >= d.calcs.len() {
                    continue;
                }
                let wants_positions = d.calcs[d.static_calc_done..].iter().any(|c| {
                    kf_core::Expr::parse(&c.expr)
                        .is_ok_and(|e| e.variables().iter().any(|v| ["x", "y", "z"].contains(&v.as_str()) && !d.static_attrs.iter().any(|a| a.name == *v)))
                });
                let positions = match &d.rest {
                    _ if !wants_positions => None,
                    Some((rest, _)) => Some(rest.as_ref().clone()),
                    None => self.renderer.read_positions(device, queue, obj),
                };
                for i in d.static_calc_done..d.calcs.len() {
                    if let Some(a) = compute_calc(&mut d.calcs[i], &d.static_attrs, positions.as_deref()) {
                        d.calcs[i].produced = true;
                        fresh.push((a.name.clone(), a.range));
                        d.static_attrs.push(a);
                    }
                }
                d.static_calc_done = d.calcs.len();
            } else {
                let Dataset { calcs, cache, .. } = &mut *d;
                for f in cache.values_mut() {
                    while f.calcs_done < calcs.len() {
                        let i = f.calcs_done;
                        if let Some(a) = compute_calc(&mut calcs[i], &f.data.attrs, Some(&f.data.positions)) {
                            calcs[i].produced = true;
                            fresh.push((a.name.clone(), a.range));
                            f.data.attrs.push(a);
                        }
                        f.calcs_done += 1;
                    }
                }
            }
            for (name, range) in fresh {
                if !d.attr_names.contains(&name) {
                    d.attr_names.push(name.clone());
                }
                d.union_range(&name, range);
            }
        }
    }
}
