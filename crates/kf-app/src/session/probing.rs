//! Picking a particle, cell or triangle and telling about it.
use super::*;

/// How many neighbours stay in view around a particle the camera is centred on.
pub(in crate::session) const PARTICLE_NEIGHBOURS: usize = 50;

/// How much of its surroundings stays in view around a cell, in units of its own size.
pub(in crate::session) const CELL_SURROUNDINGS: f32 = 3.0;

/// A particle picked to look at. It stays picked from frame to frame (by its `id` attribute if it has one).
pub struct Probe {
    pub ds: u64,
    pub(in crate::session) index: usize,
    pub(in crate::session) id: Option<f32>,
    /// The positions of a static cloud, copied back from the GPU.
    pub(in crate::session) positions: Option<Arc<Vec<Vec3>>>,
    /// Set if a cell of a volume mesh was picked rather than a particle (`index` is then the cell).
    pub(in crate::session) cell: Option<ProbedCell>,
}

pub(in crate::session) struct ProbedCell {
    /// It is a triangle of a surface, not a cell of a volume mesh.
    pub(in crate::session) triangle: bool,
    /// Which of its corners was nearest to the click.
    pub(in crate::session) corner: usize,
    /// Its points when it was picked.
    pub(in crate::session) nodes: Vec<u32>,
}

/// What is known about a probed cell. (The values of the corner nearest to the click are in
/// [`ProbeInfo::values`].)
pub struct CellInfo {
    pub kind: &'static str,
    /// The middle of its corners, as in the file.
    pub center: Vec3,
    /// The data on the cell.
    pub data: Vec<(String, f32)>,
    /// The data at its points, averaged over them.
    pub mean: Vec<(String, f32)>,
    pub corners: usize,
    /// The number of the corner nearest to the click.
    pub point: u32,
    /// Its edges where they are drawn.
    pub edges: Vec<[Vec3; 2]>,
    /// Its points are others than when it was picked: the mesh changed from frame to frame.
    pub remeshed: bool,
}

/// What is known about the probed particle in the frame shown.
pub struct ProbeInfo {
    pub dataset: String,
    /// Its place in the file (that it was picked at, if it is gone).
    pub index: usize,
    pub id: Option<f32>,
    /// `None`: it is not in this frame.
    pub values: Option<ProbeValues>,
    /// The dataset is on screen.
    pub shown: bool,
    pub ds: u64,
    /// It is a sequence, so there is something to plot over time.
    pub animated: bool,
    /// This is about a cell, not a particle.
    pub cell: Option<CellInfo>,
    /// A cell was picked (it may be gone from the frame shown).
    pub of_cell: bool,
}

pub struct ProbeValues {
    /// As in the file.
    pub position: Vec3,
    /// Where it is drawn (differs under a transform).
    pub world: Vec3,
    /// How wide it is drawn: in the world, or in pixels.
    pub diameter: f32,
    pub world_units: bool,
    pub attributes: Vec<(String, f32)>,
}

impl Session {
    /// Probe the particle at pixel `at` of a viewport of `size`, among those of cloud `ds` that are drawn.
    /// Without one there the probe is cleared.
    #[allow(clippy::too_many_arguments)]
    pub fn probe_at(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        ds: u64,
        camera: &kf_render::Camera,
        size: [u32; 2],
        at: [f32; 2],
        slack: f32,
    ) -> bool {
        self.probe = None;
        if self.datasets.iter().any(|d| d.id == ds && d.volume.is_some()) {
            return self.probe_cell_at(ds, camera, size, at);
        }
        if self.datasets.iter().any(|d| d.id == ds && !d.is_points()) {
            return self.probe_triangle_at(device, queue, ds, camera, size, at);
        }
        let Some(d) = self.datasets.iter().find(|d| d.id == ds && d.is_points()) else { return false };
        let Some(o) = d.object.and_then(|o| self.renderer.object(o)).filter(|o| o.draws_geometry()) else { return false };
        let Some(positions) = self.particle_positions(device, queue, d) else { return false };
        // What the threshold judges by: an attribute, or a coordinate.
        let filter = o
            .active_filter
            .as_deref()
            .zip(o.threshold)
            .map(|(name, range)| (d.shown_attr(name).map(|a| &a.values[..]), COORDINATES.iter().position(|c| *c == name), range));
        let invert = o.threshold_invert;
        let volume = o.clip_volume.map(|v| (v, &self.clip_grid_data[v.slot]));
        let view = probe::View {
            camera,
            size,
            model: d.model,
            diameter: if o.style.point_world { o.style.point_world_size } else { o.style.point_size },
            world_units: o.style.point_world,
        };
        let found = probe::pick(&view, &positions, at, slack, |i, world| {
            if o.clip_planes.iter().any(|c| c[0] * world.x + c[1] * world.y + c[2] * world.z + c[3] < 0.0) {
                return false;
            }
            if let Some((values, axis, [lo, hi])) = filter
                && let Some(v) = values.and_then(|v| v.get(i).copied()).or_else(|| axis.map(|k| positions[i][k]))
                && kf_core::filtered_out(v, lo, hi, invert)
            {
                return false;
            }
            volume.is_none_or(|(v, data)| {
                let u = v.from_world.transform_point3(world);
                let n = kf_render::CLIP_VOLUME_RES;
                let inside = u.min_element() >= 0.0
                    && u.max_element() < 1.0
                    && data.get(((u.z * n as f32) as usize * n + (u.y * n as f32) as usize) * n + (u.x * n as f32) as usize).is_some_and(|&b| b > 127);
                inside == v.keep_inside
            })
        });
        let Some(index) = found else { return false };
        self.probe_particle(ds, index);
        true
    }

    /// Probe particle number `index` (as it is in the frame shown) of cloud `ds`.
    pub fn probe_particle(&mut self, ds: u64, index: usize) {
        let Some(d) = self.datasets.iter().find(|d| d.id == ds) else { return };
        let id = d.shown_attr("id").and_then(|a| a.values.get(index).copied()).filter(|v| v.is_finite());
        self.status = format!("Probing particle {index} of {}", self.owner_name(ModOwner::Dataset(ds)));
        self.probe = Some(Probe { ds, index, id, positions: None, cell: None });
    }

    /// Pick the cell of the volume mesh `ds` seen at pixel `at`: on its surface, on a cut face or on a slice.
    pub(in crate::session) fn probe_cell_at(&mut self, ds: u64, camera: &kf_render::Camera, size: [u32; 2], at: [f32; 2]) -> bool {
        let Some(d) = self.datasets.iter().find(|d| d.id == ds) else { return false };
        let Some(o) = d.object.and_then(|o| self.renderer.object(o)).filter(|o| o.wanted()) else { return false };
        let Some(volume) = d.active_volume() else { return false };
        let (origin, dir) = probe::ray(camera, size, at);
        let to_object = d.model.inverse();
        let (origin, dir) = (to_object.transform_point3(origin), to_object.transform_vector3(dir));
        // What clips, crinkle clips and thresholds leave.
        let keep = d.shell.as_ref().and_then(|s| s.mask.as_ref()).map(|m| m.as_slice());
        let planes: Vec<[f32; 4]> = o.clip_planes.iter().map(|&p| plane_to_object(p, &d.model)).collect();
        let grid = o.clip_volume.map(|v| (v, &self.clip_grid_data[v.slot]));
        let seen = |p: Vec3| {
            grid.is_none_or(|(v, data)| {
                let u = v.from_world.transform_point3(d.model.transform_point3(p));
                let n = kf_render::CLIP_VOLUME_RES;
                let inside = u.min_element() >= 0.0
                    && u.max_element() < 1.0
                    && data.get(((u.z * n as f32) as usize * n + (u.y * n as f32) as usize) * n + (u.x * n as f32) as usize).is_some_and(|&b| b > 127);
                inside == v.keep_inside
            })
        };
        let found = match &d.slice_cap {
            // Only the slices are drawn: the first of them that the line of sight crosses inside a cell.
            Some(face) => {
                let mut hits: Vec<(f32, Vec3)> = face
                    .key
                    .chains
                    .iter()
                    .filter_map(|chain| {
                        let c = chain.first()?;
                        let n = Vec3::new(c[0], c[1], c[2]);
                        let t = -(n.dot(origin) + c[3]) / n.dot(dir);
                        let p = origin + dir * t;
                        (t.is_finite() && t >= 0.0 && seen(p) && planes.iter().all(|c| c[0] * p.x + c[1] * p.y + c[2] * p.z + c[3] >= 0.0)).then_some((t, p))
                    })
                    .collect();
                hits.sort_by(|a, b| a.0.total_cmp(&b.0));
                hits.into_iter().find_map(|(_, p)| probe::cell_at(&volume, p, keep).map(|i| (i, p)))
            }
            None => probe::pick_cell(&volume, origin, dir, keep, &planes, seen),
        };
        let Some((index, place)) = found else { return false };
        let Some((_, nodes)) = volume.cell(index) else { return false };
        // (Of the corners that are not cut away, if any is left.)
        let at_node = |k: usize| volume.positions[nodes[k] as usize];
        let cut_away = |k: usize| planes.iter().any(|c| c[0] * at_node(k).x + c[1] * at_node(k).y + c[2] * at_node(k).z + c[3] < 0.0);
        let rank = |&k: &usize| (cut_away(k), at_node(k).distance_squared(place));
        let corner = (0..nodes.len()).min_by(|a, b| rank(a).0.cmp(&rank(b).0).then(rank(a).1.total_cmp(&rank(b).1))).unwrap_or(0);
        let cell = ProbedCell { triangle: false, corner, nodes: nodes.to_vec() };
        self.status = format!("Probing cell {index} of {}", self.owner_name(ModOwner::Dataset(ds)));
        self.probe = Some(Probe { ds, index, id: None, positions: None, cell: Some(cell) });
        true
    }

    /// Pick the triangle of the surface `ds` seen at pixel `at`.
    pub(in crate::session) fn probe_triangle_at(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        ds: u64,
        camera: &kf_render::Camera,
        size: [u32; 2],
        at: [f32; 2],
    ) -> bool {
        let Some(d) = self.datasets.iter().find(|d| d.id == ds) else { return false };
        let Some(o) = d.object.and_then(|o| self.renderer.object(o)).filter(|o| o.draws_geometry()) else { return false };
        let Some(indices) = d.topology.as_ref().and_then(|t| t.indices.as_ref()) else { return false };
        let Some(positions) = self.particle_positions(device, queue, d) else { return false };
        let (origin, dir) = probe::ray(camera, size, at);
        let to_object = d.model.inverse();
        let (origin, dir) = (to_object.transform_point3(origin), to_object.transform_vector3(dir));
        let planes: Vec<[f32; 4]> = o.clip_planes.iter().map(|&p| plane_to_object(p, &d.model)).collect();
        let filter = o
            .active_filter
            .as_deref()
            .zip(o.threshold)
            .map(|(name, range)| (d.shown_attr(name).map(|a| &a.values[..]), COORDINATES.iter().position(|c| *c == name), range));
        let invert = o.threshold_invert;
        let grid = o.clip_volume.map(|v| (v, &self.clip_grid_data[v.slot]));
        let mut best: Option<(f32, usize, Vec3)> = None;
        for (i, tri) in indices.as_chunks::<3>().0.iter().enumerate() {
            let Some(corners) = (|| Some([*positions.get(tri[0] as usize)?, *positions.get(tri[1] as usize)?, *positions.get(tri[2] as usize)?]))() else {
                continue;
            };
            let Some((t, weights)) = probe::triangle_hit(origin, dir, corners) else { continue };
            if best.is_some_and(|b| t >= b.0) {
                continue;
            }
            // Whether that place is still there: what clips and the threshold cut follows the values across a triangle.
            let place = origin + dir * t;
            if planes.iter().any(|c| c[0] * place.x + c[1] * place.y + c[2] * place.z + c[3] < 0.0) {
                continue;
            }
            if let Some((values, axis, [lo, hi])) = filter {
                let value = |k: usize| values.and_then(|v| v.get(tri[k] as usize).copied()).or_else(|| axis.map(|a| corners[k][a]));
                if let (Some(a), Some(b), Some(c)) = (value(0), value(1), value(2)) {
                    let v = a * weights[0] + b * weights[1] + c * weights[2];
                    if kf_core::filtered_out(v, lo, hi, invert) {
                        continue;
                    }
                }
            }
            let seen = grid.is_none_or(|(v, data)| {
                let u = v.from_world.transform_point3(d.model.transform_point3(place));
                let n = kf_render::CLIP_VOLUME_RES;
                let inside = u.min_element() >= 0.0
                    && u.max_element() < 1.0
                    && data.get(((u.z * n as f32) as usize * n + (u.y * n as f32) as usize) * n + (u.x * n as f32) as usize).is_some_and(|&b| b > 127);
                inside == v.keep_inside
            });
            if seen {
                best = Some((t, i, place));
            }
        }
        let Some((_, index, place)) = best else { return false };
        let nodes = indices[index * 3..index * 3 + 3].to_vec();
        let corner = (0..3)
            .min_by(|&a, &b| positions[nodes[a] as usize].distance_squared(place).total_cmp(&positions[nodes[b] as usize].distance_squared(place)))
            .unwrap_or(0);
        self.status = format!("Probing triangle {index} of {}", self.owner_name(ModOwner::Dataset(ds)));
        self.probe = Some(Probe { ds, index, id: None, positions: None, cell: Some(ProbedCell { triangle: true, corner, nodes }) });
        true
    }

    /// What is known about a probed triangle in the frame shown.
    pub(in crate::session) fn triangle_info(&mut self, device: &wgpu::Device, queue: &wgpu::Queue) -> Option<ProbeInfo> {
        let p = self.probe.as_ref()?;
        let picked = p.cell.as_ref()?;
        let d = self.datasets.iter().find(|d| d.id == p.ds)?;
        let o = self.renderer.object(d.object?)?;
        // A static mesh's positions are read back once.
        let kept = match &p.positions {
            Some(k) => Some(k.clone()),
            None if !d.is_animated() => self.renderer.read_positions(device, queue, o.id).map(Arc::new),
            None => None,
        };
        let positions: &[Vec3] = match &kept {
            Some(k) => k,
            None => d.frame_positions()?,
        };
        let mut info = ProbeInfo {
            dataset: self.owner_name(ModOwner::Dataset(p.ds)),
            index: p.index,
            id: None,
            values: None,
            shown: o.wanted(),
            ds: p.ds,
            animated: d.is_animated(),
            cell: None,
            of_cell: true,
        };
        let tri = d.topology.as_ref().and_then(|t| t.indices.as_ref()).and_then(|i| i.get(p.index * 3..p.index * 3 + 3));
        let corners = tri.and_then(|t| Some([*positions.get(t[0] as usize)?, *positions.get(t[1] as usize)?, *positions.get(t[2] as usize)?]));
        if let (Some(tri), Some(corners)) = (tri, corners) {
            let world = corners.map(|c| d.model.transform_point3(c));
            let corner = picked.corner.min(2);
            let attributes = |k: usize| -> Vec<(String, f32)> {
                d.attr_names.iter().filter_map(|n| d.shown_attr(n).and_then(|a| a.values.get(tri[k] as usize)).map(|v| (n.clone(), *v))).collect()
            };
            let each = [attributes(0), attributes(1), attributes(2)];
            let mean = each[0].iter().enumerate().map(|(i, (n, v))| (n.clone(), (v + each[1][i].1 + each[2][i].1) / 3.0)).collect();
            // Measured on the data as loaded, like the size modifier.
            let across = (corners[1] - corners[0]).cross(corners[2] - corners[0]);
            let edges = [0, 1, 2].map(|k| corners[k].distance(corners[(k + 1) % 3]));
            let normal = across.normalize_or_zero();
            let data = [
                ("area", across.length() * 0.5),
                ("min edge", edges.into_iter().fold(f32::INFINITY, f32::min)),
                ("max edge", edges.into_iter().fold(0.0, f32::max)),
                ("normal x", normal.x),
                ("normal y", normal.y),
                ("normal z", normal.z),
            ];
            info.values =
                Some(ProbeValues { position: corners[corner], world: world[corner], diameter: 0.0, world_units: false, attributes: each[corner].clone() });
            info.cell = Some(CellInfo {
                kind: "triangle",
                center: corners.iter().sum::<Vec3>() / 3.0,
                data: data.map(|(n, v)| (n.to_string(), v)).to_vec(),
                mean,
                corners: 3,
                point: tri[corner],
                edges: [0, 1, 2].map(|k| [world[k], world[(k + 1) % 3]]).to_vec(),
                remeshed: picked.nodes != tri,
            });
        }
        if let Some(p) = &mut self.probe {
            p.positions = kept;
        }
        Some(info)
    }

    /// Whether the probe is on a particle of `ds` (whose values can be plotted over time).
    pub fn probes_particle(&self, ds: u64) -> bool {
        self.probe.as_ref().is_some_and(|p| p.ds == ds && p.cell.is_none())
    }

    /// The probed cell as it is in the frame shown.
    pub(in crate::session) fn cell_info(&self, p: &Probe, picked: &ProbedCell) -> Option<ProbeInfo> {
        let d = self.datasets.iter().find(|d| d.id == p.ds)?;
        let o = self.renderer.object(d.object?)?;
        let mut info = ProbeInfo {
            dataset: self.owner_name(ModOwner::Dataset(p.ds)),
            index: p.index,
            id: None,
            values: None,
            shown: o.wanted(),
            ds: p.ds,
            animated: d.is_animated(),
            cell: None,
            of_cell: true,
        };
        let volume = d.active_volume();
        let Some((volume, (ty, nodes))) = volume.as_ref().and_then(|v| Some((v, v.cell(p.index)?))) else { return Some(info) };
        let corners: Vec<Vec3> = nodes.iter().map(|&n| volume.positions[n as usize]).collect();
        // The data at its points, with what the calculators make of it.
        let mut at_points: Vec<Attribute> =
            volume.point_attrs.iter().map(|a| Attribute::new(a.name.clone(), nodes.iter().map(|&n| a.values[n as usize]).collect())).collect();
        add_calcs(&mut at_points, &d.calcs, &corners);
        let corner = picked.corner.min(nodes.len() - 1);
        let world: Vec<Vec3> = corners.iter().map(|&p| d.model.transform_point3(p)).collect();
        let mut edges: Vec<(usize, usize)> = kf_core::volume::faces_of(ty)
            .iter()
            .flat_map(|f| {
                (0..f.len()).map(|k| {
                    let (a, b) = (f[k], f[(k + 1) % f.len()]);
                    (a.min(b), a.max(b))
                })
            })
            .collect();
        edges.sort_unstable();
        edges.dedup();
        info.values = Some(ProbeValues {
            position: corners[corner],
            world: world[corner],
            diameter: 0.0,
            world_units: false,
            attributes: at_points.iter().map(|a| (a.name.clone(), a.values[corner])).collect(),
        });
        info.cell = Some(CellInfo {
            kind: match ty {
                kf_core::volume::TET => "tetrahedron",
                kf_core::volume::HEX => "hexahedron",
                kf_core::volume::WEDGE => "wedge",
                kf_core::volume::PYRAMID => "pyramid",
                _ => "cell",
            },
            center: corners.iter().sum::<Vec3>() / corners.len() as f32,
            data: volume.cell_attrs.iter().filter_map(|a| a.values.get(p.index).map(|v| (a.name.clone(), *v))).collect(),
            mean: at_points.iter().map(|a| (a.name.clone(), a.values.iter().sum::<f32>() / a.values.len() as f32)).collect(),
            corners: nodes.len(),
            point: nodes[corner],
            edges: edges.into_iter().map(|(a, b)| [world[a], world[b]]).collect(),
            remeshed: picked.nodes != *nodes,
        });
        Some(info)
    }

    /// The positions of a cloud in the frame shown.
    pub(in crate::session) fn particle_positions<'a>(
        &'a self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        d: &'a Dataset,
    ) -> Option<std::borrow::Cow<'a, [Vec3]>> {
        use std::borrow::Cow;
        if d.is_animated() {
            return d.frame_positions().map(|p| Cow::Borrowed(&p[..]));
        }
        self.renderer.read_positions(device, queue, d.object?).map(Cow::Owned)
    }

    /// The probed particle as it is in the frame shown.
    pub fn probe_info(&mut self, device: &wgpu::Device, queue: &wgpu::Queue) -> Option<ProbeInfo> {
        let p = self.probe.as_ref()?;
        if p.cell.as_ref().is_some_and(|c| c.triangle) {
            return self.triangle_info(device, queue);
        }
        if let Some(cell) = &p.cell {
            return self.cell_info(p, cell);
        }
        let d = self.datasets.iter().find(|d| d.id == p.ds)?;
        let o = self.renderer.object(d.object?)?;
        // A static cloud's positions are read back once.
        let kept = match &p.positions {
            Some(k) => Some(k.clone()),
            None if !d.is_animated() => self.renderer.read_positions(device, queue, o.id).map(Arc::new),
            None => None,
        };
        let positions: &[Vec3] = match &kept {
            Some(k) => k,
            None => d.frame_positions()?,
        };
        let found = probe::find(p.index, p.id, d.shown_attr("id").map(|a| &a.values[..]), positions.len()).filter(|&i| i < positions.len());
        let values = found.map(|i| ProbeValues {
            position: positions[i],
            world: d.model.transform_point3(positions[i]),
            diameter: if o.style.point_world { o.style.point_world_size * crate::session::mean_scale(&d.model) } else { o.style.point_size },
            world_units: o.style.point_world,
            attributes: d.attr_names.iter().filter_map(|n| d.shown_attr(n).and_then(|a| a.values.get(i)).map(|v| (n.clone(), *v))).collect(),
        });
        let info = ProbeInfo {
            dataset: self.owner_name(ModOwner::Dataset(p.ds)),
            index: found.unwrap_or(p.index),
            id: p.id,
            values,
            shown: o.wanted(),
            ds: p.ds,
            animated: d.is_animated(),
            cell: None,
            of_cell: false,
        };
        if let Some(p) = &mut self.probe {
            p.index = info.index;
            p.positions = kept;
        }
        Some(info)
    }

    /// What the camera should show to look at the picked particle or cell, centred on it with some of
    /// its surroundings: for a particle as far as its nearest neighbours reach, for a cell a few times its
    /// own size. `None` if nothing is picked, or it is hidden or not in this frame.
    pub fn probe_focus(&mut self, device: &wgpu::Device, queue: &wgpu::Queue) -> Option<Bounds> {
        let info = self.probe_info(device, queue).filter(|i| i.shown)?;
        let (center, radius) = if let Some(c) = &info.cell {
            let mut b = Bounds::EMPTY;
            for &p in c.edges.iter().flatten() {
                b.min = b.min.min(p);
                b.max = b.max.max(p);
            }
            if b.is_empty() {
                return None;
            }
            (b.center(), b.radius() * CELL_SURROUNDINGS)
        } else {
            let v = info.values.as_ref()?;
            let p = self.probe.as_ref()?;
            let d = self.datasets.iter().find(|d| d.id == info.ds)?;
            let positions: &[Vec3] = match &p.positions {
                Some(k) => k,
                None => d.frame_positions()?,
            };
            // The particle itself and any lying on it are at distance zero and tell nothing about the spacing.
            let mut away: Vec<f32> =
                positions.iter().map(|&q| d.model.transform_vector3(q - v.position).length_squared()).filter(|&s| s > 0.0 && s.is_finite()).collect();
            let radius = if away.is_empty() {
                0.0
            } else {
                let k = (PARTICLE_NEIGHBOURS - 1).min(away.len() - 1);
                away.select_nth_unstable_by(k, f32::total_cmp).1.sqrt()
            };
            (v.world, radius)
        };
        // A box whose bounding sphere has that radius.
        let half = Vec3::splat(radius / 3f32.sqrt());
        center.is_finite().then(|| Bounds { min: center - half, max: center + half })
    }
}

impl Session {
    /// The vertex, particle or ruler end nearest to pixel `at` of a viewport of `size`, within `radius` pixels: where
    /// a ruler end dragged with Ctrl snaps to. Of the datasets, those that are drawn count; the ends of the ruler
    /// `ignore` do not.
    #[allow(clippy::too_many_arguments)]
    pub fn snap_point(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        camera: &kf_render::Camera,
        size: [u32; 2],
        at: [f32; 2],
        radius: f32,
        ignore: Option<u64>,
    ) -> Option<Vec3> {
        let drawn: Vec<u64> = self
            .datasets
            .iter()
            .filter(|d| d.group.is_none_or(|g| group_shown(&self.groups, g)))
            .filter(|d| d.object.and_then(|o| self.renderer.object(o)).is_some_and(|o| o.draws_geometry() && o.style.visible))
            .map(|d| d.id)
            .collect();
        for &id in &drawn {
            let Some(d) = self.datasets.iter().find(|d| d.id == id) else { continue };
            let key = d.shown_frame();
            if self.snap_cache.get(&id).is_some_and(|(k, _)| *k == key) {
                continue;
            }
            if let Some(p) = self.particle_positions(device, queue, d).map(|p| p.into_owned()) {
                self.snap_cache.insert(id, (key, p));
            }
        }
        let mut best: Option<(f32, Vec3)> = None;
        let mut offer = |hit: Option<(f32, Vec3)>| {
            if let Some(h) = hit.filter(|h| best.is_none_or(|b| h.0 < b.0)) {
                best = Some(h);
            }
        };
        for id in drawn {
            if let (Some((_, positions)), Some(d)) = (self.snap_cache.get(&id), self.datasets.iter().find(|d| d.id == id)) {
                offer(probe::nearest_point(camera, size, &d.model, positions, at, radius));
            }
        }
        let ends: Vec<Vec3> =
            self.rulers.iter().filter(|r| Some(r.id) != ignore && self.ruler_shown(r)).flat_map(|r| [Some(r.a), Some(r.b), r.corner]).flatten().collect();
        offer(probe::nearest_point(camera, size, &glam::Mat4::IDENTITY, &ends, at, radius));
        best.map(|b| b.1)
    }

    /// Forget the positions kept for snapping.
    pub fn end_snapping(&mut self) {
        self.snap_cache.clear();
    }
}
