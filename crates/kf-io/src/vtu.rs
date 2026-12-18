//! VTK XML reader (`.vtu` unstructured grids, `.vtp` polydata, `.vti` image data, `.vts` structured and `.vtr`
//! rectilinear grids, and the parallel `.pvtu`, `.pvtp`, `.pvti`, `.pvts` and `.pvtr`).
//!
//! Data may be written as text (`ascii`), as base64 inside the element (`binary`) or after the XML in an
//! `AppendedData` block (raw or base64); zlib compression is understood. Like the legacy reader, volume cells are
//! shown by their outer surface (and kept for cutting), surface cells as they are, and a file without any surface
//! becomes a point cloud. Vectors become three attributes `name_x`, `name_y`, `name_z`.
//! Several pieces are joined into one mesh. Image data, rectilinear and structured grids are made of hexahedra (or
//! quadrilaterals, if flat). A parallel file (`.pvtu`, `.pvtp`, `.pvti`, `.pvts`, `.pvtr`) is the pieces it names, joined where they meet.
use crate::LoadError;
use crate::vtk::{Cells, Section, build, push_components};
use glam::Vec3;
use kf_core::Geometry;
use std::path::Path;

fn err<T>(s: impl Into<String>) -> Result<T, LoadError> {
    Err(LoadError::Format(format!("VTK XML: {}", s.into())))
}

/// An element: its attributes, the elements inside it, and the text up to the first tag inside or after it.
#[derive(Default, Debug)]
struct Node {
    name: String,
    attrs: Vec<(String, String)>,
    children: Vec<Node>,
    text: std::ops::Range<usize>,
}

impl Node {
    fn attr(&self, key: &str) -> Option<&str> {
        self.attrs.iter().find(|(k, _)| k == key).map(|(_, v)| v.as_str())
    }
    fn child(&self, name: &str) -> Option<&Node> {
        self.children.iter().find(|c| c.name == name)
    }
    fn number(&self, key: &str) -> Result<usize, LoadError> {
        let Some(v) = self.attr(key) else { return err(format!("<{}> has no {key}", self.name)) };
        v.trim().parse().or_else(|_| err(format!("{key}=\"{v}\" is no number")))
    }
}

fn unescape(s: &str) -> String {
    if !s.contains('&') {
        return s.to_string();
    }
    s.replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&apos;", "'").replace("&amp;", "&")
}

/// The `name="value"` pairs of a tag's inside (after its name).
fn attributes(mut s: &str) -> Vec<(String, String)> {
    let mut out = vec![];
    loop {
        s = s.trim_start();
        let Some(eq) = s.find('=') else { return out };
        let key = s[..eq].trim().to_string();
        let rest = s[eq + 1..].trim_start();
        let Some(quote) = rest.chars().next().filter(|c| *c == '"' || *c == '\'') else { return out };
        let Some(end) = rest[1..].find(quote) else { return out };
        out.push((key, unescape(&rest[1..1 + end])));
        s = &rest[end + 2..];
    }
}

/// Read the elements of `bytes` (which may stop anywhere: what is open is closed).
fn parse(bytes: &[u8]) -> Result<Node, LoadError> {
    let mut stack: Vec<Node> = vec![Node::default()];
    let mut i = 0;
    while i < bytes.len() {
        let Some(lt) = bytes[i..].iter().position(|&b| b == b'<').map(|p| p + i) else { break };
        let rest = &bytes[lt..];
        // Comments, declarations and doctypes.
        if rest.starts_with(b"<!--") {
            let Some(end) = find(rest, b"-->") else { break };
            i = lt + end + 3;
            continue;
        }
        if rest.starts_with(b"<?") || rest.starts_with(b"<!") {
            let Some(end) = rest.iter().position(|&b| b == b'>') else { break };
            i = lt + end + 1;
            continue;
        }
        // A tag runs to the next '>' outside quotes.
        let (mut end, mut quote) = (None, None);
        for (k, &b) in rest.iter().enumerate().skip(1) {
            match (quote, b) {
                (Some(q), b) if b == q => quote = None,
                (Some(_), _) => {}
                (None, b'"' | b'\'') => quote = Some(b),
                (None, b'>') => {
                    end = Some(k);
                    break;
                }
                _ => {}
            }
        }
        let Some(end) = end else { break };
        let Ok(inside) = std::str::from_utf8(&rest[1..end]) else { return err("a tag is no text") };
        i = lt + end + 1;
        if let Some(name) = inside.strip_prefix('/') {
            let Some(done) = stack.pop().filter(|_| !stack.is_empty()) else { return err("a closing tag has no opening tag") };
            if done.name != name.trim() {
                return err(format!("<{}> is closed by </{}>", done.name, name.trim()));
            }
            stack.last_mut().expect("the root stays").children.push(done);
            continue;
        }
        let empty = inside.ends_with('/');
        let inside = inside.trim_end_matches('/');
        let (name, attrs) = match inside.find(|c: char| c.is_whitespace()) {
            Some(k) => (&inside[..k], attributes(&inside[k..])),
            None => (inside, vec![]),
        };
        let text_end = bytes[i..].iter().position(|&b| b == b'<').map_or(bytes.len(), |p| p + i);
        let node = Node { name: name.to_string(), attrs, children: vec![], text: i..text_end };
        if empty {
            stack.last_mut().expect("the root stays").children.push(node);
        } else {
            stack.push(node);
        }
    }
    // Close what is still open (the file was cut before the appended data).
    while stack.len() > 1 {
        let done = stack.pop().expect("more than one");
        stack.last_mut().expect("the root stays").children.push(done);
    }
    Ok(stack.pop().expect("the root"))
}

fn find(hay: &[u8], needle: &[u8]) -> Option<usize> {
    // (Looking for the first byte is much faster than comparing at every place, and a file may be gigabytes.)
    let first = *needle.first()?;
    let mut from = 0;
    while let Some(p) = hay[from..].iter().position(|&b| b == first) {
        let at = from + p;
        if hay[at..].starts_with(needle) {
            return Some(at);
        }
        from = at + 1;
    }
    None
}

/// What the file says about how its numbers are stored.
struct Format<'a> {
    bytes: &'a [u8],
    big_endian: bool,
    /// Bytes of the size fields in front of binary data.
    header: usize,
    compressed: bool,
    /// Where the appended data begins (after its underscore) and whether it is base64.
    appended: Option<(usize, bool)>,
}

fn base64_value(c: u8) -> Option<u32> {
    Some(match c {
        b'A'..=b'Z' => c - b'A',
        b'a'..=b'z' => c - b'a' + 26,
        b'0'..=b'9' => c - b'0' + 52,
        b'+' => 62,
        b'/' => 63,
        _ => return None,
    } as u32)
}

/// `n` bytes of base64 text from `pos` (without the white space in it), and where the text goes on.
fn base64_take(s: &[u8], mut pos: usize, n: usize) -> Result<(Vec<u8>, usize), LoadError> {
    let wanted = n.div_ceil(3) * 4;
    let mut out = Vec::with_capacity(crate::reserve(n, s.len().saturating_sub(pos)) + 3);
    let (mut acc, mut bits, mut seen) = (0u32, 0, 0);
    while seen < wanted {
        let Some(&c) = s.get(pos) else { return err("binary data ends too soon") };
        pos += 1;
        if c.is_ascii_whitespace() {
            continue;
        }
        seen += 1;
        if c == b'=' {
            continue;
        }
        let Some(v) = base64_value(c) else { return err("binary data is no base64") };
        acc = acc << 6 | v;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8);
            acc &= (1 << bits) - 1;
        }
    }
    out.truncate(n);
    Ok((out, pos))
}

fn raw_take(s: &[u8], pos: usize, n: usize) -> Result<(Vec<u8>, usize), LoadError> {
    match pos.checked_add(n).and_then(|end| s.get(pos..end)) {
        Some(b) => Ok((b.to_vec(), pos + n)),
        None => err("binary data ends too soon"),
    }
}

impl Format<'_> {
    fn size_field(&self, b: &[u8]) -> usize {
        match (self.header, self.big_endian) {
            (8, false) => u64::from_le_bytes(b[..8].try_into().unwrap()) as usize,
            (8, true) => u64::from_be_bytes(b[..8].try_into().unwrap()) as usize,
            (_, false) => u32::from_le_bytes(b[..4].try_into().unwrap()) as usize,
            (_, true) => u32::from_be_bytes(b[..4].try_into().unwrap()) as usize,
        }
    }

    /// The bytes of one binary data block that starts at `pos` of `s`, uncompressed.
    fn block(&self, s: &[u8], pos: usize, base64: bool) -> Result<Vec<u8>, LoadError> {
        let take = |pos: usize, n: usize| if base64 { base64_take(s, pos, n) } else { raw_take(s, pos, n) };
        let hs = self.header;
        if !self.compressed {
            let (head, next) = take(pos, hs)?;
            let n = self.size_field(&head);
            return Ok(take(next, n)?.0);
        }
        // The header: block count, block size, size of the last block, then the compressed size of every block.
        let (head, _) = take(pos, 3 * hs)?;
        let blocks = self.size_field(&head);
        // No block inflates to more than the header says (nor, whatever it says, to more than a limit).
        let limit = self.size_field(&head[hs..]).max(self.size_field(&head[2 * hs..])).min(crate::max_inflated());
        if blocks > s.len() {
            return err("more compressed blocks than the file has bytes");
        }
        let (head, next) = take(pos, (3 + blocks) * hs)?;
        let sizes: Vec<usize> = (0..blocks).map(|k| self.size_field(&head[(3 + k) * hs..])).collect();
        let total = sizes.iter().try_fold(0usize, |a, &s| a.checked_add(s)).ok_or_else(|| LoadError::Format("the compressed blocks are too large".into()))?;
        let (data, _) = take(next, total)?;
        let (mut out, mut at) = (vec![], 0);
        for size in sizes {
            let part = miniz_oxide::inflate::decompress_to_vec_zlib_with_limit(&data[at..at + size], limit)
                .or_else(|e| err(format!("a compressed block is broken or larger than the header says ({:?})", e.status)))?;
            if out.len() + part.len() > crate::max_inflated() {
                return err("the data is larger than a file can be believed to hold");
            }
            out.extend(part);
            at += size;
        }
        Ok(out)
    }

    /// The numbers of a `DataArray`, each converted by `f`.
    fn array<T>(&self, node: &Node, f: impl Fn(f64) -> T) -> Result<Vec<T>, LoadError> {
        let ty = node.attr("type").unwrap_or("Float32");
        let name = node.attr("Name").unwrap_or("");
        let text = &self.bytes[node.text.clone()];
        let bytes = match node.attr("format").unwrap_or("ascii") {
            "ascii" => {
                let Ok(text) = std::str::from_utf8(text) else { return err(format!("'{name}' is no text")) };
                return text.split_ascii_whitespace().map(|w| w.parse::<f64>().map(&f).or_else(|_| err(format!("'{w}' in '{name}' is no number")))).collect();
            }
            "binary" => self.block(text, 0, true)?,
            "appended" => {
                let Some((start, base64)) = self.appended else { return err(format!("'{name}' is appended, but the file has no appended data")) };
                let offset = node.number("offset")?;
                self.block(&self.bytes[start..], offset, base64)?
            }
            other => return err(format!("data format '{other}' of '{name}' is not supported")),
        };
        let be = self.big_endian;
        macro_rules! each {
            ($t:ty) => {
                bytes
                    .chunks_exact(size_of::<$t>())
                    .map(|c| f(if be { <$t>::from_be_bytes(c.try_into().unwrap()) } else { <$t>::from_le_bytes(c.try_into().unwrap()) } as f64))
                    .collect()
            };
        }
        Ok(match ty {
            "Int8" => each!(i8),
            "UInt8" => each!(u8),
            "Int16" => each!(i16),
            "UInt16" => each!(u16),
            "Int32" => each!(i32),
            "UInt32" => each!(u32),
            "Int64" => each!(i64),
            "UInt64" => each!(u64),
            "Float32" => each!(f32),
            "Float64" => each!(f64),
            other => return err(format!("data type '{other}' of '{name}' is not supported")),
        })
    }
}

fn array_named<'a>(parent: &'a Node, name: &str) -> Result<&'a Node, LoadError> {
    match parent.children.iter().find(|c| c.name == "DataArray" && c.attr("Name") == Some(name)) {
        Some(n) => Ok(n),
        None => err(format!("<{}> has no array '{name}'", parent.name)),
    }
}

/// Cells given by their connectivity and the offsets where they end.
fn cells_of(fmt: &Format, parent: &Node, types: Option<&Node>, fixed: u8) -> Result<Cells, LoadError> {
    let conn = fmt.array(array_named(parent, "connectivity")?, |v| v as u32)?;
    let ends = fmt.array(array_named(parent, "offsets")?, |v| v as usize)?;
    if ends.windows(2).any(|w| w[0] > w[1]) || ends.last().is_some_and(|&e| e > conn.len()) {
        return err("inconsistent cell offsets");
    }
    let types = match types {
        Some(t) => fmt.array(t, |v| v as u8)?,
        None => vec![fixed; ends.len()],
    };
    if types.len() != ends.len() {
        return err("the cell types do not match the cells");
    }
    let mut offsets = Vec::with_capacity(ends.len() + 1);
    offsets.push(0);
    offsets.extend(ends);
    Ok(Cells { types, offsets, conn, grid: None })
}

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Unstructured,
    Poly,
    Image,
    Rectilinear,
    Structured,
}

/// The numbers of an attribute such as `Extent="0 4 0 2 0 0"`.
fn numbers<T: std::str::FromStr, const N: usize>(node: &Node, key: &str) -> Result<Option<[T; N]>, LoadError> {
    let Some(v) = node.attr(key) else { return Ok(None) };
    let list: Vec<T> = v.split_ascii_whitespace().filter_map(|w| w.parse().ok()).collect();
    match list.try_into() {
        Ok(a) => Ok(Some(a)),
        Err(_) => err(format!("{key}=\"{v}\" should be {N} numbers")),
    }
}

/// The points, cells and data of one `Piece` of a data set `grid`.
fn piece(fmt: &Format, grid: &Node, piece: &Node, kind: Kind, select: &crate::Select) -> Result<(Vec<Vec3>, Cells, Section), LoadError> {
    let (points, mut cells, npts, ncells);
    if matches!(kind, Kind::Unstructured | Kind::Poly) {
        npts = piece.number("NumberOfPoints")?;
        let Some(coords) = piece.child("Points").and_then(|p| p.child("DataArray")) else { return err("a piece has no points") };
        let c = fmt.array(coords, |v| v as f32)?;
        if npts.checked_mul(3) != Some(c.len()) {
            return err(format!("{} coordinates for {npts} points", c.len()));
        }
        points = c.as_chunks::<3>().0.iter().map(|c| Vec3::new(c[0], c[1], c[2])).collect();
        let mut found = Cells::default();
        if kind == Kind::Poly {
            // The cells come in this order, and so does their data.
            for (name, ty) in [("Verts", 1), ("Lines", 4), ("Strips", 6), ("Polys", 7)] {
                if let Some(part) = piece.child(name) {
                    found.append(cells_of(fmt, part, None, ty)?);
                }
            }
        } else if let Some(part) = piece.child("Cells") {
            found = cells_of(fmt, part, Some(array_named(part, "types")?), 0)?;
        }
        if found.offsets.is_empty() {
            found.offsets.push(0);
        }
        ncells = found.len();
        cells = found;
    } else {
        let Some(extent) = numbers::<i64, 6>(piece, "Extent")?.or(numbers::<i64, 6>(grid, "WholeExtent")?) else { return err("a piece has no extent") };
        let Some(dims) = crate::grid::dims_of(extent) else { return err("an extent is empty") };
        npts = crate::grid::points_in(dims)?;
        points = match kind {
            Kind::Image => {
                let origin = numbers::<f64, 3>(grid, "Origin")?.unwrap_or([0.0; 3]);
                let spacing = numbers::<f64, 3>(grid, "Spacing")?.unwrap_or([1.0; 3]);
                crate::grid::regular_points(dims, [extent[0], extent[2], extent[4]], origin, spacing, numbers::<f64, 9>(grid, "Direction")?)
            }
            Kind::Rectilinear => {
                let Some(coords) = piece.child("Coordinates") else { return err("a rectilinear piece has no coordinates") };
                let axes: Vec<Vec<f32>> =
                    coords.children.iter().filter(|c| c.name == "DataArray").map(|a| fmt.array(a, |v| v as f32)).collect::<Result<_, _>>()?;
                if axes.len() != 3 || (0..3).any(|a| axes[a].len() != dims[a]) {
                    return err("the coordinates do not fit the extent");
                }
                crate::grid::axes_points(&axes[0], &axes[1], &axes[2])
            }
            _ => {
                let Some(coords) = piece.child("Points").and_then(|p| p.child("DataArray")) else { return err("a piece has no points") };
                let c = fmt.array(coords, |v| v as f32)?;
                if npts.checked_mul(3) != Some(c.len()) {
                    return err(format!("{} coordinates for {npts} points", c.len()));
                }
                c.as_chunks::<3>().0.iter().map(|c| Vec3::new(c[0], c[1], c[2])).collect()
            }
        };
        cells = crate::grid::block_grid(dims);
        ncells = crate::grid::cell_count(dims);
    }

    let mut data = Section { point: vec![], cell: vec![] };
    for (tag, count, out) in [("PointData", npts, &mut data.point), ("CellData", ncells, &mut data.cell)] {
        for array in piece.child(tag).map_or(&[][..], |n| &n.children[..]).iter().filter(|a| a.name == "DataArray") {
            // (Text arrays are of no use here.)
            if array.attr("type") == Some("String") {
                continue;
            }
            let name = array.attr("Name").unwrap_or("data");
            let ncomp = array.attr("NumberOfComponents").and_then(|n| n.trim().parse().ok()).unwrap_or(1usize).max(1);
            if !crate::vtk::wanted(select, name, ncomp) && name != GHOST {
                continue;
            }
            let values = fmt.array(array, |v| v as f32)?;
            if values.len() != count * ncomp {
                return err(format!("'{name}' has {} values for {count} {}", values.len(), if tag == "PointData" { "points" } else { "cells" }));
            }
            push_components(out, name, ncomp, values);
        }
    }
    // A line or a point of a structured grid has no cells to show, and so no use for their data.
    if cells.len() != ncells && !matches!(kind, Kind::Unstructured | Kind::Poly) {
        data.cell.clear();
    }
    drop_ghosts(&mut cells, &mut data);
    let mut points = points;
    crate::highorder::expand(&mut cells, &mut points, &mut data)?;
    if cells.offsets.is_empty() {
        cells.offsets.push(0);
    }
    Ok((points, cells, data))
}

/// The array in which the pieces of a parallel run mark the cells (and points) that are copies of a neighbour's.
const GHOST: &str = "vtkGhostType";

/// Take out the ghost cells: the cells a piece holds only because they border it, which another piece shows. (VTK
/// marks them with bit 1, a duplicate, and bit 32, a hidden cell; the other bits say where a cell is, not that it is
/// not to be shown.) The array itself is of no use as data.
fn drop_ghosts(cells: &mut Cells, data: &mut Section) {
    data.point.retain(|(name, _)| name != GHOST);
    let Some(at) = data.cell.iter().position(|(name, _)| name == GHOST) else { return };
    let (_, flags) = data.cell.remove(at);
    let keep: Vec<bool> = flags.iter().map(|&f| (f as u32) & (1 | 32) == 0).collect();
    if keep.len() != cells.len() || keep.iter().all(|&k| k) {
        return;
    }
    cells.retain(&keep);
    for (_, values) in &mut data.cell {
        *values = values.iter().zip(&keep).filter(|(_, k)| **k).map(|(v, _)| *v).collect();
    }
}

type Parts = (Vec<Vec3>, Cells, Section);

/// Join pieces one after the other. With `weld`, points of different pieces at the same place with the same values
/// are one (the pieces of a parallel run meet at their borders).
fn join(parts: Vec<Parts>, weld: bool) -> Result<Parts, LoadError> {
    let (mut points, mut cells, mut data): (Vec<Vec3>, Cells, Option<Section>) = (vec![], Cells::default(), None);
    let single = parts.len() == 1;
    for (pts, mut cs, d) in parts {
        if single {
            // (One piece is the file's own; a grid stays a grid.)
            if weld {
                cs.materialize();
            }
            (points, cells) = (pts, cs);
        } else {
            let base = points.len() as u32;
            cs.materialize();
            cs.conn.iter_mut().for_each(|i| *i += base);
            points.extend(pts);
            cells.append(cs);
        }
        match &mut data {
            None => data = Some(d),
            Some(all) => {
                let same = |a: &[(String, Vec<f32>)], b: &[(String, Vec<f32>)]| a.len() == b.len() && a.iter().zip(b).all(|(x, y)| x.0 == y.0);
                if !same(&all.point, &d.point) || !same(&all.cell, &d.cell) {
                    return err("the pieces do not have the same data");
                }
                for (a, b) in all.point.iter_mut().zip(d.point).chain(all.cell.iter_mut().zip(d.cell)) {
                    a.1.extend(b.1);
                }
            }
        }
    }
    let Some(mut data) = data else { return err("the file has no piece") };
    if points.is_empty() {
        return err("the file has no points");
    }
    if cells.offsets.is_empty() {
        cells.offsets.push(0);
    }
    if weld {
        let mut seen: rustc_hash::FxHashMap<[u32; 4], u32> = rustc_hash::FxHashMap::default();
        let (mut remap, mut keep) = (Vec::with_capacity(points.len()), vec![]);
        for (i, p) in points.iter().enumerate() {
            // What identifies a point: where it is and what its values are.
            let values = data.point.iter().fold(0u32, |h, (_, v)| h.rotate_left(5) ^ v[i].to_bits()).wrapping_mul(0x9E37_79B1);
            let key = [p.x.to_bits(), p.y.to_bits(), p.z.to_bits(), values];
            let at = *seen.entry(key).or_insert_with(|| {
                keep.push(i);
                keep.len() as u32 - 1
            });
            remap.push(at);
        }
        cells.conn.iter_mut().for_each(|c| *c = remap[*c as usize]);
        points = keep.iter().map(|&i| points[i]).collect();
        for (_, v) in &mut data.point {
            *v = keep.iter().map(|&i| v[i]).collect();
        }
    }
    Ok((points, cells, data))
}

/// The points, cells and data of a VTK XML file; of a parallel one (`.pvtu`, `.pvtp`, `.pvti`, `.pvts`, `.pvtr`), of all the pieces it names.
pub(crate) fn read(path: &Path, select: &crate::Select) -> Result<Parts, LoadError> {
    let bytes = std::fs::read(path)?;
    // The appended data is not XML: it begins after an underscore and may hold anything.
    let appended_tag = find(&bytes, b"<AppendedData");
    let xml = parse(&bytes[..appended_tag.unwrap_or(bytes.len())])?;
    let Some(file) = xml.child("VTKFile") else { return err("not a VTK XML file") };
    let kind = match file.attr("type") {
        Some("UnstructuredGrid") => Kind::Unstructured,
        Some("PolyData") => Kind::Poly,
        Some("ImageData") => Kind::Image,
        Some("RectilinearGrid") => Kind::Rectilinear,
        Some("StructuredGrid") => Kind::Structured,
        Some(t @ ("PUnstructuredGrid" | "PPolyData" | "PImageData" | "PStructuredGrid" | "PRectilinearGrid")) => {
            // The pieces are files of their own, next to this one.
            let Some(grid) = file.children.iter().find(|c| c.name == t) else { return err("the file holds no data set") };
            let dir = path.parent().unwrap_or(Path::new("."));
            let mut parts = vec![];
            for p in grid.children.iter().filter(|c| c.name == "Piece") {
                let Some(source) = p.attr("Source") else { return err("a piece names no file") };
                parts.push(read(&dir.join(source), select)?);
            }
            return join(parts, true);
        }
        Some(other) => return err(format!("data set type {other} is not supported")),
        None => return err("the file has no type"),
    };
    let compressed = match file.attr("compressor") {
        None => false,
        Some("vtkZLibDataCompressor") => true,
        Some(other) => return err(format!("compressor {other} is not supported (zlib is)")),
    };
    let appended = match appended_tag {
        None => None,
        Some(at) => {
            let Some(close) = bytes[at..].iter().position(|&b| b == b'>').map(|p| p + at) else { return err("the appended data is cut off") };
            let tag = String::from_utf8_lossy(&bytes[at + "<AppendedData".len()..close]).into_owned();
            let base64 = attributes(&tag).iter().any(|(k, v)| k == "encoding" && v == "base64");
            let Some(under) = bytes[close..].iter().position(|&b| b == b'_').map(|p| p + close) else { return err("the appended data has no start mark") };
            Some((under + 1, base64))
        }
    };
    let fmt = Format {
        bytes: &bytes,
        big_endian: file.attr("byte_order") == Some("BigEndian"),
        header: if file.attr("header_type") == Some("UInt64") { 8 } else { 4 },
        compressed,
        appended,
    };
    let name = match kind {
        Kind::Unstructured => "UnstructuredGrid",
        Kind::Poly => "PolyData",
        Kind::Image => "ImageData",
        Kind::Rectilinear => "RectilinearGrid",
        Kind::Structured => "StructuredGrid",
    };
    let Some(grid) = file.children.iter().find(|c| c.name == name) else { return err("the file holds no data set") };
    let parts = grid.children.iter().filter(|c| c.name == "Piece").map(|p| piece(&fmt, grid, p, kind, select)).collect::<Result<Vec<_>, _>>()?;
    join(parts, false)
}

/// The files of a ParaView collection (`.pvd`) with the times they belong to, in the order of the times. Of the
/// parts that belong to one time only the first is taken, and files that are not there are left out.
pub(crate) fn collection(path: &Path) -> Result<Vec<(f64, std::path::PathBuf)>, LoadError> {
    let bytes = std::fs::read(path)?;
    let xml = parse(&bytes)?;
    let Some(set) = xml.child("VTKFile").and_then(|f| f.child("Collection")) else { return err("not a ParaView collection") };
    let dir = path.parent().unwrap_or(Path::new("."));
    let mut out: Vec<(f64, std::path::PathBuf)> = vec![];
    for d in set.children.iter().filter(|c| c.name == "DataSet") {
        let (Some(file), time) = (d.attr("file"), d.attr("timestep").and_then(|t| t.trim().parse::<f64>().ok()).unwrap_or(0.0)) else { continue };
        let Some(p) = crate::inside(dir, file) else { continue };
        if p.is_file() && !out.iter().any(|(t, _)| *t == time) {
            out.push((time, p));
        }
    }
    out.sort_by(|a, b| a.0.total_cmp(&b.0));
    Ok(out)
}

/// The piece files a parallel file (`.pvtu`, `.pvtp`, `.pvti`, `.pvts`, `.pvtr`) names, next to it; none for any other
/// file, or one that cannot be read.
pub(crate) fn pieces_of(path: &Path) -> Vec<std::path::PathBuf> {
    let parallel = path
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase)
        .is_some_and(|e| matches!(e.as_str(), "pvtu" | "pvtp" | "pvti" | "pvts" | "pvtr"));
    if !parallel {
        return vec![];
    }
    let Ok(bytes) = std::fs::read(path) else { return vec![] };
    let Ok(xml) = parse(&bytes) else { return vec![] };
    let dir = path.parent().unwrap_or(Path::new("."));
    let Some(grid) = xml.child("VTKFile").and_then(|f| f.children.iter().find(|c| c.name.starts_with('P'))) else { return vec![] };
    grid.children.iter().filter(|c| c.name == "Piece").filter_map(|p| p.attr("Source")).filter_map(|s| crate::inside(dir, s)).collect()
}

pub fn load(path: &Path, select: &crate::Select) -> Result<Geometry, LoadError> {
    let (points, cells, data) = read(path, select)?;
    Ok(build(points, &cells, data))
}

#[cfg(test)]
mod tests {
    use super::*;
    use kf_core::{Geometry, TriMesh};

    fn write(name: &str, bytes: &[u8]) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("kf_vtu_{}_{name}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join(name);
        std::fs::write(&p, bytes).unwrap();
        p
    }

    fn base64(b: &[u8]) -> String {
        const A: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
        let mut s = String::new();
        for c in b.chunks(3) {
            let v = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
            for k in 0..4 {
                if k <= c.len() {
                    s.push(A[(v >> (18 - 6 * k) & 63) as usize] as char);
                } else {
                    s.push('=');
                }
            }
        }
        s
    }

    /// Two tetrahedra that share a face, with a vector and a scalar at the points and a value per cell.
    const POINTS: [f32; 15] = [0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 1.0, 1.0, 1.0];
    const CONN: [i32; 8] = [0, 1, 2, 3, 1, 2, 3, 4];
    const VELOCITY: [f32; 15] = [0.0, 0.0, 1.0, 0.0, 0.0, 2.0, 0.0, 0.0, 3.0, 0.0, 0.0, 4.0, 3.0, 4.0, 0.0];
    const PRESSURE: [f32; 5] = [10.0, 11.0, 12.0, 13.0, 14.0];

    fn le<T: Copy, const N: usize>(v: &[T], f: impl Fn(T) -> [u8; N]) -> Vec<u8> {
        v.iter().flat_map(|&x| f(x)).collect()
    }
    fn f32s(v: &[f32]) -> Vec<u8> {
        le(v, f32::to_le_bytes)
    }
    fn i32s(v: &[i32]) -> Vec<u8> {
        le(v, i32::to_le_bytes)
    }

    /// The arrays of the file as (type, name, components, bytes).
    fn arrays() -> Vec<(&'static str, &'static str, usize, Vec<u8>)> {
        vec![
            ("Float32", "velocity", 3, f32s(&VELOCITY)),
            ("Float32", "pressure", 1, f32s(&PRESSURE)),
            ("Float32", "", 3, f32s(&POINTS)),
            ("Int32", "connectivity", 1, i32s(&CONN)),
            ("Int32", "offsets", 1, i32s(&[4, 8])),
            ("UInt8", "types", 1, vec![10, 10]),
            ("Float32", "temperature", 1, f32s(&[100.0, 200.0])),
        ]
    }

    /// The file as text, with the data stored by `store(bytes) -> (attributes, content)`.
    fn xml(extra: &str, mut store: impl FnMut(&[u8]) -> (String, String)) -> String {
        let mut a = arrays().into_iter().map(|(ty, name, nc, bytes)| {
            let (attrs, content) = store(&bytes);
            let name = if name.is_empty() { String::new() } else { format!(" Name=\"{name}\"") };
            format!("<DataArray type=\"{ty}\"{name} NumberOfComponents=\"{nc}\" {attrs}>{content}</DataArray>")
        });
        let (velocity, pressure, points, conn, offsets, types, temperature) =
            (a.next().unwrap(), a.next().unwrap(), a.next().unwrap(), a.next().unwrap(), a.next().unwrap(), a.next().unwrap(), a.next().unwrap());
        format!(
            "<?xml version=\"1.0\"?>\n<VTKFile type=\"UnstructuredGrid\" version=\"1.0\" {extra}>\n<UnstructuredGrid><Piece NumberOfPoints=\"5\" NumberOfCells=\"2\">\n<PointData Vectors=\"velocity\">{velocity}{pressure}</PointData>\n<CellData>{temperature}</CellData>\n<Points>{points}</Points>\n<Cells>{conn}{offsets}{types}</Cells>\n</Piece></UnstructuredGrid>\n</VTKFile>\n"
        )
    }

    /// ASCII text for each array, by its type.
    fn ascii_file() -> String {
        let all: Vec<String> = arrays()
            .into_iter()
            .map(|(ty, _, _, bytes)| {
                let n = match ty {
                    "Float32" | "Int32" => 4,
                    _ => 1,
                };
                let nums: Vec<String> = bytes
                    .chunks(n)
                    .map(|c| match ty {
                        "Float32" => f32::from_le_bytes(c.try_into().unwrap()).to_string(),
                        "Int32" => i32::from_le_bytes(c.try_into().unwrap()).to_string(),
                        _ => c[0].to_string(),
                    })
                    .collect();
                nums.join(" ")
            })
            .collect();
        let mut it = all.into_iter();
        xml("", move |_| ("format=\"ascii\"".into(), it.next().unwrap()))
    }

    fn mesh(g: Geometry) -> TriMesh {
        match g {
            Geometry::Mesh(m) => m,
            _ => panic!("expected a mesh"),
        }
    }

    fn check(g: Geometry) {
        let m = mesh(g);
        // Two tetrahedra sharing a face have six faces on the outside.
        assert_eq!(m.indices.len() / 3, 6);
        let names: Vec<_> = m.attrs.iter().map(|a| a.name.as_str()).collect();
        assert_eq!(names, ["velocity_x", "velocity_y", "velocity_z", "pressure", "temperature", "velocity magnitude"]);
        let pressure = m.attrs.iter().find(|a| a.name == "pressure").unwrap();
        assert!(pressure.values.iter().all(|v| PRESSURE.contains(v)));
        let temperature = m.attrs.iter().find(|a| a.name == "temperature").unwrap();
        assert!(temperature.values.iter().all(|&v| v == 100.0 || v == 200.0));
        let volume = m.volume.as_ref().expect("the cells are kept");
        assert_eq!(volume.cell_count(), 2);
        assert_eq!(volume.positions.len(), 5);
    }

    #[test]
    fn text_data_is_read_as_a_volume_mesh() {
        let p = write("ascii.vtu", ascii_file().as_bytes());
        let g = crate::load(&p).unwrap();
        check(g);
    }

    #[test]
    fn only_the_wanted_arrays_of_a_volume_mesh_are_read() {
        let p = write("select.vtu", ascii_file().as_bytes());
        let all = crate::load(&p).unwrap();
        let names: Vec<String> = all.attrs().iter().map(|a| a.name.clone()).collect();
        assert!(names.len() > 2, "{names:?}");
        let one = names.iter().find(|n| !n.contains("magnitude")).unwrap().clone();
        let g = crate::load_select(&p, &crate::Select::only([one.clone()])).unwrap();
        assert_eq!(g.attrs().iter().map(|a| a.name.clone()).collect::<Vec<_>>(), std::slice::from_ref(&one));
        let Geometry::Mesh(m) = g else { panic!("a mesh") };
        let v = m.volume.expect("the cells are still there");
        assert_eq!(v.point_attrs.iter().chain(&v.cell_attrs).map(|a| a.name.clone()).collect::<Vec<_>>(), [one]);
        assert_eq!(v.cell_count(), 2);
    }

    #[test]
    fn data_in_base64_with_and_without_compression_reads_the_same() {
        let reference = mesh(crate::load(&write("ref.vtu", ascii_file().as_bytes())).unwrap());
        let same = |g: Geometry| {
            let m = mesh(g);
            assert_eq!(m.positions, reference.positions);
            assert_eq!(m.indices, reference.indices);
            assert_eq!(m.attrs.iter().map(|a| a.values.clone()).collect::<Vec<_>>(), reference.attrs.iter().map(|a| a.values.clone()).collect::<Vec<_>>());
        };
        // Plain: a size, then the data, each in base64 of its own.
        let plain = xml("byte_order=\"LittleEndian\"", |b| ("format=\"binary\"".into(), format!("{}{}", base64(&(b.len() as u32).to_le_bytes()), base64(b))));
        same(crate::load(&write("plain.vtu", plain.as_bytes())).unwrap());
        // Compressed in blocks of 8 bytes: a header of the counts and sizes, then the blocks.
        let zlib = |b: &[u8]| -> String {
            let blocks: Vec<Vec<u8>> = b.chunks(8).map(|c| miniz_oxide::deflate::compress_to_vec_zlib(c, 6)).collect();
            let last = b.len() - (b.len() - 1) / 8 * 8;
            let head: Vec<u8> = [blocks.len() as u32, 8, last as u32]
                .iter()
                .chain(blocks.iter().map(|c| c.len() as u32).collect::<Vec<_>>().iter())
                .flat_map(|v| v.to_le_bytes())
                .collect();
            format!("{}{}", base64(&head), base64(&blocks.concat()))
        };
        let compressed = xml("byte_order=\"LittleEndian\" compressor=\"vtkZLibDataCompressor\"", |b| ("format=\"binary\"".into(), zlib(b)));
        same(crate::load(&write("zlib.vtu", compressed.as_bytes())).unwrap());
    }

    #[test]
    fn a_compressed_block_cannot_inflate_to_more_than_the_header_says() {
        // The header says 8 bytes to a block; the block is 20 MB of zeros (a few kilobytes compressed).
        let bomb = xml("byte_order=\"LittleEndian\" compressor=\"vtkZLibDataCompressor\"", |_| {
            let block = miniz_oxide::deflate::compress_to_vec_zlib(&vec![0u8; 20_000_000], 6);
            let head: Vec<u8> = [1u32, 8, 8, block.len() as u32].iter().flat_map(|v| v.to_le_bytes()).collect();
            ("format=\"binary\"".into(), format!("{}{}", base64(&head), base64(&block)))
        });
        let message = crate::load(&write("bomb.vtu", bomb.as_bytes())).err().expect("an error").to_string();
        assert!(message.contains("larger than the header says"), "{message}");
    }

    #[test]
    fn appended_data_raw_or_base64_is_found_by_its_offsets() {
        let reference = mesh(crate::load(&write("ref2.vtu", ascii_file().as_bytes())).unwrap());
        for base64_encoded in [false, true] {
            let mut blob: Vec<u8> = vec![];
            let text = xml("byte_order=\"LittleEndian\" header_type=\"UInt64\"", |b| {
                let at = blob.len();
                let mut piece = (b.len() as u64).to_le_bytes().to_vec();
                if base64_encoded {
                    blob.extend(format!("{}{}", base64(&piece), base64(b)).bytes());
                } else {
                    piece.extend(b);
                    blob.extend(piece);
                }
                (format!("format=\"appended\" offset=\"{at}\""), String::new())
            });
            let mut file = text
                .trim_end()
                .replace("</VTKFile>", &format!("<AppendedData encoding=\"{}\">\n_", if base64_encoded { "base64" } else { "raw" }))
                .into_bytes();
            file.extend(&blob);
            file.extend(b"\n</AppendedData>\n</VTKFile>\n");
            let loaded = crate::load(&write(&format!("appended{base64_encoded}.vtu"), &file));
            let m = mesh(loaded.unwrap_or_else(|e| panic!("base64 {base64_encoded}: {e}")));
            assert_eq!((m.positions.clone(), m.indices.clone()), (reference.positions.clone(), reference.indices.clone()));
        }
    }

    #[test]
    fn big_endian_data_is_swapped() {
        let swapped = xml("byte_order=\"BigEndian\"", |b| {
            // Every array here is made of 4-byte numbers or single bytes; swap the 4-byte ones.
            let four = b.len() % 4 == 0;
            let data: Vec<u8> = if four { b.chunks(4).flat_map(|c| c.iter().rev().copied().collect::<Vec<_>>()).collect() } else { b.to_vec() };
            ("format=\"binary\"".into(), format!("{}{}", base64(&(b.len() as u32).to_be_bytes()), base64(&data)))
        });
        // The 'types' array is two bytes, which is not a multiple of four, and is left as it is.
        let m = mesh(crate::load(&write("big.vtu", swapped.as_bytes())).unwrap());
        assert_eq!(m.indices.len() / 3, 6);
        assert!(m.positions.iter().all(|p| p.max_element() <= 1.0));
    }

    #[test]
    fn polydata_triangles_and_quads_are_a_surface_and_lines_alone_are_points() {
        let tri = "<?xml version=\"1.0\"?><VTKFile type=\"PolyData\" version=\"0.1\"><PolyData><Piece NumberOfPoints=\"4\" NumberOfCells=\"2\">\
            <CellData><DataArray type=\"Float32\" Name=\"id\" format=\"ascii\">7 8</DataArray></CellData>\
            <Points><DataArray type=\"Float32\" NumberOfComponents=\"3\" format=\"ascii\">0 0 0 1 0 0 1 1 0 0 1 0</DataArray></Points>\
            <Polys><DataArray type=\"Int64\" Name=\"connectivity\" format=\"ascii\">0 1 2 0 2 3</DataArray><DataArray type=\"Int64\" Name=\"offsets\" format=\"ascii\">3 6</DataArray></Polys>\
            </Piece></PolyData></VTKFile>";
        let m = mesh(crate::load(&write("tri.vtp", tri.as_bytes())).unwrap());
        assert_eq!(m.indices.len(), 6);
        assert!(m.volume.is_none());
        let id = m.attrs.iter().find(|a| a.name == "id").unwrap();
        assert!(id.values.contains(&7.0) && id.values.contains(&8.0));
        let lines = tri.replace("Polys", "Lines");
        assert!(matches!(crate::load(&write("lines.vtp", lines.as_bytes())).unwrap(), Geometry::Points(_)));
    }

    #[test]
    fn pieces_are_joined_and_broken_files_are_reported() {
        let one = ascii_file();
        let (head, rest) = one.split_once("<Piece").unwrap();
        let (piece, tail) = rest.split_once("</Piece>").unwrap();
        let two = format!("{head}<Piece{piece}</Piece><Piece{piece}</Piece>{tail}");
        let m = mesh(crate::load(&write("two.vtu", two.as_bytes())).unwrap());
        assert_eq!(m.volume.as_ref().unwrap().cell_count(), 4);
        assert_eq!(m.volume.as_ref().unwrap().positions.len(), 10);
        for (name, text) in [
            ("grid.vti", one.replace("UnstructuredGrid", "ImageData")),
            ("cut.vtu", one[..one.len() / 2].to_string()),
            ("lz4.vtu", one.replace("version=\"1.0\"", "version=\"1.0\" compressor=\"vtkLZ4DataCompressor\"")),
            ("count.vtu", one.replace("NumberOfPoints=\"5\"", "NumberOfPoints=\"6\"")),
        ] {
            assert!(crate::load(&write(name, text.as_bytes())).is_err(), "{name}");
        }
    }

    #[test]
    fn a_sequence_may_change_its_mesh_from_frame_to_frame() {
        let a = write("seq_0001.vtu", ascii_file().as_bytes());
        let b = write("seq_0002.vtu", ascii_file().replace("0 1 2 3 1 2 3 4", "0 1 2 3 0 1 2 4").as_bytes());
        let first = crate::load(&a).unwrap();
        let topology = kf_core::Topology::of(&first);
        let frame = crate::load_frame(&b, &topology).unwrap();
        let mesh = frame.mesh.expect("the frame brings its connectivity");
        assert_ne!(mesh.indices, topology.indices.clone().unwrap());
        // A format with a fixed mesh still has to keep it.
        assert!(!crate::meshes_may_change(Path::new("x.ply")) && crate::meshes_may_change(Path::new("x.VTU")));
    }

    fn file(name: &str, content: &str) -> std::path::PathBuf {
        write(name, content.as_bytes())
    }

    fn array(ty: &str, name: &str, ncomp: usize, values: &str) -> String {
        format!("<DataArray type=\"{ty}\" Name=\"{name}\" NumberOfComponents=\"{ncomp}\" format=\"ascii\">{values}</DataArray>")
    }

    fn volume(g: &Geometry) -> std::sync::Arc<kf_core::Volume> {
        match g {
            Geometry::Mesh(m) => m.volume.clone().expect("cells"),
            _ => panic!("a mesh"),
        }
    }

    #[test]
    fn image_data_is_a_block_of_hexahedra_with_its_data() {
        let xml = format!(
            "<VTKFile type=\"ImageData\" version=\"0.1\"><ImageData WholeExtent=\"0 2 0 1 0 1\" Origin=\"1 0 0\" Spacing=\"0.5 1 2\"><Piece Extent=\"0 2 0 1 0 1\">\
             <PointData>{}</PointData><CellData>{}</CellData></Piece></ImageData></VTKFile>",
            array("Float32", "f", 1, "0 1 2 0 1 2 0 1 2 0 1 2"),
            array("Float32", "c", 1, "10 20")
        );
        let g = crate::load(&file("a.vti", &xml)).unwrap();
        let v = volume(&g);
        assert_eq!(*v.types, vec![12, 12]);
        assert_eq!(v.positions.len(), 12);
        assert_eq!(v.positions[1], Vec3::new(1.5, 0.0, 0.0));
        assert_eq!(v.positions[11], Vec3::new(2.0, 1.0, 2.0));
        assert_eq!(v.cell_attrs.iter().find(|a| a.name == "c").unwrap().values, vec![10.0, 20.0]);
        assert_eq!(v.point_attrs.iter().find(|a| a.name == "f").unwrap().values[2], 2.0);
        // The extent may start anywhere: the points follow it.
        let xml = xml.replace("Extent=\"0 2 0 1 0 1\" Origin", "Extent=\"2 4 0 1 0 1\" Origin").replace("<Piece Extent=\"0 2", "<Piece Extent=\"2 4");
        assert_eq!(volume(&crate::load(&file("b.vti", &xml)).unwrap()).positions[0], Vec3::new(2.0, 0.0, 0.0));
    }

    #[test]
    fn ghost_cells_are_left_out_and_so_is_their_array() {
        let xml = format!(
            "<VTKFile type=\"ImageData\"><ImageData WholeExtent=\"0 3 0 1 0 1\"><Piece Extent=\"0 3 0 1 0 1\"><PointData>{}</PointData><CellData>{}{}</CellData></Piece></ImageData></VTKFile>",
            array("UInt8", "vtkGhostType", 1, &"0 ".repeat(16)),
            array("UInt8", "vtkGhostType", 1, "0 1 2"),
            array("Float32", "c", 1, "10 20 30")
        );
        let v = volume(&crate::load(&file("ghost.vti", &xml)).unwrap());
        // The second cell is a duplicate; the third only says it is on a border (bit 2), and stays.
        assert_eq!(v.cell_count(), 2);
        assert_eq!(v.cell_attrs.iter().map(|a| a.name.as_str()).collect::<Vec<_>>(), ["c"]);
        assert_eq!(v.cell_attrs[0].values, vec![10.0, 30.0]);
        assert!(v.point_attrs.iter().all(|a| a.name != "vtkGhostType"));
    }

    #[test]
    fn a_flat_grid_is_a_surface_and_a_line_is_points() {
        let flat = "<VTKFile type=\"ImageData\"><ImageData WholeExtent=\"0 2 0 2 0 0\"><Piece Extent=\"0 2 0 2 0 0\"><CellData>CELLS</CellData></Piece></ImageData></VTKFile>"
            .replace("CELLS", &array("Float32", "c", 1, "1 2 3 4"));
        let Geometry::Mesh(m) = crate::load(&file("flat.vti", &flat)).unwrap() else { panic!("a mesh") };
        assert_eq!((m.indices.len() / 3, m.volume.is_none()), (8, true));
        let line = "<VTKFile type=\"ImageData\"><ImageData WholeExtent=\"0 3 0 0 0 0\"><Piece Extent=\"0 3 0 0 0 0\"><PointData>@P@</PointData><CellData>@C@</CellData></Piece></ImageData></VTKFile>"
            .replace("@P@", &array("Float32", "p", 1, "1 2 3 4"))
            .replace("@C@", &array("Float32", "c", 1, "1 2 3"));
        let Geometry::Points(p) = crate::load(&file("line.vti", &line)).unwrap() else { panic!("points") };
        assert_eq!(p.positions.len(), 4);
    }

    #[test]
    fn rectilinear_and_structured_grids_are_read() {
        let r = format!(
            "<VTKFile type=\"RectilinearGrid\"><RectilinearGrid WholeExtent=\"0 2 0 1 0 1\"><Piece Extent=\"0 2 0 1 0 1\"><Coordinates>{}{}{}</Coordinates></Piece></RectilinearGrid></VTKFile>",
            array("Float32", "x", 1, "0 1 3"),
            array("Float32", "y", 1, "0 2"),
            array("Float32", "z", 1, "0 1")
        );
        let v = volume(&crate::load(&file("r.vtr", &r)).unwrap());
        assert_eq!((v.types.len(), v.positions[2]), (2, Vec3::new(3.0, 0.0, 0.0)));
        let corners = "0 0 0 1 0 0 0 1 0 1 1 0 0 0 1 1 0 1 0 1 1 1 1 1";
        let s = format!(
            "<VTKFile type=\"StructuredGrid\"><StructuredGrid WholeExtent=\"0 1 0 1 0 1\"><Piece Extent=\"0 1 0 1 0 1\"><Points>{}</Points></Piece></StructuredGrid></VTKFile>",
            array("Float32", "", 3, corners)
        );
        let v = volume(&crate::load(&file("s.vts", &s)).unwrap());
        assert_eq!((v.types.to_vec(), v.positions.len()), (vec![12], 8));
    }

    fn tet(points: &str) -> String {
        format!(
            "<VTKFile type=\"UnstructuredGrid\"><UnstructuredGrid><Piece NumberOfPoints=\"4\" NumberOfCells=\"1\"><PointData>{}</PointData><Points>{}</Points><Cells>{}{}{}</Cells></Piece></UnstructuredGrid></VTKFile>",
            array("Float32", "p", 1, "1 1 1 1"),
            array("Float32", "", 3, points),
            array("Int32", "connectivity", 1, "0 1 2 3"),
            array("Int32", "offsets", 1, "4"),
            array("UInt8", "types", 1, "10")
        )
    }

    #[test]
    fn the_pieces_of_a_parallel_file_are_joined_where_they_meet() {
        let dir = file("p_0.vtu", &tet("0 0 0 1 0 0 0 1 0 0 0 1")).parent().unwrap().to_path_buf();
        std::fs::write(dir.join("p_1.vtu"), tet("1 0 0 0 1 0 0 0 1 1 1 1")).unwrap();
        let pvtu = "<VTKFile type=\"PUnstructuredGrid\"><PUnstructuredGrid GhostLevel=\"0\"><PPointData><PDataArray type=\"Float32\" Name=\"p\"/></PPointData>\
                    <Piece Source=\"p_0.vtu\"/><Piece Source=\"p_1.vtu\"/></PUnstructuredGrid></VTKFile>";
        std::fs::write(dir.join("p.pvtu"), pvtu).unwrap();
        let g = crate::load(&dir.join("p.pvtu")).unwrap();
        let v = volume(&g);
        // Five points, not eight, and the face where they meet is inside, not on the surface: 4 + 4 - 2 triangles.
        assert_eq!((v.types.len(), v.positions.len()), (2, 5));
        let Geometry::Mesh(m) = &g else { panic!() };
        assert_eq!(m.indices.len() / 3, 6);
        // The file of one piece alone still has its own surface.
        let Geometry::Mesh(m) = crate::load(&dir.join("p_0.vtu")).unwrap() else { panic!() };
        assert_eq!(m.indices.len() / 3, 4);
    }

    /// Two pieces of a grid 0..4 in x that share the points at x = 2, written as the files of a parallel run.
    fn parallel_grid(kind: &str, extension: &str, piece: impl Fn(i64, i64) -> String) -> std::path::PathBuf {
        let dir = file(&format!("{kind}_0.{extension}"), &piece(0, 2)).parent().unwrap().to_path_buf();
        std::fs::write(dir.join(format!("{kind}_1.{extension}")), piece(2, 4)).unwrap();
        let whole = "0 4 0 1 0 1";
        let xml = format!(
            "<VTKFile type=\"P{kind}\"><P{kind} WholeExtent=\"{whole}\" GhostLevel=\"0\"><PPointData><PDataArray type=\"Float32\" Name=\"f\"/></PPointData>\
             <Piece Extent=\"0 2 0 1 0 1\" Source=\"{kind}_0.{extension}\"/><Piece Extent=\"2 4 0 1 0 1\" Source=\"{kind}_1.{extension}\"/></P{kind}></VTKFile>"
        );
        let path = dir.join(format!("{kind}.p{extension}"));
        std::fs::write(&path, xml).unwrap();
        path
    }

    /// What the joined grid must be: 4 cells in a row, 5 x 2 x 2 points where the pieces share a layer, and the data in place.
    fn check_parallel_grid(path: &std::path::Path) {
        let g = crate::load(path).unwrap();
        let v = volume(&g);
        assert_eq!(*v.types, vec![12; 4]);
        assert_eq!(v.positions.len(), 20, "the points where the pieces meet are one");
        // Every cell has its data, in the order of the pieces, and every point its value: the x it lies at.
        assert_eq!(v.cell_attrs.iter().find(|a| a.name == "c").unwrap().values, vec![1.0, 2.0, 3.0, 4.0]);
        let f = &v.point_attrs.iter().find(|a| a.name == "f").unwrap().values;
        assert!(v.positions.iter().zip(f).all(|(p, f)| (p.x - f).abs() < 1e-6));
        // The shared layer is inside, so only the outside of the box shows: 18 quads (4 + 4 on top and bottom, 4 + 4 on
        // the sides, 1 + 1 at the ends), two triangles each.
        let Geometry::Mesh(m) = &g else { panic!() };
        assert_eq!(m.indices.len() / 3, 36);
        // (And the joined grid reaches from 0 to 4.)
        assert_eq!((m.positions.iter().map(|p| p.x).fold(f32::MAX, f32::min), m.positions.iter().map(|p| p.x).fold(f32::MIN, f32::max)), (0.0, 4.0));
    }

    #[test]
    fn a_parallel_image_file_joins_its_pieces_where_their_extents_meet() {
        let piece = |lo: i64, hi: i64| {
            let n = ((hi - lo + 1) * 4) as usize;
            let f: Vec<String> = (0..4).flat_map(|_| (lo..=hi).map(|x| x.to_string())).collect();
            let c: Vec<String> = (lo..hi).map(|x| (x + 1).to_string()).collect();
            assert_eq!(f.len(), n);
            format!(
                "<VTKFile type=\"ImageData\"><ImageData WholeExtent=\"0 4 0 1 0 1\" Origin=\"0 0 0\" Spacing=\"1 1 1\"><Piece Extent=\"{lo} {hi} 0 1 0 1\"><PointData>{}</PointData><CellData>{}</CellData></Piece></ImageData></VTKFile>",
                array("Float32", "f", 1, &f.join(" ")),
                array("Float32", "c", 1, &c.join(" "))
            )
        };
        check_parallel_grid(&parallel_grid("ImageData", "vti", piece));
    }

    #[test]
    fn a_parallel_rectilinear_file_joins_its_pieces_where_their_extents_meet() {
        let piece = |lo: i64, hi: i64| {
            let xs: Vec<String> = (lo..=hi).map(|x| x.to_string()).collect();
            let f: Vec<String> = (0..4).flat_map(|_| (lo..=hi).map(|x| x.to_string())).collect();
            let c: Vec<String> = (lo..hi).map(|x| (x + 1).to_string()).collect();
            format!(
                "<VTKFile type=\"RectilinearGrid\"><RectilinearGrid WholeExtent=\"0 4 0 1 0 1\"><Piece Extent=\"{lo} {hi} 0 1 0 1\"><PointData>{}</PointData><CellData>{}</CellData>\
                 <Coordinates>{}{}{}</Coordinates></Piece></RectilinearGrid></VTKFile>",
                array("Float32", "f", 1, &f.join(" ")),
                array("Float32", "c", 1, &c.join(" ")),
                array("Float32", "x", 1, &xs.join(" ")),
                array("Float32", "y", 1, "0 1"),
                array("Float32", "z", 1, "0 1")
            )
        };
        check_parallel_grid(&parallel_grid("RectilinearGrid", "vtr", piece));
    }

    #[test]
    fn a_parallel_structured_file_joins_its_pieces_where_their_extents_meet() {
        let piece = |lo: i64, hi: i64| {
            // x runs fastest, then y, then z.
            let points: Vec<String> = (0..2).flat_map(|z| (0..2).flat_map(move |y| (lo..=hi).map(move |x| format!("{x} {y} {z}")))).collect();
            let f: Vec<String> = (0..4).flat_map(|_| (lo..=hi).map(|x| x.to_string())).collect();
            let c: Vec<String> = (lo..hi).map(|x| (x + 1).to_string()).collect();
            format!(
                "<VTKFile type=\"StructuredGrid\"><StructuredGrid WholeExtent=\"0 4 0 1 0 1\"><Piece Extent=\"{lo} {hi} 0 1 0 1\"><PointData>{}</PointData><CellData>{}</CellData><Points>{}</Points></Piece></StructuredGrid></VTKFile>",
                array("Float32", "f", 1, &f.join(" ")),
                array("Float32", "c", 1, &c.join(" ")),
                array("Float32", "", 3, &points.join(" "))
            )
        };
        check_parallel_grid(&parallel_grid("StructuredGrid", "vts", piece));
    }

    #[test]
    fn a_collection_lists_the_frames_of_a_sequence_by_time() {
        let dir = file("c_a.vtu", &tet("0 0 0 1 0 0 0 1 0 0 0 1")).parent().unwrap().to_path_buf();
        std::fs::write(dir.join("c_b.vtu"), tet("0 0 0 2 0 0 0 2 0 0 0 2")).unwrap();
        let pvd = "<VTKFile type=\"Collection\"><Collection>\
                   <DataSet timestep=\"1.5\" part=\"0\" file=\"c_b.vtu\"/><DataSet timestep=\"0.5\" part=\"0\" file=\"c_a.vtu\"/>\
                   <DataSet timestep=\"2.5\" part=\"0\" file=\"gone.vtu\"/><DataSet timestep=\"0.5\" part=\"1\" file=\"c_b.vtu\"/></Collection></VTKFile>";
        let path = dir.join("run.pvd");
        std::fs::write(&path, pvd).unwrap();
        let groups = crate::group(std::slice::from_ref(&path));
        assert_eq!(groups.len(), 1);
        assert_eq!(groups[0].name, "run");
        assert_eq!(
            groups[0].frames.iter().map(|f| (f.number, f.path.file_name().unwrap().to_str().unwrap().to_string())).collect::<Vec<_>>(),
            vec![(0, "c_a.vtu".to_string()), (1, "c_b.vtu".to_string())]
        );
        assert!(crate::is_supported(&path));
    }

    /// A `.vtu` of one cell of higher order whose nodes are on its lattice, with the data at the nodes and on the cell.
    fn higher_order(ty: u8, n: usize) -> String {
        let lat = crate::highorder::lattice(ty, n).unwrap();
        let p = lat.degree as f32;
        let coords: Vec<String> = lat.nodes.iter().flat_map(|c| c.iter().map(|&v| (f32::from(v) / p).to_string())).collect();
        let f: Vec<String> = lat.nodes.iter().map(|c| (f32::from(c[0]) / p).to_string()).collect();
        let conn: Vec<String> = (0..n).map(|i| i.to_string()).collect();
        format!(
            "<?xml version=\"1.0\"?><VTKFile type=\"UnstructuredGrid\" version=\"0.1\"><UnstructuredGrid><Piece NumberOfPoints=\"{n}\" NumberOfCells=\"1\">\
            <PointData><DataArray type=\"Float32\" Name=\"f\" format=\"ascii\">{}</DataArray></PointData>\
            <CellData><DataArray type=\"Float32\" Name=\"id\" format=\"ascii\">9</DataArray></CellData>\
            <Points><DataArray type=\"Float32\" NumberOfComponents=\"3\" format=\"ascii\">{}</DataArray></Points>\
            <Cells><DataArray type=\"Int32\" Name=\"connectivity\" format=\"ascii\">{}</DataArray><DataArray type=\"Int32\" Name=\"offsets\" format=\"ascii\">{n}</DataArray>\
            <DataArray type=\"UInt8\" Name=\"types\" format=\"ascii\">{ty}</DataArray></Cells></Piece></UnstructuredGrid></VTKFile>",
            f.join(" "),
            coords.join(" "),
            conn.join(" ")
        )
    }

    #[test]
    fn cells_of_higher_order_are_cut_into_linear_cells_of_every_degree() {
        // (type, nodes, degree, the cells it is cut into, the triangles of its surface)
        for (ty, n, p, cells, tris) in [
            (72, 8, 1, 1, 12),
            (72, 27, 2, 8, 48),
            (72, 64, 3, 27, 108),
            (72, 4913, 16, 4096, 6 * 256 * 2),
            (71, 4, 1, 1, 4),
            (71, 10, 2, 8, 16),
            (71, 969, 16, 4096, 4 * 256),
            (73, 18, 2, 8, 2 * 4 + 3 * 4 * 2),
            (73, 405, 8, 512, 2 * 64 + 3 * 64 * 2),
            (25, 20, 2, 8, 48),
            (24, 10, 2, 8, 16),
        ] {
            let m = match load(&write("ho.vtu", higher_order(ty, n).as_bytes()), &crate::Select::all()).unwrap() {
                Geometry::Mesh(m) => m,
                _ => panic!("a mesh"),
            };
            let v = m.volume.as_ref().expect("the cells are kept");
            assert_eq!(v.cell_count(), cells, "type {ty} degree {p}");
            assert_eq!(m.indices.len() / 3, tris, "type {ty} degree {p}: triangles on the surface");
            // The data at the nodes is the nodes' own, the data of the cell is on all its pieces.
            assert!(m.attrs.iter().any(|a| a.name == "f") && v.cell_attrs.iter().find(|a| a.name == "id").unwrap().values == vec![9.0; cells]);
            let f = v.point_attrs.iter().find(|a| a.name == "f").unwrap();
            for (q, x) in v.positions.iter().zip(&f.values) {
                assert!((q.x - x).abs() < 1e-5, "type {ty} degree {p}");
            }
        }
    }
}
