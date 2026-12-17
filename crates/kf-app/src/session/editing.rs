//! Adding, changing and removing modifiers, and what they work on.
use super::*;

impl Session {
    /// What a modifier owner is called in the status line: the dataset's or the group's name.
    pub(in crate::session) fn owner_name(&self, owner: ModOwner) -> String {
        match owner {
            ModOwner::Dataset(ds) => self
                .datasets
                .iter()
                .find(|d| d.id == ds)
                .map_or_else(String::new, |d| if d.name.trim().is_empty() { d.default_name.clone() } else { d.name.clone() }),
            ModOwner::Group(g) => self.groups.iter().find(|x| x.id == g).map(|x| x.name.clone()).unwrap_or_default(),
        }
    }

    /// Bounds of a dataset's object (what a modifier's defaults are based on).
    pub fn dataset_bounds(&self, ds: u64) -> Option<Bounds> {
        let o = self.renderer.object(self.datasets.iter().find(|d| d.id == ds)?.object?)?;
        let b = o.display_bounds();
        (!b.is_empty()).then_some(b)
    }

    /// Add a clip plane to a dataset's pipeline, through the middle of the data, keeping the +X half
    /// so that the effect is visible at once. Returns its id; `None` if the dataset isn't loaded yet.
    pub fn add_clip_plane(&mut self, ds: u64) -> Option<u64> {
        self.add_modifier(ds, None, NewModifier::ClipPlane)
    }

    /// The renderer object that stands for dataset `ds` on screen: the surface of what a threshold
    /// keeps of a volume mesh, or else the dataset's own.
    pub fn shown_object(&self, ds: u64) -> Option<u64> {
        let d = self.datasets.iter().find(|d| d.id == ds)?;
        d.shown()
    }

    /// The renderer objects to outline when dataset `ds` is selected: what stands for it on screen, and the
    /// iso-surfaces (which show the dataset's data where its own surface may not).
    pub fn outline_objects(&self, ds: u64) -> Vec<u64> {
        let Some(d) = self.datasets.iter().find(|d| d.id == ds) else { return vec![] };
        self.shown_object(ds).into_iter().chain(d.iso.iter().filter_map(|c| c.object)).collect()
    }

    /// Whether to offer a modifier for `owner`: a dataset, or all that is in a group.
    pub fn offers(&self, owner: ModOwner, which: NewModifier) -> bool {
        let groups: Vec<u64> = match owner {
            ModOwner::Group(g) => self.group_descendants(g).into_iter().chain([g]).collect(),
            ModOwner::Dataset(_) => vec![],
        };
        any_fits(
            self.datasets.iter().filter(|d| match owner {
                ModOwner::Dataset(ds) => d.id == ds,
                ModOwner::Group(_) => d.group.is_some_and(|g| groups.contains(&g)),
            }),
            which,
        )
    }

    /// The dataset that owns renderer object `object`.
    pub fn dataset_of_object(&self, object: u64) -> Option<u64> {
        self.datasets
            .iter()
            .find(|d| {
                d.object == Some(object)
                    || [
                        d.shell.as_ref(),
                        d.cap.as_ref(),
                        d.slice.as_ref(),
                        d.slice_cap.as_ref(),
                        d.slice_points.as_ref(),
                        d.paths.as_ref(),
                        d.streak_lines.as_ref(),
                    ]
                    .into_iter()
                    .flatten()
                    .chain(d.iso.iter())
                    .any(|c| c.object == Some(object))
            })
            .map(|d| d.id)
    }

    /// Unfold the groups a dataset is inside, so that its row is visible in the list.
    pub fn reveal_dataset(&mut self, ds: u64) {
        let mut cur = self.datasets.iter().find(|d| d.id == ds).and_then(|d| d.group);
        for _ in 0..=self.groups.len() {
            let Some(g) = cur.and_then(|c| self.groups.iter_mut().find(|g| g.id == c)) else { break };
            g.collapsed = false;
            cur = g.parent;
        }
    }

    /// The extent of what is selected, to look at it: a ruler, a group, or a dataset (also when one of its
    /// modifiers is what is selected). `None` if nothing is, or there is nothing to see of it.
    pub fn selection_bounds(&self, dataset: Option<u64>, modifier: Option<(ModOwner, u64)>, ruler: Option<u64>) -> Option<Bounds> {
        if let Some(r) = ruler.and_then(|id| self.rulers.iter().find(|r| r.id == id)) {
            let c = r.corner.unwrap_or(r.a);
            return Some(Bounds { min: r.a.min(r.b).min(c), max: r.a.max(r.b).max(c) });
        }
        if let Some(g) = self.selected_group {
            return self.owner_bounds(ModOwner::Group(g));
        }
        match modifier {
            Some((owner, _)) => self.owner_bounds(owner),
            None => self.dataset_bounds(dataset?),
        }
    }

    /// Where a modifier's things sit: the extent of its dataset, or of everything in its group.
    pub fn owner_bounds(&self, owner: ModOwner) -> Option<Bounds> {
        match owner {
            ModOwner::Dataset(ds) => self.dataset_bounds(ds),
            ModOwner::Group(g) => Some(self.group_bounds(g)).filter(|b| !b.is_empty()),
        }
    }

    /// The attributes the owner's data has with their value ranges. For a group: those of its
    /// datasets (and of the groups inside it) put together, ranges merged by name.
    pub fn owner_attributes(&self, owner: ModOwner) -> Vec<(String, (f32, f32))> {
        match owner {
            ModOwner::Dataset(ds) => self.datasets.iter().find(|d| d.id == ds).map(|d| d.attribute_ranges()).unwrap_or_default(),
            ModOwner::Group(g) => {
                let mut all = self.group_descendants(g);
                all.push(g);
                let mut out: Vec<(String, (f32, f32))> = vec![];
                for d in self.datasets.iter().filter(|d| d.group.is_some_and(|x| all.contains(&x))) {
                    for (name, r) in d.attribute_ranges() {
                        match out.iter_mut().find(|o| o.0 == name) {
                            Some(o) => o.1 = (o.1.0.min(r.0), o.1.1.max(r.1)),
                            None => out.push((name, r)),
                        }
                    }
                }
                out
            }
        }
    }

    /// Does the owner have a mesh (a dataset that is one, or a group with one inside)?
    pub fn owner_has_mesh(&self, owner: ModOwner) -> bool {
        match owner {
            ModOwner::Dataset(ds) => self.datasets.iter().any(|d| d.id == ds && d.object.is_some() && !d.is_points()),
            ModOwner::Group(g) => {
                let mut all = self.group_descendants(g);
                all.push(g);
                self.datasets.iter().any(|d| d.group.is_some_and(|x| all.contains(&x)) && d.object.is_some() && !d.is_points())
            }
        }
    }

    /// The modifier list of a dataset or group.
    pub fn modifiers_of(&self, owner: ModOwner) -> Option<&Vec<Modifier>> {
        match owner {
            ModOwner::Dataset(ds) => self.datasets.iter().find(|d| d.id == ds).map(|d| &d.modifiers),
            ModOwner::Group(g) => self.groups.iter().find(|x| x.id == g).map(|x| &x.modifiers),
        }
    }

    pub fn modifiers_of_mut(&mut self, owner: ModOwner) -> Option<&mut Vec<Modifier>> {
        match owner {
            ModOwner::Dataset(ds) => self.datasets.iter_mut().find(|d| d.id == ds).map(|d| &mut d.modifiers),
            ModOwner::Group(g) => self.groups.iter_mut().find(|x| x.id == g).map(|x| &mut x.modifiers),
        }
    }

    /// Add a modifier to a dataset or group, working on `parent` (another modifier of the same owner)
    /// or on the owner itself. A modifier of a group acts on every dataset in it. `None` if the dataset
    /// isn't loaded yet, the group doesn't exist or the parent doesn't exist.
    pub fn add_modifier(&mut self, owner: impl Into<ModOwner>, parent: Option<u64>, which: NewModifier) -> Option<u64> {
        let owner = owner.into();
        let loaded = match owner {
            ModOwner::Dataset(ds) => self.datasets.iter().any(|d| d.id == ds && d.object.is_some()),
            ModOwner::Group(g) => self.groups.iter().any(|x| x.id == g),
        };
        if !loaded || parent.is_some_and(|p| !self.modifiers_of(owner).is_some_and(|ms| ms.iter().any(|m| m.id == p))) {
            return None;
        }
        let origin = self.owner_bounds(owner).map_or(Vec3::ZERO, |b| b.center());
        let attrs = self.owner_attributes(owner);
        let kind = match which {
            NewModifier::Axes => ModifierKind::Axes(Axes::default()),
            NewModifier::ClipPlane => ModifierKind::ClipPlane(ClipPlane::plane(origin, Vec3::X)),
            NewModifier::Transform => ModifierKind::Transform(Transform::new(origin)),
            NewModifier::Slice => ModifierKind::Slice(ClipPlane::plane(origin, Vec3::X)),
            // Through the face of the data that looks along the negative x axis: the image lies beside it.
            NewModifier::Mirror => {
                let side = self.owner_bounds(owner).map_or(origin, |b| Vec3::new(b.min.x, origin.y, origin.z));
                ModifierKind::Mirror(ClipPlane::plane(side, Vec3::X))
            }
            // The first attribute, at the middle of its values.
            NewModifier::Isosurface => {
                let first = attrs.iter().find(|a| a.0 != "id").or(attrs.first());
                ModifierKind::Isosurface(Isosurface::sanitised(
                    first.map(|a| a.0.clone()),
                    vec![IsoLevel { value: first.map_or(0.0, |a| (a.1.0 + a.1.1) * 0.5), opacity: 1.0 }],
                    true,
                    true,
                ))
            }
            NewModifier::Threshold => {
                // A vector's magnitude (or a scalar) before one of its components, and those before a coordinate.
                let ordered = preferred_attribute_order(&attrs);
                let first = ordered.first();
                ModifierKind::Threshold(Threshold {
                    attribute: first.map(|a| a.0.clone()),
                    lo: first.map_or(0.0, |a| a.1.0),
                    hi: first.map_or(1.0, |a| a.1.1),
                    log: false,
                    invert: false,
                })
            }
            NewModifier::FaceOrientation => ModifierKind::FaceOrientation,
            NewModifier::Size => ModifierKind::Size,
            NewModifier::Quality => ModifierKind::Quality,
            NewModifier::Displace => {
                ModifierKind::Displace(Displace { vector: displace::likely(&attrs.iter().map(|a| a.0.clone()).collect::<Vec<_>>()), factor: 1.0 })
            }
            NewModifier::Pathlines => ModifierKind::Pathlines(Pathlines::default()),
            NewModifier::Streaklines => ModifierKind::Streaklines(Streaklines::around(self.owner_bounds(owner))),
            NewModifier::Streamlines => ModifierKind::Streamlines(Streamlines::around(
                self.owner_bounds(owner),
                displace::likely(&attrs.iter().map(|a| a.0.clone()).collect::<Vec<_>>()),
            )),
            NewModifier::Outliers => ModifierKind::Outliers(Outliers::around(self.owner_bounds(owner), &attrs.iter().map(|a| a.0.clone()).collect::<Vec<_>>())),
            NewModifier::Compare => {
                // An attribute that both have, if there is one; the first other sequence.
                let animated = match owner {
                    ModOwner::Dataset(id) => self.datasets.iter().any(|d| d.id == id && d.is_animated()),
                    ModOwner::Group(_) => true,
                };
                // (A single file is compared with another single one.)
                let others = self.datasets.iter().filter(|d| (d.is_animated() || !animated) && owner != ModOwner::Dataset(d.id));
                let other = others.clone().find(|d| attrs.iter().any(|a| d.attr_names.contains(&a.0)));
                let attribute = other
                    .and_then(|o| attrs.iter().find(|a| o.attr_names.contains(&a.0) && a.0 != "id"))
                    .or_else(|| attrs.iter().find(|a| a.0 != "id"))
                    .map(|a| a.0.clone());
                let mut c = Compare::new(attribute);
                c.other = other.or_else(|| others.clone().next()).map(|d| d.id);
                ModifierKind::Compare(c)
            }
            NewModifier::Integrate => ModifierKind::Integrate(Integrate::for_names(&attrs.iter().map(|a| a.0.clone()).collect::<Vec<_>>())),
            NewModifier::Gradient => ModifierKind::Gradient(Gradient::for_names(&attrs.iter().map(|a| a.0.clone()).collect::<Vec<_>>())),
            NewModifier::Calculator => {
                // A free name, and an expression that works at once: the first attribute (or a coordinate).
                let taken = |n: &str| {
                    attrs.iter().any(|a| a.0 == n)
                        || self.modifiers_of(owner).is_some_and(|ms| ms.iter().any(|m| matches!(&m.kind, ModifierKind::Calculator(c) if c.name == n)))
                };
                let name = std::iter::once("calc".to_string()).chain((2..).map(|i| format!("calc{i}"))).find(|n| !taken(n)).unwrap_or_default();
                let expr = attrs.first().map_or("x".to_string(), |a| if a.0.contains(' ') { format!("`{}`", a.0) } else { a.0.clone() });
                ModifierKind::Calculator(Calculator { name, expr })
            }
            NewModifier::Glyphs => {
                let names: Vec<String> = attrs.iter().map(|a| a.0.clone()).collect();
                // The first vector attribute, or the surface normals of a mesh.
                let vector =
                    kf_core::vector_groups(&names).into_iter().next().map(|g| g.0).or_else(|| self.owner_has_mesh(owner).then(|| SURFACE_NORMAL.to_string()));
                ModifierKind::Glyphs(Glyphs { vector, ..Glyphs::default() })
            }
        };
        let id = self.next_modifier;
        self.next_modifier += 1;
        let what = kind.name();
        self.modifiers_of_mut(owner)?.push(Modifier { id, enabled: true, parent, kind });
        self.status = format!("Added {what} to {}", self.owner_name(owner));
        Some(id)
    }

    /// Whether what a modifier works on is on screen (its handles are only shown then).
    pub(in crate::session) fn source_shown(&self, owner: ModOwner) -> bool {
        match owner {
            ModOwner::Dataset(ds) => {
                self.datasets.iter().find(|d| d.id == ds).and_then(|d| d.object).and_then(|o| self.renderer.object(o)).is_some_and(|o| o.wanted())
            }
            ModOwner::Group(g) => {
                let mut all = self.group_descendants(g);
                all.push(g);
                group_shown(&self.groups, g)
                    && self
                        .datasets
                        .iter()
                        .filter(|d| d.group.is_some_and(|x| all.contains(&x)))
                        .any(|d| d.object.and_then(|o| self.renderer.object(o)).is_some_and(|o| o.wanted()))
            }
        }
    }

    /// The transform whose handles to draw in the viewport, if it is on and its handles are not hidden.
    pub fn transform_widget(&self, owner: impl Into<ModOwner>, modifier: u64) -> Option<Transform> {
        let owner = owner.into();
        if !self.source_shown(owner) {
            return None;
        }
        let mods = self.modifiers_of(owner)?;
        let ModifierKind::Transform(t) = &mods.iter().find(|m| m.id == modifier)?.kind else { return None };
        (modifiers_active(mods, modifier) && t.show_widget).then(|| t.clone())
    }

    /// Change a transform modifier (the handles do this while they are dragged).
    pub fn edit_transform(&mut self, owner: impl Into<ModOwner>, modifier: u64, f: impl FnOnce(&mut Transform)) {
        let m = self.modifiers_of_mut(owner.into()).and_then(|ms| ms.iter_mut().find(|m| m.id == modifier));
        if let Some(Modifier { kind: ModifierKind::Transform(t), .. }) = m {
            f(t);
        }
    }

    /// What to draw for a clip plane's viewport widget: the plane and the extent of its owner's data.
    /// `None` if the plane is switched off, its widget is hidden, or there is nothing visible to cut.
    pub fn clip_widget(&self, owner: impl Into<ModOwner>, modifier: u64) -> Option<(ClipPlane, Bounds)> {
        let owner = owner.into();
        // A modifier's things are only shown while its source is.
        let visible = match owner {
            ModOwner::Dataset(ds) => self.datasets.iter().find(|d| d.id == ds)?.object.and_then(|o| self.renderer.object(o)).is_some_and(|o| o.wanted()),
            ModOwner::Group(g) => {
                let mut all = self.group_descendants(g);
                all.push(g);
                group_shown(&self.groups, g)
                    && self
                        .datasets
                        .iter()
                        .filter(|d| d.group.is_some_and(|x| all.contains(&x)))
                        .any(|d| d.object.and_then(|o| self.renderer.object(o)).is_some_and(|o| o.wanted()))
            }
        };
        if !visible {
            return None;
        }
        let mods = self.modifiers_of(owner)?;
        let plane = match &mods.iter().find(|m| m.id == modifier)?.kind {
            ModifierKind::ClipPlane(plane) | ModifierKind::Slice(plane) | ModifierKind::Mirror(plane) => plane,
            ModifierKind::Streaklines(s) => &s.region,
            ModifierKind::Streamlines(s) => &s.region,
            ModifierKind::Outliers(o) if o.outside => &o.region,
            _ => return None,
        };
        (modifiers_active(mods, modifier) && plane.show_widget)
            .then(|| (plane.clone(), self.owner_bounds(owner).unwrap_or(Bounds { min: Vec3::splat(-1.0), max: Vec3::ONE })))
    }

    /// The axes modifiers that are on and whose data is shown, each with the box around its data.
    pub fn axes_widgets(&self) -> Vec<(Axes, Bounds)> {
        let owners =
            self.datasets.iter().map(|d| (ModOwner::Dataset(d.id), &d.modifiers)).chain(self.groups.iter().map(|g| (ModOwner::Group(g.id), &g.modifiers)));
        let mut out = vec![];
        for (owner, mods) in owners {
            for m in mods {
                if let ModifierKind::Axes(a) = &m.kind
                    && modifiers_active(mods, m.id)
                    && self.source_shown(owner)
                    && let Some(b) = self.owner_bounds(owner)
                {
                    out.push((a.clone(), b));
                }
            }
        }
        out
    }

    /// Move a clip plane by a world-space offset.
    pub fn move_clip_plane(&mut self, owner: impl Into<ModOwner>, modifier: u64, delta: Vec3) {
        let m = self.modifiers_of_mut(owner.into()).and_then(|ms| ms.iter_mut().find(|m| m.id == modifier));
        if let Some(Modifier { kind: ModifierKind::ClipPlane(p) | ModifierKind::Slice(p) | ModifierKind::Mirror(p), .. }) = m {
            p.origin += delta;
            if let ClipShape::Box { center, .. } = &mut p.shape {
                *center += delta;
            }
        }
    }

    /// Move one face of a clip box outwards by `by` (inwards if negative), the opposite face staying put.
    pub fn resize_clip_box(&mut self, owner: impl Into<ModOwner>, modifier: u64, axis: usize, positive: bool, by: f32) {
        let m = self.modifiers_of_mut(owner.into()).and_then(|ms| ms.iter_mut().find(|m| m.id == modifier));
        if let Some(Modifier {
            kind:
                ModifierKind::ClipPlane(ClipPlane { shape: ClipShape::Box { center, size }, .. })
                | ModifierKind::Streaklines(Streaklines { region: ClipPlane { shape: ClipShape::Box { center, size }, .. }, .. })
                | ModifierKind::Streamlines(Streamlines { region: ClipPlane { shape: ClipShape::Box { center, size }, .. }, .. })
                | ModifierKind::Outliers(Outliers { region: ClipPlane { shape: ClipShape::Box { center, size }, .. }, .. }),
            ..
        }) = m
        {
            let by = by.max(-size[axis].abs()); // not past the opposite face
            size[axis] = size[axis].abs() + by;
            center[axis] += if positive { by * 0.5 } else { -by * 0.5 };
        }
    }

    pub fn remove_modifier(&mut self, owner: impl Into<ModOwner>, modifier: u64) {
        let owner = owner.into();
        if let Some(m) = self.modifiers_of(owner).and_then(|ms| ms.iter().find(|m| m.id == modifier)) {
            self.status = format!("Removed {} from {}", m.kind.name(), self.owner_name(owner));
        }
        if let Some(mods) = self.modifiers_of_mut(owner) {
            // Whatever worked on the removed modifier goes with it.
            let gone: Vec<u64> =
                modifier_tree(mods).iter().map(|&(i, _)| mods[i].id).filter(|&id| id == modifier || modifiers_below(mods, id, modifier)).collect();
            mods.retain(|m| !gone.contains(&m.id));
        }
    }
}

/// The attributes with those that are a whole in front: scalars and the magnitudes of vectors, then the components
/// of vectors, then the coordinates (each in the order they came in).
pub fn preferred_attribute_order(attrs: &[(String, (f32, f32))]) -> Vec<(String, (f32, f32))> {
    let names: Vec<String> = attrs.iter().map(|a| a.0.clone()).collect();
    let components: Vec<usize> = kf_core::vector_groups(&names).into_iter().flat_map(|(_, idx)| idx).collect();
    let class = |i: usize, n: &str| {
        if COORDINATES.contains(&n) {
            2
        } else if components.contains(&i) {
            1
        } else {
            0
        }
    };
    let mut out: Vec<(usize, usize)> = attrs.iter().enumerate().map(|(i, a)| (class(i, &a.0), i)).collect();
    out.sort_unstable();
    out.into_iter().map(|(_, i)| attrs[i].clone()).collect()
}

#[cfg(test)]
mod order_tests {
    use super::*;

    #[test]
    fn a_vectors_magnitude_and_scalars_come_before_components_and_coordinates() {
        let r = (0.0, 1.0);
        let attrs: Vec<(String, (f32, f32))> = ["v x", "v y", "v z", "pressure", "v magnitude", "x", "y", "z"].iter().map(|n| (n.to_string(), r)).collect();
        let names: Vec<String> = preferred_attribute_order(&attrs).into_iter().map(|a| a.0).collect();
        assert_eq!(names, ["pressure", "v magnitude", "v x", "v y", "v z", "x", "y", "z"]);
    }
}
