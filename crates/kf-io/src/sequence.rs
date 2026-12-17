//! Detecting numbered file sequences (`frame_0001.ply`, `frame_0002.ply`, ...).
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, PartialEq)]
pub struct FrameFile {
    /// The number parsed from the file name (0 for standalone files).
    pub number: i64,
    pub path: PathBuf,
}

#[derive(Clone, Debug)]
pub struct Group {
    pub name: String,
    /// Sorted by number. A standalone file is a group of one.
    pub frames: Vec<FrameFile>,
}

pub fn is_supported(p: &Path) -> bool {
    crate::foam::case_of(p).is_some()
        || crate::ensight::case_of(p).is_some()
        || crate::su2_solution::is_solution(p)
        || matches!(
            p.extension().and_then(|e| e.to_str()).map(str::to_ascii_lowercase).as_deref(),
            Some("stl" | "ply" | "vtk" | "vtu" | "vtp" | "vti" | "vts" | "vtr" | "pvtu" | "pvtp" | "pvti" | "pvts" | "pvtr" | "pvd" | "obj" | "msh" | "su2")
        )
}

/// Leave out the files that are pieces of a parallel file (`.pvtu`, `.pvti`, ...) among them: the parallel file stands for
/// them, and opened as well they would show the same data again (and run together as a sequence of their own).
fn without_pieces(files: Vec<PathBuf>) -> Vec<PathBuf> {
    let name = |p: &Path| std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
    let pieces: std::collections::HashSet<PathBuf> = files.iter().flat_map(|f| crate::vtu::pieces_of(f)).map(|p| name(&p)).collect();
    if pieces.is_empty() {
        return files;
    }
    files.into_iter().filter(|f| !pieces.contains(&name(f))).collect()
}

/// Replace directories by the supported files they contain. The pieces of a parallel file are left out when the
/// parallel file is there too, as ParaView does in its file dialog.
pub fn expand_dirs(paths: Vec<PathBuf>) -> Vec<PathBuf> {
    let mut out = vec![];
    for p in paths {
        if p.is_dir() {
            // An OpenFOAM case is one dataset, whatever it holds. (So is a time directory of one, and the time
            // directories a dataset was saved with come back as the one case.)
            if let Some(case) = crate::foam::case_of(&p) {
                if !out.contains(&case) {
                    out.push(case);
                }
                continue;
            }
            let mut files: Vec<PathBuf> = std::fs::read_dir(&p)
                .map(|rd| rd.filter_map(|e| e.ok().map(|e| e.path())).filter(|p| p.is_file() && is_supported(p)).collect())
                .unwrap_or_default();
            files.sort();
            out.extend(files);
        } else {
            // (The `.foam` file stands for its case.)
            match crate::foam::case_of(&p) {
                Some(case) => out.push(case),
                None => out.push(p),
            }
        }
    }
    without_pieces(out)
}

/// The frames of a ParaView collection: the files it lists, one for each time.
fn collection_group(path: &Path) -> Option<Group> {
    let files = crate::vtu::collection(path).ok().filter(|f| !f.is_empty())?;
    let name = path.file_stem().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let numbers = crate::foam::numbers(&files);
    Some(Group { name, frames: files.into_iter().zip(numbers).map(|((_, path), number)| FrameFile { number, path }).collect() })
}

/// The frames of an OpenFOAM case: its time directories (the case itself if there are none).
fn foam_group(case: &Path) -> Group {
    let times = crate::foam::times(case);
    let name = case.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    if times.is_empty() {
        return Group { name, frames: vec![FrameFile { number: 0, path: case.to_path_buf() }] };
    }
    let numbers = crate::foam::numbers(&times);
    Group { name, frames: times.into_iter().zip(numbers).map(|((_, path), number)| FrameFile { number, path }).collect() }
}

/// Split the stem into (prefix, trailing number).
fn split_number(stem: &str) -> Option<(&str, i64)> {
    let digits = stem.bytes().rev().take_while(u8::is_ascii_digit).count();
    if digits == 0 {
        return None;
    }
    let (prefix, num) = stem.split_at(stem.len() - digits);
    Some((prefix, num.parse().ok()?))
}

type Key = (PathBuf, String, String); // (dir, prefix, extension)

fn key_of(path: &Path) -> Option<(Key, i64)> {
    let stem = path.file_stem()?.to_str()?;
    let (prefix, n) = split_number(stem)?;
    let ext = path.extension()?.to_str()?.to_ascii_lowercase();
    Some(((path.parent()?.to_path_buf(), prefix.to_string(), ext), n))
}

fn group_name(prefix: &str, fallback: &Path) -> String {
    let p = prefix.trim_end_matches(['_', '-', '.', ' ']);
    if p.is_empty() { fallback.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default() } else { p.to_string() }
}

/// Group files into sequences; files without a trailing number stand alone.
pub fn group(paths: &[PathBuf]) -> Vec<Group> {
    let mut seqs: BTreeMap<Key, Vec<FrameFile>> = BTreeMap::new();
    let mut singles = vec![];
    let mut cases = vec![];
    let mut seen_cases: Vec<PathBuf> = vec![];
    for p in paths {
        if p.is_dir()
            && let Some(case) = crate::foam::case_of(p)
        {
            if !seen_cases.contains(&case) {
                cases.push(foam_group(&case));
                seen_cases.push(case);
            }
            continue;
        }
        if let Some((case, _)) = crate::ensight::case_of(p) {
            // (Each of the steps of a case is the case.)
            if !seen_cases.contains(&case) {
                let frames = crate::ensight::frames(&case);
                let numbers = crate::foam::numbers(&frames);
                let name = case.file_stem().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                cases.push(Group { name, frames: frames.into_iter().zip(numbers).map(|((_, path), number)| FrameFile { number, path }).collect() });
                seen_cases.push(case);
            }
            continue;
        }
        if p.extension().is_some_and(|e| e.eq_ignore_ascii_case("pvd"))
            && let Some(g) = collection_group(p)
        {
            cases.push(g);
            continue;
        }
        match key_of(p) {
            Some((k, n)) => seqs.entry(k).or_default().push(FrameFile { number: n, path: p.clone() }),
            None => singles.push(Group {
                name: p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(),
                frames: vec![FrameFile { number: 0, path: p.clone() }],
            }),
        }
    }
    let mut out: Vec<Group> = seqs
        .into_iter()
        .map(|((_, prefix, _), mut frames)| {
            frames.sort_by(|a, b| a.number.cmp(&b.number).then_with(|| a.path.cmp(&b.path)));
            frames.dedup_by(|a, b| a.path == b.path);
            let name = if frames.len() == 1 {
                frames[0].path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
            } else {
                group_name(&prefix, &frames[0].path)
            };
            Group { name, frames }
        })
        .collect();
    out.extend(singles);
    out.extend(cases);
    out
}

/// For one numbered file, every file of the same sequence in its folder (itself included), sorted by number.
pub fn sequence_of(path: &Path) -> Option<Group> {
    // (The steps of an EnSight case are found again by the case, not by their names.)
    if crate::ensight::case_of(path).is_some() {
        return None;
    }
    if path.is_dir() {
        return crate::foam::case_of(path).map(|c| foam_group(&c));
    }
    let (key, _) = key_of(path)?;
    let siblings: Vec<PathBuf> = std::fs::read_dir(&key.0)
        .ok()?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| is_supported(p) && key_of(p).is_some_and(|(k, _)| k == key))
        .collect();
    group(&siblings).into_iter().next()
}

/// For one numbered file, find its siblings in the same folder (>= 2 files in total).
pub fn find_siblings(path: &Path) -> Option<Group> {
    sequence_of(path).filter(|g| g.frames.len() >= 2)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_format_that_can_be_read_is_supported() {
        for f in
            ["a.stl", "a.ply", "a.obj", "a.vtk", "a.vtu", "a.vtp", "a.vti", "a.vts", "a.vtr", "a.pvtu", "a.pvtp", "a.pvd", "a.msh", "a.su2", "a.case", "a.CASE"]
        {
            assert!(is_supported(Path::new(f)), "{f}");
        }
        assert!(!is_supported(Path::new("a.txt")));
    }

    #[test]
    fn the_time_directories_a_case_was_saved_with_open_as_the_one_case() {
        let case = std::env::temp_dir().join(format!("kf_foam_times_{}", std::process::id())).join("rbc");
        std::fs::create_dir_all(case.join("constant").join("polyMesh")).unwrap();
        std::fs::write(case.join("constant").join("polyMesh").join("points"), "x").unwrap();
        let times: Vec<PathBuf> = ["0", "1", "10"].iter().map(|t| case.join(t)).collect();
        for t in &times {
            std::fs::create_dir_all(t).unwrap();
            std::fs::write(t.join("T"), "x").unwrap();
        }
        // What a dataset keeps of its frames (a removal that is undone, a session that is restored).
        assert_eq!(expand_dirs(times.clone()), vec![case.clone()]);
        assert_eq!(expand_dirs(vec![case.clone()]), vec![case.clone()]);
        let groups = group(&times);
        assert_eq!(groups.len(), 1, "one dataset");
        assert_eq!(groups[0].frames.iter().map(|f| f.number).collect::<Vec<_>>(), [0, 1, 10]);
        assert!(times.iter().all(|t| is_supported(t)));
        let _ = std::fs::remove_dir_all(case.parent().unwrap());
    }

    #[test]
    fn the_pieces_of_a_parallel_file_are_not_opened_besides_it() {
        let dir = std::env::temp_dir().join(format!("kf_pieces_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        for f in ["p_0.vtu", "p_1.vtu", "other.vtu", "q_0.vtu", "q_1.vtu"] {
            std::fs::write(dir.join(f), "x").unwrap();
        }
        let parallel = |ty: &str, files: &[&str]| {
            let pieces: String = files.iter().map(|f| format!("<Piece Source=\"{f}\"/>")).collect();
            format!("<VTKFile type=\"P{ty}\"><P{ty} GhostLevel=\"0\">{pieces}</P{ty}></VTKFile>")
        };
        std::fs::write(dir.join("p.pvtu"), parallel("UnstructuredGrid", &["p_0.vtu", "p_1.vtu"])).unwrap();
        let names = |v: Vec<PathBuf>| v.iter().map(|p| p.file_name().unwrap().to_str().unwrap().to_string()).collect::<Vec<_>>();
        // A folder: the pieces of `p.pvtu` stay out; `q_0` and `q_1` have no parallel file, and stay.
        assert_eq!(names(expand_dirs(vec![dir.clone()])), ["other.vtu", "p.pvtu", "q_0.vtu", "q_1.vtu"]);
        // Selected one by one, the same.
        let all: Vec<PathBuf> = ["p_0.vtu", "p.pvtu", "p_1.vtu", "other.vtu"].iter().map(|f| dir.join(f)).collect();
        assert_eq!(names(expand_dirs(all)), ["p.pvtu", "other.vtu"]);
        // A piece on its own is still opened.
        assert_eq!(names(expand_dirs(vec![dir.join("p_0.vtu")])), ["p_0.vtu"]);
        // Every kind of parallel file names its pieces.
        for (ty, ext) in [("ImageData", "pvti"), ("StructuredGrid", "pvts"), ("RectilinearGrid", "pvtr"), ("PolyData", "pvtp")] {
            let path = dir.join(format!("x.{ext}"));
            std::fs::write(&path, parallel(ty, &["a.piece", "b.piece"])).unwrap();
            assert_eq!(names(crate::vtu::pieces_of(&path)), ["a.piece", "b.piece"], "{ext}");
        }
        assert!(crate::vtu::pieces_of(&dir.join("other.vtu")).is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn splits_trailing_numbers() {
        assert_eq!(split_number("frame_0042"), Some(("frame_", 42)));
        assert_eq!(split_number("a1b2"), Some(("a1b", 2)));
        assert_eq!(split_number("model"), None);
    }

    #[test]
    fn a_sequence_is_found_again_with_the_files_that_came_later() {
        let dir = std::env::temp_dir().join(format!("kf_seq_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        for n in [1, 2] {
            std::fs::write(dir.join(format!("f_{n}.ply")), "x").unwrap();
        }
        std::fs::write(dir.join("other_1.ply"), "x").unwrap();
        assert_eq!(sequence_of(&dir.join("f_1.ply")).unwrap().frames.len(), 2);
        std::fs::write(dir.join("f_3.ply"), "x").unwrap();
        assert_eq!(sequence_of(&dir.join("f_1.ply")).unwrap().frames.iter().map(|f| f.number).collect::<Vec<_>>(), vec![1, 2, 3]);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn groups_and_sorts_numerically() {
        let p = |s: &str| PathBuf::from(s);
        let g = group(&[p("/d/f_10.ply"), p("/d/f_2.ply"), p("/d/f_1.ply"), p("/d/other.stl"), p("/d/g_1.ply"), p("/e/f_3.ply")]);
        assert_eq!(g.len(), 4);
        let f = g.iter().find(|g| g.frames.len() == 3).unwrap();
        assert_eq!(f.name, "f");
        assert_eq!(f.frames.iter().map(|x| x.number).collect::<Vec<_>>(), vec![1, 2, 10]);
        assert!(g.iter().any(|g| g.name == "other.stl" && g.frames.len() == 1));
        assert!(g.iter().any(|g| g.name == "g_1.ply"));
    }
}
