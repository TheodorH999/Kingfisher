//! The curves over time: what they are of and reading the frames for them.
use super::*;

/// The curves over time that are open: of which dataset, about what, and what has been read for them.
pub struct Plot {
    pub ds: u64,
    /// The curve is of the probed particle rather than of the whole dataset.
    pub particle: bool,
    /// The attribute (or coordinate) drawn.
    pub column: String,
    /// Which curves of the whole dataset are drawn, by [`plot::MIN`], [`plot::MEAN`], [`plot::MAX`] and [`plot::SUM`].
    pub parts: [bool; 4],
    /// Whether a pair of quantiles is drawn too: `quantile` percent of the points lie below the lower one, and as
    /// many above the upper one.
    pub quantiles: bool,
    pub quantile: u32,
    pub(in crate::session) whole: Option<Series>,
    pub(in crate::session) one: Option<Series>,
}

impl Plot {
    /// What has been read for the curves asked for now.
    pub fn series(&self) -> Option<&Series> {
        if self.particle { self.one.as_ref() } else { self.whole.as_ref() }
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
    /// Open the curves over time of a sequence: of the probed particle, or of the whole dataset.
    pub fn open_plot(&mut self, ds: u64, particle: bool) {
        let Some(d) = self.datasets.iter().find(|d| d.id == ds && d.is_animated()) else { return };
        // The attribute it is colored by is what one is most likely after.
        let column = match &d.color_by {
            ColorBy::Attribute(n) => n.clone(),
            ColorBy::Coordinate(a) => COORDINATES[*a as usize].to_string(),
            _ => d.attr_names.iter().find(|n| *n != "id").cloned().unwrap_or_else(|| "x".into()),
        };
        match &mut self.plot {
            Some(p) if p.ds == ds => p.particle = particle,
            _ => self.plot = Some(Plot { ds, particle, column, parts: [true, true, true, false], quantiles: false, quantile: 25, whole: None, one: None }),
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
            threshold: o.active_filter.clone().zip(o.threshold).map(|(n, [lo, hi])| (n, lo, hi)),
            mesh: mesh.as_ref().map(|m| m.0),
            grid: mesh.map(|m| m.1),
        }
    }

    /// Keep the series of the curves in line with what they are about: they follow the probed particle, the
    /// attributes, calculators and other modifiers, and the frames of the sequence.
    pub(in crate::session) fn sync_plot(&mut self) {
        let cut =
            self.plot.as_ref().filter(|p| !p.particle).and_then(|p| self.datasets.iter().find(|d| d.id == p.ds)).map(|d| self.plot_cut(d)).unwrap_or_default();
        let Some(plot) = &mut self.plot else { return };
        let probed = self.probe.as_ref().filter(|p| plot.particle && p.cell.is_none() && self.datasets.iter().any(|d| d.id == p.ds && d.is_animated()));
        if let Some(p) = probed
            && p.ds != plot.ds
        {
            (plot.ds, plot.whole, plot.one) = (p.ds, None, None);
        }
        let Some(d) = self.datasets.iter().find(|d| d.id == plot.ds && d.is_animated()) else {
            self.plot = None;
            return;
        };
        if d.object.is_none() {
            return;
        }
        let mut columns: Vec<String> = d.attr_names.clone();
        columns.extend(COORDINATES.iter().map(|c| c.to_string()).filter(|c| !d.attr_names.contains(c)));
        if !columns.contains(&plot.column) {
            plot.column = columns.first().cloned().unwrap_or_default();
        }
        let subject = if plot.particle {
            // Without a probe the curve of the particle looked at before stays.
            match probed.map(|p| plot::Subject::Particle(p.index, p.id)).or(plot.one.as_ref().map(|s| s.subject)) {
                Some(s) => s,
                None => return,
            }
        } else {
            plot::Subject::All
        };
        let calcs: Vec<(u64, String, String)> = d.calcs.iter().map(|c| (c.id, c.name.clone(), c.expr.clone())).collect();
        let numbers: Vec<i64> = d.frames.iter().map(|f| f.number).collect();
        // A particle is looked at as it is in the files.
        let (cut, quantile) = if plot.particle { (plot::Cut::default(), None) } else { (cut, plot.quantiles.then_some(plot.quantile.clamp(1, 50))) };
        let slot = if plot.particle { &mut plot.one } else { &mut plot.whole };
        if let Some(s) =
            slot.as_mut().filter(|s| s.subject.same(&subject) && *s.columns == columns && s.calcs == calcs && s.cut == cut && numbers.starts_with(&s.numbers))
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
            return;
        }
        *slot = Some(Series {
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

    /// Add the frame now shown to the curves, from the data on hand.
    pub(in crate::session) fn fill_plot(&mut self) {
        let Some(plot) = &mut self.plot else { return };
        let Some(d) = self.datasets.iter().find(|d| d.id == plot.ds) else { return };
        let series = if plot.particle { &mut plot.one } else { &mut plot.whole };
        let (Some(series), Some(i)) = (series, d.shown) else { return };
        let Some(frame) = d.cache.get(&i).filter(|c| c.calcs_done >= d.calcs.len()) else { return };
        if i < series.rows.len() && !series.complete(i) {
            series.rows[i] = Some(plot::row(&series.columns, series.subject, &frame.data.positions, &frame.data.attrs, &series.cut, series.quantile));
        }
    }

    /// Read every frame the curves do not have yet.
    pub fn calculate_plot(&mut self, ctx: &egui::Context) {
        if self.memory_pressure {
            return;
        }
        let Some(plot) = &mut self.plot else { return };
        let Some(d) = self.datasets.iter().find(|d| d.id == plot.ds) else { return };
        let Some(topology) = d.topology.clone() else { return };
        let Some(series) = (if plot.particle { plot.one.as_mut() } else { plot.whole.as_mut() }) else { return };
        if series.reading.is_some() {
            return;
        }
        let wanted: Vec<(usize, PathBuf)> =
            d.frames.iter().enumerate().filter(|(i, _)| *i < series.rows.len() && !series.complete(*i)).map(|(i, f)| (i, f.path.clone())).collect();
        if wanted.is_empty() {
            return;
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
                            let (topology, columns, calcs, cut) = (&topology, &columns, &calcs, &cut);
                            (
                                *i,
                                scope.spawn(move || {
                                    let mut f = kf_io::load_frame(path, topology).ok()?;
                                    for (id, name, expr) in calcs {
                                        let mut c = Calc { id: *id, name: name.clone(), expr: expr.clone(), error: None, produced: false };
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
    }

    /// Stop reading frames for the curves; what has been read stays.
    pub fn stop_plot(&mut self) {
        let Some(plot) = &mut self.plot else { return };
        if let Some(series) = if plot.particle { plot.one.as_mut() } else { plot.whole.as_mut() } {
            series.halt();
        }
    }
}
