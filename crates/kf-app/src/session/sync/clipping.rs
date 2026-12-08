//! Clipping to the inside of another mesh.
use super::*;

/// Everything that acts on a dataset: the active modifiers of the groups it is in (the outermost
/// group's first), then its own.
/// A mesh sampled into one of the renderer's clip grids.
#[derive(Clone, Copy, Debug)]
pub(in crate::session) struct ClipGrid {
    pub(in crate::session) source: u64,
    pub(in crate::session) key: u64,
    pub(in crate::session) from_world: Mat4,
}

impl Session {
    /// The dataset a mesh clip cuts with, if it is there, a mesh of its own (not `owner` itself) and loaded.
    pub(in crate::session) fn mesh_clip_source(&self, shape: &ClipShape, owner: u64) -> Option<u64> {
        let ClipShape::Mesh { dataset, file } = shape else { return None };
        let id = dataset.filter(|id| self.datasets.iter().any(|d| d.id == *id)).or_else(|| {
            let file = file.as_ref()?;
            self.datasets.iter().find(|d| d.frames.first().is_some_and(|f| f.path == *file)).map(|d| d.id)
        })?;
        let d = self.datasets.iter().find(|d| d.id == id)?;
        (id != owner && d.object.is_some() && d.topology.as_ref().is_some_and(|t| t.indices.is_some())).then_some(id)
    }

    /// Sample the meshes that clips use into the renderer's grids (again when one moved or changed), and
    /// point every dataset's objects at the grid of the mesh clip acting on it.
    pub(in crate::session) fn sync_mesh_clips(&mut self, device: &wgpu::Device, queue: &wgpu::Queue) {
        // (dataset, mesh it is cut by, keep the inside)
        let mut wanted: Vec<(usize, u64, bool)> = vec![];
        for (i, d) in self.datasets.iter().enumerate() {
            let found = active_modifiers(&self.groups, d).into_iter().find_map(|m| match m.kind {
                ModifierKind::ClipPlane(c) if matches!(c.shape, ClipShape::Mesh { .. }) => self.mesh_clip_source(&c.shape, d.id).map(|s| (s, !c.invert)),
                _ => None,
            });
            if let Some((source, keep_inside)) = found {
                wanted.push((i, source, keep_inside));
            }
        }
        // A grid for each mesh in use: the one it already has, else a free one (the meshes beyond the last grid are not used).
        let mut in_use: Vec<u64> = vec![];
        for (_, s, _) in &wanted {
            if !in_use.contains(s) {
                in_use.push(*s);
            }
        }
        for g in self.clip_grids.iter_mut() {
            if g.is_some_and(|g| !in_use.contains(&g.source)) {
                *g = None;
            }
        }
        for source in in_use {
            let slot = match self.clip_grids.iter().position(|g| g.is_some_and(|g| g.source == source)) {
                Some(slot) => slot,
                None => match self.clip_grids.iter().position(|g| g.is_none()) {
                    Some(slot) => slot,
                    None => continue,
                },
            };
            let Some(src) = self.datasets.iter().find(|d| d.id == source) else { continue };
            let (Some(obj), Some(indices)) = (src.object, src.topology.as_ref().and_then(|t| t.indices.as_deref())) else { continue };
            let key = {
                use std::hash::{Hash, Hasher};
                let mut h = std::collections::hash_map::DefaultHasher::new();
                src.model.to_cols_array().map(f32::to_bits).hash(&mut h);
                src.shown.hash(&mut h);
                format!("{:?}", src.displaced.as_ref().map(|x| &x.key)).hash(&mut h);
                h.finish()
            };
            if self.clip_grids[slot].is_some_and(|g| g.key == key) {
                continue;
            }
            let positions: Option<Vec<Vec3>> =
                if src.is_animated() { src.frame_positions().cloned() } else { self.renderer.read_positions(device, queue, obj) };
            let Some(mut positions) = positions else { continue };
            for p in &mut positions {
                *p = src.model.transform_point3(*p);
            }
            let n = kf_render::CLIP_VOLUME_RES;
            let Some(grid) = kf_core::inside_grid(&positions, indices, [n, n, n]) else { continue };
            if !self.renderer.set_clip_volume(queue, slot, &grid.data) {
                continue;
            }
            self.clip_grid_data[slot] = Arc::new(grid.data);
            self.clip_grids[slot] =
                Some(ClipGrid { source, key, from_world: Mat4::from_scale(Vec3::ONE / (grid.max - grid.min)) * Mat4::from_translation(-grid.min) });
        }
        for (i, d) in self.datasets.iter().enumerate() {
            let want = wanted.iter().find(|w| w.0 == i).and_then(|&(_, source, keep_inside)| {
                let slot = self.clip_grids.iter().position(|g| g.is_some_and(|g| g.source == source))?;
                Some(kf_render::ClipVolume { slot, from_world: self.clip_grids[slot]?.from_world, keep_inside })
            });
            // The loaded surface and what is shown instead of it (the surface of kept cells).
            for obj in [d.object, d.shown(), d.paths.as_ref().and_then(|c| c.object), d.streak_lines.as_ref().and_then(|c| c.object)].into_iter().flatten() {
                if let Some(o) = self.renderer.object_mut(obj) {
                    o.clip_volume = want;
                }
            }
        }
    }
}
