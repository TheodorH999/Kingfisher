//! Which of the points or the cells of a file to read: every Nth, or ones that are random but evenly spread, and
//! only those inside a box.
use crate::LoadError;
use glam::Vec3;
use kf_core::Geometry;
use std::sync::{Arc, Mutex};

/// How many of the points (or, for a mesh, the cells) in the region are kept.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Thin {
    /// All of them.
    #[default]
    All,
    /// Every Nth, in the order of the file.
    Every(u32),
    /// One in N, at random but evenly spread (no two close together, as a plain random pick leaves).
    Spaced(u32),
}

/// The part of the points (of a cloud) or of the cells (of a mesh: its triangles or the cells of its volume) that is
/// read: those inside `region`, of those every Nth or one in N evenly spread. The points that are left are those of
/// the cells that are.
///
/// A sequence takes the same ones from every frame: they are chosen from the first one read, and a clone of the
/// subset remembers them. A frame with another number of points or cells chooses for itself.
#[derive(Clone, Debug, Default)]
pub struct Subset {
    /// The corners (smaller, larger) of a box: only what is inside is read. A cell is inside if its middle is.
    pub region: Option<[Vec3; 2]>,
    pub thin: Thin,
    chosen: Arc<Mutex<Option<Chosen>>>,
}

#[derive(Debug)]
struct Chosen {
    of: usize,
    keep: Arc<Vec<u32>>,
}

impl PartialEq for Subset {
    fn eq(&self, other: &Self) -> bool {
        self.region == other.region && self.thin == other.thin
    }
}

impl Subset {
    pub fn new(region: Option<[Vec3; 2]>, thin: Thin) -> Subset {
        Subset { region, thin, chosen: Arc::default() }
    }

    /// Whether everything is read.
    pub fn is_all(&self) -> bool {
        self.region.is_none() && matches!(self.thin, Thin::All | Thin::Every(0..=1) | Thin::Spaced(0..=1))
    }

    /// The numbers (ascending) of the `count` items that are kept; `at` gives where each is.
    ///
    /// `at` is asked for only if where they are matters (a box, or the spread pick): a reader that reads part of a
    /// file takes the positions from it by themselves, before the rest. A result with none left is an error.
    pub(crate) fn keep(&self, count: usize, what: &str, at: impl FnOnce() -> Result<Vec<Vec3>, LoadError>) -> Result<Arc<Vec<u32>>, LoadError> {
        let mut chosen = self.chosen.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(c) = chosen.as_ref().filter(|c| c.of == count) {
            return check(c.keep.clone(), what);
        }
        let places = if self.region.is_some() || matches!(self.thin, Thin::Spaced(2..)) { at()? } else { Vec::new() };
        let inside: Vec<u32> = match self.region {
            None => (0..count as u32).collect(),
            Some([lo, hi]) => (0..count as u32).filter(|&i| places[i as usize].cmpge(lo).all() && places[i as usize].cmple(hi).all()).collect(),
        };
        let keep: Vec<u32> = match self.thin {
            Thin::All | Thin::Every(0..=1) | Thin::Spaced(0..=1) => inside,
            Thin::Every(n) => kf_core::every_nth(inside.len(), n).into_iter().map(|k| inside[k as usize]).collect(),
            Thin::Spaced(n) if self.region.is_none() => kf_core::spaced_sample(&places, n),
            Thin::Spaced(n) => {
                let spots: Vec<Vec3> = inside.iter().map(|&i| places[i as usize]).collect();
                drop(places);
                kf_core::spaced_sample(&spots, n).into_iter().map(|k| inside[k as usize]).collect()
            }
        };
        let keep = Arc::new(keep);
        if chosen.is_none() {
            *chosen = Some(Chosen { of: count, keep: keep.clone() });
        }
        check(keep, what)
    }

    /// Leave out of a geometry what is not wanted (after a reader read all of it).
    pub(crate) fn apply(&self, g: &mut Geometry) -> Result<(), LoadError> {
        if self.is_all() {
            return Ok(());
        }
        // (A reader that made attributes of another length than its points has a fault; it is not for this to index with it.)
        if g.attrs().iter().any(|a| a.values.len() != g.positions().len()) {
            return Err(LoadError::Format("an attribute does not have a value for each point".into()));
        }
        match g {
            Geometry::Points(p) => {
                let keep = self.keep(p.positions.len(), "points", || Ok(p.positions.clone()))?;
                *p = p.subset(&keep);
                Ok(())
            }
            Geometry::Mesh(m) => match m.volume.clone() {
                Some(v) => {
                    let keep = self.keep(v.cell_count(), "cells", || Ok(v.centroids()))?;
                    let part = v.subset(&keep);
                    *m = part.surface(None);
                    m.volume = Some(Arc::new(part));
                    Ok(())
                }
                None => {
                    let keep = self.keep(m.indices.len() / 3, "triangles", || Ok(m.triangle_centers()))?;
                    *m = m.subset(&keep);
                    Ok(())
                }
            },
        }
    }
}

fn check(keep: Arc<Vec<u32>>, what: &str) -> Result<Arc<Vec<u32>>, LoadError> {
    if keep.is_empty() { Err(LoadError::Format(format!("no {what} are left in the part to read"))) } else { Ok(keep) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Select, load_frame_select, load_select};
    use kf_core::Topology;

    fn write(tag: &str, name: &str, text: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("kf-io-subset-{tag}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join(name);
        std::fs::write(&p, text).unwrap();
        p
    }

    /// A cloud of a 10 x 10 x 10 lattice with one value, each point's number.
    fn cloud(shift: f32) -> String {
        let mut s =
            "ply\nformat ascii 1.0\nelement vertex 1000\nproperty float x\nproperty float y\nproperty float z\nproperty float id\nend_header\n".to_string();
        for i in 0..1000 {
            s += &format!("{} {} {} {i}\n", (i % 10) as f32 + shift, (i / 10 % 10) as f32, (i / 100) as f32);
        }
        s
    }

    fn ids(g: &Geometry) -> Vec<f32> {
        g.attrs().iter().find(|a| a.name == "id").unwrap().values.clone()
    }

    #[test]
    fn every_nth_point_and_a_box_of_a_cloud() {
        let path = write("cloud", "c.ply", &cloud(0.0));
        let get = |sub: Subset| load_select(&path, &Select::all().with_subset(sub)).unwrap();
        assert_eq!(get(Subset::default()).positions().len(), 1000);
        let every = get(Subset::new(None, Thin::Every(10)));
        assert_eq!(ids(&every), (0..100).map(|i| (i * 10) as f32).collect::<Vec<_>>());
        // The box takes x 0 to 2 (three of ten), the other two whole: 300 points.
        let inside = get(Subset::new(Some([Vec3::new(-0.5, -1.0, -1.0), Vec3::new(2.5, 99.0, 99.0)]), Thin::All));
        assert_eq!(inside.positions().len(), 300);
        assert!(inside.positions().iter().all(|p| p.x <= 2.0));
        // Both: every second of those.
        let both = get(Subset::new(Some([Vec3::new(-0.5, -1.0, -1.0), Vec3::new(2.5, 99.0, 99.0)]), Thin::Every(2)));
        assert_eq!(both.positions().len(), 150);
        // Spaced: the number asked for, the same each time, and the data goes with the points.
        let spaced = get(Subset::new(None, Thin::Spaced(10)));
        assert_eq!(spaced.positions().len(), 100);
        assert_eq!(ids(&spaced), ids(&get(Subset::new(None, Thin::Spaced(10)))));
        let full = get(Subset::default());
        for (p, id) in spaced.positions().iter().zip(ids(&spaced)) {
            assert_eq!(*p, full.positions()[id as usize]);
        }
        // A box with nothing in it is an error, not an empty cloud.
        assert!(load_select(&path, &Select::all().with_subset(Subset::new(Some([Vec3::splat(50.0), Vec3::splat(60.0)]), Thin::All))).is_err());
        std::fs::remove_dir_all(path.parent().unwrap()).ok();
    }

    /// A binary cloud of the same points as `cloud`, with a colour, as little or big endian.
    fn binary_cloud(big: bool) -> Vec<u8> {
        let order = if big { "binary_big_endian" } else { "binary_little_endian" };
        let mut b = format!("ply\nformat {order} 1.0\nelement vertex 1000\nproperty float x\nproperty float y\nproperty float z\nproperty uchar red\nproperty uchar green\nproperty uchar blue\nproperty double id\nend_header\n").into_bytes();
        for i in 0..1000u32 {
            let xyz = [(i % 10) as f32, (i / 10 % 10) as f32, (i / 100) as f32 + (i % 7) as f32 * 0.01];
            for v in xyz {
                b.extend(if big { v.to_be_bytes() } else { v.to_le_bytes() });
            }
            b.extend([i as u8, 1, 2]);
            b.extend(if big { (i as f64).to_be_bytes() } else { (i as f64).to_le_bytes() });
        }
        b
    }

    #[test]
    fn a_binary_cloud_read_in_part_is_the_same_as_read_whole_and_cut() {
        let region = Some([Vec3::new(-0.5, 1.5, -1.0), Vec3::new(6.5, 99.0, 99.0)]);
        let thins = [Thin::All, Thin::Every(7), Thin::Spaced(5)];
        for big in [false, true] {
            let dir = std::env::temp_dir().join(format!("kf-io-part-{big}-{}", std::process::id()));
            std::fs::create_dir_all(&dir).unwrap();
            let path = dir.join("b.ply");
            std::fs::write(&path, binary_cloud(big)).unwrap();
            for region in [None, region] {
                for thin in thins {
                    let sub = Subset::new(region, thin);
                    if sub.is_all() {
                        continue;
                    }
                    // Streamed (what load_select does for a binary cloud) against the whole, then cut.
                    let part = load_select(&path, &Select::all().with_subset(sub.clone())).unwrap();
                    let mut whole = crate::ply::load(&path, &Select::all()).unwrap();
                    Subset::new(region, thin).apply(&mut whole).unwrap();
                    assert_eq!(part.positions(), whole.positions(), "{big} {region:?} {thin:?}");
                    let (Geometry::Points(a), Geometry::Points(b)) = (&part, &whole) else { panic!("points") };
                    assert_eq!(a.colors, b.colors);
                    assert_eq!(
                        a.attrs.iter().map(|x| (&x.name, &x.values)).collect::<Vec<_>>(),
                        b.attrs.iter().map(|x| (&x.name, &x.values)).collect::<Vec<_>>()
                    );
                }
            }
            // Only some attributes, and a second frame that takes the first's points.
            let select = Select::only(["id".to_string()]).with_subset(Subset::new(None, Thin::Spaced(4)));
            let g = load_select(&path, &select).unwrap();
            assert_eq!(g.attrs().len(), 1);
            let f = load_frame_select(&path, &Topology::of(&g), &select).unwrap();
            assert_eq!(f.positions, g.positions());
            // A box with nothing in it, and a file that ends early, are errors.
            assert!(load_select(&path, &Select::all().with_subset(Subset::new(Some([Vec3::splat(50.0), Vec3::splat(60.0)]), Thin::All))).is_err());
            let bytes = std::fs::read(&path).unwrap();
            std::fs::write(&path, &bytes[..bytes.len() - 5]).unwrap();
            assert!(load_select(&path, &Select::all().with_subset(Subset::new(None, Thin::Every(3)))).is_err());
            std::fs::remove_dir_all(&dir).ok();
        }
    }

    #[test]
    fn the_frames_of_a_sequence_keep_the_same_points_even_where_the_cloud_moved() {
        let first = write("seq", "a_0.ply", &cloud(0.0));
        let second = write("seq", "a_1.ply", &cloud(3.5));
        // A box that holds other points in the second frame: the points are the ones of the first.
        let select = Select::all().with_subset(Subset::new(Some([Vec3::new(-0.5, -1.0, -1.0), Vec3::new(2.5, 99.0, 99.0)]), Thin::Spaced(3)));
        let g = load_select(&first, &select).unwrap();
        let topology = Topology::of(&g);
        let f = load_frame_select(&second, &topology, &select).unwrap();
        assert_eq!(f.positions.len(), g.positions().len());
        let moved: Vec<f32> = f.attrs.iter().find(|a| a.name == "id").unwrap().values.clone();
        assert_eq!(moved, ids(&g));
        std::fs::remove_dir_all(first.parent().unwrap()).ok();
    }

    #[test]
    fn cells_of_a_volume_mesh_and_triangles_of_a_surface() {
        // Two tetrahedra side by side with a value on each cell and at each point.
        let vtk = "# vtk DataFile Version 3.0\nt\nASCII\nDATASET UNSTRUCTURED_GRID\nPOINTS 8 float\n0 0 0 1 0 0 0 1 0 0 0 1\n5 0 0 6 0 0 5 1 0 5 0 1\nCELLS 2 10\n4 0 1 2 3\n4 4 5 6 7\nCELL_TYPES 2\n10\n10\nCELL_DATA 2\nSCALARS c float 1\nLOOKUP_TABLE default\n7 8\nPOINT_DATA 8\nSCALARS p float 1\nLOOKUP_TABLE default\n0 1 2 3 4 5 6 7\n";
        let path = write("vol", "v.vtk", vtk);
        let get = |sub: Subset| load_select(&path, &Select::all().with_subset(sub)).unwrap();
        let Geometry::Mesh(all) = get(Subset::default()) else { panic!("mesh") };
        assert_eq!(all.volume.as_ref().unwrap().cell_count(), 2);
        // Every second cell: the first. Its points and its surface only.
        let Geometry::Mesh(first) = get(Subset::new(None, Thin::Every(2))) else { panic!("mesh") };
        let v = first.volume.as_ref().unwrap();
        assert_eq!((v.cell_count(), v.positions.len(), first.positions.len(), first.indices.len() / 3), (1, 4, 4, 4));
        assert_eq!(v.cell_attrs.iter().find(|a| a.name == "c").unwrap().values, [7.0]);
        assert!(first.attrs.iter().any(|a| a.name == "p"));
        // A box around the second only.
        let Geometry::Mesh(second) = get(Subset::new(Some([Vec3::new(4.0, -1.0, -1.0), Vec3::new(7.0, 2.0, 2.0)]), Thin::All)) else { panic!("mesh") };
        let v = second.volume.as_ref().unwrap();
        assert_eq!(v.cell_attrs.iter().find(|a| a.name == "c").unwrap().values, [8.0]);
        assert_eq!(v.point_attrs.iter().find(|a| a.name == "p").unwrap().values, [4.0, 5.0, 6.0, 7.0]);

        // Triangles: a strip of four, every second.
        let ply = "ply\nformat ascii 1.0\nelement vertex 6\nproperty float x\nproperty float y\nproperty float z\nelement face 4\nproperty list uchar int vertex_indices\nend_header\n0 0 0\n1 0 0\n0 1 0\n1 1 0\n0 2 0\n1 2 0\n3 0 1 2\n3 1 3 2\n3 2 3 4\n3 3 5 4\n";
        let path = write("tri", "s.ply", ply);
        let Geometry::Mesh(half) = load_select(&path, &Select::all().with_subset(Subset::new(None, Thin::Every(2)))).unwrap() else { panic!("mesh") };
        assert_eq!((half.indices.len() / 3, half.positions.len()), (2, 5));
        std::fs::remove_dir_all(path.parent().unwrap()).ok();
    }
}
