//! The curves over time: what they are of and reading the frames for them.
use super::*;

/// The curves over time that are open: of which datasets, about what, and what has been read for them.
pub struct Plot {
    /// What is plotted: the whole of a dataset or one particle of it, in any mix. Never empty.
    pub traces: Vec<Trace>,
    /// The attribute (or coordinate) drawn, the same for all the datasets (one that has none gets no curve).
    pub column: String,
    /// Which curves of the whole datasets are drawn, by [`plot::MIN`], [`plot::MEAN`], [`plot::MAX`] and [`plot::SUM`].
    pub parts: [bool; 4],
    /// Whether a pair of quantiles is drawn too: `quantile` percent of the points lie below the lower one, and as
    /// many above the upper one.
    pub quantiles: bool,
    pub quantile: u32,
    /// "Calculate all" was asked for: the traces are read one after the other.
    pub calculating: bool,
}

/// One dataset in the plot, as a whole or as the probed particle.
pub struct Trace {
    pub ds: u64,
    /// The curve is of the probed particle rather than of the whole dataset.
    pub particle: bool,
    /// Tells the traces apart by color: the lowest number no other trace has.
    pub slot: usize,
    pub series: Option<Series>,
}

impl Plot {
    /// Let go of what was read of a dataset (its files changed).
    pub fn forget(&mut self, ds: u64) {
        for t in self.traces.iter_mut().filter(|t| t.ds == ds) {
            t.series = None;
        }
    }
}

/// What is known of the frames of a sequence for one subject: every column at once, so that choosing another
/// attribute needs no reading. Each frame is added when it is shown; all the others only when asked for.
pub struct Series {
    pub subject: plot::Subject,
    pub columns: Arc<Vec<String>>,
    /// The frame numbers.
    pub numbers: Vec<i64>,
    pub rows: Vec<Option<plot::Row>>,
    /// The pair of quantiles asked for (of the whole dataset only).
    pub quantile: Option<u32>,
    /// What the modifiers did to the data when it was measured.
    pub(in crate::session) cut: plot::Cut,
    /// While all the other frames are being read: how many of those are done, and how many there are.
    pub reading: Option<(usize, usize)>,
    /// Frames that were asked for and could not be read.
    pub unreadable: usize,
    /// The calculators applied to the frames read, as (id, name, expression).
    pub(in crate::session) calcs: Vec<(u64, String, String)>,
    pub(in crate::session) cancel: Arc<AtomicBool>,
}

impl Series {
    /// Whether frame `i` has all that is asked for. (One measured for other quantiles still has the rest.)
    pub fn complete(&self, i: usize) -> bool {
        self.rows.get(i).and_then(|r| r.as_ref()).is_some_and(|r| self.quantile.is_none() || r.quantile == self.quantile)
    }

    /// How many frames are complete.
    pub fn known(&self) -> usize {
        (0..self.rows.len()).filter(|&i| self.complete(i)).count()
    }

    /// Part `part` of column `column` in every frame; NaN where it is not known.
    pub fn line(&self, column: usize, part: usize) -> Vec<f32> {
        self.rows
            .iter()
            .map(|r| r.as_ref().filter(|r| part < plot::LOW || r.quantile == self.quantile).and_then(|r| r.cells.get(column)).map_or(f32::NAN, |c| c[part]))
            .collect()
    }

    pub(in crate::session) fn halt(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
        self.cancel = Arc::new(AtomicBool::new(false));
        self.reading = None;
    }
}

impl Drop for Series {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}

impl Session {
    /// Add the curves over time of a sequence to the plot, and open it if it is not: of the probed particle, or of
    /// the whole dataset.
    pub fn open_plot(&mut self, ds: u64, particle: bool) {
        let Some(d) = self.datasets.iter().find(|d| d.id == ds && d.is_animated()) else { return };
        // The attribute it is colored by is what one is most likely after.
        let column = match &d.color_by {
            ColorBy::Attribute(n) => n.clone(),
            ColorBy::Coordinate(a) => COORDINATES[*a as usize].to_string(),
            _ => d.attr_names.iter().find(|n| *n != "id").cloned().unwrap_or_else(|| "x".into()),
        };
        let plot = self.plot.get_or_insert_with(|| Plot {
            traces: vec![],
            column,
            parts: [true, true, true, false],
            quantiles: false,
            quantile: 25,
            calculating: false,
        });
        if !plot.traces.iter().any(|t| t.ds == ds && t.particle == particle) {
            let slot = (0..).find(|s| !plot.traces.iter().any(|t| t.slot == *s)).unwrap_or(0);
            plot.traces.push(Trace { ds, particle, slot, series: None });
        }
    }

    /// What the modifiers of `d` do to its points, as they act on the frame shown.
    pub(in crate::session) fn plot_cut(&self, d: &Dataset) -> plot::Cut {
        let Some(o) = d.object.and_then(|o| self.renderer.object(o)) else { return plot::Cut::default() };
        let mesh = o.clip_volume.and_then(|v| {
            let source = self.clip_grids[v.slot]?.source;
            let model = self.datasets.iter().find(|x| x.id == source)?.model;
            Some(((source, model.to_cols_array().map(f32::to_bits), v.keep_inside), (v.from_world, self.clip_grid_data[v.slot].clone())))
        });
        plot::Cut {
            displace: d.displaced.as_ref().map(|x| x.key.0.clone()).unwrap_or_default(),
            model: d.model,
            planes: o.clip_planes.clone(),
            threshold: o.active_filter.clone().zip(o.threshold).map(|(n, [lo, hi])| (n, lo, hi, o.threshold_invert)),
            mesh: mesh.as_ref().map(|m| m.0),
            grid: mesh.map(|m| m.1),
        }
    }

    /// Keep the series of the curves in line with what they are about: they follow the probed particle, the
    /// attributes, calculators and other modifiers, and the frames of the sequences.
    pub(in crate::session) fn sync_plot(&mut self) {
        let cuts: Vec<(u64, plot::Cut)> = self
            .plot
            .iter()
            .flat_map(|p| p.traces.iter().filter(|t| !t.particle))
            .filter_map(|t| self.datasets.iter().find(|d| d.id == t.ds).map(|d| (d.id, self.plot_cut(d))))
            .collect();
        let Some(plot) = &mut self.plot else { return };
        plot.traces.retain(|t| self.datasets.iter().any(|d| d.id == t.ds && d.is_animated()));
        if plot.traces.is_empty() {
            self.plot = None;
            return;
        }
        // The attribute is one for all: it has to be one of some dataset.
        let mut all: Vec<String> = vec![];
        for d in plot.traces.iter().filter_map(|t| self.datasets.iter().find(|d| d.id == t.ds)) {
            for c in plot_columns(d) {
                if !all.contains(&c) {
                    all.push(c);
                }
            }
        }
        if !all.contains(&plot.column) {
            plot.column = all.first().cloned().unwrap_or_default();
        }
        let (parts_quantile, whole_quantile) = (plot.quantile.clamp(1, 50), plot.quantiles);
        for t in &mut plot.traces {
            let Some(d) = self.datasets.iter().find(|d| d.id == t.ds) else { continue };
            if d.object.is_none() {
                continue;
            }
            let columns = plot_columns(d);
            let subject = if t.particle {
                // Without a probe in this dataset the curve of the particle looked at before stays.
                let probed = self.probe.as_ref().filter(|p| p.ds == t.ds && p.cell.is_none());
                match probed.map(|p| plot::Subject::Particle(p.index, p.id)).or(t.series.as_ref().map(|s| s.subject)) {
                    Some(s) => s,
                    None => continue,
                }
            } else {
                plot::Subject::All
            };
            let calcs: Vec<(u64, String, String)> = d.calcs.iter().map(|c| (c.id, c.name.clone(), c.expr.clone())).collect();
            let numbers: Vec<i64> = d.frames.iter().map(|f| f.number).collect();
            // A particle is looked at as it is in the files.
            let cut = cuts.iter().find(|c| c.0 == t.ds).map(|c| c.1.clone()).unwrap_or_default();
            let (cut, quantile) = if t.particle { (plot::Cut::default(), None) } else { (cut, whole_quantile.then_some(parts_quantile)) };
            if let Some(s) = t
                .series
                .as_mut()
                .filter(|s| s.subject.same(&subject) && *s.columns == columns && s.calcs == calcs && s.cut == cut && numbers.starts_with(&s.numbers))
            {
                s.cut = cut;
                // Other quantiles: what else is known stays, and frames are measured again as they are shown or asked for.
                if s.quantile != quantile {
                    s.halt();
                    s.quantile = quantile;
                }
                // Frames that came later (a reload) are added at the end; what is known stays.
                if s.numbers.len() < numbers.len() {
                    s.rows.resize(numbers.len(), None);
                    s.numbers = numbers;
                }
                continue;
            }
            t.series = Some(Series {
                subject,
                columns: Arc::new(columns),
                rows: vec![None; numbers.len()],
                quantile,
                cut,
                numbers,
                reading: None,
                unreadable: 0,
                calcs,
                cancel: Arc::new(AtomicBool::new(false)),
            });
        }
    }

    /// Add the frame now shown to the curves, from the data on hand.
    pub(in crate::session) fn fill_plot(&mut self) {
        let Some(plot) = &mut self.plot else { return };
        for t in &mut plot.traces {
            let Some(d) = self.datasets.iter().find(|d| d.id == t.ds) else { continue };
            let (Some(series), Some(i)) = (&mut t.series, d.shown) else { continue };
            let Some(frame) = d.cache.get(&i).filter(|c| c.calcs_done >= d.calcs.len()) else { continue };
            if i < series.rows.len() && !series.complete(i) {
                series.rows[i] = Some(plot::row(&series.columns, series.subject, &frame.data.positions, &frame.data.attrs, &series.cut, series.quantile));
            }
        }
    }

    /// Read every frame the curves do not have yet: of one dataset after the other, so that not all are read at once.
    pub fn calculate_plot(&mut self, ctx: &egui::Context) {
        if let Some(plot) = &mut self.plot {
            plot.calculating = true;
        }
        self.advance_plot(ctx);
    }

    /// While "calculate all" is going: start reading the next dataset when none is being read.
    pub(in crate::session) fn advance_plot(&mut self, ctx: &egui::Context) {
        if self.memory_pressure {
            return;
        }
        let Some(plot) = &mut self.plot else { return };
        if !plot.calculating || plot.traces.iter().any(|t| t.series.as_ref().is_some_and(|s| s.reading.is_some())) {
            return;
        }
        for t in &mut plot.traces {
            let Some(d) = self.datasets.iter().find(|d| d.id == t.ds) else { continue };
            let Some(topology) = d.topology.clone() else { continue };
            let select = d.select.clone();
            // (One with frames that cannot be read would be tried again and again.)
            let Some(series) = t.series.as_mut().filter(|s| s.unreadable == 0) else { continue };
            let wanted: Vec<(usize, PathBuf)> =
                d.frames.iter().enumerate().filter(|(i, _)| *i < series.rows.len() && !series.complete(*i)).map(|(i, f)| (i, f.path.clone())).collect();
            if wanted.is_empty() {
                continue;
            }
            series.cancel = Arc::new(AtomicBool::new(false));
            series.reading = Some((0, wanted.len()));
            series.unreadable = 0;
            let (subject, columns, calcs, cancel) = (series.subject, series.columns.clone(), series.calcs.clone(), series.cancel.clone());
            let (cut, quantile) = (series.cut.clone(), series.quantile);
            let (tx, ctx) = (self.tx.clone(), ctx.clone());
            std::thread::spawn(move || {
                for batch in wanted.chunks(STREAK_READERS) {
                    if cancel.load(Ordering::Relaxed) {
                        return;
                    }
                    let rows = std::thread::scope(|scope| {
                        let readers: Vec<_> = batch
                            .iter()
                            .map(|(i, path)| {
                                let (topology, columns, calcs, cut, select) = (&topology, &columns, &calcs, &cut, &select);
                                (
                                    *i,
                                    scope.spawn(move || {
                                        let mut f = kf_io::load_frame_select(path, topology, select).ok()?;
                                        for (id, name, expr) in calcs {
                                            let mut c = Calc { id: *id, name: name.clone(), expr: expr.clone(), error: None, produced: false, compare: None };
                                            if let Some(a) = compute_calc(&mut c, &f.attrs, Some(&f.positions)) {
                                                f.attrs.push(a);
                                            }
                                        }
                                        Some(plot::row(columns, subject, &f.positions, &f.attrs, cut, quantile))
                                    }),
                                )
                            })
                            .collect();
                        readers.into_iter().map(|(i, r)| (i, r.join().ok().flatten())).collect()
                    });
                    if tx.send(Msg::Plot { rows, cancel: cancel.clone() }).is_err() {
                        return;
                    }
                    ctx.request_repaint();
                }
            });
            return;
        }
        // Nothing is left to read.
        plot.calculating = false;
    }

    /// Stop reading frames for the curves; what has been read stays.
    pub fn stop_plot(&mut self) {
        let Some(plot) = &mut self.plot else { return };
        plot.calculating = false;
        for series in plot.traces.iter_mut().filter_map(|t| t.series.as_mut()) {
            series.halt();
        }
    }
}

/// What can be plotted of a dataset: its attributes and the coordinates.
fn plot_columns(d: &Dataset) -> Vec<String> {
    let mut columns: Vec<String> = d.attr_names.clone();
    columns.extend(COORDINATES.iter().map(|c| c.to_string()).filter(|c| !d.attr_names.contains(c)));
    columns
}
