//! Which of the data in a file to read: a mesh with a hundred fields on it often needs three of them.
use kf_core::Geometry;
use std::collections::BTreeSet;
use crate::subset::Subset;
use std::sync::Arc;

/// What of a file is read: which attributes, and which of the points or cells. The positions and the connectivity of
/// what is read always are.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Select {
    pub attrs: Attrs,
    pub subset: Subset,
}

/// The attributes of a file that are read.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Attrs {
    /// All of them.
    #[default]
    All,
    /// These, by the names they have in the file (the three components of a vector are three names).
    Only(Arc<BTreeSet<String>>),
    /// None of them, but the names are written down: to find out what a file has without reading it.
    Scan(Names),
}

/// The names a scan came across, in the order of the file.
#[derive(Clone, Debug, Default)]
pub struct Names(Arc<std::sync::Mutex<Vec<String>>>);

impl PartialEq for Names {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}
impl Eq for Names {}

impl Names {
    fn note(&self, name: &str) {
        if let Ok(mut names) = self.0.lock()
            && !names.iter().any(|n| n == name)
        {
            names.push(name.to_string());
        }
    }

    pub(crate) fn list(&self) -> Vec<String> {
        self.0.lock().map(|n| n.clone()).unwrap_or_default()
    }
}

impl Select {
    /// All the attributes, and all the points and cells.
    pub fn all() -> Select {
        Select::default()
    }

    /// Only these attributes.
    pub fn only(names: impl IntoIterator<Item = String>) -> Select {
        Select { attrs: Attrs::Only(Arc::new(names.into_iter().collect())), subset: Subset::default() }
    }

    pub(crate) fn scan(names: Names) -> Select {
        Select { attrs: Attrs::Scan(names), subset: Subset::default() }
    }

    /// The same, reading only this part of the points or cells.
    pub fn with_subset(mut self, subset: Subset) -> Select {
        self.subset = subset;
        self
    }

    /// The names of the attributes that are read, unless it is all of them.
    pub fn names(&self) -> Option<&BTreeSet<String>> {
        match &self.attrs {
            Attrs::Only(names) => Some(names),
            _ => None,
        }
    }

    /// Whether the attribute of this name is read.
    pub fn wants(&self, name: &str) -> bool {
        match &self.attrs {
            Attrs::All => true,
            Attrs::Only(names) => names.contains(name),
            Attrs::Scan(seen) => {
                seen.note(name);
                false
            }
        }
    }

    /// Whether an attribute whose components are called `base`, `base_x`, `base_0` and so on may be wanted: for a reader
    /// that has one file or block for each and can leave it unread.
    pub fn wants_field(&self, base: &str) -> bool {
        match &self.attrs {
            Attrs::All => true,
            Attrs::Only(names) => names.iter().any(|n| n == base || n.strip_prefix(base).is_some_and(|rest| rest.starts_with('_'))),
            Attrs::Scan(seen) => {
                seen.note(base);
                false
            }
        }
    }

    /// Whether all the attributes are read.
    pub fn is_all(&self) -> bool {
        matches!(self.attrs, Attrs::All)
    }

    /// Leave out of a geometry what is not wanted (what a reader did not already skip).
    pub(crate) fn apply(&self, g: &mut Geometry) {
        if self.is_all() {
            return;
        }
        g.attrs_mut().retain(|a| self.wants(&a.name));
        if let Geometry::Mesh(m) = g
            && let Some(volume) = m.volume.as_mut()
        {
            let v = Arc::make_mut(volume);
            v.point_attrs.retain(|a| self.wants(&a.name));
            v.cell_attrs.retain(|a| self.wants(&a.name));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{attribute_names, load_select};

    fn write(tag: &str, name: &str, text: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("kf-io-select-{tag}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join(name);
        std::fs::write(&p, text).unwrap();
        p
    }

    #[test]
    fn only_the_attributes_asked_for_are_read_from_a_ply_and_vectors_still_get_a_magnitude() {
        let ply = "ply\nformat ascii 1.0\nelement vertex 2\nproperty float x\nproperty float y\nproperty float z\nproperty float t\nproperty float junk\nproperty float vx\nproperty float vy\nproperty float vz\nend_header\n0 0 0 1 9 3 4 0\n1 1 1 2 9 0 0 2\n";
        let path = write("ply", "a.ply", ply);
        assert_eq!(attribute_names(&path).unwrap(), ["t", "junk", "vx", "vy", "vz"]);
        let names = |s: &Select| load_select(&path, s).unwrap().attrs().iter().map(|a| a.name.clone()).collect::<Vec<_>>();
        assert_eq!(names(&Select::all()), ["t", "junk", "vx", "vy", "vz", "v magnitude"]);
        assert_eq!(names(&Select::only(["t".to_string()])), ["t"]);
        assert_eq!(names(&Select::only(["vx", "vy", "vz"].map(String::from))), ["vx", "vy", "vz", "v magnitude"]);
        assert!(names(&Select::only([])).is_empty());
        // What is read has its values.
        let g = load_select(&path, &Select::only(["t".to_string()])).unwrap();
        assert_eq!(g.attrs()[0].values, [1.0, 2.0]);
        std::fs::remove_dir_all(path.parent().unwrap()).ok();
    }
}
