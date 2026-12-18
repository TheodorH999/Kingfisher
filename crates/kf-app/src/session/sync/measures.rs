//! Calculator attributes and the measures of a size modifier.
use super::*;

/// Apply the first active threshold acting on the dataset (its own or a group's) to its renderer object (later ones are ignored: the
/// renderer filters by one attribute at a time).
/// Measure what a size modifier is on, and give the cells of a volume mesh their sizes as data.
pub(in crate::session) fn sync_size(renderer: &Renderer, device: &wgpu::Device, queue: &wgpu::Queue, d: &mut Dataset, active: &[Modifier]) {
    let Some(parent) = d.object else { return };
    let (sizes, quality) = (active.iter().any(|m| m.kind == ModifierKind::Size), active.iter().any(|m| m.kind == ModifierKind::Quality));
    let gradients: Vec<(u64, Gradient)> = active
        .iter()
        .filter_map(|m| match &m.kind {
            ModifierKind::Gradient(g) if g.attribute.is_some() => Some((m.id, g.clone())),
            _ => None,
        })
        .collect();
    if !sizes {
        d.size_report = None;
    }
    if !sizes && !quality && gradients.is_empty() {
        d.quality_report = None;
        d.made.clear();
        d.sized_key = None;
        if d.sized_volume.take().is_some()
            && let ColorBy::Attribute(n) = &d.color_by
            && !d.attr_names.contains(n)
        {
            d.color_by = ColorBy::Solid;
            d.applied = None;
        }
        return;
    }
    // The cells hold what is asked for: the sizes, the quality, the gradients, or some of them.
    let key = (sizes, quality, gradients.clone());
    if let Some(v) = d.volume.clone()
        && (d.sized_volume.is_none() || d.sized_key.as_ref() != Some(&key) || (sizes && d.sized_model != d.model))
    {
        // (The sizes are those of the cells as they are shown, so with the transform.)
        d.sized_model = d.model;
        let same = d.measure_cache.as_ref().filter(|c| {
            Arc::ptr_eq(&c.positions, &v.positions)
                && Arc::ptr_eq(&c.types, &v.types)
                && Arc::ptr_eq(&c.conn, &v.conn)
                && c.grid == v.grid
                && (c.sizes, c.quality) == (sizes, quality)
                && (!sizes || c.model == d.model)
        });
        let mut measured;
        if let Some(c) = same {
            // The same cells as the frame before: what was measured of them still holds.
            measured = (*v).clone();
            measured.cell_attrs.retain(|a| !c.attrs.iter().any(|k| k.name == a.name));
            measured.cell_attrs.extend(c.attrs.iter().cloned());
            d.quality_report = c.report.clone().map(|r| (0, r));
        } else {
            measured = if sizes { with_sizes_shown(&v, &d.model) } else { (*v).clone() };
            d.quality_report = quality.then(|| (0, Arc::new(measured.add_quality())));
            d.measure_cache = (sizes || quality).then(|| MeasureCache {
                positions: v.positions.clone(),
                types: v.types.clone(),
                conn: v.conn.clone(),
                grid: v.grid,
                model: d.model,
                sizes,
                quality,
                attrs: measured
                    .cell_attrs
                    .iter()
                    .filter(|a| {
                        [kf_core::CELL_VOLUME, kf_core::CELL_MIN_EDGE, kf_core::CELL_MAX_EDGE].contains(&a.name.as_str())
                            || kf_core::QUALITY_NAMES.contains(&a.name.as_str())
                    })
                    .cloned()
                    .collect(),
                report: d.quality_report.as_ref().map(|r| r.1.clone()),
            });
        }
        // What the gradients make is data of the cells too; a name that is taken is not used twice.
        let mut taken: Vec<String> =
            measured.point_attrs.iter().chain(&measured.cell_attrs).map(|a| a.name.clone()).chain(d.attr_names.iter().cloned()).collect();
        d.made.clear();
        for (id, g) in &gradients {
            if let Some(attrs) = gradient_attributes(&measured, g, &mut taken) {
                d.made.push((*id, attrs.iter().map(|a| a.name.clone()).collect()));
                measured.cell_attrs.extend(attrs);
            }
        }
        // (Colored by what is gone, it is not any more.)
        if let ColorBy::Attribute(n) = &d.color_by
            && !d.attr_names.contains(n)
            && !measured.cell_attrs.iter().any(|a| a.name == *n)
        {
            d.color_by = ColorBy::Solid;
            d.applied = None;
        }
        d.sized_key = Some(key);
        d.sized_volume = Some(Arc::new(measured));
    }
    if !sizes {
        return;
    }
    // (What the measures are of: the points and the connectivity, which a frame may have as the one before, and the transform.)
    let key = d.model.to_cols_array().iter().fold(geometry_key(d), |h, v| h.rotate_left(7) ^ u64::from(v.to_bits()).wrapping_mul(0x9E37_79B9_7F4A_7C15));
    if d.size_report.as_ref().is_some_and(|(k, _)| *k == key) {
        return;
    }
    let positions: Option<Vec<Vec3>> = if d.is_animated() { d.frame_positions().cloned() } else { renderer.read_positions(device, queue, parent) };
    let Some(positions) = positions else { return };
    let indices = d.topology.as_ref().and_then(|t| t.indices.clone());
    // The data as it is shown: with the transform, which may scale one axis more than another.
    let positions = shown_positions(positions, &d.model);
    let report = match (&d.volume, &indices) {
        (Some(v), Some(i)) => shown_volume(v, &d.model).report((&positions, i)),
        (None, Some(i)) => {
            let at = Arc::as_ptr(i) as usize;
            let closed = match d.closed_cache {
                Some((was, closed)) if was == at => closed,
                _ => kf_core::surface_closed(i),
            };
            d.closed_cache = Some((at, closed));
            kf_core::surface_report_with(&positions, i, closed)
        }
        _ => kf_core::points_report(&positions),
    };
    d.size_report = Some((key, Arc::new(report)));
}

/// A number that is the same for two frames that have the same points and connectivity: of the cells' lists for a volume
/// mesh (a frame shares them with the one before when they are equal), of the points' values for a sequence, else of the frame.
pub(in crate::session) fn geometry_key(d: &Dataset) -> u64 {
    let mix = |h: u64, v: u64| (h.rotate_left(5) ^ v).wrapping_mul(0x9E37_79B9_7F4A_7C15);
    if let Some(v) = &d.volume {
        return [Arc::as_ptr(&v.positions) as usize, Arc::as_ptr(&v.types) as usize, Arc::as_ptr(&v.conn) as usize].iter().fold(1, |h, &p| mix(h, p as u64));
    }
    let indices = d.topology.as_ref().and_then(|t| t.indices.as_ref()).map_or(0, |i| Arc::as_ptr(i) as usize as u64);
    // (A point cloud is measured faster than its points could be compared, so it is measured again with every frame.)
    match d.frame_positions().filter(|_| d.is_animated() && indices != 0) {
        Some(p) => p.iter().fold(mix(2, indices), |h, p| mix(mix(mix(h, u64::from(p.x.to_bits())), u64::from(p.y.to_bits())), u64::from(p.z.to_bits()))),
        None => mix(3, d.shown.map_or(0, |f| f as u64 + 1)),
    }
}

/// The data the gradient `g` makes on the cells of `v`, with names that are not in `taken` (and now are). `None` if the
/// field is not in the data.
fn gradient_attributes(v: &Volume, g: &Gradient, taken: &mut Vec<String>) -> Option<Vec<Attribute>> {
    use kf_core::gradient::{Field, gradients, scalar_attributes, vector_attributes};
    let name = g.attribute.as_deref()?;
    let find = |attrs: &'_ [Attribute], n: &str| attrs.iter().position(|a| a.name == n);
    // Data at the points first (as everywhere), else the cells'.
    let (attrs, at_points) = if v.point_attrs.iter().any(|a| a.name == name)
        || kf_core::vector_groups(&v.point_attrs.iter().map(|a| a.name.clone()).collect::<Vec<_>>()).iter().any(|g| g.0 == name)
    {
        (&v.point_attrs, true)
    } else {
        (&v.cell_attrs, false)
    };
    let names: Vec<String> = attrs.iter().map(|a| a.name.clone()).collect();
    let group = kf_core::vector_groups(&names).into_iter().find(|g| g.0 == name);
    let columns: Vec<&[f32]> = match &group {
        Some((_, parts)) => parts.iter().map(|&i| &attrs[i].values[..]).collect(),
        None => vec![&attrs[find(attrs, name)?].values[..]],
    };
    let want = if at_points { v.positions.len() } else { v.cell_count() };
    if columns.iter().any(|c| c.len() != want) {
        return None;
    }
    let grads = gradients(v, &Field { columns, at_points }, g.method);
    let mut made = if group.is_some() { vector_attributes(name, &grads, &g.outputs) } else { scalar_attributes(name, &grads) };
    for a in &mut made {
        let base = a.name.clone();
        let mut n = 1;
        while taken.contains(&a.name) {
            n += 1;
            a.name = format!("{base} ({n})");
        }
        taken.push(a.name.clone());
    }
    Some(made)
}

fn shown_positions(mut positions: Vec<Vec3>, model: &glam::Mat4) -> Vec<Vec3> {
    if *model != glam::Mat4::IDENTITY {
        positions.iter_mut().for_each(|p| *p = model.transform_point3(*p));
    }
    positions
}

/// The cells with their points moved by the transform they are shown with.
fn shown_volume(v: &Volume, model: &glam::Mat4) -> Volume {
    let mut shown = v.clone();
    if *model != glam::Mat4::IDENTITY {
        shown.positions = Arc::new(v.positions.iter().map(|p| model.transform_point3(*p)).collect());
    }
    shown
}

/// The cells (as they are, to be drawn) with the sizes the cells have once the transform is applied.
fn with_sizes_shown(v: &Volume, model: &glam::Mat4) -> Volume {
    if *model == glam::Mat4::IDENTITY {
        return v.with_sizes();
    }
    let sized = shown_volume(v, model).with_sizes();
    let mut out = v.clone();
    out.cell_attrs = sized.cell_attrs;
    out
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
        // Which dataset a compare modifier means: by id, or by the first file of a restored session.
        let places: Vec<(u64, Option<PathBuf>)> = self.datasets.iter().map(|d| (d.id, d.frames.first().map(|f| f.path.clone()))).collect();
        let other_of = |c: &Compare| -> Option<u64> {
            c.other.filter(|id| places.iter().any(|p| p.0 == *id)).or_else(|| places.iter().find(|p| c.file.is_some() && p.1 == c.file).map(|p| p.0))
        };
        for d in &mut self.datasets {
            if d.object.is_none() {
                continue;
            }
            let own = d.id;
            let want: Vec<(u64, String, String, Option<CompareSpec>)> = active_modifiers(&self.groups, d)
                .into_iter()
                .flat_map(|m| match m.kind {
                    ModifierKind::Calculator(c) => vec![(m.id, c.name, c.expr, None)],
                    ModifierKind::Compare(c) => compare_calcs(m.id, &c, other_of(&c).filter(|o| *o != own)),
                    _ => vec![],
                })
                .collect();
            let have: Vec<(u64, String, String)> = d.calcs.iter().map(|c| (c.id, c.name.clone(), c.expr.clone())).collect();
            let want_key: Vec<(u64, String, String)> = want.iter().map(|w| (w.0, w.1.clone(), w.2.clone())).collect();
            if want_key == have {
                continue;
            }
            let keep = want_key.iter().zip(&have).take_while(|(a, b)| a == b).count();
            let coloured = d.color_by.clone();
            while d.calcs.len() > keep {
                d.remove_calc(d.calcs.len() - 1);
            }
            for (id, name, expr, compare) in want.into_iter().skip(keep) {
                d.calcs.push(Calc { id, name, expr, error: None, produced: false, compare });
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
    /// cached frame (frames that arrive later are caught up on the next update). A comparison with another
    /// sequence needs the frame of that one too, and is worked out for one frame at a time (the one wanted first).
    pub(in crate::session) fn run_calcs(&mut self, device: &wgpu::Device, queue: &wgpu::Queue) {
        let wanted_at = self.timeline.current_time();
        let mut comparisons_left = 1;
        for di in 0..self.datasets.len() {
            let d = &mut self.datasets[di];
            let Some(obj) = d.object else { continue };
            if d.calcs.is_empty() {
                continue;
            }
            let mut fresh: Vec<(String, (f32, f32))> = vec![];
            if !d.is_animated() {
                if d.static_calc_done >= d.calcs.len() {
                    continue;
                }
                let compares = d.calcs[d.static_calc_done..].iter().any(|c| c.compare.is_some());
                let wants_positions = compares
                    || d.calcs[d.static_calc_done..].iter().any(|c| {
                        kf_core::Expr::parse(&c.expr)
                            .is_ok_and(|e| e.variables().iter().any(|v| ["x", "y", "z"].contains(&v.as_str()) && !d.static_attrs.iter().any(|a| a.name == *v)))
                    });
                let positions = match &d.rest {
                    _ if !wants_positions => None,
                    Some((rest, _)) => Some(rest.as_ref().clone()),
                    None => self.renderer.read_positions(device, queue, obj),
                };
                let (own, model, start) = (d.id, d.model, d.static_calc_done);
                // (Out of the dataset while this goes on, so that the others can be looked at.)
                let (mut calcs, mut attrs) = (std::mem::take(&mut d.calcs), std::mem::take(&mut d.static_attrs));
                let mut done = start;
                for calc in calcs.iter_mut().skip(start) {
                    let made = match calc.compare.clone() {
                        None => compute_calc(calc, &attrs, positions.as_deref()),
                        Some(spec) => {
                            let Some(other) = self.datasets.iter().find(|o| o.id == spec.other && o.id != own) else {
                                calc.error = Some("the other mesh is gone".into());
                                done += 1;
                                continue;
                            };
                            if other.is_animated() {
                                calc.error = Some("a single mesh can only be compared with another single one".into());
                                done += 1;
                                continue;
                            }
                            // (Its own calculator attributes may be what is compared; unless it waits for this one in turn.)
                            if other.object.is_none() || (other.static_calc_done < other.calcs.len() && !other.calcs.iter().any(|c| c.compare.is_some())) {
                                break;
                            }
                            let theirs = match &other.rest {
                                Some((rest, _)) => Some(rest.as_ref().clone()),
                                None => other.object.and_then(|o| self.renderer.read_positions(device, queue, o)),
                            };
                            let Some(theirs) = theirs else { break };
                            let surface = other.topology.as_ref().and_then(|t| t.indices.as_deref().map(|i| i.as_slice()));
                            let mine = Side { positions: positions.as_deref().unwrap_or(&[]), attrs: &attrs, model: &model };
                            compare_values(calc, &spec, mine, Side { positions: &theirs, attrs: &other.static_attrs, model: &other.model }, surface)
                        }
                    };
                    if let Some(a) = made {
                        calc.produced = true;
                        fresh.push((a.name.clone(), a.range));
                        attrs.push(a);
                    }
                    done += 1;
                }
                let d = &mut self.datasets[di];
                (d.calcs, d.static_attrs, d.static_calc_done) = (calcs, attrs, done);
            } else {
                // (Out of the dataset while this goes on, so that the others can be looked at.)
                let (own, target) = (d.id, wanted_at.map(|t| d.target_frame(t)));
                let (model, numbers) = (d.model, d.frames.iter().map(|f| f.number).collect::<Vec<_>>());
                let (mut cache, mut calcs) = (std::mem::take(&mut d.cache), std::mem::take(&mut d.calcs));
                let mut order: Vec<usize> = cache.keys().copied().collect();
                order.sort_by_key(|i| (Some(*i) != target, *i));
                for i in order {
                    let Some(f) = cache.get_mut(&i) else { continue };
                    while f.calcs_done < calcs.len() {
                        let k = f.calcs_done;
                        let made = match calcs[k].compare.clone() {
                            None => compute_calc(&mut calcs[k], &f.data.attrs, Some(&f.data.positions)),
                            Some(spec) => {
                                let Some(number) = numbers.get(i).copied() else { break };
                                // The same frame of the other sequence: wait for it to come in.
                                let Some(other) = self.datasets.iter().find(|o| o.id == spec.other && o.id != own) else {
                                    calcs[k].error = Some("the other sequence is gone".into());
                                    f.calcs_done += 1;
                                    continue;
                                };
                                let j = other.target_frame(number);
                                if other.failed.contains_key(&j) {
                                    calcs[k].error =
                                        Some(format!("frame {} of the other sequence could not be read", other.frames.get(j).map_or(number, |f| f.number)));
                                    f.calcs_done += 1;
                                    continue;
                                }
                                let Some(theirs) = other.cache.get(&j) else { break };
                                // (Its own calculator attributes may be what is compared; unless it waits for this one in turn.)
                                if theirs.calcs_done < other.calcs.len() && !other.calcs.iter().any(|c| c.compare.is_some()) {
                                    break;
                                }
                                if comparisons_left == 0 {
                                    break;
                                }
                                comparisons_left -= 1;
                                // (A surface is compared with along itself, the points of a cloud one by one.)
                                let surface = theirs
                                    .data
                                    .mesh
                                    .as_ref()
                                    .map(|m| &*m.indices as &Vec<u32>)
                                    .or_else(|| other.topology.as_ref().and_then(|t| t.indices.as_deref()));
                                let mine = Side { positions: &f.data.positions, attrs: &f.data.attrs, model: &model };
                                compare_values(
                                    &mut calcs[k],
                                    &spec,
                                    mine,
                                    Side { positions: &theirs.data.positions, attrs: &theirs.data.attrs, model: &other.model },
                                    surface.map(|i| i.as_slice()),
                                )
                            }
                        };
                        if let Some(a) = made {
                            calcs[k].produced = true;
                            fresh.push((a.name.clone(), a.range));
                            f.data.attrs.push(a);
                        }
                        f.calcs_done += 1;
                    }
                }
                let d = &mut self.datasets[di];
                (d.cache, d.calcs) = (cache, calcs);
            }
            let d = &mut self.datasets[di];
            for (name, range) in fresh {
                if !d.attr_names.contains(&name) {
                    d.attr_names.push(name.clone());
                }
                d.union_range(&name, range);
            }
        }
    }
}

/// The attributes a compare modifier makes (the values of the other sequence first, when they are kept, for the
/// difference to take from there), with the dataset it compares with. None if it has nothing to compare yet.
fn compare_calcs(id: u64, c: &Compare, other: Option<u64>) -> Vec<(u64, String, String, Option<CompareSpec>)> {
    let (Some(other), Some(attribute)) = (other, c.attribute.clone()) else { return vec![] };
    let spec = |values: bool, from: Option<String>| CompareSpec {
        other,
        attribute: attribute.clone(),
        method: c.method,
        reach: c.reach,
        values,
        from,
        zero: c.uncovered == Uncovered::Zero && !values,
    };
    let text = |values: bool| {
        let zero = c.uncovered == Uncovered::Zero && !values;
        format!(
            "{attribute} compared with #{other}, {:?}, reach {}{}{}",
            c.method,
            c.reach,
            if values { ", the values of the other" } else { "" },
            if zero { ", 0 where there is none" } else { "" }
        )
    };
    let mut out = vec![];
    if c.keep_other {
        out.push((id, c.other_name(), text(true), Some(spec(true, None))));
    }
    out.push((id, c.difference_name(), text(false), Some(spec(false, c.keep_other.then(|| c.other_name())))));
    out
}

/// The points where the transform `model` puts them.
fn in_world<'a>(points: &'a [Vec3], model: &Mat4) -> Cow<'a, [Vec3]> {
    if *model == Mat4::IDENTITY { Cow::Borrowed(points) } else { Cow::Owned(points.iter().map(|p| model.transform_point3(*p)).collect()) }
}

/// Where the points of a frame or a single mesh are, what is known of them, and the transform that puts them in the world.
struct Side<'a> {
    positions: &'a [Vec3],
    attrs: &'a [Attribute],
    model: &'a Mat4,
}

/// The values of `spec.attribute` of `theirs` at the places of the points of `mine`, or what they differ by.
/// Both sit in the world where their transforms put them. `surface`: the triangles of `theirs`, if it is one.
fn compare_values(c: &mut Calc, spec: &CompareSpec, mine: Side, theirs: Side, surface: Option<&[u32]>) -> Option<Attribute> {
    c.error = None;
    let fail = |c: &mut Calc, e: String| {
        c.error = Some(e);
        None
    };
    if mine.attrs.iter().any(|a| a.name == c.name) {
        return fail(c, "an attribute with this name already exists".into());
    }
    let Some(b) = theirs.attrs.iter().find(|a| a.name == spec.attribute) else { return fail(c, format!("the other sequence has no {}", spec.attribute)) };
    let a = mine.attrs.iter().find(|a| a.name == spec.attribute);
    if !spec.values && a.is_none() {
        return fail(c, format!("this data has no {}", spec.attribute));
    }
    // (A difference takes the values of the other from the attribute that keeps them, if there is one.)
    let kept = spec.from.as_ref().and_then(|n| mine.attrs.iter().find(|a| a.name == *n));
    let sampled: Cow<[f32]> = match kept {
        Some(k) if !spec.values => Cow::Borrowed(&k.values),
        _ => {
            let (from, to) = (in_world(theirs.positions, theirs.model), in_world(mine.positions, mine.model));
            Cow::Owned(match surface {
                Some(indices) => kf_core::compare::sample_surface(&from, indices, &b.values, &to, spec.method, spec.reach),
                None => kf_core::compare::sample(&from, &b.values, &to, spec.method, spec.reach),
            })
        }
    };
    let values: Vec<f32> = match (spec.values, a) {
        (false, Some(a)) => a.values.iter().zip(sampled.iter()).map(|(x, y)| if spec.zero && y.is_nan() { 0.0 } else { x - y }).collect(),
        _ => sampled.into_owned(),
    };
    if values.len() != mine.positions.len() {
        return fail(c, "the values do not line up with the points".into());
    }
    Some(Attribute::new(c.name.clone(), values))
}

/// Measure the shape of the elements of a surface mesh (a volume mesh gets its quality with its sizes, see `sync_size`). A mesh that
/// is not a sequence gets the worst value of the triangles at each vertex as data; of a sequence, only the frame shown is summed up.
pub(in crate::session) fn sync_quality(renderer: &Renderer, device: &wgpu::Device, queue: &wgpu::Queue, d: &mut Dataset, active: &[Modifier]) {
    let Some(parent) = d.object else { return };
    if d.volume.is_some() {
        return;
    }
    let is_quality = |n: &str| kf_core::QUALITY_NAMES.contains(&n);
    if !active.iter().any(|m| m.kind == ModifierKind::Quality) {
        d.quality_report = None;
        if d.static_attrs.iter().any(|a| is_quality(&a.name)) {
            d.static_attrs.retain(|a| !is_quality(&a.name));
            d.attr_names.retain(|n| !is_quality(n));
            d.attr_ranges.retain(|n, _| !is_quality(n));
            if matches!(&d.color_by, ColorBy::Attribute(n) if is_quality(n)) {
                d.color_by = ColorBy::Solid;
                d.applied = None;
            }
        }
        return;
    }
    let Some(indices) = d.topology.as_ref().and_then(|t| t.indices.clone()) else { return };
    // (The frame and the transform the measures are of.)
    let key = d.model.to_cols_array().iter().fold(geometry_key(d), |h, v| h.rotate_left(7) ^ u64::from(v.to_bits()).wrapping_mul(0x9E37_79B9_7F4A_7C15));
    if d.quality_report.as_ref().is_some_and(|(k, _)| *k == key) {
        return;
    }
    let positions: Option<Vec<Vec3>> = if d.is_animated() {
        d.frame_positions().cloned()
    } else {
        match &d.rest {
            Some((rest, _)) => Some(rest.as_ref().clone()),
            None => renderer.read_positions(device, queue, parent),
        }
    };
    let Some(positions) = positions else { return };
    let q = kf_core::triangle_quality(&positions, &indices);
    let report = q.report();
    if !d.is_animated() {
        for (name, values) in kf_core::worst_at_vertices(&q, &indices, positions.len()).named() {
            if d.static_attrs.iter().any(|a| a.name == name) {
                continue;
            }
            let a = Attribute::new(name, values);
            d.attr_names.push(name.to_string());
            d.union_range(name, a.range);
            d.static_attrs.push(a);
        }
    }
    d.quality_report = Some((key, Arc::new(report)));
}
