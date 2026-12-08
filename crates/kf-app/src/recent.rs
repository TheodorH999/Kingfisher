//! The list of recently opened files and folders, kept in a small JSON file next to the session.
use std::path::{Path, PathBuf};

/// How many entries are remembered.
pub const MAX_RECENT: usize = 12;

/// Put `opened` at the front of `list` (most recent first), without duplicates, keeping at most
/// [`MAX_RECENT`] entries. Several paths opened together keep their order.
pub fn push(list: &mut Vec<PathBuf>, opened: &[PathBuf]) {
    for p in opened.iter().rev() {
        list.retain(|q| q != p);
        list.insert(0, p.clone());
    }
    list.truncate(MAX_RECENT);
}

/// Where the list is stored: beside the session file.
pub fn path() -> Option<PathBuf> {
    crate::persist::session_path().map(|p| p.with_file_name("recent.json"))
}

pub fn load(path: &Path) -> Vec<PathBuf> {
    let Ok(text) = std::fs::read_to_string(path) else { return vec![] };
    let mut list: Vec<PathBuf> = serde_json::from_str(&text).unwrap_or_default();
    list.truncate(MAX_RECENT);
    list
}

pub fn save(path: &Path, list: &[PathBuf]) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    std::fs::write(path, serde_json::to_string_pretty(list).map_err(std::io::Error::other)?)
}

/// A short label for a menu: the name, and the folder it lies in.
pub fn label(p: &Path) -> String {
    let name = p.file_name().map_or_else(|| p.display().to_string(), |n| n.to_string_lossy().into_owned());
    match p.parent().and_then(|d| d.file_name()) {
        Some(dir) => format!("{name}  —  {}", dir.to_string_lossy()),
        None => name,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(s: &str) -> PathBuf {
        PathBuf::from(s)
    }

    #[test]
    fn newest_comes_first_without_duplicates_and_the_list_is_capped() {
        let mut l = vec![];
        push(&mut l, &[p("/a")]);
        push(&mut l, &[p("/b"), p("/c")]);
        assert_eq!(l, vec![p("/b"), p("/c"), p("/a")], "files opened together keep their order");
        push(&mut l, &[p("/a")]);
        assert_eq!(l, vec![p("/a"), p("/b"), p("/c")], "reopening moves to the front");
        for i in 0..30 {
            push(&mut l, &[p(&format!("/f{i}"))]);
        }
        assert_eq!(l.len(), MAX_RECENT);
        assert_eq!(l[0], p("/f29"));
    }

    #[test]
    fn the_list_survives_a_round_trip_and_garbage_gives_an_empty_list() {
        let dir = std::env::temp_dir().join(format!("kf-recent-{}", std::process::id()));
        let file = dir.join("recent.json");
        assert!(load(&file).is_empty(), "missing file");
        save(&file, &[p("/x/y.ply"), p("/z")]).unwrap();
        assert_eq!(load(&file), vec![p("/x/y.ply"), p("/z")]);
        std::fs::write(&file, "not json").unwrap();
        assert!(load(&file).is_empty());
        std::fs::remove_dir_all(dir).ok();
        assert_eq!(label(&p("/data/run1/frame_001.ply")), "frame_001.ply  —  run1");
        assert_eq!(label(&p("/")), "/");
    }
}
