//! Opening, reloading and removing datasets.
use super::*;

/// How a file was when it was last looked at: when it was written and how long it is.
pub type Stamp = (std::time::SystemTime, u64);

fn stamp(path: &Path) -> Option<Stamp> {
    let m = std::fs::metadata(path).ok()?;
    Some((m.modified().ok()?, m.len()))
}

fn stamps_of(frames: &[FrameFile]) -> HashMap<PathBuf, Stamp> {
    frames.iter().filter_map(|f| Some((f.path.clone(), stamp(&f.path)?))).collect()
}

/// A folder that was opened: new files turning up in it are opened by a reload.
#[derive(Clone, Debug)]
pub struct Folder {
    pub path: PathBuf,
    /// The files that have been seen there (so that data that was removed does not come back).
    pub seen: BTreeSet<PathBuf>,
}

fn files_in(folder: &Path) -> Vec<PathBuf> {
    kf_io::expand_dirs(vec![folder.to_path_buf()]).into_iter().filter(|p| p.is_file()).collect()
}

/// What looking at a dataset's files again found.
#[derive(Default)]
struct Refreshed {
    /// Files read before that were written again.
    changed: usize,
    new_frames: usize,
    gone: usize,
}

impl Refreshed {
    fn words(&self) -> String {
        [(self.changed, "changed file(s)"), (self.new_frames, "new frame(s)"), (self.gone, "gone")]
            .iter()
            .filter(|x| x.0 > 0)
            .map(|(n, what)| format!("{n} {what}"))
            .collect::<Vec<_>>()
            .join(", ")
    }
}

impl Session {
    /// Add the files and folders as datasets. Returns the one to select: the last of those added, or
    /// nothing if none of the paths could be opened.
    pub fn open(&mut self, ctx: &egui::Context, paths: Vec<PathBuf>) -> Option<u64> {
        let first_new = self.next_id;
        for folder in paths.iter().filter(|p| p.is_dir()) {
            let seen = files_in(folder).into_iter().collect();
            match self.folders.iter_mut().find(|f| f.path == *folder) {
                Some(f) => f.seen = seen,
                None => self.folders.push(Folder { path: folder.clone(), seen }),
            }
        }
        let all = kf_io::expand_dirs(paths);
        let (ok, skipped): (Vec<_>, Vec<_>) = all.into_iter().partition(|p| kf_io::is_supported(p));
        let mut groups = kf_io::group(&ok);
        for g in &mut groups {
            if g.frames.len() == 1
                && let Some(sib) = kf_io::find_siblings(&g.frames[0].path)
            {
                *g = sib;
            }
        }
        let mut msg = String::new();
        for g in groups {
            if g.frames.len() > 1 {
                msg = format!("Detected sequence '{}' with {} frames", g.name, g.frames.len());
            }
            self.add_dataset(ctx, g);
        }
        if !skipped.is_empty() {
            msg = format!("{msg} (skipped {} unsupported file(s))", skipped.len());
        }
        if !msg.is_empty() {
            self.status = msg.trim().to_string();
        }
        self.datasets.last().map(|d| d.id).filter(|&id| id >= first_new)
    }

    /// A single file is read again. For a sequence, look in its folder for frames that came after it was
    /// opened (a simulation that is still writing) and for frames that were written again.
    /// Find out which attributes the files of a dataset have (without reading them), to choose which to read.
    pub fn list_data(&mut self, ctx: &egui::Context, ds: u64) {
        let Some(d) = self.datasets.iter_mut().find(|d| d.id == ds) else { return };
        let Some(first) = d.frames.first().map(|f| f.path.clone()) else { return };
        if d.listing {
            return;
        }
        d.listing = true;
        self.spawn(ctx, move || Msg::Attributes { ds, res: kf_io::attribute_names(&first).map_err(|e| e.to_string()) });
    }

    /// Read only these attributes of the files from now on (all of them with `Select::All`): the dataset is read again, from
    /// its first file, with its modifiers and look kept.
    pub fn set_select(&mut self, ctx: &egui::Context, ds: u64, select: kf_io::Select) {
        let Some(d) = self.datasets.iter_mut().find(|d| d.id == ds) else { return };
        if d.select == select {
            return;
        }
        let Some(first) = d.frames.first().map(|f| f.path.clone()) else { return };
        let before = std::mem::replace(&mut d.select, select.clone());
        d.select_before.get_or_insert(before);
        // Nothing read with the old choice can be trusted, and what is on its way is dropped on arrival.
        d.cache.clear();
        d.failed.clear();
        d.loading.clear();
        d.shown = None;
        d.tracks_key = None;
        (d.streak_run, d.outlier_search) = (None, None);
        if matches!(d.scan, Scan::Done) {
            d.scan = Scan::Idle;
        }
        let name = d.name.clone();
        let never = d.object.is_none();
        if let Some(p) = &mut self.plot {
            p.forget(ds);
        }
        self.times_key.clear();
        self.status = format!("Reading {name} again, with {}…", if select.is_all() { "all its data".to_string() } else { "the data chosen".to_string() });
        self.spawn(ctx, move || {
            let res = kf_io::load_select(&first, &select).map_err(|e| e.to_string());
            if never { Msg::First { ds, res } } else { Msg::Reload { ds, res } }
        });
    }

    pub fn reload(&mut self, ctx: &egui::Context, ds: u64) {
        let Some(d) = self.datasets.iter().find(|d| d.id == ds) else { return };
        let (name, animated) = (d.name.clone(), d.is_animated());
        let found = self.refresh(ctx, ds, true);
        // (A single file says what happens to it itself.)
        let Some(d) = self.datasets.iter().find(|d| d.id == ds) else { return };
        if !animated && !d.is_animated() {
            return;
        }
        let total = d.frames.len();
        self.status = match found {
            None => format!("{name}: not a numbered sequence, nothing to look for"),
            Some(r) if r.changed + r.new_frames + r.gone == 0 => format!("{name}: no new frames ({total} in total)"),
            Some(r) => format!("{name}: {}, {total} in total", r.words()),
        };
    }

    /// Bring everything up to date with the disk: files that were written again are read again, sequences get
    /// their new frames, and new files in the folders that were opened are opened. What has not changed is
    /// left alone, and the view and the selection stay.
    pub fn reload_all(&mut self, ctx: &egui::Context) {
        let mut all = Refreshed::default();
        for id in self.datasets.iter().map(|d| d.id).collect::<Vec<_>>() {
            if let Some(r) = self.refresh(ctx, id, false) {
                all.changed += r.changed;
                all.new_frames += r.new_frames;
                all.gone += r.gone;
            }
        }
        // A folder none of whose data is open any more is forgotten.
        let datasets = &self.datasets;
        self.folders.retain(|f| datasets.iter().any(|d| d.frames.iter().any(|x| x.path.parent() == Some(f.path.as_path()))));
        let mut new = vec![];
        for folder in &mut self.folders {
            for file in files_in(&folder.path) {
                // (A new frame of an open sequence has joined it above.)
                if folder.seen.insert(file.clone()) && !datasets.iter().any(|d| d.frames.iter().any(|f| f.path == file)) {
                    new.push(file);
                }
            }
        }
        let mut opened = 0;
        if !new.is_empty() {
            let first = self.next_id;
            self.open(ctx, new);
            for d in self.datasets.iter_mut().filter(|d| d.id >= first) {
                d.keep_view = true;
                opened += 1;
            }
        }
        let mut words = all.words();
        if opened > 0 {
            words = format!("{words}{}{opened} new dataset(s)", if words.is_empty() { "" } else { ", " });
        }
        self.status = if words.is_empty() { "Reload: nothing has changed".into() } else { format!("Reload: {words}") };
    }

    /// Look at a dataset's files again. A single file is read again if it changed, or in any case with
    /// `force`. `None` if there was nothing to look at (still loading, or a sequence whose files are gone).
    fn refresh(&mut self, ctx: &egui::Context, ds: u64, force: bool) -> Option<Refreshed> {
        let d = self.datasets.iter_mut().find(|d| d.id == ds)?;
        // Still loading: that is as fresh as it gets.
        if d.object.is_none() && d.load_error.is_none() {
            return None;
        }
        let first_path = d.frames.first()?.path.clone();
        let found = kf_io::sequence_of(&first_path).map(|g| g.frames);
        // A single numbered file may have become the start of a sequence.
        let frames = match found {
            Some(f) if d.is_animated() || f.len() > 1 => f,
            _ if d.is_animated() => return None,
            _ => d.frames.clone(),
        };
        let now = stamps_of(&frames);
        let known = |p: &Path| d.frames.iter().any(|f| f.path == p);
        let changed: Vec<usize> = (0..frames.len()).filter(|&i| known(&frames[i].path) && now.get(&frames[i].path) != d.stamps.get(&frames[i].path)).collect();
        let result = Refreshed {
            changed: changed.len(),
            new_frames: frames.iter().filter(|f| !known(&f.path)).count(),
            gone: d.frames.iter().filter(|o| !frames.iter().any(|f| f.path == o.path)).count(),
        };
        let same_files = result.new_frames == 0 && result.gone == 0;
        // The first file says what the dataset is made of: when it changed (or the dataset turns into a
        // sequence, or never loaded) everything is read anew.
        let anew =
            d.object.is_none() || (frames.len() > 1) != d.is_animated() || changed.iter().any(|&i| frames[i].path == first_path) || (!d.is_animated() && force);
        if !anew && same_files && changed.is_empty() {
            return Some(result);
        }
        let keeps_indices = frames.len() >= d.frames.len() && frames.iter().zip(&d.frames).all(|(n, o)| n.path == o.path);
        let first = frames[0].path.clone();
        d.frames = frames;
        d.stamps = now;
        d.tracks_key = None;
        if anew || !keeps_indices {
            // Nothing cached can be trusted, and what is on its way is dropped on arrival.
            d.cache.clear();
            d.failed.clear();
            d.loading.clear();
            d.shown = None;
        } else {
            for i in &changed {
                d.cache.remove(i);
                d.failed.remove(i);
                d.loading.remove(i);
                if d.shown == Some(*i) {
                    d.shown = None;
                }
            }
        }
        // The overall bounds and ranges do not cover what is new.
        if matches!(d.scan, Scan::Done) {
            d.scan = Scan::Idle;
        }
        if !changed.is_empty() {
            // What was worked out from the frames no longer holds.
            (d.streak_run, d.outlier_search) = (None, None);
            if let Some(p) = &mut self.plot {
                p.forget(ds);
            }
        }
        self.times_key.clear();
        if anew {
            // One that never loaded starts over.
            let never = d.object.is_none();
            if never {
                (d.load_error, d.info) = (None, "loading…".into());
            }
            self.status = format!("Reloading {}…", d.name);
            let select = d.select.clone();
            self.spawn(ctx, move || {
                let res = kf_io::load_select(&first, &select).map_err(|e| e.to_string());
                if never { Msg::First { ds, res } } else { Msg::Reload { ds, res } }
            });
        }
        Some(result)
    }

    /// Let a dataset read another file, or the sequence in another folder, instead of its own. How it is shown
    /// and its modifiers stay; everything that was read from the old files is dropped. If the new files cannot be
    /// read, nothing changes.
    pub fn change_source(&mut self, ctx: &egui::Context, ds: u64, path: PathBuf) {
        if !self.datasets.iter().any(|d| d.id == ds) {
            return;
        }
        let folder = path.is_dir().then(|| path.clone());
        let all = kf_io::expand_dirs(vec![path.clone()]);
        let ok: Vec<PathBuf> = all.into_iter().filter(|p| kf_io::is_supported(p)).collect();
        // (A folder with several sequences gives the longest.)
        let group = if folder.is_some() {
            kf_io::group(&ok).into_iter().max_by_key(|g| g.frames.len())
        } else {
            ok.first().and_then(|p| kf_io::find_siblings(p).or_else(|| kf_io::group(std::slice::from_ref(p)).into_iter().next()))
        };
        let Some(group) = group else {
            self.status = format!("Nothing to read in {}", path.display());
            return;
        };
        let first = group.frames[0].path.clone();
        self.status = format!("Reading {}…", group.name);
        // (What was chosen to be read is kept, for names the new files have.)
        let select = self.datasets.iter().find(|d| d.id == ds).map(|d| d.select.clone()).unwrap_or_default();
        self.spawn(ctx, move || Msg::Switch { ds, group, folder, res: kf_io::load_select(&first, &select).map_err(|e| e.to_string()) });
    }

    pub(in crate::session) fn switched(&mut self, device: &wgpu::Device, ds: u64, group: FileGroup, folder: Option<PathBuf>, res: Result<Geometry, String>) {
        let Some(d) = self.datasets.iter_mut().find(|d| d.id == ds) else { return };
        if let Err(e) = &res {
            self.status = format!("Could not read {}, kept {}: {e}", group.name, d.name);
            return;
        }
        // Whatever is still being worked out for the old files is of no use.
        d.cancel.store(true, Ordering::Relaxed);
        if d.name == d.default_name {
            d.name = group.name.clone();
        }
        d.default_name = group.name.clone();
        d.stamps = stamps_of(&group.frames);
        d.frames = group.frames;
        if let Some(folder) = folder {
            let seen = files_in(&folder).into_iter().collect();
            match self.folders.iter_mut().find(|f| f.path == folder) {
                Some(f) => f.seen = seen,
                None => self.folders.push(Folder { path: folder, seen }),
            }
        }
        // (Without a keep_view the camera is fitted to the new data, as it was a different one.)
        self.reloaded(device, ds, res);
        self.times_key.clear();
        self.rebuild_times();
        if let Some(d) = self.datasets.iter().find(|d| d.id == ds) {
            self.status = format!("{} now reads {} ({})", d.name, d.default_name, d.info);
        }
    }

    pub(in crate::session) fn add_dataset(&mut self, ctx: &egui::Context, g: FileGroup) {
        let id = self.force_id.take().unwrap_or_else(|| {
            self.next_id += 1;
            self.next_id - 1
        });
        let first = g.frames[0].path.clone();
        let mut d = Dataset::blank(id, g);
        d.stamps = stamps_of(&d.frames);
        d.select = self.restore_select.clone();
        let select = d.select.clone();
        self.datasets.push(d);
        self.rebuild_times();
        self.spawn(ctx, move || Msg::First { ds: id, res: kf_io::load_select(&first, &select).map_err(|e| e.to_string()) });
    }

    pub fn remove(&mut self, id: u64) {
        if self.probe.as_ref().is_some_and(|p| p.ds == id) {
            self.probe = None;
        }
        if let Some(p) = &mut self.plot {
            p.traces.retain(|t| t.ds != id);
            if p.traces.is_empty() {
                self.plot = None;
            }
        }
        if self.datasets.iter().any(|d| d.id == id) {
            self.status = format!("Removed {}", self.owner_name(ModOwner::Dataset(id)));
        }
        self.reviving.remove(&id);
        // Undo can open it again from its files.
        if let Some(d) = self.datasets.iter().find(|d| d.id == id).filter(|d| !d.frames.is_empty()) {
            self.trash.insert(id, d.frames.iter().map(|f| f.path.clone()).collect());
            self.removed.push(id);
        }
        if let Some(d) = self.datasets.iter().find(|d| d.id == id) {
            d.cancel.store(true, Ordering::Relaxed);
            if let Some(o) = d.object {
                self.renderer.remove(o);
            }
            for o in
                [d.shell.as_ref(), d.cap.as_ref(), d.slice.as_ref(), d.slice_cap.as_ref(), d.slice_points.as_ref(), d.paths.as_ref(), d.streak_lines.as_ref()]
                    .into_iter()
                    .flatten()
                    .chain(d.iso.iter())
                    .filter_map(|c| c.object)
            {
                self.renderer.remove(o);
            }
        }
        self.datasets.retain(|d| d.id != id);
        self.rebuild_times();
    }

    pub(in crate::session) fn spawn(&self, ctx: &egui::Context, job: impl FnOnce() -> Msg + Send + 'static) {
        let (tx, ctx) = (self.tx.clone(), ctx.clone());
        std::thread::spawn(move || {
            let _ = tx.send(job());
            ctx.request_repaint();
        });
    }

    /// The first file of a dataset has been read (or could not be).
    pub(in crate::session) fn first_loaded(&mut self, device: &wgpu::Device, ds: u64, res: Result<Geometry, String>) {
        let Some(d) = self.datasets.iter_mut().find(|d| d.id == ds) else { return };
        match res {
            Ok(geom) => {
                let n = geom.positions().len();
                d.info = match &geom {
                    Geometry::Mesh(m) => format!("{n} vertices, {} triangles", m.indices.len() / 3),
                    Geometry::Points(_) => format!("{n} points"),
                };
                d.bounds_union = geom.bounds();
                d.shown_count = n;
                d.attr_names = geom.attrs().iter().map(|a| a.name.clone()).collect();
                d.note_ranges(geom.attrs());
                if !d.is_animated() {
                    d.static_attrs = geom.attrs().to_vec();
                }
                d.has_extent = has_extent(&geom.bounds());
                d.topology = Some(Arc::new(Topology::of(&geom)));
                if let Geometry::Mesh(m) = &geom {
                    d.volume = m.volume.clone();
                    if let Some(v) = &m.volume {
                        d.info.push_str(&format!(", {} cells", v.cell_count()));
                    }
                }
                let obj = self.renderer.add(device, &geom);
                d.object = Some(obj);
                // Initial color source matches what the renderer chose.
                d.color_by = match self.renderer.object(obj).map(|o| (o.style.color_mode, o.style.axis)) {
                    Some((ColorMode::PerPoint, _)) => ColorBy::FileColors,
                    // A point cloud without colors of its own starts as a plain color.
                    _ => {
                        if let Some(o) = self.renderer.object_mut(obj) {
                            o.style.color_mode = ColorMode::Solid;
                        }
                        ColorBy::Solid
                    }
                };
                d.applied = Some(d.color_by.clone());
                if let Some(i) = d.frames.first().and_then(|f| self.pending_restore.iter().position(|(p, _)| *p == f.path)) {
                    let (_, saved) = self.pending_restore.remove(i);
                    self.reviving.remove(&d.id);
                    apply_saved(&mut self.renderer, d, obj, &saved, &mut self.next_modifier, false);
                    if self.legacy_faces
                        && !self.renderer.object(obj).is_some_and(|o| o.is_points)
                        && !d.modifiers.iter().any(|m| m.kind == ModifierKind::FaceOrientation)
                    {
                        d.modifiers.push(Modifier { id: self.next_modifier, enabled: true, parent: None, kind: ModifierKind::FaceOrientation });
                        self.next_modifier += 1;
                    }
                }
                if d.is_animated() {
                    let first = d.frames.first().map(|f| f.path.clone()).unwrap_or_default();
                    d.cache.insert(0, Cached { data: kf_io::frame_of(&first, geom), last_used: self.tick, calcs_done: 0 });
                    d.shown = Some(0);
                }
                if !d.keep_view {
                    self.need_fit = true;
                }
                self.status = format!("Loaded {} ({})", d.name, d.info);
            }
            Err(e) => {
                self.pending_restore.retain(|(p, _)| d.frames.first().is_none_or(|f| f.path != *p));
                self.reviving.remove(&d.id);
                self.status = format!("Failed to load {}: {e}", d.name);
                d.info = "failed".into();
                d.load_error = Some(e);
            }
        }
    }

    /// A single file has been read again: its data takes the place of the old, which is shown the same way
    /// and keeps its modifiers. The view stays where it is. A file that cannot be read changes nothing.
    pub(in crate::session) fn reloaded(&mut self, device: &wgpu::Device, ds: u64, res: Result<Geometry, String>) {
        let Some(at) = self.datasets.iter().position(|d| d.id == ds) else { return };
        let geom = match res {
            Ok(g) => g,
            Err(e) => {
                // (A choice of what to read that failed is given up.)
                let d = &mut self.datasets[at];
                if let Some(before) = d.select_before.take() {
                    d.select = before;
                    d.part_draft = None;
                    d.select_draft = None;
                }
                self.status = format!("Could not reload {}, kept what was loaded: {e}", self.datasets[at].name);
                // Try again next time, also if the file does not change any more.
                self.datasets[at].stamps.clear();
                return;
            }
        };
        let saved = self.saved_dataset(&self.datasets[at], false);
        if let Some(p) = &mut self.plot {
            p.forget(ds);
        }
        // What was picked is a place in the old file.
        if self.probe.as_ref().is_some_and(|p| p.ds == ds) {
            self.probe = None;
        }
        let old = &self.datasets[at];
        for o in [
            old.shell.as_ref(),
            old.cap.as_ref(),
            old.slice.as_ref(),
            old.slice_cap.as_ref(),
            old.slice_points.as_ref(),
            old.paths.as_ref(),
            old.streak_lines.as_ref(),
        ]
        .into_iter()
        .flatten()
        .chain(old.iso.iter())
        .filter_map(|c| c.object)
        .chain(old.object)
        {
            self.renderer.remove(o);
        }
        let mut fresh = Dataset::blank(ds, FileGroup { name: old.default_name.clone(), frames: old.frames.clone() });
        (fresh.name, fresh.group) = (old.name.clone(), old.group);
        (fresh.stamps, fresh.keep_view) = (old.stamps.clone(), old.keep_view);
        (fresh.select, fresh.available) = (old.select.clone(), old.available.clone());
        self.datasets[at] = fresh;
        let fit = self.need_fit;
        self.first_loaded(device, ds, Ok(geom));
        self.need_fit = fit;
        let d = &mut self.datasets[at];
        if let Some(obj) = d.object {
            apply_saved(&mut self.renderer, d, obj, &saved, &mut self.next_modifier, true);
        }
        self.status = format!("Reloaded {} ({})", d.name, d.info);
    }
}
