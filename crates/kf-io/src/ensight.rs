//! EnSight Gold cases (`.case` with its geometry and variable files, text or "C Binary").
//!
//! Parts of unstructured elements (triangles, quadrilaterals, tetrahedra, pyramids, prisms, hexahedra, polygons and
//! polyhedra) and structured blocks are read, with scalars, vectors and tensors per node and per element. Elements with
//! nodes on their edges are cut into linear ones (see `highorder`; pyramids show their corners); polyhedra are cut into pieces as for OpenFOAM. Only the elements
//! of the highest dimension are shown (the boundary parts of a volume mesh would lie on its surface). The time
//! steps of the case are its frames, and a frame of a case with more than one is named `file.case#step`.
use crate::LoadError;
use crate::vtk::{Cells, Section, build, push_components};
use glam::Vec3;
use kf_core::Geometry;
use rustc_hash::FxHashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

fn err<T>(s: impl Into<String>) -> Result<T, LoadError> {
    Err(LoadError::Format(format!("EnSight: {}", s.into())))
}

// ---- the case file ----

#[derive(Debug, Default)]
struct TimeSet {
    steps: usize,
    start: i64,
    increment: i64,
    numbers: Vec<i64>,
    values: Vec<f64>,
}

#[derive(Debug)]
struct Var {
    /// Values per entry: 1, 3, 6 (a symmetric tensor) or 9.
    ncomp: usize,
    per_node: bool,
    name: String,
    time_set: Option<i64>,
    file: String,
}

#[derive(Debug, Default)]
struct Case {
    geometry: Option<(Option<i64>, String)>,
    vars: Vec<Var>,
    sets: Vec<(i64, TimeSet)>,
}

impl Case {
    fn set(&self, n: i64) -> Option<&TimeSet> {
        self.sets.iter().find(|(k, _)| *k == n).map(|(_, s)| s)
    }

    /// The set the frames follow: of those the files refer to, the one with the most steps.
    fn frame_set(&self) -> Option<(i64, &TimeSet)> {
        let used = self.geometry.iter().filter_map(|g| g.0).chain(self.vars.iter().filter_map(|v| v.time_set));
        used.filter_map(|n| self.set(n).map(|s| (n, s))).max_by_key(|(_, s)| s.steps)
    }
}

fn parse_case(text: &str) -> Case {
    let mut case = Case::default();
    let mut section = String::new();
    let mut current: Option<usize> = None;
    let mut continued = false;
    for raw in text.lines() {
        let line = raw.split('#').next().unwrap_or("").trim();
        if line.is_empty() {
            continue;
        }
        let Some((key, value)) = line.split_once(':') else {
            // A list of times that goes on over several lines.
            if continued && let Some(i) = current {
                case.sets[i].1.values.extend(line.split_whitespace().filter_map(|w| w.parse::<f64>().ok()));
            } else if !line.contains(' ') || line.chars().all(|c| c.is_ascii_uppercase() || c == ' ') {
                section = line.to_ascii_uppercase();
            }
            continue;
        };
        let (key, value) = (key.trim().to_ascii_lowercase(), value.trim());
        continued = false;
        let words: Vec<&str> = value.split_whitespace().collect();
        match section.as_str() {
            "GEOMETRY" if key == "model" => {
                // `[time set [file set]] file [change_coords_only]`
                let mut at = 0;
                let mut ts = None;
                while at < 2 && words.len() > at + 1 && words[at].parse::<i64>().is_ok() {
                    if at == 0 {
                        ts = words[0].parse().ok();
                    }
                    at += 1;
                }
                if let Some(f) = words.get(at) {
                    case.geometry = Some((ts, f.to_string()));
                }
            }
            "VARIABLE" => {
                let ncomp = match key.split(" per ").next().unwrap_or("") {
                    "scalar" => 1,
                    "vector" => 3,
                    "tensor symm" => 6,
                    "tensor asym" => 9,
                    _ => continue,
                };
                let per_node = key.ends_with("per node");
                if !per_node && !key.ends_with("per element") {
                    continue;
                }
                let mut at = 0;
                let mut ts = None;
                while at < 2 && words.len() > at + 2 && words[at].parse::<i64>().is_ok() {
                    if at == 0 {
                        ts = words[0].parse().ok();
                    }
                    at += 1;
                }
                if words.len() >= at + 2 {
                    case.vars.push(Var { ncomp, per_node, name: words[at].to_string(), time_set: ts, file: words[at + 1].to_string() });
                }
            }
            "TIME" => match key.as_str() {
                "time set" => {
                    let n = words.first().and_then(|w| w.parse().ok()).unwrap_or(1);
                    case.sets.push((n, TimeSet { increment: 1, ..Default::default() }));
                    current = Some(case.sets.len() - 1);
                }
                "number of steps" => {
                    if let Some(i) = current {
                        case.sets[i].1.steps = words.first().and_then(|w| w.parse().ok()).unwrap_or(0);
                    }
                }
                "filename start number" => {
                    if let Some(i) = current {
                        case.sets[i].1.start = words.first().and_then(|w| w.parse().ok()).unwrap_or(0);
                    }
                }
                "filename increment" => {
                    if let Some(i) = current {
                        case.sets[i].1.increment = words.first().and_then(|w| w.parse().ok()).unwrap_or(1);
                    }
                }
                "filename numbers" => {
                    if let Some(i) = current {
                        case.sets[i].1.numbers.extend(words.iter().filter_map(|w| w.parse::<i64>().ok()));
                    }
                }
                "time values" => {
                    if let Some(i) = current {
                        case.sets[i].1.values.extend(words.iter().filter_map(|w| w.parse::<f64>().ok()));
                        continued = true;
                    }
                }
                _ => {}
            },
            _ => {}
        }
    }
    for (_, s) in &mut case.sets {
        if s.steps == 0 {
            s.steps = s.values.len().max(s.numbers.len());
        }
    }
    case
}

/// The file name for a step of a time set: the run of `*` is the step's number, with as many digits.
fn file_name(pattern: &str, set: Option<&TimeSet>, step: usize) -> String {
    let Some(set) = set else { return pattern.to_string() };
    let step = step.min(set.steps.saturating_sub(1));
    let number = set.numbers.get(step).copied().unwrap_or(set.start + step as i64 * set.increment);
    let Some(first) = pattern.find('*') else { return pattern.to_string() };
    let width = pattern[first..].chars().take_while(|&c| c == '*').count();
    format!("{}{number:0width$}{}", &pattern[..first], &pattern[first + width..])
}

/// A case file, or one of its time steps (`file.case#3`): the case file and the step.
pub fn case_of(path: &Path) -> Option<(PathBuf, usize)> {
    let name = path.file_name()?.to_str()?;
    if name.to_ascii_lowercase().ends_with(".case") {
        return Some((path.to_path_buf(), 0));
    }
    let (file, step) = name.rsplit_once('#')?;
    file.to_ascii_lowercase().ends_with(".case").then(|| Some((path.with_file_name(file), step.parse().ok()?)))?
}

/// The frames of a case: one for each time step, with its time. A case of one step is its file itself.
pub fn frames(case: &Path) -> Vec<(f64, PathBuf)> {
    let Ok(text) = std::fs::read(case).map(|b| String::from_utf8_lossy(&b).into_owned()) else { return vec![] };
    let parsed = parse_case(&text);
    match parsed.frame_set() {
        Some((_, s)) if s.steps > 1 => {
            let name = case.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            (0..s.steps).map(|k| (s.values.get(k).copied().unwrap_or(k as f64), case.with_file_name(format!("{name}#{k}")))).collect()
        }
        _ => vec![(0.0, case.to_path_buf())],
    }
}

// ---- reading the geometry and variable files ----

enum Mode<'a> {
    Text { lines: Vec<&'a str>, at: usize },
    Binary { b: &'a [u8], pos: usize, big: bool },
}

struct Src<'a>(Mode<'a>);

impl<'a> Src<'a> {
    /// A file read as text or as bytes: as the geometry file was, if that is known.
    fn new(b: &'a [u8], text: &'a str, binary: Option<(bool, bool)>) -> Self {
        let is_binary = binary.map_or_else(|| b.len() >= 8 && b[..8].eq_ignore_ascii_case(b"C Binary"), |m| m.0);
        if is_binary { Src(Mode::Binary { b, pos: 0, big: binary.is_some_and(|m| m.1) }) } else { Src(Mode::Text { lines: text.lines().collect(), at: 0 }) }
    }

    fn binary(&self) -> bool {
        matches!(self.0, Mode::Binary { .. })
    }

    /// Whether a binary file has its numbers the big-endian way.
    fn big(&self) -> bool {
        matches!(self.0, Mode::Binary { big: true, .. })
    }

    /// The next line of text (80 characters in a binary file); `None` at the end.
    fn text(&mut self) -> Option<String> {
        match &mut self.0 {
            Mode::Text { lines, at } => {
                while *at < lines.len() {
                    let l = lines[*at].trim();
                    *at += 1;
                    if !l.is_empty() {
                        return Some(l.to_string());
                    }
                }
                None
            }
            Mode::Binary { b, pos, .. } => {
                let s = b.get(*pos..*pos + 80)?;
                *pos += 80;
                Some(String::from_utf8_lossy(s).trim_matches(|c: char| c == '\0' || c.is_whitespace()).to_string())
            }
        }
    }

    fn ints(&mut self, n: usize) -> Result<Vec<i32>, LoadError> {
        match &mut self.0 {
            Mode::Text { .. } => {
                self.tokens(n)?.into_iter().map(|t| t.parse::<i32>().or_else(|_| err(format!("an integer was expected, found '{t}'")))).collect()
            }
            Mode::Binary { b, pos, big } => {
                let Some(s) = b.get(*pos..*pos + 4 * n) else { return err("the file ends too soon") };
                *pos += 4 * n;
                Ok(s.as_chunks::<4>().0.iter().map(|c| if *big { i32::from_be_bytes(*c) } else { i32::from_le_bytes(*c) }).collect())
            }
        }
    }

    fn floats(&mut self, n: usize) -> Result<Vec<f32>, LoadError> {
        match &mut self.0 {
            Mode::Text { .. } => {
                self.tokens(n)?.into_iter().map(|t| t.parse::<f32>().or_else(|_| err(format!("a number was expected, found '{t}'")))).collect()
            }
            Mode::Binary { b, pos, big } => {
                let Some(s) = b.get(*pos..*pos + 4 * n) else { return err("the file ends too soon") };
                *pos += 4 * n;
                Ok(s.as_chunks::<4>().0.iter().map(|c| if *big { f32::from_be_bytes(*c) } else { f32::from_le_bytes(*c) }).collect())
            }
        }
    }

    /// `n` words from the lines of a text file (a line is used up once one of its words is taken).
    fn tokens(&mut self, n: usize) -> Result<Vec<&'a str>, LoadError> {
        let Mode::Text { lines, at } = &mut self.0 else { return err("no text") };
        let mut out = Vec::with_capacity(crate::reserve(n, lines.len().saturating_sub(*at)));
        while out.len() < n {
            let Some(l) = lines.get(*at) else { return err("the file ends too soon") };
            *at += 1;
            out.extend(l.split_whitespace());
        }
        out.truncate(n);
        Ok(out)
    }

    /// The part number that follows `part`; a binary file that gives an absurd one is written the other way round.
    fn part_number(&mut self) -> Result<i32, LoadError> {
        if let Mode::Binary { b, pos, big } = &mut self.0
            && let Some(s) = b.get(*pos..*pos + 4)
        {
            let v = i32::from_le_bytes(s.try_into().expect("four"));
            if !(0..=1_000_000).contains(&v) {
                *big = true;
            }
        }
        Ok(self.ints(1)?[0])
    }
}

/// What the elements of a block of a part are, and where their cells are.
#[derive(Clone)]
enum Outs {
    One,
    Zero,
    /// A polyhedron is cut into several cells.
    Many(Vec<u32>),
}

#[derive(Clone)]
struct Block {
    /// The element type without a ghost mark, or `block`.
    ty: String,
    count: usize,
    first_cell: usize,
    outs: Outs,
}

struct Part {
    number: i32,
    first_point: usize,
    points: usize,
    blocks: Vec<Block>,
}

struct Geo {
    points: Vec<Vec3>,
    cells: Cells,
    parts: Vec<Part>,
    /// How the file stores numbers: whether it is binary and then whether big-endian (the variable files follow).
    mode: (bool, bool),
}

/// Elements as read, before it is known which of them are shown.
struct Raw {
    ty: String,
    count: usize,
    /// For an element type with a fixed number of nodes: those nodes as indices of all the points; for polygons the
    /// points of all of them one after the other, and `sizes` how many each has; for polyhedra `faces` how many
    /// faces each has and `sizes` how many nodes each face has.
    conn: Vec<u32>,
    sizes: Vec<u32>,
    faces: Vec<u32>,
    block: Option<[usize; 3]>,
}

/// The VTK type of an element type, its node count in the file, how many of its nodes are kept (all, but for the line
/// of three nodes) and its dimension. The elements with nodes on their edges are VTK's quadratic types, whose order of
/// nodes is the same (see `highorder`).
fn element(ty: &str) -> Option<(u8, usize, usize, u8)> {
    Some(match ty {
        "point" => (1, 1, 1, 0),
        "bar2" => (3, 2, 2, 1),
        "bar3" => (3, 3, 2, 1),
        "tria3" => (5, 3, 3, 2),
        "tria6" => (22, 6, 6, 2),
        "quad4" => (9, 4, 4, 2),
        "quad8" => (23, 8, 8, 2),
        "tetra4" => (10, 4, 4, 3),
        "tetra10" => (24, 10, 10, 3),
        "pyramid5" => (14, 5, 5, 3),
        "pyramid13" => (27, 13, 13, 3),
        "penta6" => (13, 6, 6, 3),
        "penta15" => (26, 15, 15, 3),
        "hexa8" => (12, 8, 8, 3),
        "hexa20" => (25, 20, 20, 3),
        _ => return None,
    })
}

fn dimension_of(r: &Raw) -> u8 {
    match r.ty.as_str() {
        "nsided" => 2,
        "nfaced" => 3,
        "block" => r.block.map_or(0, |d| d.iter().filter(|&&n| n > 1).count() as u8),
        t => element(t).map_or(0, |e| e.3),
    }
}

fn read_geometry(path: &Path) -> Result<Geo, LoadError> {
    let bytes = std::fs::read(path)?;
    let text = if bytes.starts_with(b"C Binary") { String::new() } else { String::from_utf8_lossy(&bytes).into_owned() };
    let mut src = Src::new(&bytes, &text, None);
    // Two lines of description (a binary file has the line that says it is one before them).
    for _ in 0..if src.binary() { 3 } else { 2 } {
        src.text();
    }
    let (mut node_ids, mut element_ids) = (false, false);
    let mut points: Vec<Vec3> = vec![];
    let mut parts: Vec<(Part, Vec<Raw>)> = vec![];
    while let Some(line) = src.text() {
        let key = line.to_ascii_lowercase();
        let words: Vec<&str> = key.split_whitespace().collect();
        match words.first().copied().unwrap_or("") {
            "node" if words.get(1) == Some(&"id") => node_ids = matches!(words.get(2), Some(&"given" | &"ignore")),
            "element" if words.get(1) == Some(&"id") => element_ids = matches!(words.get(2), Some(&"given" | &"ignore")),
            "extents" => {
                src.floats(6)?;
            }
            "part" => {
                let number = src.part_number()?;
                src.text();
                parts.push((Part { number, first_point: points.len(), points: 0, blocks: vec![] }, vec![]));
            }
            "coordinates" => {
                let Some((part, _)) = parts.last_mut() else { return err("coordinates outside a part") };
                let n = src.ints(1)?[0].max(0) as usize;
                if node_ids {
                    src.ints(n)?;
                }
                let (x, y, z) = (src.floats(n)?, src.floats(n)?, src.floats(n)?);
                points.extend((0..n).map(|i| Vec3::new(x[i], y[i], z[i])));
                part.points = n;
            }
            "block" => {
                let Some((part, raws)) = parts.last_mut() else { return err("a block outside a part") };
                let d = src.ints(3)?;
                let dims = [d[0].max(0) as usize, d[1].max(0) as usize, d[2].max(0) as usize];
                let n = crate::grid::points_in(dims)?;
                if words.contains(&"uniform") {
                    let (o, s) = (src.floats(3)?, src.floats(3)?);
                    points.extend(crate::grid::regular_points(
                        dims,
                        [0; 3],
                        [o[0] as f64, o[1] as f64, o[2] as f64],
                        [s[0] as f64, s[1] as f64, s[2] as f64],
                        None,
                    ));
                } else if words.contains(&"rectilinear") {
                    let (x, y, z) = (src.floats(dims[0])?, src.floats(dims[1])?, src.floats(dims[2])?);
                    points.extend(crate::grid::axes_points(&x, &y, &z));
                } else {
                    let (x, y, z) = (src.floats(n)?, src.floats(n)?, src.floats(n)?);
                    points.extend((0..n).map(|i| Vec3::new(x[i], y[i], z[i])));
                }
                if words.contains(&"iblanked") {
                    src.ints(n)?;
                }
                part.points = n;
                raws.push(Raw { ty: "block".into(), count: crate::grid::cell_count(dims), conn: vec![], sizes: vec![], faces: vec![], block: Some(dims) });
            }
            other => {
                let ty = other.strip_prefix("g_").unwrap_or(other).to_string();
                let ghost = other.starts_with("g_");
                let Some((part, raws)) = parts.last_mut() else { return err(format!("'{line}' outside a part")) };
                let n = src.ints(1)?[0].max(0) as usize;
                if element_ids {
                    src.ints(n)?;
                }
                let base = part.first_point as u32;
                let local = |v: &[i32]| -> Vec<u32> { v.iter().map(|&i| base + (i.max(1) as u32 - 1)).collect() };
                let mut raw = Raw { ty: ty.clone(), count: n, conn: vec![], sizes: vec![], faces: vec![], block: None };
                if let Some((_, npe, corners, _)) = element(&ty) {
                    let v = src.ints(n * npe)?;
                    raw.conn = local(&v).chunks(npe).flat_map(|c| c[..corners].to_vec()).collect();
                } else if ty == "nsided" {
                    raw.sizes = src.ints(n)?.iter().map(|&s| s.max(0) as u32).collect();
                    let total: u32 = raw.sizes.iter().sum();
                    raw.conn = local(&src.ints(total as usize)?);
                } else if ty == "nfaced" {
                    raw.faces = src.ints(n)?.iter().map(|&s| s.max(0) as u32).collect();
                    let nfaces: u32 = raw.faces.iter().sum();
                    raw.sizes = src.ints(nfaces as usize)?.iter().map(|&s| s.max(0) as u32).collect();
                    let total: u32 = raw.sizes.iter().sum();
                    raw.conn = local(&src.ints(total as usize)?);
                } else {
                    return err(format!("the element type '{line}' is not known"));
                }
                // Ghost elements are the copies of a neighbouring part's: they are read, and not used.
                if !ghost {
                    raws.push(raw);
                } else {
                    raws.push(Raw { count: n, ty: "ghost".into(), conn: vec![], sizes: vec![], faces: vec![], block: None });
                }
            }
        }
    }
    if points.is_empty() {
        return err("the geometry has no points");
    }
    // Only what has the highest dimension is shown.
    let top = parts.iter().flat_map(|(_, r)| r.iter()).map(dimension_of).max().unwrap_or(0);
    let mut cells = Cells { offsets: vec![0], ..Default::default() };
    let mut centres: FxHashMap<u64, u32> = FxHashMap::default();
    let mut out_parts = vec![];
    for (mut part, raws) in parts {
        for r in raws {
            let first_cell = cells.len();
            let mut outs = Outs::One;
            let dim = dimension_of(&r);
            if r.ty == "ghost" || dim < top || dim == 0 && top == 0 {
                outs = Outs::Zero;
            } else if let Some((vtk, _, corners, _)) = element(&r.ty) {
                for c in r.conn.chunks(corners) {
                    cells.types.push(vtk);
                    cells.conn.extend_from_slice(c);
                    cells.offsets.push(cells.conn.len());
                }
            } else if r.ty == "nsided" {
                let mut at = 0;
                for &s in &r.sizes {
                    cells.types.push(7);
                    cells.conn.extend_from_slice(&r.conn[at..at + s as usize]);
                    cells.offsets.push(cells.conn.len());
                    at += s as usize;
                }
            } else if r.ty == "nfaced" {
                let (mut per, mut face_at, mut node_at) = (vec![], 0usize, 0usize);
                for &nf in &r.faces {
                    let mut faces: Vec<&[u32]> = vec![];
                    for &s in &r.sizes[face_at..face_at + nf as usize] {
                        faces.push(&r.conn[node_at..node_at + s as usize]);
                        node_at += s as usize;
                    }
                    face_at += nf as usize;
                    let keys: Vec<u64> = faces
                        .iter()
                        .map(|f| {
                            let mut k = f.to_vec();
                            k.sort_unstable();
                            k.iter().fold(0xcbf2_9ce4_8422_2325u64, |h, &p| (h ^ p as u64).wrapping_mul(0x0000_0100_0000_01b3))
                        })
                        .collect();
                    let before = cells.len();
                    crate::foam::polyhedron(&mut points, &faces, &keys, &mut centres, &mut |ty, nodes| {
                        cells.types.push(ty);
                        cells.conn.extend_from_slice(nodes);
                        cells.offsets.push(cells.conn.len());
                    });
                    per.push((cells.len() - before) as u32);
                }
                outs = Outs::Many(per);
            } else if let Some(dims) = r.block {
                let b = crate::grid::block_cells(dims);
                if b.len() == r.count {
                    let base = part.first_point as u32;
                    for c in 0..b.len() {
                        cells.types.push(b.types[c]);
                        cells.conn.extend(b.cell(c).iter().map(|&p| p + base));
                        cells.offsets.push(cells.conn.len());
                    }
                } else {
                    outs = Outs::Zero;
                }
            }
            part.blocks.push(Block { ty: r.ty, count: r.count, first_cell, outs });
        }
        out_parts.push(part);
    }
    if cells.len() == 0 {
        // (Points and lines only.)
        cells.offsets = vec![0];
    }
    Ok(Geo { points, cells, parts: out_parts, mode: (src.binary(), src.big()) })
}

type GeoCache = Option<(PathBuf, std::time::SystemTime, Arc<Geo>)>;
static GEO: Mutex<GeoCache> = Mutex::new(None);

fn geometry(path: &Path) -> Result<Arc<Geo>, LoadError> {
    let stamp = std::fs::metadata(path).and_then(|m| m.modified()).ok();
    if let (Some((p, t, g)), Some(stamp)) = (&*GEO.lock().unwrap_or_else(|e| e.into_inner()), stamp)
        && p == path
        && *t == stamp
    {
        return Ok(g.clone());
    }
    let geo = Arc::new(read_geometry(path)?);
    if let Some(stamp) = stamp {
        *GEO.lock().unwrap_or_else(|e| e.into_inner()) = Some((path.to_path_buf(), stamp, geo.clone()));
    }
    Ok(geo)
}

/// The names of the components of a variable with this many values.
fn component_names(ncomp: usize) -> &'static [&'static str] {
    match ncomp {
        3 => &["x", "y", "z"],
        // (EnSight's order for a symmetric tensor: 11 22 33 12 13 23.)
        6 => &["xx", "yy", "zz", "xy", "xz", "yz"],
        9 => &["xx", "xy", "xz", "yx", "yy", "yz", "zx", "zy", "zz"],
        _ => &[""],
    }
}

/// One variable's values at the points or the cells, one list for each component (NaN where the file has none).
fn read_variable(path: &Path, var: &Var, geo: &Geo) -> Result<Vec<Vec<f32>>, LoadError> {
    let bytes = std::fs::read(path)?;
    let text = if bytes.starts_with(b"C Binary") { String::new() } else { String::from_utf8_lossy(&bytes).into_owned() };
    let mut src = Src::new(&bytes, &text, Some(geo.mode));
    src.text(); // the description
    let len = if var.per_node { geo.points.len() } else { geo.cells.len() };
    let mut cols = vec![vec![f32::NAN; len]; var.ncomp];
    let mut part: Option<&Part> = None;
    let mut used: Vec<bool> = vec![];
    while let Some(line) = src.text() {
        let key = line.to_ascii_lowercase();
        let first = key.split_whitespace().next().unwrap_or("");
        if first == "part" {
            let n = src.part_number()?;
            part = geo.parts.iter().find(|p| p.number == n);
            used = vec![false; part.map_or(0, |p| p.blocks.len())];
            continue;
        }
        let Some(p) = part else { continue };
        if var.per_node {
            // `coordinates` or `block`, then the values one component after the other.
            let n = p.points;
            let values = src.floats(n * var.ncomp)?;
            for (k, col) in cols.iter_mut().enumerate() {
                col[p.first_point..p.first_point + n].copy_from_slice(&values[k * n..(k + 1) * n]);
            }
        } else {
            // (A ghost block is the next one of the geometry that was one; the others are found by their type.)
            let ty = if first.starts_with("g_") { "ghost" } else { first };
            let Some(bi) = p.blocks.iter().enumerate().position(|(i, b)| !used[i] && b.ty == ty) else {
                return err(format!("the variable '{}' has elements ({line}) that the geometry has not", var.name));
            };
            used[bi] = true;
            let b = &p.blocks[bi];
            // (The values of ghost elements are read and dropped.)
            let n = b.count;
            let values = src.floats(n * var.ncomp)?;
            for (k, col) in cols.iter_mut().enumerate() {
                let v = &values[k * n..(k + 1) * n];
                match &b.outs {
                    Outs::One => col[b.first_cell..b.first_cell + n].copy_from_slice(v),
                    Outs::Zero => {}
                    Outs::Many(per) => {
                        let mut at = b.first_cell;
                        for (e, &m) in per.iter().enumerate() {
                            col[at..at + m as usize].fill(v[e]);
                            at += m as usize;
                        }
                    }
                }
            }
        }
    }
    Ok(cols)
}

/// A case at one time step.
pub fn load(path: &Path, select: &crate::Select) -> Result<Geometry, LoadError> {
    let Some((case_file, step)) = case_of(path) else { return err("not an EnSight case") };
    let text = String::from_utf8_lossy(&std::fs::read(&case_file)?).into_owned();
    let case = parse_case(&text);
    let dir = case_file.parent().unwrap_or(Path::new("."));
    let Some((ts, pattern)) = &case.geometry else { return err("the case names no geometry") };
    let name = file_name(pattern, ts.and_then(|n| case.set(n)), step);
    let Some(geo_file) = crate::inside(dir, &name) else { return err(format!("the case names a file outside its folder: {name}")) };
    let geo = geometry(&geo_file)?;
    let mut data = Section::default();
    for var in &case.vars {
        // (A variable that is not wanted is not even read.)
        if !select.wants_field(&var.name) {
            continue;
        }
        // (A variable that is not there for this step, or lies outside the folder, is left out.)
        let Some(file) = crate::inside(dir, &file_name(&var.file, var.time_set.and_then(|n| case.set(n)), step)) else { continue };
        let Ok(cols) = read_variable(&file, var, &geo) else { continue };
        let names = component_names(var.ncomp);
        let flat: Vec<f32> = (0..cols[0].len()).flat_map(|i| cols.iter().map(move |c| c[i])).collect();
        let target = if var.per_node { &mut data.point } else { &mut data.cell };
        if var.ncomp == 1 || var.ncomp == 3 {
            push_components(target, &var.name, var.ncomp, flat);
        } else {
            for (k, n) in names.iter().enumerate() {
                target.push((format!("{}_{n}", var.name), cols[k].clone()));
            }
        }
    }
    if geo.cells.len() == 0 {
        let attrs = data.point.into_iter().map(|(n, v)| kf_core::Attribute::new(n, v)).collect();
        return Ok(Geometry::Points(kf_core::PointCloud { positions: geo.points.clone(), colors: None, attrs }));
    }
    // The elements of higher order are cut into linear ones (what the geometry holds stays as it was, for the other steps).
    if geo.cells.types.iter().any(|&t| crate::highorder::is_high_order(t)) {
        let (mut points, mut cells) =
            (geo.points.clone(), Cells { types: geo.cells.types.clone(), offsets: geo.cells.offsets.clone(), conn: geo.cells.conn.clone(), grid: None });
        crate::highorder::expand(&mut cells, &mut points, &mut data)?;
        return Ok(build(points, &cells, data));
    }
    Ok(build(geo.points.clone(), &geo.cells, data))
}

#[cfg(test)]
mod tests {
    use super::*;
    use kf_core::volume::{HEX, PYRAMID, TET, tets_of};

    /// A writer of the files in either form: lines of text and numbers, or 80-byte strings and 4-byte numbers.
    struct Out {
        binary: bool,
        b: Vec<u8>,
    }

    impl Out {
        fn text(&mut self, s: &str) -> &mut Self {
            if self.binary {
                let mut v = s.as_bytes().to_vec();
                v.resize(80, 0);
                self.b.extend(v);
            } else {
                self.b.extend(format!("{s}\n").as_bytes());
            }
            self
        }
        fn ints(&mut self, v: &[i32]) -> &mut Self {
            for x in v {
                if self.binary {
                    self.b.extend(x.to_le_bytes());
                } else {
                    self.b.extend(format!("{x:10}\n").as_bytes());
                }
            }
            self
        }
        fn floats(&mut self, v: &[f32]) -> &mut Self {
            for x in v {
                if self.binary {
                    self.b.extend(x.to_le_bytes());
                } else {
                    self.b.extend(format!("{x:12.5e}\n").as_bytes());
                }
            }
            self
        }
    }

    fn dir(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("kf_ens_{}_{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    /// Two hexahedra side by side (part 1) and the triangle of a boundary (part 2).
    fn geometry(binary: bool) -> Vec<u8> {
        let mut o = Out { binary, b: vec![] };
        if binary {
            o.text("C Binary");
        }
        o.text("test geometry")
            .text("second line")
            .text("node id off")
            .text("element id off")
            .text("part")
            .ints(&[1])
            .text("volume")
            .text("coordinates")
            .ints(&[12]);
        let at = |n: i32| ((n % 3) as f32, ((n / 3) % 2) as f32, (n / 6) as f32);
        o.floats(&(0..12).map(|n| at(n).0).collect::<Vec<_>>())
            .floats(&(0..12).map(|n| at(n).1).collect::<Vec<_>>())
            .floats(&(0..12).map(|n| at(n).2).collect::<Vec<_>>());
        let p = |i: i32, j: i32, k: i32| 1 + i + 3 * (j + 2 * k);
        o.text("hexa8").ints(&[2]);
        for c in 0..2 {
            o.ints(&[p(c, 0, 0), p(c + 1, 0, 0), p(c + 1, 1, 0), p(c, 1, 0), p(c, 0, 1), p(c + 1, 0, 1), p(c + 1, 1, 1), p(c, 1, 1)]);
        }
        o.text("part").ints(&[2]).text("boundary").text("coordinates").ints(&[3]).floats(&[0.0, 1.0, 0.0]).floats(&[0.0, 0.0, 1.0]).floats(&[0.0; 3]);
        o.text("tria3").ints(&[1]).ints(&[1, 2, 3]);
        o.b
    }

    fn variable(binary: bool, node: Option<(usize, f32)>, element: bool) -> Vec<u8> {
        let mut o = Out { binary, b: vec![] };
        o.text("a variable");
        if let Some((ncomp, offset)) = node {
            for (part, n) in [(1, 12usize), (2, 3)] {
                o.text("part").ints(&[part]).text("coordinates");
                for k in 0..ncomp {
                    // Component k of node i of part 1 is its x plus the offset (and k).
                    o.floats(&(0..n).map(|i| if part == 1 { (i % 3) as f32 } else { 9.0 } + offset + k as f32).collect::<Vec<_>>());
                }
            }
        }
        if element {
            o.text("part").ints(&[1]).text("hexa8").floats(&[10.0, 20.0]).text("part").ints(&[2]).text("tria3").floats(&[5.0]);
        }
        o.b
    }

    fn volume(g: &Geometry) -> Arc<kf_core::Volume> {
        match g {
            Geometry::Mesh(m) => m.volume.clone().expect("cells"),
            _ => panic!("a mesh"),
        }
    }

    fn write_case(d: &Path, binary: bool) -> PathBuf {
        std::fs::write(d.join("geo.geo"), geometry(binary)).unwrap();
        for step in 0..2 {
            std::fs::write(d.join(format!("T.{step:03}.scl")), variable(binary, Some((1, step as f32 * 100.0)), false)).unwrap();
        }
        std::fs::write(d.join("V.vec"), variable(binary, Some((3, 0.0)), false)).unwrap();
        std::fs::write(d.join("C.scl"), variable(binary, None, true)).unwrap();
        let case = "FORMAT\ntype: ensight gold\n\nGEOMETRY\nmodel: geo.geo\n\nVARIABLE\nscalar per node: 1 temp T.***.scl\nvector per node: vel V.vec\nscalar per element: id C.scl\n\n\
                    TIME\ntime set: 1\nnumber of steps: 2\nfilename start number: 0\nfilename increment: 1\ntime values: 0.5\n 1.5\n";
        let path = d.join("run.case");
        std::fs::write(&path, case).unwrap();
        path
    }

    #[test]
    fn a_case_is_its_time_steps_with_their_variables_as_text_or_binary() {
        for binary in [false, true] {
            let d = dir(if binary { "bin" } else { "txt" });
            let case = write_case(&d, binary);
            let groups = crate::group(std::slice::from_ref(&case));
            assert_eq!(groups.len(), 1, "binary {binary}");
            assert_eq!((groups[0].name.as_str(), groups[0].frames.len()), ("run", 2));
            // The times are not whole numbers, so the frames are numbered by their place.
            assert_eq!(groups[0].frames.iter().map(|f| f.number).collect::<Vec<_>>(), vec![0, 1]);
            for (k, frame) in groups[0].frames.iter().enumerate() {
                let g = crate::load(&frame.path).unwrap();
                let v = volume(&g);
                // The triangle part is not shown: only the cells of the highest dimension are.
                assert_eq!((v.types.to_vec(), v.positions.len()), (vec![HEX, HEX], 15), "binary {binary}");
                let Geometry::Mesh(m) = &g else { panic!() };
                assert_eq!(m.indices.len() / 3, 20);
                let point = |n: &str| v.point_attrs.iter().find(|a| a.name == n).unwrap_or_else(|| panic!("{n}")).values.clone();
                assert_eq!(point("temp")[..3], [k as f32 * 100.0, 1.0 + k as f32 * 100.0, 2.0 + k as f32 * 100.0]);
                assert_eq!((point("vel_x")[1], point("vel_y")[1], point("vel_z")[1]), (1.0, 2.0, 3.0));
                assert_eq!(v.cell_attrs.iter().find(|a| a.name == "id").unwrap().values, vec![10.0, 20.0]);
            }
            // A frame is found by the case, whichever step is given.
            assert_eq!(case_of(&groups[0].frames[1].path), Some((case.clone(), 1)));
            std::fs::remove_dir_all(d).ok();
        }
    }

    #[test]
    fn a_polyhedron_of_a_case_is_cut_into_pieces_that_fill_it() {
        let d = dir("nfaced");
        let n = 5;
        let (mut x, mut y, mut z) = (vec![], vec![], vec![]);
        for h in [0.0f32, 2.0] {
            for i in 0..n {
                let a = i as f32 / n as f32 * std::f32::consts::TAU;
                x.push(a.cos());
                y.push(a.sin());
                z.push(h);
            }
        }
        let mut faces: Vec<Vec<i32>> = vec![(1..=n).rev().collect(), (n + 1..=2 * n).collect()];
        for i in 0..n {
            faces.push(vec![i + 1, (i + 1) % n + 1, n + (i + 1) % n + 1, n + i + 1]);
        }
        let mut o = Out { binary: false, b: vec![] };
        o.text("g").text("g").text("node id off").text("element id off").text("part").ints(&[1]).text("prism").text("coordinates").ints(&[2 * n]);
        o.floats(&x).floats(&y).floats(&z);
        o.text("nfaced").ints(&[1, 7]).ints(&faces.iter().map(|f| f.len() as i32).collect::<Vec<_>>());
        o.ints(&faces.concat());
        std::fs::write(d.join("p.geo"), &o.b).unwrap();
        let mut v = Out { binary: false, b: vec![] };
        v.text("d").text("part").ints(&[1]).text("nfaced").floats(&[7.0]);
        std::fs::write(d.join("e.scl"), &v.b).unwrap();
        std::fs::write(d.join("p.case"), "FORMAT\ntype: ensight gold\nGEOMETRY\nmodel: p.geo\nVARIABLE\nscalar per element: T e.scl\n").unwrap();
        let g = crate::load(&d.join("p.case")).unwrap();
        let vol = volume(&g);
        assert_eq!((vol.types.iter().filter(|&&t| t == TET).count(), vol.types.iter().filter(|&&t| t == PYRAMID).count()), (10, 5));
        let (mut at, mut total) = (0, 0.0);
        for &ty in vol.types.iter() {
            let p = |i: usize| vol.positions[vol.conn[at + i] as usize];
            let one: f32 = tets_of(ty).iter().map(|t| (p(t[1]) - p(t[0])).cross(p(t[2]) - p(t[0])).dot(p(t[3]) - p(t[0])) / 6.0).sum();
            assert!(one > 0.0);
            total += one;
            at += kf_core::volume::nodes_of(ty).unwrap();
        }
        let area = 0.5 * n as f32 * (std::f32::consts::TAU / n as f32).sin();
        assert!((total - area * 2.0).abs() < 1e-4, "{total}");
        // The value of the element is the value of every piece.
        assert!(vol.cell_attrs.iter().find(|a| a.name == "T").unwrap().values.iter().all(|&t| t == 7.0));
        std::fs::remove_dir_all(d).ok();
    }

    #[test]
    fn the_case_file_says_which_files_belong_to_which_step() {
        let c = parse_case(
            "GEOMETRY\nmodel: 2 1 geo.*****.geo\nVARIABLE\nscalar per node: 2 p p.****\ntensor symm per element: s s.dat\nconstant per case: c 1\nTIME\ntime set: 2\nnumber of steps: 3\nfilename numbers: 5 7 9\ntime values: 1 2 3\n",
        );
        assert_eq!(c.geometry, Some((Some(2), "geo.*****.geo".to_string())));
        assert_eq!(c.vars.len(), 2);
        assert_eq!((c.vars[0].ncomp, c.vars[0].per_node, c.vars[1].ncomp, c.vars[1].per_node), (1, true, 6, false));
        let set = c.set(2);
        assert_eq!(file_name("geo.*****.geo", set, 1), "geo.00007.geo");
        // Past the last step the last file stays.
        assert_eq!(file_name("p.****", set, 9), "p.0009");
        assert_eq!(file_name("fixed.geo", set, 1), "fixed.geo");
        assert_eq!(c.frame_set().map(|(n, s)| (n, s.steps)), Some((2, 3)));
    }

    /// A case of one element of higher order whose nodes are on its lattice, with a variable at the nodes and one on the element.
    fn higher_order_case(d: &Path, name: &str, vtk: u8, n: usize, binary: bool) -> PathBuf {
        let lat = crate::highorder::lattice(vtk, n).unwrap();
        let p = lat.degree as f32;
        let coord = |k: usize| lat.nodes.iter().map(|c| f32::from(c[k]) / p).collect::<Vec<_>>();
        let mut g = Out { binary, b: vec![] };
        if binary {
            g.text("C Binary");
        }
        g.text("one element")
            .text("of higher order")
            .text("node id off")
            .text("element id off")
            .text("part")
            .ints(&[1])
            .text("volume")
            .text("coordinates")
            .ints(&[n as i32]);
        g.floats(&coord(0)).floats(&coord(1)).floats(&coord(2));
        g.text(name).ints(&[1]).ints(&(1..=n as i32).collect::<Vec<_>>());
        std::fs::write(d.join("e.geo"), g.b).unwrap();
        let mut f = Out { binary, b: vec![] };
        f.text("x").text("part").ints(&[1]).text("coordinates").floats(&coord(0));
        std::fs::write(d.join("x.scl"), f.b).unwrap();
        let mut e = Out { binary, b: vec![] };
        e.text("id").text("part").ints(&[1]).text(name).floats(&[7.0]);
        std::fs::write(d.join("id.scl"), e.b).unwrap();
        let case = "FORMAT\ntype: ensight gold\n\nGEOMETRY\nmodel: e.geo\n\nVARIABLE\nscalar per node: x x.scl\nscalar per element: id id.scl\n";
        let path = d.join("e.case");
        std::fs::write(&path, case).unwrap();
        path
    }

    #[test]
    fn elements_with_nodes_on_their_edges_are_cut_into_linear_ones_with_their_data() {
        // (name in the file, VTK type of the same order of nodes, nodes, pieces it is cut into, triangles of its surface)
        for (name, vtk, n, pieces, tris) in
            [("tria6", 22, 6, 4, 4), ("quad8", 23, 8, 8, 8), ("tetra10", 24, 10, 8, 16), ("penta15", 26, 15, 8, 2 * 4 + 3 * 4 * 2), ("hexa20", 25, 20, 8, 48)]
        {
            for binary in [false, true] {
                let d = dir(&format!("ho_{name}_{binary}"));
                let case = higher_order_case(&d, name, vtk, n, binary);
                let g = crate::load(&case).unwrap();
                let v = volume_or_surface(&g);
                assert_eq!(v.0, pieces, "{name}: pieces");
                assert_eq!(v.1, tris, "{name}: triangles");
                std::fs::remove_dir_all(d).ok();
            }
        }
    }

    /// The pieces of a mesh (cells of its volume, or its triangles if it is a surface) and its triangles; the data at the
    /// nodes and the cells is checked to be the data of the nodes' places and the one of the element.
    fn volume_or_surface(g: &Geometry) -> (usize, usize) {
        let Geometry::Mesh(m) = g else { panic!("a mesh") };
        let x = m.attrs.iter().find(|a| a.name == "x").expect("data at the nodes");
        for (p, v) in m.positions.iter().zip(&x.values) {
            assert!((p.x - v).abs() < 1e-5);
        }
        assert!(m.attrs.iter().find(|a| a.name == "id").unwrap().values.iter().all(|&v| v == 7.0));
        match &m.volume {
            Some(v) => (v.cell_count(), m.indices.len() / 3),
            None => (m.indices.len() / 3, m.indices.len() / 3),
        }
    }
}
