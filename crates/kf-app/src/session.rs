//! Datasets, background loading, frame cache and the global timeline.
use crate::displace;
use crate::outliers;
use crate::persist::{SavedColor, SavedDataset, SavedGroup, SavedKind, SavedModifier, SavedSession, SavedStyle};
use crate::plot;
use crate::probe;
use crate::streaks;
use eframe::egui;
use eframe::wgpu;
use glam::{Mat4, Quat, Vec3, Vec4};
use kf_core::{Attribute, Bounds, FrameData, Geometry, Topology, Volume};
use kf_io::{FrameFile, Group as FileGroup};
use kf_render::{Axis, ColorMode, Colormap, Renderer};
use std::borrow::Cow;
use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};

mod appearance;
mod clipboard;
mod editing;
mod files;
mod frames;
mod groups;
mod line;
mod plotting;
mod probing;
mod saved;
mod steps;
mod sync;
pub use appearance::*;
pub use clipboard::*;
pub use editing::preferred_attribute_order;
pub use files::*;
pub use frames::*;
pub use groups::*;
pub use plotting::*;
pub use probing::*;
pub use saved::*;
pub use sync::*;

mod dataset;
mod modifiers;
pub use dataset::*;
pub use modifiers::*;

enum Msg {
    First {
        ds: u64,
        res: Result<Geometry, String>,
    },
    /// A single file read again.
    Reload {
        ds: u64,
        res: Result<Geometry, String>,
    },
    /// The first file of another source for a dataset, read; its files take the place of the old ones if it could be.
    Switch {
        ds: u64,
        group: FileGroup,
        folder: Option<PathBuf>,
        res: Result<Geometry, String>,
    },
    /// A loaded frame, with how long reading it took and how big its file is.
    Frame {
        ds: u64,
        idx: usize,
        res: Result<FrameData, String>,
        secs: f32,
        bytes: u64,
    },
    ScanBounds {
        ds: u64,
        res: ScanResult,
    },
    /// The names of the attributes the files of a dataset have.
    Attributes {
        ds: u64,
        res: Result<Vec<String>, String>,
    },
    ScanDone {
        ds: u64,
    },
    /// The positions of the tracked particles in one frame (`None`: the frame cannot be used).
    Track {
        ds: u64,
        idx: usize,
        key: TrackKey,
        res: Option<TrackFrame>,
    },
    /// The streaks brought to the frame `target` by the job holding `cancel`.
    Streaks {
        ds: u64,
        state: streaks::State,
        target: usize,
        cancel: Arc<AtomicBool>,
    },
    /// How far the search holding `cancel` has come; `end` once it is over: the first frame with outliers
    /// and how many it has, if there is one, and how many frames could not be read.
    OutlierSearch {
        ds: u64,
        done: usize,
        end: Option<(Option<(usize, usize)>, usize)>,
        cancel: Arc<AtomicBool>,
    },
    /// Frames read for the curves of the series holding `cancel`: by their place in the sequence, `None` if unreadable.
    Plot {
        rows: Vec<(usize, Option<plot::Row>)>,
        cancel: Arc<AtomicBool>,
    },
}

pub struct Session {
    pub renderer: Renderer,
    pub rulers: Vec<Ruler>,
    /// The group that is selected in the list (then no dataset, modifier or ruler is).
    pub selected_group: Option<u64>,
    /// The grids that meshes clipping by their inside are sampled on: what each holds (the mesh's dataset and a
    /// key of how it looked) and where it lies in the world.
    clip_grids: [Option<ClipGrid>; kf_render::CLIP_VOLUME_SLOTS],
    /// What is in each of those grids, to tell which particles a mesh clip hides.
    clip_grid_data: [Arc<Vec<u8>>; kf_render::CLIP_VOLUME_SLOTS],
    /// The particle being looked at.
    pub probe: Option<Probe>,
    pub copied_display: Option<CopiedDisplay>,
    pub copied_modifier: Option<CopiedModifier>,
    /// The curves over time, while they are open.
    pub plot: Option<Plot>,
    /// Which sequences the timeline was built from, and whether each was shown: it is built again when this changes.
    times_key: Vec<(u64, bool)>,
    next_ruler: u64,
    /// The positions of what the ruler end that is dragged with Ctrl can snap to, by dataset (and the frame they are
    /// of); kept only while it is dragged.
    snap_cache: HashMap<u64, (Option<usize>, Vec<Vec3>)>,
    pub datasets: Vec<Dataset>,
    /// The folders that were opened.
    pub folders: Vec<Folder>,
    pub groups: Vec<Group>,
    pub timeline: Timeline,
    pub status: String,
    /// How fast the frames of sequences come in, for the statistics in the viewport.
    pub load_stats: LoadStats,
    /// How long showing the frame and keeping everything the modifiers make in step with it takes, in milliseconds
    /// (averaged over the last frames), for the statistics in the viewport.
    pub sync_ms: f32,
    /// The process is using too much memory: nothing new is loaded and cached frames are dropped.
    pub memory_pressure: bool,
    /// Set when a dataset has just appeared; the app should re-fit the camera.
    pub need_fit: bool,
    tx: Sender<Msg>,
    rx: Receiver<Msg>,
    next_id: u64,
    next_group: u64,
    next_modifier: u64,
    tick: u64,
    /// Saved datasets waiting for their data to load, by the first file: their look is applied then.
    pending_restore: Vec<(PathBuf, SavedDataset)>,
    /// Colormap files of a restored session, loaded on the next update (that has the GPU queue).
    pending_colormaps: Vec<String>,
    /// The plots over a line of a restored session, for the app to put into tiles.
    pub restored_line_plots: Vec<(u32, crate::line_plot::LinePlot)>,
    /// Built-in colormaps the user deleted from the menu.
    pub hidden_colormaps: Vec<String>,
    /// A restored session from before face orientation was a modifier had it switched on for everything.
    legacy_faces: bool,
    /// The files of the datasets that were removed, so that undo can open them again.
    trash: HashMap<u64, Vec<PathBuf>>,
    /// The datasets removed since the history last looked (they are steps of it, not the end of it).
    pub(crate) removed: Vec<u64>,
    /// The datasets that undo has opened again and that are still loading, with how they are to look.
    reviving: HashMap<u64, SavedDataset>,
    /// The id the next dataset that is opened gets (a dataset that undo brings back keeps its own).
    force_id: Option<u64>,
    /// What the datasets that are opened now read of their files (a restored one reads what it did).
    restore_select: kf_io::Select,
    /// The context of the window, to start loading from where there is none at hand (taken at each update).
    ctx: Option<egui::Context>,
}

impl Session {
    pub fn new(device: &wgpu::Device, queue: &wgpu::Queue) -> Self {
        let (tx, rx) = channel();
        Self {
            renderer: Renderer::new(device, queue),
            rulers: vec![],
            selected_group: None,
            clip_grids: Default::default(),
            clip_grid_data: Default::default(),
            probe: None,
            copied_display: None,
            copied_modifier: None,
            plot: None,
            times_key: vec![],
            next_ruler: 1,
            snap_cache: HashMap::new(),
            datasets: vec![],
            folders: vec![],
            groups: vec![],
            timeline: Timeline::new(),
            memory_pressure: false,
            status: "Open or drop .stl / .ply / .obj / .vtk / .vtu / .vtp / .vti / .vts / .vtr / .pvtu / .pvd / .msh / .su2 / .csv / .dat / .case / .foam files, an OpenFOAM case, or a folder of numbered files".into(),
            load_stats: LoadStats::default(),
            sync_ms: 0.0,
            need_fit: false,
            tx,
            rx,
            next_id: 1,
            next_group: 1,
            next_modifier: 1,
            pending_restore: vec![],
            restore_select: kf_io::Select::all(),
            pending_colormaps: vec![],
            restored_line_plots: vec![],
            hidden_colormaps: vec![],
            legacy_faces: false,
            trash: HashMap::new(),
            removed: vec![],
            reviving: HashMap::new(),
            force_id: None,
            ctx: None,
            tick: 0,
        }
    }

    pub fn update(&mut self, ctx: &egui::Context, device: &wgpu::Device, queue: &wgpu::Queue, dt: f32) {
        self.tick += 1;
        self.ctx = Some(ctx.clone());
        for src in std::mem::take(&mut self.pending_colormaps) {
            if let Err(e) = self.load_colormap(queue, Path::new(&src)) {
                self.status = format!("Colormap {src}: {e}");
            }
        }
        self.drain_messages(device);
        self.sync_calcs();
        self.run_calcs(device, queue);
        if self.timeline_sources() != self.times_key {
            self.rebuild_times();
        }
        self.advance_time(dt);
        let started = std::time::Instant::now();
        self.show_frames(ctx, device, queue);
        let ms = started.elapsed().as_secs_f32() * 1000.0;
        self.sync_ms = if self.sync_ms == 0.0 { ms } else { self.sync_ms * 0.9 + ms * 0.1 };
        self.sync_mesh_clips(device, queue);
        // (After these, which settle what the modifiers do to the frame shown.)
        self.sync_plot();
        self.fill_plot();
        self.advance_plot(ctx);
        if self.memory_pressure {
            // Hold everything back: no new loads, and let go of every frame that is not on screen.
            if self.timeline.playing {
                self.timeline.playing = false;
            }
            self.evict_all_but_shown();
        } else {
            self.prefetch(ctx);
            self.evict();
        }
        if self.timeline.playing {
            ctx.request_repaint();
        }
    }

    fn drain_messages(&mut self, device: &wgpu::Device) {
        while let Ok(msg) = self.rx.try_recv() {
            match msg {
                Msg::Plot { rows, cancel } => {
                    let Some(plot) = &mut self.plot else { continue };
                    let Some(series) = plot.traces.iter_mut().filter_map(|t| t.series.as_mut()).find(|s| Arc::ptr_eq(&s.cancel, &cancel)) else { continue };
                    let Some((mut done, total)) = series.reading else { continue };
                    for (i, row) in rows {
                        done += 1;
                        let Some(slot) = series.rows.get_mut(i) else { continue };
                        // (A frame that has been shown meanwhile has its values already.)
                        if row.is_none() {
                            series.unreadable += 1;
                        }
                        if row.is_some() {
                            *slot = row;
                        }
                    }
                    series.reading = (done < total).then_some((done, total));
                }
                Msg::OutlierSearch { ds, done, end, cancel } => {
                    let Some(d) = self.datasets.iter_mut().find(|d| d.id == ds) else { continue };
                    let Some(search) = d.outlier_search.as_mut().filter(|s| Arc::ptr_eq(&s.cancel, &cancel)) else { continue };
                    search.done = done;
                    let Some((first, unreadable)) = end else { continue };
                    let mut text = match first {
                        Some((idx, count)) => match d.frames.get(idx) {
                            Some(f) => {
                                self.timeline.cur = self.timeline.nearest(f.number);
                                self.timeline.playing = false;
                                self.timeline.acc_reset();
                                format!("First in frame {}: {count} point(s)", f.number)
                            }
                            None => "The files changed while searching".into(),
                        },
                        None => format!("No outliers in any of the {done} frames"),
                    };
                    if unreadable > 0 {
                        text.push_str(&format!(" ({unreadable} frame(s) could not be read)"));
                    }
                    search.ended = Some(text.clone());
                    self.status = text;
                }
                Msg::First { ds, res } => self.first_loaded(device, ds, res),
                Msg::Reload { ds, res } => self.reloaded(device, ds, res),
                Msg::Switch { ds, group, folder, res } => self.switched(device, ds, group, folder, res),
                Msg::Frame { ds, idx, res, secs, bytes } => {
                    let Some(d) = self.datasets.iter_mut().find(|d| d.id == ds) else { continue };
                    // A frame that was asked for before a reload changed the numbering is of no use.
                    if !d.loading.remove(&idx) {
                        continue;
                    }
                    if res.is_ok() {
                        self.load_stats.loaded(secs, bytes);
                    }
                    match res {
                        Ok(mut data) => {
                            // A frame whose mesh is the same as one already held shares it instead of keeping a copy.
                            if let Some(mesh) = data.mesh.as_mut() {
                                let other = d.cache.values().find_map(|c| c.data.mesh.clone());
                                if let Some(other) = other {
                                    Arc::make_mut(mesh).share_with(&other);
                                }
                            }
                            d.bounds_union = d.bounds_union.union(&data.bounds);
                            d.note_ranges(&data.attrs);
                            d.cache.insert(idx, Cached { data, last_used: self.tick, calcs_done: 0 });
                        }
                        Err(e) => {
                            self.status = format!("{}: frame {} skipped: {e}", d.name, d.frames[idx].number);
                            d.failed.insert(idx, e);
                        }
                    }
                }
                Msg::ScanBounds { ds, res } => {
                    let Some(d) = self.datasets.iter_mut().find(|d| d.id == ds) else { continue };
                    if let Ok((b, ranges)) = res {
                        d.bounds_union = d.bounds_union.union(&b);
                        for (name, r) in ranges {
                            d.union_range(&name, r);
                        }
                    }
                    if let Scan::Running { done } = &mut d.scan {
                        *done += 1;
                    }
                }
                Msg::Streaks { ds, state, target, cancel } => {
                    let Some(run) = self.datasets.iter_mut().find(|d| d.id == ds).and_then(|d| d.streak_run.as_mut()) else { continue };
                    // A job of settings that are gone has nothing to say.
                    if !Arc::ptr_eq(&run.cancel, &cancel) {
                        continue;
                    }
                    run.building = false;
                    run.gave_up = (state.last != Some(target)).then_some(target);
                    run.state = state;
                    self.status = "Streaklines ready".into();
                }
                Msg::Track { ds, idx, key, res } => {
                    let Some(d) = self.datasets.iter_mut().find(|d| d.id == ds) else { continue };
                    d.track_loading.remove(&idx);
                    if d.tracks_key.as_ref() != Some(&key) {
                        continue;
                    }
                    match res {
                        Some(v) => {
                            d.tracks.insert(idx, v);
                        }
                        None => {
                            d.track_failed.insert(idx);
                        }
                    }
                }
                Msg::Attributes { ds, res } => {
                    if let Some(d) = self.datasets.iter_mut().find(|d| d.id == ds) {
                        d.listing = false;
                        match res {
                            Ok(names) => d.available = Some(names),
                            Err(e) => self.status = format!("Could not list the data of {}: {e}", d.name),
                        }
                    }
                }
                Msg::ScanDone { ds } => {
                    if let Some(d) = self.datasets.iter_mut().find(|d| d.id == ds) {
                        d.scan = Scan::Done;
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests;
