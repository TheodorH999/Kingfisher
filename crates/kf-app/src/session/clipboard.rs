//! Copying a modifier and putting it on another dataset or group.
use super::*;

/// A copied modifier, with those that work on it.
#[derive(Clone, Debug)]
pub struct CopiedModifier {
    /// The copied one first; the ids are those they had where they were copied from.
    pub(in crate::session) modifiers: Vec<Modifier>,
}

impl CopiedModifier {
    /// What the copied modifier is called ("Clip", "Threshold", ...).
    pub fn name(&self) -> &'static str {
        self.modifiers[0].kind.name()
    }
}

impl Session {
    /// Take a copy of a modifier (and of what works on it) to paste it elsewhere.
    pub fn copy_modifier(&mut self, owner: ModOwner, modifier: u64) -> bool {
        let Some(mods) = self.modifiers_of(owner) else { return false };
        let Some(root) = mods.iter().find(|m| m.id == modifier) else { return false };
        let mut taken = vec![Modifier { parent: None, ..root.clone() }];
        // (Parents come before their children in the tree's order.)
        taken.extend(modifier_tree(mods).iter().map(|&(i, _)| &mods[i]).filter(|m| m.id != modifier && modifiers_below(mods, m.id, modifier)).cloned());
        self.status = format!("Copied {} of {}", root.kind.name(), self.owner_name(owner));
        self.copied_modifier = Some(CopiedModifier { modifiers: taken });
        true
    }

    /// Add the copied modifier to a dataset or group, with the same settings. A plane, box or pivot that would
    /// miss the new data altogether is moved to its middle. Returns the new modifier's id; `None` if nothing
    /// was added (the status line says why).
    pub fn paste_modifier(&mut self, owner: ModOwner) -> Option<u64> {
        let copied = self.copied_modifier.clone()?;
        let (what, to) = (copied.name(), self.owner_name(owner));
        let loaded = match owner {
            ModOwner::Dataset(ds) => self.datasets.iter().any(|d| d.id == ds && d.object.is_some()),
            ModOwner::Group(g) => self.groups.iter().any(|x| x.id == g),
        };
        if !loaded {
            return None;
        }
        if !self.offers(owner, copied.modifiers[0].kind.sort()) {
            self.status = format!("{what} does not work on {to}");
            return None;
        }
        let bounds = self.owner_bounds(owner);
        let names: Vec<String> = self.owner_attributes(owner).into_iter().map(|a| a.0).collect();
        let vectors: Vec<String> = kf_core::vector_groups(&names).into_iter().map(|g| g.0).collect();
        let mut ids: HashMap<u64, u64> = HashMap::new();
        let mut missing: Vec<String> = vec![];
        for m in &copied.modifiers {
            let id = self.next_modifier;
            self.next_modifier += 1;
            let mut kind = m.kind.clone();
            if let Some(b) = bounds {
                bring_to(&mut kind, &b);
            }
            match &mut kind {
                // It cannot cut with itself.
                ModifierKind::ClipPlane(c) => {
                    if let ClipShape::Mesh { dataset, file } = &mut c.shape
                        && dataset.is_some_and(|d| owner == ModOwner::Dataset(d))
                    {
                        (*dataset, *file) = (None, None);
                    }
                }
                // Two calculators must not make the same attribute.
                ModifierKind::Calculator(c) => {
                    let taken =
                        |n: &str| self.modifiers_of(owner).is_some_and(|ms| ms.iter().any(|x| matches!(&x.kind, ModifierKind::Calculator(o) if o.name == n)));
                    if taken(&c.name) {
                        c.name = (2..).map(|i| format!("{}{i}", c.name)).find(|n| !taken(n)).unwrap_or_default();
                    }
                }
                ModifierKind::Threshold(t) => missing.extend(t.attribute.clone().filter(|a| !names.contains(a) && !COORDINATES.contains(&a.as_str()))),
                ModifierKind::Glyphs(g) => missing.extend(g.vector.clone().filter(|v| v != SURFACE_NORMAL && !vectors.contains(v))),
                ModifierKind::Displace(x) => missing.extend(x.vector.clone().filter(|v| !vectors.contains(v))),
                ModifierKind::Streamlines(x) => missing.extend(x.vector.clone().filter(|v| !vectors.contains(v))),
                ModifierKind::Isosurface(i) => missing.extend(i.attribute.clone().filter(|a| !names.contains(a))),
                ModifierKind::Compare(c) => missing.extend(c.attribute.clone().filter(|a| !names.contains(a))),
                _ => {}
            }
            let parent = m.parent.and_then(|p| ids.get(&p).copied());
            ids.insert(m.id, id);
            self.modifiers_of_mut(owner)?.push(Modifier { id, enabled: m.enabled, parent, kind });
        }
        self.status = format!("Pasted {what} on {to}");
        if let Some(name) = missing.first() {
            self.status.push_str(&format!(" (it has no data called {name}: pick another)"));
        }
        ids.get(&copied.modifiers[0].id).copied()
    }
}

/// Move what a modifier has placed in space to the middle of `b` if it does not reach it at all.
fn bring_to(kind: &mut ModifierKind, b: &Bounds) {
    let center = b.center();
    let slack = Vec3::splat(b.radius() * 1e-3);
    let (lo, hi) = (b.min - slack, b.max + slack);
    let outside = |p: Vec3| p.cmplt(lo).any() || p.cmpgt(hi).any();
    match kind {
        ModifierKind::Transform(t) => {
            if outside(t.pivot) {
                t.pivot = center;
            }
        }
        ModifierKind::ClipPlane(c)
        | ModifierKind::Slice(c)
        | ModifierKind::Mirror(c)
        | ModifierKind::Streaklines(Streaklines { region: c, .. })
        | ModifierKind::Streamlines(Streamlines { region: c, .. })
        | ModifierKind::Outliers(Outliers { region: c, .. }) => match &mut c.shape {
            ClipShape::Plane => {
                // Does the plane pass between the corners?
                let n = c.normal.normalize_or(Vec3::X);
                let sides = (0..8).map(|i| {
                    n.dot(
                        Vec3::new(if i & 1 == 0 { lo.x } else { hi.x }, if i & 2 == 0 { lo.y } else { hi.y }, if i & 4 == 0 { lo.z } else { hi.z }) - c.origin,
                    )
                });
                let (min, max) = sides.fold((f32::INFINITY, f32::NEG_INFINITY), |r, d| (r.0.min(d), r.1.max(d)));
                if min > 0.0 || max < 0.0 {
                    c.origin = center;
                }
            }
            ClipShape::Box { center: at, size } => {
                let half = size.abs() * 0.5;
                if (*at + half).cmplt(lo).any() || (*at - half).cmpgt(hi).any() {
                    c.origin += center - *at;
                    *at = center;
                }
            }
            ClipShape::Mesh { .. } => {}
        },
        _ => {}
    }
}
