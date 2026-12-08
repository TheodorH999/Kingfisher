//! The arrows of a glyph modifier.
use super::*;

/// The objects arrows are put on: the dataset's own, or for a volume mesh what is drawn in its place: the
/// surface of the cells a threshold or crinkle clip keeps and the cut face, or the face of a slice.
pub(in crate::session) fn glyph_targets(d: &Dataset, own: u64) -> Vec<u64> {
    if d.volume.is_none() {
        return vec![own];
    }
    if d.slice.is_some() || d.slice_cap.is_some() {
        return d.slice_cap.iter().filter_map(|c| c.object).collect();
    }
    let surface = match &d.shell {
        Some(s) => s.object,
        None => Some(own),
    };
    surface.into_iter().chain(d.cap.as_ref().and_then(|c| c.object)).collect()
}

/// Positions or normals: borrowed from what is at hand, or copied back from the GPU.
pub(in crate::session) type ReadBack<'a> = Option<Cow<'a, [Vec3]>>;

/// What one object's arrows are made from.
pub(in crate::session) struct ArrowSource<'a> {
    pub(in crate::session) object: u64,
    pub(in crate::session) positions: Cow<'a, [Vec3]>,
    pub(in crate::session) components: Option<[&'a [f32]; 3]>,
    pub(in crate::session) normals: Option<Cow<'a, [Vec3]>>,
    /// The attribute it is thresholded by, and its values (`None`: a coordinate of the positions).
    pub(in crate::session) filter: Option<(String, Option<&'a [f32]>)>,
    /// The vertices that may get an arrow, if not all: of a volume mesh one per place (faces and cells
    /// have their own copies of a point).
    pub(in crate::session) places: Option<Vec<u32>>,
}

/// The first vertex at every place, places closer than `grain` counting as one; of the vertices in `among`,
/// or of all of them.
pub(in crate::session) fn one_per_place(positions: &[Vec3], among: Option<&[u32]>, grain: f32) -> Vec<u32> {
    let mut seen = HashSet::new();
    let mut first = |&i: &u32| positions.get(i as usize).is_some_and(|&p| seen.insert((p / grain.max(f32::MIN_POSITIVE)).round().to_array().map(|c| c as i64)));
    match among {
        Some(a) => a.iter().copied().filter(|i| first(i)).collect(),
        None => (0..positions.len() as u32).filter(|i| first(i)).collect(),
    }
}

/// Keep the arrows on the GPU in line with the dataset's glyph settings and what it shows.
pub(in crate::session) fn sync_glyphs(renderer: &mut Renderer, device: &wgpu::Device, queue: &wgpu::Queue, d: &mut Dataset, active: &[Modifier]) {
    let Some(obj) = d.object else { return };
    // The first active glyph modifier decides (the renderer shows one set of arrows per dataset).
    let settings = active.iter().find_map(|m| match &m.kind {
        ModifierKind::Glyphs(g) if g.vector.is_some() => Some(g.clone()),
        _ => None,
    });
    let is_mesh = !d.is_points();
    // Which vector: the surface normals of a mesh, or three attributes forming a vector.
    let comps: Option<Option<[String; 3]>> = settings.as_ref().and_then(|s| s.vector.as_ref()).and_then(|group| {
        if group == SURFACE_NORMAL {
            return is_mesh.then_some(None);
        }
        kf_core::vector_groups(&d.attr_names).into_iter().find(|(n, _)| n == group).map(|(_, idx)| Some(idx.map(|i| d.attr_names[i].clone())))
    });
    // No glyphs, or the chosen vector does not exist (any more): no arrows.
    // With the data hidden, whatever carries arrows draws only those; nothing is hidden without arrows.
    let only = settings.as_ref().is_some_and(|s| !s.show_data) && comps.is_some();
    let carriers = glyph_targets(d, obj);
    for o in [Some(obj)].into_iter().chain([&d.shell, &d.cap, &d.slice_cap].map(|c| c.as_ref().and_then(|c| c.object))).flatten() {
        if let Some(r) = renderer.object_mut(o) {
            r.glyphs_only = only && carriers.contains(&o);
        }
    }
    let (Some(settings), Some(comps)) = (settings, comps) else {
        if let Some(key) = d.glyph_key.take() {
            for (o, _) in key.5 {
                renderer.clear_glyphs(o);
            }
            d.glyph_positions = None;
            d.glyph_normals = None;
        }
        return;
    };
    let Some(o) = renderer.object(obj) else { return };
    let bounds = o.locked_bounds.unwrap_or(o.bounds);
    let size = if bounds.is_empty() { 0.0 } else { bounds.radius() * 2.0 };
    let (colormap, reverse) = (o.style.colormap, o.style.reverse_map);
    let targets: Vec<(u64, Option<String>)> = carriers.into_iter().map(|t| (t, renderer.object(t).and_then(|o| o.active_filter.clone()))).collect();
    let key: GlyphKey = (d.shown, settings.clone(), colormap, reverse, size.to_bits(), targets.clone());
    if d.glyph_key.as_ref() == Some(&key) {
        return;
    }

    // Positions (and normals) of the loaded data: from the cached frame, or (static data) copied back from
    // the GPU once.
    if !d.is_animated() && targets.iter().any(|t| t.0 == obj) {
        if d.glyph_positions.is_none() {
            d.glyph_positions = renderer.read_positions(device, queue, obj).map(Arc::new);
        }
        if comps.is_none() && d.glyph_normals.is_none() {
            d.glyph_normals = renderer.read_normals(device, queue, obj).map(Arc::new);
        }
    }
    let frame = d.shown.and_then(|s| d.cache.get(&s)).map(|c| &c.data);
    let mut sources = vec![];
    for (target, filter_name) in &targets {
        let derived = [&d.shell, &d.cap, &d.slice_cap].into_iter().flatten().find(|c| c.object == Some(*target));
        let attr = |name: &str| match derived {
            Some(c) => c.attrs.iter().find(|a| a.name == name),
            None => d.shown_attr(name),
        };
        let (positions, normals): (ReadBack, ReadBack) = if derived.is_some() {
            (
                renderer.read_positions(device, queue, *target).map(Cow::Owned),
                comps.is_none().then(|| renderer.read_normals(device, queue, *target)).flatten().map(Cow::Owned),
            )
        } else if d.is_animated() {
            let normals = match &d.displaced {
                Some(x) => x.normals.as_deref(),
                None => frame.and_then(|f| f.normals.as_ref()),
            };
            (d.frame_positions().map(|p| Cow::Borrowed(p.as_slice())), normals.map(|n| Cow::Borrowed(n.as_slice())))
        } else {
            (d.glyph_positions.as_ref().map(|p| Cow::Borrowed(p.as_slice())), d.glyph_normals.as_ref().map(|n| Cow::Borrowed(n.as_slice())))
        };
        let Some(positions) = positions else { return };
        let components = match &comps {
            Some(c) => match (attr(&c[0]), attr(&c[1]), attr(&c[2])) {
                (Some(x), Some(y), Some(z)) if [&x, &y, &z].iter().all(|a| a.values.len() == positions.len()) => {
                    Some([&x.values[..], &y.values[..], &z.values[..]])
                }
                _ => return,
            },
            None if normals.as_ref().is_some_and(|n| n.len() == positions.len()) => None,
            None => return,
        };
        // The values a threshold judges by, one per arrow's vertex: an attribute, or a coordinate.
        let filter = filter_name.as_ref().map(|n| (n.clone(), attr(n).map(|a| &a.values[..])));
        let places = d.volume.is_some().then(|| one_per_place(&positions, derived.and_then(|c| c.arrow_places.as_deref()), size * 1e-6));
        sources.push(ArrowSource { object: *target, positions, components, normals, filter, places });
    }

    // At most so many arrows altogether, taken evenly from all the places there are.
    let count = |s: &ArrowSource| s.places.as_ref().map_or(s.positions.len(), |p| p.len());
    let total: usize = sources.iter().map(count).sum();
    let stride = total.div_ceil(settings.max_count.max(1) as usize).max(1);
    let mut before = 0;
    let chosen: Vec<Vec<usize>> = sources
        .iter()
        .map(|s| {
            let n = count(s);
            let picked = ((stride - before % stride) % stride..n).step_by(stride).map(|k| s.places.as_ref().map_or(k, |p| p[k] as usize)).collect();
            before += n;
            picked
        })
        .collect();
    // Arrows are measured against the longest vector of the data, so that all objects agree.
    let group = settings.vector.as_deref().unwrap_or_default();
    let longest = d.attr_ranges.get(&kf_core::magnitude_name(group)).map(|r| r.1).filter(|m| m.is_finite() && *m > 0.0).unwrap_or_else(|| {
        sources
            .iter()
            .zip(&chosen)
            .flat_map(|(s, picked)| {
                picked.iter().map(|&i| match (&s.components, &s.normals) {
                    (Some(c), _) => Vec3::new(c[0][i], c[1][i], c[2][i]).length(),
                    (None, Some(n)) => n[i].length(),
                    (None, None) => 0.0,
                })
            })
            .filter(|m| m.is_finite())
            .fold(0.0, f32::max)
    });
    let every = Glyphs { max_count: u32::MAX, ..settings.clone() };
    let mut made = vec![];
    for (s, picked) in sources.iter().zip(&chosen) {
        let positions: Vec<Vec3> = picked.iter().map(|&i| s.positions[i]).collect();
        let columns: Option<[Vec<f32>; 3]> = s.components.map(|c| c.map(|values| picked.iter().map(|&i| values[i]).collect()));
        let normals: Vec<Vec3> = s.normals.as_ref().filter(|_| columns.is_none()).map_or_else(Vec::new, |n| picked.iter().map(|&i| n[i]).collect());
        let vectors = match &columns {
            Some([x, y, z]) => GlyphVectors::Components(x, y, z),
            None => GlyphVectors::Normals(&normals),
        };
        let filter: Option<Vec<f32>> = s.filter.as_ref().and_then(|(name, values)| match values {
            Some(v) => Some(picked.iter().map(|&i| v.get(i).copied().unwrap_or(0.0)).collect()),
            None => COORDINATES.iter().position(|c| c == name).map(|k| positions.iter().map(|p| p[k]).collect()),
        });
        let Some(instances) = glyph_instances(&positions, &vectors, &every, size, Some(longest), filter.as_deref(), &|t| {
            renderer.colormap_sample(colormap, if reverse { 1.0 - t } else { t })
        }) else {
            return;
        };
        made.push((s.object, instances));
    }
    drop(sources);
    if let Some(old) = &d.glyph_key {
        for (o, _) in old.5.iter().filter(|o| !targets.iter().any(|t| t.0 == o.0)) {
            renderer.clear_glyphs(*o);
        }
    }
    for (target, instances) in made {
        renderer.set_glyphs(device, queue, target, &instances);
    }
    d.glyph_key = Some(key);
}

/// Where the arrows of a glyphs modifier get their vectors from.
pub enum GlyphVectors<'a> {
    /// Three attributes (x, y, z), one value per point.
    Components(&'a [f32], &'a [f32], &'a [f32]),
    /// A mesh's vertex normals: unit vectors.
    Normals(&'a [Vec3]),
}

/// The arrows for `positions`: at most `settings.max_count`, thinned evenly. Their length is
/// `settings.scale * size`, scaled by the vector's length relative to `longest` (the longest vector;
/// found among the arrows if `None`) unless `settings.normalize`. Colours come from `colour_of`, given how long
/// the vector is relative to the longest (normals: how much they point up, since all have length 1).
/// `None` if the data does not line up with the positions.
pub fn glyph_instances(
    positions: &[Vec3],
    vectors: &GlyphVectors,
    settings: &Glyphs,
    size: f32,
    longest: Option<f32>,
    filter: Option<&[f32]>,
    colour_of: &dyn Fn(f32) -> [u8; 3],
) -> Option<Vec<kf_render::GlyphInstance>> {
    let n = positions.len();
    let vector = |i: usize| -> Vec3 {
        match vectors {
            GlyphVectors::Components(x, y, z) => Vec3::new(x[i], y[i], z[i]),
            GlyphVectors::Normals(v) => v[i],
        }
    };
    let ok = match vectors {
        GlyphVectors::Components(x, y, z) => [x.len(), y.len(), z.len()] == [n; 3],
        GlyphVectors::Normals(v) => v.len() == n,
    };
    if !ok {
        return None;
    }
    let stride = n.div_ceil(settings.max_count.max(1) as usize).max(1);
    let longest = longest.unwrap_or_else(|| (0..n).step_by(stride).map(|i| vector(i).length()).filter(|m| m.is_finite()).fold(0.0, f32::max));
    Some(
        (0..n)
            .step_by(stride)
            .filter_map(|i| {
                let v = vector(i);
                let m = v.length();
                if !m.is_finite() || m <= 0.0 || longest <= 0.0 {
                    return None;
                }
                let rel = (m / longest).min(1.0);
                let length = settings.scale * size * if settings.normalize { 1.0 } else { rel };
                let shade = if matches!(vectors, GlyphVectors::Normals(_)) { 0.5 + 0.5 * (v.z / m) } else { rel };
                Some(kf_render::GlyphInstance {
                    pos: positions[i].to_array(),
                    dir: (v / m * length).to_array(),
                    color: colour_of(shade).map(|u| u as f32 / 255.0),
                    filt: filter.and_then(|f| f.get(i)).copied().unwrap_or(0.0),
                })
            })
            .collect(),
    )
}
