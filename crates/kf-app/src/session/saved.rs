//! Saved sessions and the state undo goes back to.
use super::*;

/// What undo and redo work on (see [`Session::edit_state`]).
#[derive(Clone, Debug, PartialEq)]
pub struct EditState {
    pub(in crate::session) groups: Vec<SavedGroup>,
    pub(in crate::session) datasets: Vec<SavedDataset>,
    /// The rulers and protractors, each with its id.
    pub(in crate::session) rulers: Vec<(u64, crate::persist::SavedRuler)>,
}

/// Give a freshly loaded dataset the look it had in a saved session.
/// With `exact_ids` the modifiers keep the ids they were saved with (undo); otherwise they get new ones.
/// What a saved dataset read of its files.
fn select_of(sd: &SavedDataset) -> kf_io::Select {
    let attrs = sd.load_only.clone().map_or(kf_io::Select::all(), kf_io::Select::only);
    attrs.with_subset(sd.load_part.as_ref().map(|p| p.to_subset()).unwrap_or_default())
}

pub(in crate::session) fn apply_saved(renderer: &mut Renderer, d: &mut Dataset, obj: u64, saved: &SavedDataset, next_modifier: &mut u64, exact_ids: bool) {
    d.color_by = saved.color_by.to_color_by();
    d.applied = None; // sync_color puts it on the object
    d.manual_range = saved.manual_range.filter(|r| r.iter().all(|x| x.is_finite()));
    d.lock_range = saved.lock_range;
    d.notation = Notation::ALL.get(saved.notation as usize).copied().unwrap_or_default();
    d.symmetric = saved.symmetric;
    d.keep_range = d.manual_range.is_some();
    let customs: Vec<(Colormap, String)> = renderer.custom_colormaps().into_iter().map(|(c, _, src)| (c, src.to_string())).collect();
    if let (Some(style), Some(o)) = (&saved.style, renderer.object_mut(obj)) {
        style.apply(&mut o.style, &customs);
    }
    let mut ids = HashMap::new();
    d.modifiers.clear();
    for m in &saved.modifiers {
        if exact_ids {
            ids.insert(m.id, m.id);
            *next_modifier = (*next_modifier).max(m.id + 1);
        } else {
            ids.insert(m.id, *next_modifier);
            *next_modifier += 1;
        }
    }
    for m in &saved.modifiers {
        d.modifiers.push(Modifier { id: ids[&m.id], enabled: m.enabled, parent: m.parent.and_then(|p| ids.get(&p).copied()), kind: m.to_kind() });
    }
    // Sessions saved when the calculator was a dataset setting.
    for c in &saved.calcs {
        let id = if exact_ids { d.modifiers.iter().map(|m| m.id).max().unwrap_or(0) + 1 } else { *next_modifier };
        *next_modifier = (*next_modifier).max(id + 1);
        d.modifiers.push(Modifier {
            id,
            enabled: true,
            parent: None,
            kind: ModifierKind::Calculator(Calculator { name: c.name.clone(), expr: c.expr.clone() }),
        });
    }
    // Sessions saved before glyphs became a modifier kept them as a dataset setting.
    if let Some(g) = saved.glyphs.as_ref().filter(|g| g.enabled)
        && !d.modifiers.iter().any(|m| matches!(m.kind, ModifierKind::Glyphs(_)))
    {
        let id = if exact_ids { d.modifiers.iter().map(|m| m.id).max().unwrap_or(0) + 1 } else { *next_modifier };
        *next_modifier = (*next_modifier).max(id + 1);
        d.modifiers.push(Modifier {
            id,
            enabled: true,
            parent: None,
            kind: ModifierKind::Glyphs(Glyphs::sanitised(g.vector.clone(), g.scale, g.normalize, g.max_count, true)),
        });
    }
}

impl Session {
    /// Everything about the open data and how it is shown, for saving. (The camera and the
    /// viewport's own switches are added by the app.)
    pub fn capture(&self) -> SavedSession {
        let datasets = self.datasets.iter().filter(|d| d.load_error.is_none() && !d.frames.is_empty()).map(|d| self.saved_dataset(d, true)).collect();
        SavedSession {
            version: 1,
            groups: self
                .groups
                .iter()
                .map(|g| SavedGroup {
                    id: g.id,
                    name: g.name.clone(),
                    visible: g.visible,
                    parent: g.parent,
                    collapsed: g.collapsed,
                    modifiers: g.modifiers.iter().map(|m| self.saved_modifier(m)).collect(),
                })
                .collect(),
            datasets,
            camera: None,
            layout: None,
            line_plots: vec![],
            overlay: None,
            folders: self.folders.iter().map(|f| (f.path.clone(), f.seen.iter().cloned().collect())).collect(),
            frame_number: self.timeline.current_time(),
            fps: Some(self.timeline.fps),
            looping: Some(self.timeline.looping),
            start_frame: self.timeline.start,
            end_frame: self.timeline.end,
            show_axes: [false; 3],
            ortho: false,
            up_axis: None,
            face_orientation: false,
            background: Some(self.renderer.background),
            custom_colormaps: self.renderer.custom_colormaps().into_iter().map(|(_, _, src)| src.to_string()).collect(),
            rulers: self.rulers.iter().map(|r| self.saved_ruler(r)).collect(),
            view: Some(crate::persist::SavedView {
                mode: self.renderer.view_mode as u8,
                grid: self.renderer.grid.show,
                grid_scale: self.renderer.grid.scale,
                grid_subdivisions: self.renderer.grid.subdivisions,
                stats: false,
                ruler: true,
                cavity: self.renderer.cavity.on,
                ridge: self.renderer.cavity.ridge,
                valley: self.renderer.cavity.valley,
                random_colors: self.renderer.object_colors == kf_render::ObjectColors::Random,
                highlights: self.renderer.highlights,
                colorbar: [0.5, 1.0],
                colorbar_size: None,
                outline: true,
            }),
        }
    }

    /// A modifier as it is saved: what it refers to in another dataset is named by that dataset's first file.
    pub(in crate::session) fn saved_modifier(&self, m: &Modifier) -> SavedModifier {
        let mut saved = SavedModifier::of(m);
        let first_file = |id: Option<u64>| id.and_then(|id| self.datasets.iter().find(|d| d.id == id)).and_then(|d| d.frames.first().map(|f| f.path.clone()));
        match (&m.kind, &mut saved.kind) {
            (ModifierKind::Compare(c), SavedKind::Compare { file, .. }) => *file = first_file(c.other).or_else(|| c.file.clone()),
            (ModifierKind::ClipPlane(c), SavedKind::ClipPlane { clip_mesh, .. }) => {
                if let ClipShape::Mesh { dataset, file } = &c.shape {
                    *clip_mesh = first_file(*dataset).or_else(|| file.clone());
                }
            }
            _ => {}
        }
        saved
    }

    /// How one dataset is set up, with or without the list of its files (a sequence has thousands).
    pub(in crate::session) fn saved_dataset(&self, d: &Dataset, with_files: bool) -> SavedDataset {
        let customs: Vec<(Colormap, String)> = self.renderer.custom_colormaps().into_iter().map(|(c, _, src)| (c, src.to_string())).collect();
        SavedDataset {
            id: d.id,
            files: if with_files { d.frames.iter().map(|f| f.path.clone()).collect() } else { vec![] },
            name: d.name.clone(),
            group: d.group,
            color_by: SavedColor::of(&d.color_by),
            manual_range: d.manual_range,
            symmetric: d.symmetric,
            calcs: vec![],
            glyphs: None,
            lock_range: d.lock_range,
            notation: d.notation as u8,
            style: d.object.and_then(|o| self.renderer.object(o)).map(|o| SavedStyle::of(&o.style, &customs)),
            modifiers: d.modifiers.iter().map(|m| self.saved_modifier(m)).collect(),
            load_only: d.select.names().map(|names| names.iter().cloned().collect()),
            load_part: crate::persist::SavedPart::of(&d.select.subset),
        }
    }

    fn saved_ruler(&self, r: &Ruler) -> crate::persist::SavedRuler {
        crate::persist::SavedRuler {
            name: r.name.clone(),
            a: r.a.to_array(),
            b: r.b.to_array(),
            corner: r.corner.map(|c| c.to_array()),
            line: r.line,
            visible: r.visible,
            color: Some(r.color),
            group: r.group,
            at_top: self.ruler_place(r) == Place::Top,
            after: match self.ruler_place(r) {
                Place::After(d) => Some(d),
                _ => None,
            },
        }
    }

    /// Everything undo and redo work on: the groups and how each dataset is set up (look, modifiers,
    /// calculator, arrows), but not the files and not what is only about the UI (folded groups).
    pub fn edit_state(&self) -> EditState {
        EditState {
            groups: self
                .groups
                .iter()
                .map(|g| SavedGroup {
                    id: g.id,
                    name: g.name.clone(),
                    visible: g.visible,
                    parent: g.parent,
                    collapsed: false,
                    modifiers: g.modifiers.iter().map(|m| self.saved_modifier(m)).collect(),
                })
                .collect(),
            datasets: self
                .datasets
                .iter()
                .filter(|d| !d.frames.is_empty())
                // (One that undo brought back and that is still loading is as it is to look.)
                .map(|d| self.reviving.get(&d.id).filter(|_| d.object.is_none()).cloned().unwrap_or_else(|| self.saved_dataset(d, false)))
                .collect(),
            rulers: self.rulers.iter().map(|r| (r.id, self.saved_ruler(r))).collect(),
        }
    }

    /// Which datasets exist and whether each has loaded. Opening, closing or finishing the load of a
    /// dataset is not something undo can take back, so the history starts over when this changes.
    pub fn shape_key(&self) -> Vec<(u64, bool)> {
        // (Their order in the list is an edit like any other, so it does not count here.)
        let mut key: Vec<(u64, bool)> = self.datasets.iter().map(|d| (d.id, d.object.is_some() || self.reviving.contains_key(&d.id))).collect();
        key.sort_unstable();
        key
    }

    /// Put the groups and datasets back as in `st`. Datasets that are gone are skipped.
    pub fn apply_edit_state(&mut self, st: &EditState) {
        let folded: HashMap<u64, bool> = self.groups.iter().map(|g| (g.id, g.collapsed)).collect();
        self.groups = st
            .groups
            .iter()
            .map(|g| Group {
                id: g.id,
                name: g.name.clone(),
                visible: g.visible,
                parent: g.parent,
                collapsed: folded.get(&g.id).copied().unwrap_or(false),
                modifiers: g.modifiers.iter().map(|m| Modifier { id: m.id, enabled: m.enabled, parent: m.parent, kind: m.to_kind() }).collect(),
            })
            .collect();
        for m in st.groups.iter().flat_map(|g| &g.modifiers) {
            self.next_modifier = self.next_modifier.max(m.id + 1);
        }
        self.next_group = self.next_group.max(st.groups.iter().map(|g| g.id + 1).max().unwrap_or(1));
        // Datasets that the state does not have are gone again (a removal that is redone).
        for id in self.datasets.iter().filter(|d| !d.frames.is_empty() && !st.datasets.iter().any(|s| s.id == d.id)).map(|d| d.id).collect::<Vec<_>>() {
            self.remove(id);
        }
        // And the ones it has that were removed are opened again, as they were.
        if let Some(ctx) = self.ctx.clone() {
            for sd in &st.datasets {
                if self.datasets.iter().any(|d| d.id == sd.id) {
                    continue;
                }
                let Some(files) = self.trash.get(&sd.id).map(|f| f.iter().filter(|p| p.exists()).cloned().collect::<Vec<_>>()).filter(|f| !f.is_empty()) else {
                    continue;
                };
                let before = self.datasets.len();
                self.force_id = Some(sd.id);
                self.restore_select = select_of(sd);
                self.open(&ctx, files);
                self.restore_select = kf_io::Select::all();
                self.force_id = None;
                for d in self.datasets.iter_mut().skip(before).filter(|d| d.id == sd.id) {
                    if !sd.name.trim().is_empty() {
                        d.name = sd.name.clone();
                    }
                    d.group = sd.group;
                    if let Some(first) = d.frames.first() {
                        self.pending_restore.push((first.path.clone(), sd.clone()));
                    }
                    self.reviving.insert(sd.id, sd.clone());
                }
            }
        }
        self.datasets.sort_by_key(|d| st.datasets.iter().position(|s| s.id == d.id).unwrap_or(usize::MAX));
        self.rulers = st
            .rulers
            .iter()
            .map(|(id, r)| Ruler {
                id: *id,
                name: r.name.clone(),
                a: Vec3::from(r.a),
                b: Vec3::from(r.b),
                corner: r.corner.map(Vec3::from),
                line: r.line,
                visible: r.visible,
                color: r.color.unwrap_or_else(|| ruler_color(*id)),
                group: r.group,
                place: match (r.at_top, r.after) {
                    (_, Some(d)) => Place::After(d),
                    (true, None) => Place::Top,
                    _ => Place::End,
                },
            })
            .collect();
        self.next_ruler = self.next_ruler.max(st.rulers.iter().map(|(id, _)| id + 1).max().unwrap_or(1));
        for sd in &st.datasets {
            let Some(d) = self.datasets.iter_mut().find(|d| d.id == sd.id) else { continue };
            d.name = sd.name.clone();
            d.group = sd.group;
            let Some(obj) = d.object else { continue };
            apply_saved(&mut self.renderer, d, obj, sd, &mut self.next_modifier, true);
        }
    }

    /// Are restored datasets still loading?
    pub fn restoring(&self) -> bool {
        !self.pending_restore.is_empty()
    }

    /// Replace what is open with a saved session. Files that are gone are skipped; the rest load in
    /// the background and get their saved look when they arrive. Returns how many datasets were skipped.
    pub fn restore(&mut self, ctx: &egui::Context, saved: &SavedSession) -> usize {
        for id in self.datasets.iter().map(|d| d.id).collect::<Vec<_>>() {
            self.remove(id);
        }
        self.groups.clear();
        self.pending_restore.clear();
        // (What a session replaces cannot be taken back.)
        self.removed.clear();
        self.trash.clear();
        self.reviving.clear();
        self.pending_colormaps = saved.custom_colormaps.clone();
        let mut group_ids = HashMap::new();
        for g in &saved.groups {
            let id = self.new_group();
            group_ids.insert(g.id, id);
            if let Some(x) = self.groups.iter_mut().find(|x| x.id == id) {
                x.name = g.name.clone();
                x.visible = g.visible;
                x.collapsed = g.collapsed;
                // Modifiers get new ids; the ones working on others are re-pointed.
                let ids: HashMap<u64, u64> = g.modifiers.iter().enumerate().map(|(i, m)| (m.id, self.next_modifier + i as u64)).collect();
                self.next_modifier += g.modifiers.len() as u64;
                x.modifiers = g
                    .modifiers
                    .iter()
                    .map(|m| Modifier { id: ids[&m.id], enabled: m.enabled, parent: m.parent.and_then(|p| ids.get(&p).copied()), kind: m.to_kind() })
                    .collect();
            }
        }
        for g in &saved.groups {
            if let (Some(&id), Some(parent)) = (group_ids.get(&g.id), g.parent.and_then(|p| group_ids.get(&p))) {
                self.set_group_parent(id, Some(*parent));
            }
        }
        let mut skipped = 0;
        let mut dataset_ids: HashMap<u64, u64> = HashMap::new();
        for sd in &saved.datasets {
            let existing: Vec<PathBuf> = sd.files.iter().filter(|p| p.exists()).cloned().collect();
            if existing.is_empty() {
                skipped += 1;
                continue;
            }
            let before = self.datasets.len();
            self.restore_select = select_of(sd);
            self.open(ctx, existing);
            self.restore_select = kf_io::Select::all();
            if let Some(first) = self.datasets.get(before) {
                dataset_ids.insert(sd.id, first.id);
            }
            for d in self.datasets.iter_mut().skip(before) {
                if !sd.name.trim().is_empty() {
                    d.name = sd.name.clone();
                }
                d.group = sd.group.and_then(|g| group_ids.get(&g).copied());
                if let Some(first) = d.frames.first() {
                    self.pending_restore.push((first.path.clone(), sd.clone()));
                }
            }
            if self.datasets.len() == before {
                skipped += 1;
            }
        }
        let tl = &mut self.timeline;
        if let Some(f) = saved.fps.filter(|f| f.is_finite() && *f > 0.0) {
            tl.fps = f.min(240.0);
        }
        if let Some(l) = saved.looping {
            tl.looping = l;
        }
        (tl.start, tl.end) = (saved.start_frame, saved.end_frame);
        if let Some(n) = saved.frame_number
            && !tl.times.is_empty()
        {
            tl.cur = tl.times.partition_point(|&t| t < n).min(tl.times.len() - 1);
        }
        self.folders = saved.folders.iter().map(|(path, seen)| Folder { path: path.clone(), seen: seen.iter().cloned().collect() }).collect();
        self.legacy_faces = saved.face_orientation;
        self.rulers.clear();
        let mut ruler_ids: HashMap<usize, u64> = HashMap::new();
        for (at, r) in saved.rulers.iter().enumerate() {
            let (a, b) = (Vec3::from(r.a), Vec3::from(r.b));
            let corner = r.corner.map(Vec3::from);
            if a.is_finite() && b.is_finite() && corner.is_none_or(Vec3::is_finite) {
                let id = self.add_measure(corner, r.line && corner.is_none(), a, b);
                ruler_ids.insert(at, id);
                if let Some(x) = self.rulers.iter_mut().find(|x| x.id == id) {
                    x.name = r.name.clone();
                    x.visible = r.visible;
                    if let Some(c) = r.color {
                        x.color = c;
                    }
                    x.group = r.group.and_then(|g| group_ids.get(&g).copied());
                    x.place = match (r.at_top, r.after.and_then(|d| dataset_ids.get(&d))) {
                        (_, Some(&d)) => Place::After(d),
                        (true, None) => Place::Top,
                        _ => Place::End,
                    };
                }
            }
        }
        self.restored_line_plots = saved.line_plots.iter().filter_map(|p| crate::line_plot::restore(p, &ruler_ids, &dataset_ids)).collect();
        self.renderer.background = saved.background.unwrap_or(kf_render::DEFAULT_BACKGROUND);
        if let Some(v) = &saved.view {
            self.renderer.view_mode = [kf_render::ViewMode::Normal, kf_render::ViewMode::Wireframe, kf_render::ViewMode::Translucent]
                .get(v.mode as usize)
                .copied()
                .unwrap_or_default();
            self.renderer.cavity = kf_render::Cavity {
                on: v.cavity,
                ridge: if v.ridge.is_finite() { v.ridge.clamp(0.0, 4.0) } else { 1.0 },
                valley: if v.valley.is_finite() { v.valley.clamp(0.0, 4.0) } else { 1.0 },
            };
            self.renderer.object_colors = if v.random_colors { kf_render::ObjectColors::Random } else { kf_render::ObjectColors::Own };
            self.renderer.highlights = v.highlights;
            self.renderer.grid = kf_render::GridSettings {
                show: v.grid,
                scale: if v.grid_scale > 0.0 { v.grid_scale } else { 1.0 },
                subdivisions: v.grid_subdivisions.clamp(1, 100),
            };
        }
        self.status = format!(
            "Restored session: {} dataset(s){}",
            self.datasets.len(),
            if skipped > 0 { format!(", {skipped} skipped (files missing)") } else { String::new() }
        );
        skipped
    }
}
