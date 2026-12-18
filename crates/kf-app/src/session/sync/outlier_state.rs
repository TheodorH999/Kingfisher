//! What an outliers modifier finds.
use super::*;

pub(in crate::session) fn outlier_settings(active: &[Modifier]) -> Option<&Outliers> {
    active.iter().find_map(|m| match &m.kind {
        ModifierKind::Outliers(o) => Some(o),
        _ => None,
    })
}

/// What was found in the frame shown, and what that was found with: rules, frame and number of attributes.
pub(in crate::session) struct OutlierState {
    pub(in crate::session) rules: outliers::Rules,
    pub(in crate::session) frame: Option<usize>,
    pub(in crate::session) attributes: usize,
    pub(in crate::session) report: Arc<outliers::Report>,
    /// A static cloud's positions, copied back from the GPU once.
    pub(in crate::session) positions: Option<Arc<Vec<Vec3>>>,
}

/// A search through the frames of a sequence for the first one with outliers.
pub(in crate::session) struct OutlierSearch {
    pub(in crate::session) rules: outliers::Rules,
    /// Frames looked at so far.
    pub(in crate::session) done: usize,
    /// How it ended, once it has.
    pub(in crate::session) ended: Option<String>,
    pub(in crate::session) cancel: Arc<AtomicBool>,
}

impl Drop for OutlierSearch {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}

/// What the panel and the view show about a dataset's outliers.
pub struct OutlierInfo {
    pub dataset: u64,
    pub name: String,
    pub report: Arc<outliers::Report>,
    pub model: Mat4,
    pub shown: bool,
    pub animated: bool,
    /// (frames looked at, frames) while a search runs.
    pub searching: Option<(usize, usize)>,
    /// What the last search with these settings came to.
    pub searched: Option<String>,
}

/// Keep what a dataset's outliers modifier found in step with the frame shown.
pub(in crate::session) fn sync_outliers(renderer: &Renderer, device: &wgpu::Device, queue: &wgpu::Queue, d: &mut Dataset, active: &[Modifier]) {
    let settings = outlier_settings(active).filter(|_| d.is_points());
    let (Some(settings), Some(obj)) = (settings, d.object) else {
        d.outliers = None;
        d.outlier_search = None;
        return;
    };
    let rules = settings.rules(&d.model);
    // A search with other rules is of no use any more.
    if d.outlier_search.as_ref().is_some_and(|s| s.rules != rules) {
        d.outlier_search = None;
    }
    let attributes = d.attr_names.len();
    if d.outliers.as_ref().is_some_and(|s| s.rules == rules && s.frame == d.shown && s.attributes == attributes) {
        return;
    }
    let (report, positions) = if d.is_animated() {
        let Some(c) = d.shown.and_then(|s| d.cache.get(&s)) else { return };
        (outliers::check(d.frame_positions().unwrap_or(&c.data.positions), &c.data.attrs, &rules), None)
    } else {
        let Some(p) = d.outliers.as_ref().and_then(|s| s.positions.clone()).or_else(|| renderer.read_positions(device, queue, obj).map(Arc::new)) else {
            return;
        };
        (outliers::check(&p, &d.static_attrs, &rules), Some(p))
    };
    d.outliers = Some(OutlierState { rules, frame: d.shown, attributes, report: Arc::new(report), positions });
}

impl Session {
    /// What the outliers modifiers acting on datasets found, for those of `owner`'s data (`None`: all).
    pub fn outlier_info(&self, owner: Option<ModOwner>) -> Vec<OutlierInfo> {
        let groups: Vec<u64> = match owner {
            Some(ModOwner::Group(g)) => self.group_descendants(g).into_iter().chain([g]).collect(),
            _ => vec![],
        };
        self.datasets
            .iter()
            .filter(|d| match owner {
                None => true,
                Some(ModOwner::Dataset(ds)) => d.id == ds,
                Some(ModOwner::Group(_)) => d.group.is_some_and(|g| groups.contains(&g)),
            })
            .filter_map(|d| {
                let state = d.outliers.as_ref()?;
                let search = d.outlier_search.as_ref();
                Some(OutlierInfo {
                    dataset: d.id,
                    name: self.owner_name(ModOwner::Dataset(d.id)),
                    report: state.report.clone(),
                    model: d.model,
                    shown: d.object.and_then(|o| self.renderer.object(o)).is_some_and(|o| o.wanted()),
                    animated: d.is_animated(),
                    searching: search.filter(|s| s.ended.is_none()).map(|s| (s.done, d.frames.len())),
                    searched: search.and_then(|s| s.ended.clone()),
                })
            })
            .collect()
    }

    /// Read through the frames of a sequence from the start until one has outliers, and go there.
    pub fn find_first_outlier(&mut self, ctx: &egui::Context, ds: u64) {
        if self.memory_pressure {
            return;
        }
        let Some(d) = self.datasets.iter_mut().find(|d| d.id == ds && d.is_animated()) else { return };
        let (Some(rules), Some(topology)) = (d.outliers.as_ref().map(|s| s.rules.clone()), d.topology.clone()) else { return };
        let select = d.select.clone();
        let cancel = Arc::new(AtomicBool::new(false));
        d.outlier_search = Some(OutlierSearch { rules: rules.clone(), done: 0, ended: None, cancel: cancel.clone() });
        let paths: Vec<PathBuf> = d.frames.iter().map(|f| f.path.clone()).collect();
        let (tx, ctx) = (self.tx.clone(), ctx.clone());
        std::thread::spawn(move || {
            let (mut done, mut unreadable, mut first) = (0, 0, None);
            for (b, batch) in paths.chunks(STREAK_READERS).enumerate() {
                if cancel.load(Ordering::Relaxed) {
                    return;
                }
                // A few frames side by side; they are judged in order.
                let found: Vec<Option<usize>> = std::thread::scope(|scope| {
                    let readers: Vec<_> = batch
                        .iter()
                        .map(|path| {
                            let (topology, rules, select) = (&topology, &rules, &select);
                            scope.spawn(move || {
                                kf_io::load_frame_select(path, topology, select).ok().map(|f| outliers::check(&f.positions, &f.attrs, rules).total)
                            })
                        })
                        .collect();
                    readers.into_iter().map(|r| r.join().ok().flatten()).collect()
                });
                for (i, count) in found.into_iter().enumerate() {
                    done += 1;
                    match count {
                        Some(0) => {}
                        Some(n) => {
                            first = Some((b * STREAK_READERS + i, n));
                            break;
                        }
                        None => unreadable += 1,
                    }
                }
                if first.is_some() {
                    break;
                }
                let _ = tx.send(Msg::OutlierSearch { ds, done, end: None, cancel: cancel.clone() });
                ctx.request_repaint();
            }
            let _ = tx.send(Msg::OutlierSearch { ds, done, end: Some((first, unreadable)), cancel });
            ctx.request_repaint();
        });
    }

    pub fn stop_outlier_search(&mut self, ds: u64) {
        if let Some(d) = self.datasets.iter_mut().find(|d| d.id == ds) {
            d.outlier_search = None;
        }
    }
}
