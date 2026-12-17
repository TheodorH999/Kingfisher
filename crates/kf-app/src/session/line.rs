//! Plot over line: the values of datasets at evenly spaced places along a ruler.
use super::sync::rendering::cell_values;
use super::*;
use crate::line_plot::{Curve, LinePlot, MAX_KEPT, Samples, Sweep};

/// How long a frame is waited for while the timeline is stepped through before it is left out.
const SWEEP_PATIENCE_SECONDS: u64 = 30;
use glam::Vec3;
use kf_core::locate::Locator;
use std::hash::{Hash, Hasher};

impl Session {
    /// The ruler whose line is plotted, if it is still there.
    pub fn line_of(&self, ruler: u64) -> Option<(Vec3, Vec3)> {
        self.rulers.iter().find(|r| r.id == ruler && r.line && r.corner.is_none()).map(|r| (r.a, r.b))
    }

    /// The attributes the datasets offer for the plot: what they hold, and what modifiers made of them.
    pub fn line_attributes(&self, dataset: u64) -> Vec<String> {
        let Some(d) = self.datasets.iter().find(|d| d.id == dataset) else { return vec![] };
        let mut names = d.attr_names.clone();
        names.extend(d.size_attr_names());
        names
    }

    /// Whether the dataset is a volume mesh, which is read where the line runs through it.
    pub fn line_is_volume(&self, dataset: u64) -> bool {
        self.datasets.iter().any(|d| d.id == dataset && d.active_volume().is_some())
    }

    /// The time (frame number) of what the first dataset of the plot shows now.
    fn line_time(&self, plot: &LinePlot) -> Option<i64> {
        let d = plot.spec.datasets.iter().find_map(|id| self.datasets.iter().find(|d| d.id == *id))?;
        d.shown.and_then(|i| d.frames.get(i)).filter(|_| d.frames.len() > 1).map(|f| f.number)
    }

    /// Sample again if the line, the settings or the data changed since the last time. What was sampled for a
    /// time that is now over is kept for the views of the past, unless the line or the settings changed too.
    pub fn update_line_plot(&mut self, plot: &mut LinePlot, device: &wgpu::Device, queue: &wgpu::Queue) {
        let Some((a, b)) = self.line_of(plot.ruler) else { return };
        let mut h = std::collections::hash_map::DefaultHasher::new();
        for v in [a, b] {
            v.to_array().map(f32::to_bits).hash(&mut h);
        }
        (plot.spec.count, &plot.spec.attributes, plot.spec.method as u8, plot.spec.reach.to_bits(), &plot.spec.datasets).hash(&mut h);
        let shape = h.finish();
        for id in &plot.spec.datasets {
            let Some(d) = self.datasets.iter().find(|d| d.id == *id) else { continue };
            (id, format!("{:?}", d.shown), d.model.to_cols_array().map(f32::to_bits), d.active_volume().map(|v| Arc::as_ptr(&v) as usize)).hash(&mut h);
            (d.modifiers.len(), d.static_attrs.len()).hash(&mut h);
        }
        let key = h.finish();
        if plot.key == Some(key) {
            self.step_line_sweep(plot);
            return;
        }
        let time = self.line_time(plot);
        let old = std::mem::take(&mut plot.samples);
        if plot.shape != Some(shape) {
            plot.history.clear();
        } else if let (Some(before), Some(now)) = (plot.time, time)
            && before != now
        {
            plot.remember(before, old);
        }
        plot.shape = Some(shape);
        plot.key = Some(key);
        plot.time = time;
        // (The present is not also in the past.)
        plot.history.retain(|p| Some(p.time) != time);
        plot.samples = self.sample_line(plot, a, b, device, queue);
        self.step_line_sweep(plot);
    }

    /// Step through the timeline to sample the line at every frame: the plot keeps what it finds, and the timeline goes back
    /// to where it was.
    pub fn start_line_sweep(&mut self, plot: &mut LinePlot) {
        let of = self.timeline.times.len();
        if of < 2 {
            return;
        }
        self.timeline.playing = false;
        plot.sweep = Some(Sweep { target: 0, of, original: self.timeline.cur, since: std::time::Instant::now() });
        plot.keep = plot.keep.max(of.min(MAX_KEPT));
        self.timeline.cur = 0;
    }

    pub fn stop_line_sweep(&mut self, plot: &mut LinePlot) {
        if let Some(sweep) = plot.sweep.take() {
            self.timeline.cur = sweep.original.min(self.timeline.times.len().saturating_sub(1));
        }
    }

    /// One step of the sweep: once the frame that is wanted has been sampled (or has not come for a long time), the next.
    fn step_line_sweep(&mut self, plot: &mut LinePlot) {
        let Some(sweep) = &mut plot.sweep else { return };
        let wanted = self.timeline.times.get(sweep.target).copied();
        if wanted.is_none() || self.timeline.times.len() != sweep.of {
            self.stop_line_sweep(plot);
            return;
        }
        if plot.time != wanted && sweep.since.elapsed().as_secs() < SWEEP_PATIENCE_SECONDS {
            return;
        }
        sweep.target += 1;
        sweep.since = std::time::Instant::now();
        if sweep.target >= sweep.of {
            self.stop_line_sweep(plot);
        } else {
            self.timeline.cur = sweep.target;
        }
    }

    fn sample_line(&self, plot: &mut LinePlot, a: Vec3, b: Vec3, device: &wgpu::Device, queue: &wgpu::Queue) -> Samples {
        let n = plot.spec.count.clamp(2, 100_000);
        let length = (b - a).length();
        let points: Vec<Vec3> = (0..n).map(|i| a.lerp(b, i as f32 / (n - 1) as f32)).collect();
        let distance: Vec<f32> = (0..n).map(|i| length * i as f32 / (n - 1) as f32).collect();
        let mut curves = vec![];
        for id in plot.spec.datasets.clone() {
            let Some(d) = self.datasets.iter().find(|d| d.id == id) else { continue };
            let inverse = d.model.inverse();
            let local: Vec<Vec3> = points.iter().map(|p| inverse.transform_point3(*p)).collect();
            let names: Vec<&String> = plot.spec.attributes.iter().collect();
            if let Some(volume) = d.active_volume() {
                let cached = plot.locators.get(&id).filter(|(p, _)| *p == Arc::as_ptr(&volume) as usize).map(|c| c.1.clone());
                let locator = match cached {
                    Some(l) => Some(l),
                    None => Locator::new(volume.clone()).map(Arc::new),
                };
                let Some(locator) = locator else { continue };
                plot.locators.insert(id, (Arc::as_ptr(&volume) as usize, locator.clone()));
                let hits: Vec<_> = local.iter().map(|p| locator.find(*p)).collect();
                for name in names {
                    // (This also works out what the calculator made of the attributes, which the volume does not hold.)
                    let Some((all, on_cells)) = cell_values(&volume, &d.calcs, name) else { continue };
                    let values: Vec<f32> =
                        hits.iter().map(|h| h.as_ref().map_or(f32::NAN, |h| if on_cells { h.on_cells(&all) } else { h.at_points(&all) })).collect();
                    curves.push(Curve { dataset: d.name.clone(), attribute: name.clone(), values });
                }
                continue;
            }
            let Some(positions) = self.particle_positions(device, queue, d) else { continue };
            let indices = d.topology.as_ref().and_then(|t| t.indices.clone());
            for name in names {
                let Some(attr) = d.shown_attr(name) else { continue };
                let values = match &indices {
                    Some(ix) => kf_core::compare::sample_surface(&positions, ix, &attr.values, &local, plot.spec.method, plot.spec.reach),
                    None => kf_core::compare::sample(&positions, &attr.values, &local, plot.spec.method, plot.spec.reach),
                };
                curves.push(Curve { dataset: d.name.clone(), attribute: name.clone(), values });
            }
        }
        Samples { points, distance, curves }
    }
}
