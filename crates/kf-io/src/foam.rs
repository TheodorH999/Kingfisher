//! OpenFOAM cases: the mesh in `constant/polyMesh` and the cell fields of the time directories (ASCII or binary,
//! also gzipped). A case is opened as its directory (or the `.foam` file in it); each time directory is one frame.
//!
//! The mesh is made of faces that point from an owner cell to a neighbour. Cells that are hexahedra, prisms,
//! pyramids or tetrahedra become those cells; any other polyhedron is cut into tetrahedra and pyramids around
//! its centre (and the centres of its faces with more than four corners), each carrying the cell's values.
//! Boundary patches and point fields are not read.
use crate::LoadError;
use crate::vtk::{Cells, Section, build, err};
use glam::Vec3;
use kf_core::Geometry;
use rustc_hash::FxHashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

/// Whether `dir` is an OpenFOAM case: it has a mesh.
pub fn is_case(dir: &Path) -> bool {
    let mesh = dir.join("constant").join("polyMesh");
    dir.is_dir() && (mesh.join("points").is_file() || mesh.join("points.gz").is_file())
}

/// The case a path stands for: a case directory, a `.foam` file in one, or a time directory of one.
pub fn case_of(path: &Path) -> Option<PathBuf> {
    if path.is_dir() {
        if is_case(path) {
            return Some(path.to_path_buf());
        }
        return path.parent().filter(|p| is_case(p)).filter(|_| time_of(path).is_some()).map(Path::to_path_buf);
    }
    let ext = path.extension()?.to_str()?.to_ascii_lowercase();
    if ext == "foam" || ext == "openfoam" { path.parent().filter(|p| is_case(p)).map(Path::to_path_buf) } else { None }
}

/// The time a directory is named after.
fn time_of(dir: &Path) -> Option<f64> {
    let t: f64 = dir.file_name()?.to_str()?.parse().ok()?;
    t.is_finite().then_some(t)
}

/// The time directories of a case that hold something, in the order of their times, with their times.
pub fn times(case: &Path) -> Vec<(f64, PathBuf)> {
    let Ok(rd) = std::fs::read_dir(case) else { return vec![] };
    let mut out: Vec<(f64, PathBuf)> = rd
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.is_dir())
        .filter_map(|p| time_of(&p).map(|t| (t, p)))
        .filter(|(_, p)| std::fs::read_dir(p).is_ok_and(|mut r| r.any(|e| e.is_ok_and(|e| e.path().is_file()))))
        .collect();
    out.sort_by(|a, b| a.0.total_cmp(&b.0));
    out
}

/// The numbers the frames of a case go by: the times when they are all whole, else the places in the order.
pub fn numbers(times: &[(f64, PathBuf)]) -> Vec<i64> {
    if times.iter().all(|(t, _)| t.fract() == 0.0 && t.abs() < 1e15) {
        times.iter().map(|(t, _)| *t as i64).collect()
    } else {
        (0..times.len() as i64).collect()
    }
}

// ---- reading files ----

fn gunzip(b: &[u8]) -> Result<Vec<u8>, LoadError> {
    gunzip_limited(b, crate::max_inflated())
}

/// The contents of a gzip file, if they are no more than `limit` bytes.
pub(crate) fn gunzip_limited(b: &[u8], limit: usize) -> Result<Vec<u8>, LoadError> {
    if b.len() < 18 || b[0] != 0x1f || b[1] != 0x8b || b[2] != 8 {
        return err("not a gzip file");
    }
    let flags = b[3];
    let mut pos = 10;
    if flags & 4 != 0 {
        let n = b.get(pos..pos + 2).map_or(0, |x| x[0] as usize | (x[1] as usize) << 8);
        pos += 2 + n;
    }
    for bit in [8, 16] {
        if flags & bit != 0 {
            while *b.get(pos).ok_or_else(|| LoadError::Format("short gzip header".into()))? != 0 {
                pos += 1;
            }
            pos += 1;
        }
    }
    if flags & 2 != 0 {
        pos += 2;
    }
    let body = b.get(pos..b.len() - 8).ok_or_else(|| LoadError::Format("short gzip file".into()))?;
    miniz_oxide::inflate::decompress_to_vec_with_limit(body, limit)
        .map_err(|e| LoadError::Format(format!("gzip: {e:?} (broken, or larger than a file can be believed to hold)")))
}

/// A file of the case, or its gzipped twin.
fn read(path: &Path) -> Result<Vec<u8>, LoadError> {
    if path.is_file() {
        return Ok(std::fs::read(path)?);
    }
    let mut gz = path.as_os_str().to_os_string();
    gz.push(".gz");
    gunzip(&std::fs::read(&gz)?)
}

struct Header {
    binary: bool,
    label_bytes: usize,
    scalar_bytes: usize,
    class: String,
}

/// A reader of OpenFOAM's dictionary syntax: words, numbers, lists in ASCII or binary.
struct Reader<'a> {
    b: &'a [u8],
    pos: usize,
    head: Header,
}

fn delimiter(c: u8) -> bool {
    c.is_ascii_whitespace() || matches!(c, b';' | b'(' | b')' | b'{' | b'}')
}

/// Little-endian numbers of 4 or 8 bytes each.
fn floats(raw: &[u8], size: usize) -> Vec<f64> {
    if size == 4 {
        raw.as_chunks::<4>().0.iter().map(|c| f32::from_le_bytes(*c) as f64).collect()
    } else {
        raw.as_chunks::<8>().0.iter().map(|c| f64::from_le_bytes(*c)).collect()
    }
}

fn ints(raw: &[u8], size: usize) -> Vec<u32> {
    if size == 4 {
        raw.as_chunks::<4>().0.iter().map(|c| u32::from_le_bytes(*c)).collect()
    } else {
        raw.as_chunks::<8>().0.iter().map(|c| u64::from_le_bytes(*c) as u32).collect()
    }
}

impl<'a> Reader<'a> {
    fn new(b: &'a [u8]) -> Result<Self, LoadError> {
        let start = b.windows(8).position(|w| w == b"FoamFile").ok_or_else(|| LoadError::Format("not an OpenFOAM file (no FoamFile header)".into()))?;
        let open = b[start..].iter().position(|&c| c == b'{').map(|i| start + i).ok_or_else(|| LoadError::Format("the FoamFile header has no body".into()))?;
        let close = b[open..].iter().position(|&c| c == b'}').map(|i| open + i).ok_or_else(|| LoadError::Format("the FoamFile header is not closed".into()))?;
        let mut head = Header { binary: false, label_bytes: 4, scalar_bytes: 8, class: String::new() };
        // (The entries end in `;`, but the one in the quotes of `arch "LSB;label=32;scalar=64"` does not.)
        let text = String::from_utf8_lossy(&b[open + 1..close]).into_owned();
        let mut entries = vec![];
        let (mut quoted, mut from) = (false, 0);
        for (i, c) in text.char_indices() {
            match c {
                '"' => quoted = !quoted,
                ';' if !quoted => {
                    entries.push(&text[from..i]);
                    from = i + 1;
                }
                _ => {}
            }
        }
        for entry in entries {
            let mut w = entry.split_whitespace();
            let (Some(key), value) = (w.next(), w.collect::<Vec<_>>().join(" ")) else { continue };
            let value = value.trim_matches('"');
            match key {
                "format" => head.binary = value == "binary",
                "class" => head.class = value.to_string(),
                "arch" => {
                    head.label_bytes = if value.contains("label=64") { 8 } else { 4 };
                    head.scalar_bytes = if value.contains("scalar=32") { 4 } else { 8 };
                }
                _ => {}
            }
        }
        Ok(Reader { b, pos: close + 1, head })
    }

    /// Past white space and comments.
    fn skip(&mut self) {
        loop {
            while self.b.get(self.pos).is_some_and(u8::is_ascii_whitespace) {
                self.pos += 1;
            }
            let rest = &self.b[self.pos.min(self.b.len())..];
            if rest.starts_with(b"//") {
                while self.b.get(self.pos).is_some_and(|&c| c != b'\n') {
                    self.pos += 1;
                }
            } else if rest.starts_with(b"/*") {
                self.pos = rest[2..].windows(2).position(|w| w == b"*/").map_or(self.b.len(), |i| self.pos + 2 + i + 2);
            } else {
                return;
            }
        }
    }

    /// The next word (a number is one too). A bracket or brace is a word of its own; `;` is skipped.
    fn word(&mut self) -> Option<String> {
        loop {
            self.skip();
            let start = self.pos;
            let c = *self.b.get(start)?;
            if c == b';' {
                self.pos += 1;
                continue;
            }
            if c == b'"' {
                let end = self.b[start + 1..].iter().position(|&c| c == b'"').map_or(self.b.len(), |i| start + 1 + i + 1);
                self.pos = end;
                return Some(String::from_utf8_lossy(&self.b[start..end]).into_owned());
            }
            if delimiter(c) {
                self.pos += 1;
                return Some((c as char).to_string());
            }
            while self.b.get(self.pos).is_some_and(|&c| !delimiter(c)) {
                self.pos += 1;
            }
            return Some(String::from_utf8_lossy(&self.b[start..self.pos]).into_owned());
        }
    }

    fn peek(&mut self) -> Option<u8> {
        self.skip();
        self.b.get(self.pos).copied()
    }

    fn expect(&mut self, c: u8) -> Result<(), LoadError> {
        if self.peek() == Some(c) {
            self.pos += 1;
            Ok(())
        } else {
            err(format!("'{}' expected at byte {}", c as char, self.pos))
        }
    }

    fn count(&mut self) -> Result<usize, LoadError> {
        let w = self.word().unwrap_or_default();
        w.parse().map_err(|_| LoadError::Format(format!("a count was expected, found '{w}'")))
    }

    /// Open a list `N (`: how many items it says it has, and where its binary bytes would start.
    fn open_list(&mut self) -> Result<usize, LoadError> {
        let n = if self.peek().is_some_and(|c| c.is_ascii_digit()) { self.count()? } else { 0 };
        self.expect(b'(')?;
        Ok(n)
    }

    /// The raw bytes of a binary list of `len` bytes, after its `(`.
    fn raw(&mut self, len: usize) -> Result<&'a [u8], LoadError> {
        let raw = self.pos.checked_add(len).and_then(|end| self.b.get(self.pos..end)).ok_or_else(|| LoadError::Format("a binary list is cut short".into()))?;
        self.pos += len;
        self.expect(b')')?;
        Ok(raw)
    }

    /// The numbers of an ASCII list whose `(` was taken, brackets of the items included, up to its `)`.
    fn ascii_numbers(&mut self, n: usize) -> Result<Vec<f64>, LoadError> {
        let mut out = Vec::with_capacity(crate::reserve(n, self.b.len().saturating_sub(self.pos)));
        let mut depth = 0;
        loop {
            match self.peek() {
                None => return err("a list is not closed"),
                Some(b'(') => {
                    depth += 1;
                    self.pos += 1;
                }
                Some(b')') => {
                    self.pos += 1;
                    if depth == 0 {
                        return Ok(out);
                    }
                    depth -= 1;
                }
                Some(_) => {
                    let w = self.word().unwrap_or_default();
                    out.push(w.parse::<f64>().map_err(|_| LoadError::Format(format!("a number was expected, found '{w}'")))?);
                }
            }
        }
    }

    /// A list of integers.
    fn labels(&mut self) -> Result<Vec<u32>, LoadError> {
        let n = self.open_list()?;
        if self.head.binary {
            let size = self.head.label_bytes;
            return Ok(ints(self.raw(n.checked_mul(size).ok_or_else(|| LoadError::Format("a list is too long".into()))?)?, size));
        }
        Ok(self.ascii_numbers(n)?.into_iter().map(|v| v as u32).collect())
    }

    /// A list of items of `per` scalars each, flattened.
    fn scalars(&mut self, per: usize) -> Result<Vec<f64>, LoadError> {
        let n = self.open_list()?;
        if self.head.binary {
            let size = self.head.scalar_bytes;
            return Ok(floats(
                self.raw(n.checked_mul(per).and_then(|m| m.checked_mul(size)).ok_or_else(|| LoadError::Format("a list is too long".into()))?)?,
                size,
            ));
        }
        self.ascii_numbers(n.checked_mul(per).ok_or_else(|| LoadError::Format("a list is too long".into()))?)
    }

    /// The faces: each a list of points, as a flat list and the place where each starts (one more than faces).
    fn faces(&mut self) -> Result<(Vec<u32>, Vec<usize>), LoadError> {
        if self.head.class == "faceCompactList" {
            // Two lists: where each face starts, and all the points.
            let starts = self.labels()?;
            let points = self.labels()?;
            return Ok((points, starts.into_iter().map(|s| s as usize).collect()));
        }
        let n = self.open_list()?;
        let (mut flat, mut at) = (vec![], Vec::with_capacity(crate::reserve(n, self.b.len().saturating_sub(self.pos)) + 1));
        at.push(0);
        loop {
            match self.peek() {
                None => return err("the faces are not closed"),
                Some(b')') => {
                    self.pos += 1;
                    return Ok((flat, at));
                }
                Some(_) => {
                    let k = self.count()?;
                    if self.head.binary {
                        self.expect(b'(')?;
                        let size = self.head.label_bytes;
                        flat.extend(ints(self.raw(k * size)?, size));
                    } else {
                        self.expect(b'(')?;
                        flat.extend(self.ascii_numbers(k)?.into_iter().map(|v| v as u32));
                    }
                    at.push(flat.len());
                }
            }
        }
    }
}

// ---- the mesh ----

/// The mesh of a case as cells the viewer knows, and the OpenFOAM cell each of them belongs to.
struct Mesh {
    points: Vec<Vec3>,
    types: Vec<u8>,
    conn: Vec<u32>,
    /// For each of `types`.
    parent: Vec<u32>,
    cells: usize,
}

fn poly(case: &Path, name: &str) -> Result<Vec<u8>, LoadError> {
    read(&case.join("constant").join("polyMesh").join(name))
}

fn read_mesh(case: &Path) -> Result<Mesh, LoadError> {
    let bytes = poly(case, "points")?;
    let mut r = Reader::new(&bytes)?;
    let flat = r.scalars(3)?;
    let points: Vec<Vec3> = flat.as_chunks::<3>().0.iter().map(|p| Vec3::new(p[0] as f32, p[1] as f32, p[2] as f32)).collect();
    let bytes = poly(case, "faces")?;
    let (face_points, starts) = Reader::new(&bytes)?.faces()?;
    let bytes = poly(case, "owner")?;
    let owner = Reader::new(&bytes)?.labels()?;
    let bytes = poly(case, "neighbour")?;
    let neighbour = Reader::new(&bytes)?.labels()?;
    let faces = starts.len().saturating_sub(1);
    if owner.len() != faces || neighbour.len() > faces {
        return err(format!("{faces} faces, {} owners and {} neighbours", owner.len(), neighbour.len()));
    }
    if face_points.iter().any(|&p| p as usize >= points.len()) || starts.windows(2).any(|w| w[0] > w[1] || w[1] > face_points.len()) {
        return err("a face names a point that is not there");
    }
    // Every cell has faces, so there are no more cells than the lists name: a cell number far above that is a broken file.
    let cells = owner.iter().chain(&neighbour).map(|&c| c as usize + 1).max().unwrap_or(0);
    if cells > owner.len() + neighbour.len() {
        return err("a cell number is higher than the faces can account for");
    }
    Ok(cells_of(points, &face_points, &starts, &owner, &neighbour))
}

/// How a cell is made of faces: for each cell the faces it has, as (face, whether the cell owns it).
fn cell_faces(cells: usize, owner: &[u32], neighbour: &[u32]) -> (Vec<usize>, Vec<(u32, bool)>) {
    let mut at = vec![0usize; cells + 1];
    for &o in owner {
        at[o as usize + 1] += 1;
    }
    for &n in neighbour {
        at[n as usize + 1] += 1;
    }
    for i in 0..cells {
        at[i + 1] += at[i];
    }
    let mut fill = at.clone();
    let mut list = vec![(0u32, false); at[cells]];
    for (f, &o) in owner.iter().enumerate() {
        list[fill[o as usize]] = (f as u32, true);
        fill[o as usize] += 1;
    }
    for (f, &n) in neighbour.iter().enumerate() {
        list[fill[n as usize]] = (f as u32, false);
        fill[n as usize] += 1;
    }
    (at, list)
}

fn cells_of(mut points: Vec<Vec3>, face_points: &[u32], starts: &[usize], owner: &[u32], neighbour: &[u32]) -> Mesh {
    let cells = owner.iter().chain(neighbour).map(|&c| c as usize + 1).max().unwrap_or(0);
    let (at, list) = cell_faces(cells, owner, neighbour);
    let mut mesh = Mesh { points: vec![], types: Vec::with_capacity(cells), conn: Vec::with_capacity(cells * 8), parent: Vec::with_capacity(cells), cells };
    // The faces of the cell that is being looked at, each pointing out of it.
    let (mut flat, mut at_face, mut ids): (Vec<u32>, Vec<usize>, Vec<u32>) = (vec![], vec![0], vec![]);
    let mut centres: FxHashMap<u64, u32> = FxHashMap::default();
    for c in 0..cells {
        flat.clear();
        at_face.truncate(1);
        ids.clear();
        for &(f, owns) in &list[at[c]..at[c + 1]] {
            let face = &face_points[starts[f as usize]..starts[f as usize + 1]];
            if owns {
                flat.extend_from_slice(face);
            } else {
                flat.extend(face.iter().rev());
            }
            at_face.push(flat.len());
            ids.push(f);
        }
        let faces: Vec<&[u32]> = at_face.windows(2).map(|w| &flat[w[0]..w[1]]).collect();
        let keys: Vec<u64> = ids.iter().map(|&f| f as u64).collect();
        polyhedron(&mut points, &faces, &keys, &mut centres, &mut |ty, nodes| {
            mesh.types.push(ty);
            mesh.conn.extend_from_slice(nodes);
            mesh.parent.push(c as u32);
        });
    }
    mesh.points = points;
    mesh
}

/// A cell that is given by its faces, each pointing out of it: if it is a tetrahedron, hexahedron, prism or pyramid, as
/// that; any other cell is cut into pyramids and tetrahedra around its centre (and the centres of its faces with
/// more than four corners, which are the same points for the cell on the other side of the face: `keys` tell the faces
/// apart, `centres` remembers their points). Each piece is handed to `emit` with its type, and how many there were is
/// returned.
pub(crate) fn polyhedron(
    points: &mut Vec<Vec3>,
    faces: &[&[u32]],
    keys: &[u64],
    centres: &mut FxHashMap<u64, u32>,
    emit: &mut impl FnMut(u8, &[u32]),
) -> usize {
    if let Some((ty, nodes)) = shape(faces) {
        emit(ty, &nodes[..kf_core::volume::nodes_of(ty).unwrap_or(0)]);
        return 1;
    }
    let mut unique: Vec<u32> = faces.iter().flat_map(|f| f.iter().copied()).collect();
    unique.sort_unstable();
    unique.dedup();
    if unique.len() < 4 || unique.iter().any(|&p| p as usize >= points.len()) {
        return 0;
    }
    let centre = unique.iter().map(|&p| points[p as usize]).sum::<Vec3>() / unique.len() as f32;
    let apex = points.len() as u32;
    points.push(centre);
    let mut made = 0;
    for (key, face) in keys.iter().zip(faces) {
        match face.len() {
            0..=2 => {}
            3 => {
                emit(kf_core::volume::TET, &[face[0], face[2], face[1], apex]);
                made += 1;
            }
            4 => {
                emit(kf_core::volume::PYRAMID, &[face[0], face[3], face[2], face[1], apex]);
                made += 1;
            }
            n => {
                let middle = *centres.entry(*key).or_insert_with(|| {
                    points.push(face.iter().map(|&p| points[p as usize]).sum::<Vec3>() / n as f32);
                    points.len() as u32 - 1
                });
                for i in 0..n {
                    emit(kf_core::volume::TET, &[face[i], middle, face[(i + 1) % n], apex]);
                }
                made += n;
            }
        }
    }
    made
}

/// If the faces (each pointing out) are those of a tetrahedron, hexahedron, prism or pyramid: its type and its points
/// in the order of that type.
fn shape(faces: &[&[u32]]) -> Option<(u8, [u32; 8])> {
    use kf_core::volume::{HEX, PYRAMID, TET, WEDGE};
    let (tris, quads) = (faces.iter().filter(|f| f.len() == 3).count(), faces.iter().filter(|f| f.len() == 4).count());
    // The neighbour of `v` in the faces that is not in `not`: there must be exactly one.
    let up = |v: u32, not: &[u32]| -> Option<u32> {
        let mut found = None;
        for f in faces {
            if let Some(i) = f.iter().position(|&p| p == v) {
                for w in [f[(i + 1) % f.len()], f[(i + f.len() - 1) % f.len()]] {
                    if !not.contains(&w) {
                        if found.is_some_and(|x| x != w) {
                            return None;
                        }
                        found = Some(w);
                    }
                }
            }
        }
        found
    };
    let mut n = [0u32; 8];
    match (faces.len(), tris, quads) {
        (4, 4, 0) => {
            let o = faces[0];
            let apex = *faces[1].iter().find(|p| !o.contains(p))?;
            n[..4].copy_from_slice(&[o[0], o[2], o[1], apex]);
            Some((TET, n))
        }
        (5, 2, 3) => {
            let o = faces.iter().find(|f| f.len() == 3)?;
            let bottom = [o[0], o[2], o[1]];
            for i in 0..3 {
                n[i] = bottom[i];
                n[3 + i] = up(bottom[i], &bottom)?;
            }
            // The top is the other triangle.
            let other = faces.iter().filter(|f| f.len() == 3).find(|f| !std::ptr::eq(**f, *o))?;
            n[3..6].iter().all(|p| other.contains(p)).then_some((WEDGE, n))
        }
        (5, 4, 1) => {
            let q = faces.iter().find(|f| f.len() == 4)?;
            let t = faces.iter().find(|f| f.len() == 3)?;
            let apex = *t.iter().find(|p| !q.contains(p))?;
            n[..5].copy_from_slice(&[q[0], q[3], q[2], q[1], apex]);
            Some((PYRAMID, n))
        }
        (6, 0, 6) => {
            let o = faces[0];
            let bottom = [o[0], o[3], o[2], o[1]];
            for i in 0..4 {
                n[i] = bottom[i];
                n[4 + i] = up(bottom[i], &bottom)?;
            }
            let mut all = n;
            all.sort_unstable();
            all.windows(2).all(|w| w[0] != w[1]).then_some((HEX, n))
        }
        _ => None,
    }
}

/// The mesh of the last case read, so that the frames of a sequence do not read it again each.
type Stamps = Vec<(PathBuf, std::time::SystemTime)>;
static MESH: Mutex<Option<(PathBuf, Stamps, Arc<Mesh>)>> = Mutex::new(None);

fn mesh_of(case: &Path) -> Result<Arc<Mesh>, LoadError> {
    let stamps: Stamps = ["points", "faces", "owner", "neighbour"]
        .iter()
        .flat_map(|n| [n.to_string(), format!("{n}.gz")])
        .map(|n| case.join("constant").join("polyMesh").join(n))
        .filter_map(|p| std::fs::metadata(&p).and_then(|m| m.modified()).ok().map(|t| (p, t)))
        .collect();
    if let Some((c, s, m)) = &*MESH.lock().unwrap_or_else(|e| e.into_inner())
        && c == case
        && *s == stamps
    {
        return Ok(m.clone());
    }
    let mesh = Arc::new(read_mesh(case)?);
    *MESH.lock().unwrap_or_else(|e| e.into_inner()) = Some((case.to_path_buf(), stamps, mesh.clone()));
    Ok(mesh)
}

// ---- fields ----

/// The components of a field class (`volScalarField` ...) and what to call them.
fn components(class: &str) -> Option<&'static [&'static str]> {
    Some(match class {
        "volScalarField" | "volSphericalTensorField" => &[""],
        "volVectorField" => &["x", "y", "z"],
        "volSymmTensorField" => &["xx", "xy", "xz", "yy", "yz", "zz"],
        "volTensorField" => &["xx", "xy", "xz", "yx", "yy", "yz", "zx", "zy", "zz"],
        _ => return None,
    })
}

/// The values of one field file in the cells, one list per component. `None` if it is not a cell field.
type Components = Vec<(String, Vec<f32>)>;

fn read_field(path: &Path, cells: usize) -> Result<Option<Components>, LoadError> {
    let bytes = read(path)?;
    let Ok(mut r) = Reader::new(&bytes) else { return Ok(None) };
    let Some(parts) = components(&r.head.class) else { return Ok(None) };
    let per = parts.len();
    while let Some(w) = r.word() {
        if w == "internalField" {
            break;
        }
    }
    let values: Vec<f64> = match r.word().as_deref() {
        Some("uniform") => {
            let one: Vec<f64> = if r.peek() == Some(b'(') {
                r.pos += 1;
                r.ascii_numbers(per)?
            } else {
                vec![r.word().unwrap_or_default().parse().map_err(|_| LoadError::Format("a uniform value was expected".into()))?]
            };
            if one.len() != per {
                return err(format!("a uniform value of {} numbers, {per} expected", one.len()));
            }
            (0..cells).flat_map(|_| one.iter().copied()).collect()
        }
        Some("nonuniform") => {
            // `List<scalar>` and the like.
            if r.peek().is_some_and(|c| !c.is_ascii_digit()) {
                r.word();
            }
            r.scalars(per)?
        }
        _ => return Ok(None),
    };
    if values.len() != cells * per {
        return err(format!("{} values for {cells} cells", values.len() / per));
    }
    let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("field").trim_end_matches(".gz").to_string();
    Ok(Some(
        (0..per)
            .map(|k| (if per == 1 { name.clone() } else { format!("{name}_{}", parts[k]) }, (0..cells).map(|c| values[c * per + k] as f32).collect()))
            .collect(),
    ))
}

/// A case at one of its times (or without fields if `at` is the case itself).
pub fn load(path: &Path, select: &crate::Select) -> Result<Geometry, LoadError> {
    let Some(case) = case_of(path) else { return err("not an OpenFOAM case") };
    let mesh = mesh_of(&case)?;
    let mut data = Section::default();
    if path != case {
        let mut files: Vec<PathBuf> = std::fs::read_dir(path)?.filter_map(|e| e.ok().map(|e| e.path())).filter(|p| p.is_file()).collect();
        files.sort();
        for f in files {
            // (A field that is not wanted is not even read.)
            if !f.file_name().and_then(|n| n.to_str()).is_some_and(|n| select.wants_field(n.trim_end_matches(".gz"))) {
                continue;
            }
            // (What is not a field of cells, or cannot be read, is not shown.)
            if let Ok(Some(parts)) = read_field(&f, mesh.cells) {
                for (name, v) in parts {
                    data.cell.push((name, mesh.parent.iter().map(|&c| v[c as usize]).collect()));
                }
            }
        }
    }
    if mesh.types.is_empty() {
        return err("the case has no cells");
    }
    let mut cells = Cells { types: mesh.types.clone(), offsets: vec![0], conn: mesh.conn.clone(), grid: None };
    for &t in &mesh.types {
        let last = *cells.offsets.last().unwrap_or(&0);
        cells.offsets.push(last + kf_core::volume::nodes_of(t).unwrap_or(0));
    }
    Ok(build(mesh.points.clone(), &cells, data))
}

#[cfg(test)]
mod tests {
    use super::*;
    use kf_core::volume::{HEX, faces_of, tets_of};

    const HEADER: &str = "FoamFile\n{\n    version 2.0;\n    format ascii;\n    class CLASS;\n    object OBJECT;\n}\n// * * * //\n";

    fn header(class: &str, object: &str) -> String {
        HEADER.replace("CLASS", class).replace("OBJECT", object)
    }

    type TwoCells = (Vec<[f32; 3]>, Vec<Vec<u32>>, Vec<u32>, Vec<u32>);

    /// Two hexahedra side by side along x: 12 points, 11 faces (one of them between the cells).
    fn two_cells() -> TwoCells {
        let p = |i: u32, j: u32, k: u32| i + 3 * (j + 2 * k);
        let points: Vec<[f32; 3]> = (0..12).map(|n| [(n % 3) as f32, ((n / 3) % 2) as f32, (n / 6) as f32]).collect();
        let cell = |c: u32| [p(c, 0, 0), p(c + 1, 0, 0), p(c + 1, 1, 0), p(c, 1, 0), p(c, 0, 1), p(c + 1, 0, 1), p(c + 1, 1, 1), p(c, 1, 1)];
        let faces_of_cell = |c: u32| -> Vec<Vec<u32>> { faces_of(HEX).iter().map(|f| f.iter().map(|&i| cell(c)[i]).collect()).collect() };
        // The face between the cells is the second face of the first cell and the first of the second (reversed).
        let (a, b) = (faces_of_cell(0), faces_of_cell(1));
        let mut faces = vec![a[1].clone()];
        let mut owner = vec![0];
        faces.extend(a.iter().enumerate().filter(|(i, _)| *i != 1).map(|(_, f)| f.clone()));
        owner.extend([0; 5]);
        faces.extend(b.iter().enumerate().filter(|(i, _)| *i != 0).map(|(_, f)| f.clone()));
        owner.extend([1; 5]);
        (points, faces, owner, vec![1])
    }

    fn write_case(dir: &Path, binary: bool, gz: bool) {
        let (points, faces, owner, neighbour) = two_cells();
        let mesh = dir.join("constant").join("polyMesh");
        std::fs::create_dir_all(&mesh).unwrap();
        let put = |name: &str, bytes: Vec<u8>| {
            if gz {
                let mut out = vec![0x1f, 0x8b, 8, 0, 0, 0, 0, 0, 0, 3];
                out.extend(miniz_oxide::deflate::compress_to_vec(&bytes, 6));
                out.extend([0u8; 8]);
                std::fs::write(mesh.join(format!("{name}.gz")), out).unwrap();
            } else {
                std::fs::write(mesh.join(name), bytes).unwrap();
            }
        };
        let head = |class: &str, object: &str| {
            let h = header(class, object);
            if binary { h.replace("format ascii;", "format binary;\n    arch \"LSB;label=32;scalar=64\";") } else { h }
        };
        let labels = |list: &[u32]| -> Vec<u8> {
            if binary {
                let mut b = format!("{}\n(", list.len()).into_bytes();
                list.iter().for_each(|v| b.extend(v.to_le_bytes()));
                b.extend(b")\n");
                b
            } else {
                format!("{}\n(\n{}\n)\n", list.len(), list.iter().map(u32::to_string).collect::<Vec<_>>().join("\n")).into_bytes()
            }
        };
        let mut pts = head("vectorField", "points").into_bytes();
        if binary {
            pts.extend(format!("{}\n(", points.len()).into_bytes());
            points.iter().flatten().for_each(|v| pts.extend((*v as f64).to_le_bytes()));
            pts.extend(b")\n");
        } else {
            pts.extend(
                format!("{}\n(\n{}\n)\n", points.len(), points.iter().map(|p| format!("({} {} {})", p[0], p[1], p[2])).collect::<Vec<_>>().join("\n"))
                    .into_bytes(),
            );
        }
        put("points", pts);
        let mut f = vec![];
        if binary {
            let mut starts = vec![0u32];
            let mut all = vec![];
            for face in &faces {
                all.extend(face);
                starts.push(all.len() as u32);
            }
            f.extend(head("faceCompactList", "faces").into_bytes());
            f.extend(labels(&starts));
            f.extend(labels(&all));
        } else {
            f.extend(head("faceList", "faces").into_bytes());
            f.extend(
                format!(
                    "{}\n(\n{}\n)\n",
                    faces.len(),
                    faces.iter().map(|f| format!("{}({})", f.len(), f.iter().map(u32::to_string).collect::<Vec<_>>().join(" "))).collect::<Vec<_>>().join("\n")
                )
                .into_bytes(),
            );
        }
        put("faces", f);
        put("owner", [head("labelList", "owner").into_bytes(), labels(&owner)].concat());
        put("neighbour", [head("labelList", "neighbour").into_bytes(), labels(&neighbour)].concat());
    }

    fn write_time(dir: &Path, time: &str, binary: bool) {
        let t = dir.join(time);
        std::fs::create_dir_all(&t).unwrap();
        let ascii = |class: &str, name: &str, body: &str| {
            std::fs::write(
                t.join(name),
                format!(
                    "{}dimensions [0 0 0 0 0 0 0];\ninternalField {body};\nboundaryField\n{{\n    walls {{ type zeroGradient; }}\n}}\n",
                    header(class, name)
                ),
            )
            .unwrap();
        };
        let v: f32 = time.parse().unwrap();
        if binary {
            let mut b = header("volScalarField", "p").replace("format ascii;", "format binary;\n    arch \"LSB;label=32;scalar=32\";").into_bytes();
            b.extend(b"dimensions [0 0 0 0 0 0 0];\ninternalField nonuniform List<scalar> 2(");
            b.extend((1.0 + v).to_le_bytes());
            b.extend((2.0 + v).to_le_bytes());
            b.extend(b");\n");
            std::fs::write(t.join("p"), b).unwrap();
        } else {
            ascii("volScalarField", "p", &format!("nonuniform List<scalar>\n2\n(\n{}\n{}\n)", 1.0 + v, 2.0 + v));
        }
        ascii("volVectorField", "U", "uniform (1 2 2)");
        ascii("pointScalarField", "pp", "uniform 0");
    }

    fn tmp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("kf_foam_{}_{name}", std::process::id()));
        std::fs::remove_dir_all(&d).ok();
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn volume_of(g: &Geometry) -> Arc<kf_core::Volume> {
        match g {
            Geometry::Mesh(m) => m.volume.clone().expect("cells"),
            _ => panic!("a mesh"),
        }
    }

    /// The volume of the cells, each from the tetrahedra it is made of (positive if every cell is the right way round).
    fn cell_volumes(v: &kf_core::Volume) -> Vec<f32> {
        let (mut at, mut out) = (0, vec![]);
        for &ty in v.types.iter() {
            let n = kf_core::volume::nodes_of(ty).unwrap();
            let p = |i: usize| v.positions[v.conn[at + i] as usize];
            out.push(tets_of(ty).iter().map(|t| (p(t[1]) - p(t[0])).cross(p(t[2]) - p(t[0])).dot(p(t[3]) - p(t[0])) / 6.0).sum());
            at += n;
        }
        out
    }

    fn check_two_cells(g: &Geometry, p: [f32; 2]) {
        let v = volume_of(g);
        assert_eq!(*v.types, vec![HEX, HEX]);
        assert!(cell_volumes(&v).iter().all(|&x| (x - 1.0).abs() < 1e-5), "{:?}", cell_volumes(&v));
        let cell = |n: &str| {
            v.cell_attrs
                .iter()
                .find(|a| a.name == n)
                .unwrap_or_else(|| panic!("{n}: {:?}", v.cell_attrs.iter().map(|a| &a.name).collect::<Vec<_>>()))
                .values
                .clone()
        };
        assert_eq!(cell("p"), p.to_vec());
        assert_eq!(cell("U_y"), vec![2.0, 2.0]);
        assert_eq!(cell("U magnitude"), vec![3.0, 3.0]);
        // Only a cell field is read, not a point field.
        assert!(v.cell_attrs.iter().all(|a| !a.name.starts_with("pp")));
        // The surface: ten quadrilaterals of the outside, none where the cells meet.
        let Geometry::Mesh(m) = g else { panic!() };
        assert_eq!(m.indices.len() / 3, 20);
    }

    #[test]
    fn an_ascii_case_is_read_with_its_fields_and_the_cells_the_right_way_round() {
        let d = tmp("ascii");
        write_case(&d, false, false);
        write_time(&d, "0", false);
        write_time(&d, "2", false);
        assert!(is_case(&d));
        check_two_cells(&crate::load(&d.join("2")).unwrap(), [3.0, 4.0]);
        check_two_cells(&crate::load(&d.join("0")).unwrap(), [1.0, 2.0]);
        std::fs::remove_dir_all(d).ok();
    }

    #[test]
    fn fields_that_are_not_wanted_are_not_read() {
        let d = tmp("select");
        write_case(&d, false, false);
        write_time(&d, "0", false);
        let names = |s: &crate::Select| -> Vec<String> {
            let g = crate::load_select(&d.join("0"), s).unwrap();
            let Geometry::Mesh(m) = g else { panic!() };
            let v = m.volume.unwrap();
            v.cell_attrs.iter().map(|a| a.name.clone()).collect()
        };
        let all = names(&crate::Select::all());
        assert!(all.len() >= 2, "{all:?}");
        assert_eq!(names(&crate::Select::only(["p".to_string()])), ["p"]);
        assert!(names(&crate::Select::only([])).is_empty());
        // A vector is chosen by the name of the field, as the scan lists it, and comes with all its components.
        assert!(crate::attribute_names(&d.join("0")).unwrap().contains(&"U".to_string()));
        let u = names(&crate::Select::only(["U".to_string()]));
        assert!(u.len() == 4 && u.iter().all(|n| n.starts_with('U')), "{u:?}");
        std::fs::remove_dir_all(d).ok();
    }

    #[test]
    fn binary_and_gzipped_cases_are_read_too() {
        let d = tmp("binary");
        write_case(&d, true, true);
        write_time(&d, "1", true);
        check_two_cells(&crate::load(&d.join("1")).unwrap(), [2.0, 3.0]);
        let d2 = tmp("binary_plain");
        write_case(&d2, true, false);
        write_time(&d2, "1", true);
        check_two_cells(&crate::load(&d2.join("1")).unwrap(), [2.0, 3.0]);
        std::fs::remove_dir_all(d).ok();
        std::fs::remove_dir_all(d2).ok();
    }

    #[test]
    fn the_times_of_a_case_are_its_frames_in_order_and_the_foam_file_stands_for_it() {
        let d = tmp("times");
        write_case(&d, false, false);
        for t in ["10", "2", "0"] {
            write_time(&d, t, false);
        }
        std::fs::write(d.join("case.foam"), "").unwrap();
        // (Neither of these is a time.)
        std::fs::create_dir_all(d.join("system")).unwrap();
        let opened = crate::expand_dirs(vec![d.join("case.foam")]);
        assert_eq!(opened, vec![d.clone()]);
        let groups = crate::group(&opened);
        assert_eq!(groups.len(), 1);
        assert_eq!(groups[0].frames.iter().map(|f| f.number).collect::<Vec<_>>(), vec![0, 2, 10]);
        // Any of its frames finds them all again.
        assert_eq!(crate::sequence_of(&groups[0].frames[1].path).unwrap().frames.len(), 3);
        // A frame is loaded like a file, and a sequence of cells may change its mesh from frame to frame.
        let g = crate::load(&groups[0].frames[2].path).unwrap();
        let topology = kf_core::Topology::of(&g);
        assert!(crate::load_frame(&groups[0].frames[0].path, &topology).is_ok());
        // Times that are not whole numbers are numbered by their place.
        write_time(&d, "0.5", false);
        let g = crate::sequence_of(&d.join("0.5")).unwrap();
        assert_eq!(g.frames.iter().map(|f| f.number).collect::<Vec<_>>(), vec![0, 1, 2, 3]);
        std::fs::remove_dir_all(d).ok();
    }

    #[test]
    fn a_polyhedron_is_cut_into_pieces_that_fill_it() {
        // A pentagonal prism: two pentagons and five quadrilaterals, 7 faces.
        let d = tmp("prism");
        let n = 5;
        let mut pts = vec![];
        for z in [0.0f32, 2.0] {
            for i in 0..n {
                let a = i as f32 / n as f32 * std::f32::consts::TAU;
                pts.push([a.cos(), a.sin(), z]);
            }
        }
        let mut faces: Vec<Vec<u32>> = vec![(0..n).rev().collect(), (n..2 * n).collect()];
        for i in 0..n {
            faces.push(vec![i, (i + 1) % n, n + (i + 1) % n, n + i]);
        }
        let mesh = d.join("constant").join("polyMesh");
        std::fs::create_dir_all(&mesh).unwrap();
        let list = |class: &str, object: &str, body: String| std::fs::write(mesh.join(object), format!("{}{body}", header(class, object))).unwrap();
        list(
            "vectorField",
            "points",
            format!("{}\n(\n{}\n)\n", pts.len(), pts.iter().map(|p| format!("({} {} {})", p[0], p[1], p[2])).collect::<Vec<_>>().join("\n")),
        );
        list(
            "faceList",
            "faces",
            format!(
                "{}\n(\n{}\n)\n",
                faces.len(),
                faces.iter().map(|f| format!("{}({})", f.len(), f.iter().map(u32::to_string).collect::<Vec<_>>().join(" "))).collect::<Vec<_>>().join("\n")
            ),
        );
        list("labelList", "owner", "7\n(\n0\n0\n0\n0\n0\n0\n0\n)\n".to_string());
        list("labelList", "neighbour", "0\n(\n)\n".to_string());
        std::fs::create_dir_all(d.join("0")).unwrap();
        std::fs::write(d.join("0").join("T"), format!("{}internalField uniform 7;\n", header("volScalarField", "T"))).unwrap();
        let g = crate::load(&d.join("0")).unwrap();
        let v = volume_of(&g);
        // 10 tetrahedra for the pentagons, 5 pyramids for the quadrilaterals.
        assert_eq!(v.types.iter().filter(|&&t| t == kf_core::volume::TET).count(), 10);
        assert_eq!(v.types.iter().filter(|&&t| t == kf_core::volume::PYRAMID).count(), 5);
        let vols = cell_volumes(&v);
        assert!(vols.iter().all(|&x| x > 0.0), "{vols:?}");
        let area = 0.5 * n as f32 * (std::f32::consts::TAU / n as f32).sin();
        assert!((vols.iter().sum::<f32>() - area * 2.0).abs() < 1e-4, "{}", vols.iter().sum::<f32>());
        assert!(v.cell_attrs.iter().find(|a| a.name == "T").unwrap().values.iter().all(|&x| x == 7.0));
        std::fs::remove_dir_all(d).ok();
    }
}
