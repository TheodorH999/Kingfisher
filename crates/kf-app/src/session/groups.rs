//! Groups of datasets, and rulers and protractors.
use super::*;

/// A named collection of datasets that can be hidden or removed together (like a Blender collection).
pub struct Group {
    pub id: u64,
    pub name: String,
    pub visible: bool,
    /// The group this one is inside; `None` at the top level.
    pub parent: Option<u64>,
    /// Whether the member list is folded away in the UI.
    pub collapsed: bool,
    /// Modifiers applied to every dataset in the group (and in the groups inside it).
    pub modifiers: Vec<Modifier>,
}

pub(in crate::session) fn group_shown(groups: &[Group], group: u64) -> bool {
    let mut cur = Some(group);
    for _ in 0..=groups.len() {
        let Some(g) = cur.and_then(|c| groups.iter().find(|g| g.id == c)) else { return true };
        if !g.visible {
            return false;
        }
        cur = g.parent;
    }
    true
}

/// A ruler in the viewport: a line between two points that can be dragged, with its length. With a corner it is
/// a protractor: two arms from the corner to `a` and `b`, with the angle between them.
#[derive(Clone, Debug, PartialEq)]
pub struct Ruler {
    pub id: u64,
    pub name: String,
    pub a: Vec3,
    pub b: Vec3,
    pub corner: Option<Vec3>,
    /// A plain line (to plot along): it has no length shown, and is not called a ruler.
    pub line: bool,
    pub visible: bool,
    /// The color it is drawn in (sRGB).
    pub color: [u8; 3],
    /// The group it is listed in, which hides it with the group; `None` outside of groups.
    pub group: Option<u64>,
    /// Where it is listed among the datasets of its group.
    pub place: Place,
}

/// Where a ruler or protractor is listed among the datasets of its group: above all of them, right below one of
/// them (and its modifiers), or, as at first, below all of them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Place {
    Top,
    After(u64),
    #[default]
    End,
}

/// Where a ruler really is listed: below the dataset it follows only while that is still in its group.
pub fn effective_place(datasets: &[Dataset], r: &Ruler) -> Place {
    match r.place {
        Place::After(d) if !datasets.iter().any(|x| x.id == d && x.group == r.group) => Place::End,
        p => p,
    }
}

/// A color for the n-th ruler: hue, saturation and brightness each step by their own irrational fraction, so the
/// colors spread over the bright, saturated part of the color picker and each differs from those before.
pub fn ruler_color(n: u64) -> [u8; 3] {
    let n = n as f32;
    let hue = (0.08 + n * 0.754_877_7).fract();
    let saturation = 0.4 + 0.6 * (0.3 + n * 0.569_840_3).fract();
    let value = 0.7 + 0.3 * (0.6 + n * 0.438_579_5).fract();
    egui::ecolor::Hsva::new(hue, saturation, value, 1.0).to_srgb()
}

impl Ruler {
    /// The distance between the end points (the L2 norm of the difference).
    pub fn length(&self) -> f32 {
        (self.b - self.a).length()
    }

    /// What it is, for lists and headings.
    pub fn kind(&self) -> &'static str {
        if self.corner.is_some() {
            "Protractor"
        } else if self.line {
            "Line"
        } else {
            "Ruler"
        }
    }

    /// Make a ruler a line or a line a ruler. A name it was given by default goes along with it.
    pub fn set_line(&mut self, line: bool) {
        if self.corner.is_some() || self.line == line {
            return;
        }
        let old = format!("{} {}", self.kind(), self.id);
        self.line = line;
        if self.name == old {
            self.name = format!("{} {}", self.kind(), self.id);
        }
    }

    /// The angle of a protractor in degrees, 0 to 180. `None` for a ruler, or while an arm has no length.
    pub fn angle(&self) -> Option<f32> {
        let c = self.corner?;
        let (u, v) = ((self.a - c).try_normalize()?, (self.b - c).try_normalize()?);
        // (Exact also near 0 and 180 degrees, unlike the arc cosine.)
        Some(u.cross(v).length().atan2(u.dot(v)).to_degrees())
    }
}

impl Session {
    /// Put a ruler between two points; returns its id.
    pub fn add_ruler(&mut self, a: Vec3, b: Vec3) -> u64 {
        self.add_measure(None, false, a, b)
    }

    /// Put a line (to plot along) between two points; returns its id.
    pub fn add_line(&mut self, a: Vec3, b: Vec3) -> u64 {
        self.add_measure(None, true, a, b)
    }

    /// Put a protractor with its corner and the ends of its arms there; returns its id.
    pub fn add_protractor(&mut self, corner: Vec3, a: Vec3, b: Vec3) -> u64 {
        self.add_measure(Some(corner), false, a, b)
    }

    pub(in crate::session) fn add_measure(&mut self, corner: Option<Vec3>, line: bool, a: Vec3, b: Vec3) -> u64 {
        let id = self.next_ruler;
        self.next_ruler += 1;
        let mut r = Ruler { id, name: String::new(), a, b, corner, line, visible: true, color: ruler_color(id), group: None, place: Place::End };
        r.name = format!("{} {id}", r.kind());
        self.status = format!("Added {}", r.name);
        self.rulers.push(r);
        id
    }

    /// Put a ruler or protractor into a group (`None` = no group). Unknown ids are ignored.
    pub fn assign_ruler_group(&mut self, id: u64, group: Option<u64>) {
        if group.is_some_and(|g| !self.groups.iter().any(|x| x.id == g)) {
            return;
        }
        let group_name = group.and_then(|g| self.groups.iter().find(|x| x.id == g)).map(|g| g.name.clone());
        if let Some(r) = self.rulers.iter_mut().find(|r| r.id == id) {
            r.group = group;
            self.status = match group_name {
                Some(g) => format!("Moved {} into {g}", r.name),
                None => format!("Took {} out of its group", r.name),
            };
        }
    }

    /// Where a ruler really is listed: below the dataset it follows only while that is still in its group.
    pub fn ruler_place(&self, r: &Ruler) -> Place {
        effective_place(&self.datasets, r)
    }

    /// Put a ruler or protractor right before or after another one, in the same group and place.
    pub fn move_ruler(&mut self, id: u64, next_to: u64, after: bool) {
        if id == next_to {
            return;
        }
        let Some(target) = self.rulers.iter().find(|r| r.id == next_to).map(|r| (r.group, self.ruler_place(r))) else { return };
        let Some(from) = self.rulers.iter().position(|r| r.id == id) else { return };
        let mut r = self.rulers.remove(from);
        (r.group, r.place) = target;
        let at = self.rulers.iter().position(|x| x.id == next_to).map_or(self.rulers.len(), |i| i + usize::from(after));
        self.status = format!("Moved {}", r.name);
        self.rulers.insert(at, r);
    }

    /// Put a ruler or protractor right above or below a dataset (below: under its modifiers too), in its group.
    pub fn place_ruler_by_dataset(&mut self, id: u64, ds: u64, after: bool) {
        let Some(group) = self.datasets.iter().find(|d| d.id == ds).map(|d| d.group) else { return };
        let Some(from) = self.rulers.iter().position(|r| r.id == id) else { return };
        let mut r = self.rulers.remove(from);
        r.group = group;
        r.place = if after {
            Place::After(ds)
        } else {
            // Above it: below the dataset that comes before it in the group, if there is one.
            let before = self.datasets.iter().take_while(|d| d.id != ds).filter(|d| d.group == group).last();
            before.map_or(Place::Top, |d| Place::After(d.id))
        };
        self.status = format!("Moved {}", r.name);
        let place = self.ruler_place(&r);
        let sharing: Vec<usize> = (0..self.rulers.len()).filter(|&i| self.rulers[i].group == group && self.ruler_place(&self.rulers[i]) == place).collect();
        // Right below the dataset it follows; above a dataset, last of those that are above it.
        let at = if after { sharing.first().copied() } else { sharing.last().map(|i| i + 1) }.unwrap_or(self.rulers.len());
        self.rulers.insert(at, r);
    }

    /// Put a dataset right above or below a ruler or protractor, in its group.
    pub fn place_dataset_by_ruler(&mut self, ds: u64, ruler: u64, after: bool) {
        let Some((group, place)) = self.rulers.iter().find(|r| r.id == ruler).map(|r| (r.group, self.ruler_place(r))) else { return };
        if place == Place::After(ds) || !self.datasets.iter().any(|d| d.id == ds) {
            return;
        }
        let sharing: Vec<u64> = self.rulers.iter().filter(|r| r.group == group && self.ruler_place(r) == place).map(|r| r.id).collect();
        let at = sharing.iter().position(|r| *r == ruler).unwrap_or(0) + usize::from(after);
        let (head, tail) = sharing.split_at(at.min(sharing.len()));
        let in_group = |s: &Self| s.datasets.iter().filter(|d| d.group == group && d.id != ds).map(|d| d.id).collect::<Vec<u64>>();
        let others = in_group(self);
        let mut head_place = None;
        match place {
            Place::After(a) => self.move_dataset(ds, a, true),
            Place::Top => match others.first() {
                Some(&f) => self.move_dataset(ds, f, false),
                None => self.assign_group(ds, group),
            },
            Place::End => {
                // The rulers above stay above it: they follow the dataset that was last.
                head_place = Some(others.last().map_or(Place::Top, |l| Place::After(*l)));
                match others.last() {
                    Some(&l) => self.move_dataset(ds, l, true),
                    None => self.assign_group(ds, group),
                }
            }
        }
        for r in self.rulers.iter_mut() {
            if tail.contains(&r.id) {
                r.place = Place::After(ds);
            } else if let Some(p) = head_place.filter(|_| head.contains(&r.id)) {
                r.place = p;
            }
        }
    }

    /// Whether the views draw it: it is visible and so are the groups it is in.
    pub fn ruler_shown(&self, r: &Ruler) -> bool {
        r.visible && r.group.is_none_or(|g| group_shown(&self.groups, g))
    }

    pub fn remove_ruler(&mut self, id: u64) {
        if let Some(r) = self.rulers.iter().find(|r| r.id == id) {
            self.status = format!("Removed {}", r.name);
        }
        self.rulers.retain(|r| r.id != id);
    }

    /// Create an empty group and return its id.
    pub fn new_group(&mut self) -> u64 {
        let id = self.next_group;
        self.next_group += 1;
        self.groups.push(Group { id, name: format!("Group {id}"), visible: true, parent: None, collapsed: false, modifiers: vec![] });
        self.status = format!("Added Group {id}");
        id
    }

    /// Put a dataset into a group (`None` = no group). Unknown ids are ignored.
    pub fn assign_group(&mut self, ds: u64, group: Option<u64>) {
        if let Some(g) = group
            && !self.groups.iter().any(|x| x.id == g)
        {
            return;
        }
        let group_name = group.and_then(|g| self.groups.iter().find(|x| x.id == g)).map(|g| g.name.clone());
        if let Some(d) = self.datasets.iter_mut().find(|d| d.id == ds) {
            d.group = group;
            let name = if d.name.trim().is_empty() { &d.default_name } else { &d.name };
            self.status = match group_name {
                Some(g) => format!("Moved {name} into {g}"),
                None => format!("Took {name} out of its group"),
            };
        }
    }

    /// Put a dataset right before or after another one in the list, in the same group as that one.
    pub fn move_dataset(&mut self, ds: u64, next_to: u64, after: bool) {
        if ds == next_to {
            return;
        }
        let (Some(from), Some(group)) = (self.datasets.iter().position(|d| d.id == ds), self.datasets.iter().find(|d| d.id == next_to).map(|d| d.group)) else {
            return;
        };
        let mut d = self.datasets.remove(from);
        d.group = group;
        let at = self.datasets.iter().position(|x| x.id == next_to).map_or(self.datasets.len(), |i| i + usize::from(after));
        self.datasets.insert(at, d);
        self.status = format!(
            "Moved {} {} {}",
            self.owner_name(ModOwner::Dataset(ds)),
            if after { "below" } else { "above" },
            self.owner_name(ModOwner::Dataset(next_to))
        );
    }

    /// The groups inside `group`, at any depth (not including itself).
    pub fn group_descendants(&self, group: u64) -> Vec<u64> {
        let mut out = vec![];
        let mut todo = vec![group];
        while let Some(g) = todo.pop() {
            for c in self.groups.iter().filter(|c| c.parent == Some(g)) {
                if !out.contains(&c.id) {
                    out.push(c.id);
                    todo.push(c.id);
                }
            }
        }
        out
    }

    /// Put a group inside another (`None` = top level). Ignored for unknown ids and when it would
    /// make a group contain itself.
    pub fn set_group_parent(&mut self, group: u64, parent: Option<u64>) {
        if let Some(p) = parent
            && (p == group || !self.groups.iter().any(|g| g.id == p) || self.group_descendants(group).contains(&p))
        {
            return;
        }
        if let Some(g) = self.groups.iter_mut().find(|g| g.id == group) {
            g.parent = parent;
        }
    }

    /// Delete a group. What is in it (datasets and groups) moves up to the group around it, unless
    /// `with_datasets`: then everything inside goes too.
    pub fn delete_group(&mut self, group: u64, with_datasets: bool) {
        let Some(parent) = self.groups.iter().find(|g| g.id == group).map(|g| g.parent) else { return };
        let name = self.owner_name(ModOwner::Group(group));
        let mut doomed = if with_datasets { self.group_descendants(group) } else { vec![] };
        doomed.push(group);
        let members: Vec<u64> = self.datasets.iter().filter(|d| d.group.is_some_and(|g| doomed.contains(&g))).map(|d| d.id).collect();
        for id in members {
            if with_datasets {
                self.remove(id);
            } else {
                self.assign_group(id, parent);
            }
        }
        let rulers: Vec<u64> = self.rulers.iter().filter(|r| r.group.is_some_and(|g| doomed.contains(&g))).map(|r| r.id).collect();
        for id in rulers {
            if with_datasets {
                self.rulers.retain(|r| r.id != id);
            } else {
                self.assign_ruler_group(id, parent);
            }
        }
        for g in self.groups.iter_mut().filter(|g| g.parent == Some(group)) {
            g.parent = parent;
        }
        self.groups.retain(|g| !doomed.contains(&g.id));
        self.status = if with_datasets { format!("Removed {name} and everything in it") } else { format!("Removed {name}, its datasets stay") };
    }

    /// Union of the bounds of a group's datasets, including those in groups inside it (for framing it).
    pub fn group_bounds(&self, group: u64) -> Bounds {
        let mut all = self.group_descendants(group);
        all.push(group);
        self.datasets
            .iter()
            .filter(|d| d.group.is_some_and(|g| all.contains(&g)))
            .filter_map(|d| self.renderer.object(d.object?))
            .map(|o| o.display_bounds())
            .fold(Bounds::EMPTY, |a, b| a.union(&b))
    }
}
