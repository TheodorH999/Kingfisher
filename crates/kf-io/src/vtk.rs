//! Legacy VTK reader (`.vtk`, ASCII and BINARY), for unstructured grids and polydata, and structured points, structured
//! grids and rectilinear grids (which are made of hexahedra, or quadrilaterals if flat).
//!
//! Volume cells (tetrahedra, hexahedra, wedges, pyramids) are shown by their outer surface: a
//! face used by exactly one cell. Surface cells (triangles, quads, polygons, strips) are shown
//! as they are. A file without any surface becomes a point cloud. Point data becomes attributes
//! on the points; cell data becomes attributes on the surface faces of that cell, which needs the
//! points of differently valued cells to be separate, so they are split only where the values differ.
//! Vectors become three attributes `name_x`, `name_y`, `name_z`.
use crate::LoadError;
use glam::Vec3;
use kf_core::{Attribute, Geometry, PointCloud, TriMesh, Volume, volume::nodes_of};
use rustc_hash::{FxHashMap, FxHashSet};
use std::{path::Path, sync::Arc};

pub(crate) fn err<T>(s: impl Into<String>) -> Result<T, LoadError> {
    Err(LoadError::Format(format!("VTK: {}", s.into())))
}

struct Reader<'a> {
    b: &'a [u8],
    pos: usize,
    binary: bool,
}

impl<'a> Reader<'a> {
    fn line(&mut self) -> &'a str {
        let rest = &self.b[self.pos..];
        let n = rest.iter().position(|&c| c == b'\n').unwrap_or(rest.len());
        self.pos += (n + 1).min(rest.len());
        std::str::from_utf8(&rest[..n]).unwrap_or("").trim_end_matches('\r')
    }

    fn token(&mut self) -> Option<&'a str> {
        while self.pos < self.b.len() && self.b[self.pos].is_ascii_whitespace() {
            self.pos += 1;
        }
        let start = self.pos;
        while self.pos < self.b.len() && !self.b[self.pos].is_ascii_whitespace() {
            self.pos += 1;
        }
        (self.pos > start).then(|| std::str::from_utf8(&self.b[start..self.pos]).unwrap_or(""))
    }

    fn word(&mut self) -> Result<&'a str, LoadError> {
        self.token().map_or_else(|| err("unexpected end of file"), Ok)
    }

    fn number(&mut self) -> Result<usize, LoadError> {
        let w = self.word()?;
        w.parse().or_else(|_| err(format!("expected a number, found '{w}'")))
    }

    fn float(&mut self) -> Result<f64, LoadError> {
        let w = self.word()?;
        w.parse().or_else(|_| err(format!("expected a number, found '{w}'")))
    }

    /// Go past `n` values of the VTK type `ty` without reading them.
    fn skip(&mut self, n: usize, ty: &str) -> Result<(), LoadError> {
        if !self.binary {
            for _ in 0..n {
                self.word()?;
            }
            return Ok(());
        }
        while self.pos < self.b.len() && self.b[self.pos] != b'\n' {
            self.pos += 1;
        }
        self.pos = (self.pos + 1).min(self.b.len());
        let Some(bytes) = n.checked_mul(type_size(ty)?).filter(|b| self.pos + b <= self.b.len()) else { return err("the file ends inside a data block") };
        self.pos += bytes;
        Ok(())
    }

    /// `n` values of the VTK type `ty`, converted by `f`.
    fn array<T>(&mut self, n: usize, ty: &str, f: impl Fn(f64) -> T) -> Result<Vec<T>, LoadError> {
        let mut out = Vec::with_capacity(crate::reserve(n, self.b.len().saturating_sub(self.pos)));
        if !self.binary {
            for _ in 0..n {
                let w = self.word()?;
                out.push(f(w.parse::<f64>().or_else(|_| err(format!("bad number '{w}'")))?));
            }
            return Ok(out);
        }
        // The data starts on the line after the keyword line.
        while self.pos < self.b.len() && self.b[self.pos] != b'\n' {
            self.pos += 1;
        }
        self.pos = (self.pos + 1).min(self.b.len());
        let size = type_size(ty)?;
        let Some(bytes) = n.checked_mul(size).filter(|b| self.pos + b <= self.b.len()) else { return err("the file ends inside a data block") };
        let data = &self.b[self.pos..self.pos + bytes];
        self.pos += bytes;
        macro_rules! each {
            ($t:ty) => {
                data.chunks_exact(size_of::<$t>()).for_each(|c| out.push(f(<$t>::from_be_bytes(c.try_into().unwrap()) as f64)))
            };
        }
        match ty.to_ascii_lowercase().as_str() {
            "unsigned_char" | "vtktypeuint8" | "bit" => each!(u8),
            "char" | "signed_char" | "vtktypeint8" => each!(i8),
            "unsigned_short" | "vtktypeuint16" => each!(u16),
            "short" | "vtktypeint16" => each!(i16),
            "unsigned_int" | "vtktypeuint32" => each!(u32),
            "int" | "vtktypeint32" => each!(i32),
            "unsigned_long" | "unsigned_long_long" | "vtktypeuint64" | "vtkidtype" => each!(u64),
            "long" | "long_long" | "vtktypeint64" => each!(i64),
            "float" | "vtktypefloat32" => each!(f32),
            "double" | "vtktypefloat64" => each!(f64),
            _ => return err(format!("unknown data type '{ty}'")),
        }
        Ok(out)
    }
}

fn type_size(ty: &str) -> Result<usize, LoadError> {
    Ok(match ty.to_ascii_lowercase().as_str() {
        "unsigned_char" | "char" | "signed_char" | "vtktypeuint8" | "vtktypeint8" => 1,
        "unsigned_short" | "short" | "vtktypeuint16" | "vtktypeint16" => 2,
        "unsigned_int" | "int" | "float" | "vtktypeint32" | "vtktypeuint32" | "vtktypefloat32" => 4,
        "unsigned_long" | "unsigned_long_long" | "long" | "long_long" | "double" | "vtktypeint64" | "vtktypeuint64" | "vtktypefloat64" | "vtkidtype" => 8,
        _ => return err(format!("unsupported data type '{ty}'")),
    })
}

#[derive(Default)]
pub(crate) struct Cells {
    pub types: Vec<u8>,
    /// `offsets[i]..offsets[i + 1]` is the slice of `conn` for cell `i`.
    pub offsets: Vec<usize>,
    pub conn: Vec<u32>,
    /// Set for the hexahedra of a structured grid (the number of points along each axis), which are not listed: that
    /// would take 8 numbers for each, where the dimensions say it all. Only `len` and `build` know them; anything
    /// else that goes through the cells one by one must call `materialize` first.
    pub grid: Option<[usize; 3]>,
}

impl Cells {
    pub fn len(&self) -> usize {
        self.grid.map_or(self.types.len(), crate::grid::cell_count)
    }
    pub fn cell(&self, i: usize) -> &[u32] {
        debug_assert!(self.grid.is_none(), "the cells of a grid are not listed");
        &self.conn[self.offsets[i]..self.offsets[i + 1]]
    }
    /// List the cells of a grid, as for any other mesh.
    pub fn materialize(&mut self) {
        if let Some(dims) = self.grid.take() {
            *self = crate::grid::block_cells(dims);
        }
    }
    /// Keep the cells `keep` says to keep.
    pub fn retain(&mut self, keep: &[bool]) {
        self.materialize();
        let mut kept = Cells { offsets: vec![0], ..Default::default() };
        for i in (0..self.len()).filter(|&i| keep[i]) {
            kept.types.push(self.types[i]);
            kept.conn.extend_from_slice(self.cell(i));
            kept.offsets.push(kept.conn.len());
        }
        *self = kept;
    }
    pub fn append(&mut self, mut other: Cells) {
        self.materialize();
        other.materialize();
        if self.offsets.is_empty() {
            self.offsets.push(0);
        }
        let base = self.conn.len();
        self.types.extend(other.types);
        self.offsets.extend(other.offsets.iter().skip(1).map(|o| o + base));
        self.conn.extend(other.conn);
    }
}

/// The cell list after a `CELLS` / `POLYGONS` / ... keyword, in the old (`n k v v v ...`) or the
/// VTK 5 (`OFFSETS` and `CONNECTIVITY`) layout. All cells get `ty`; the caller fixes types later.
fn read_cells(r: &mut Reader, ty: u8) -> Result<Cells, LoadError> {
    let (n, size) = (r.number()?, r.number()?);
    let mut cells = Cells { offsets: vec![0], ..Default::default() };
    let save = r.pos;
    if r.token() == Some("OFFSETS") {
        let t = r.word()?.to_string();
        let offsets = r.array(n, &t, |v| v as usize)?;
        if r.word()? != "CONNECTIVITY" {
            return err("CONNECTIVITY expected after OFFSETS");
        }
        let t = r.word()?.to_string();
        cells.conn = r.array(size, &t, |v| v as u32)?;
        if offsets.first() != Some(&0) || offsets.last() != Some(&cells.conn.len()) || offsets.windows(2).any(|w| w[0] > w[1]) {
            return err("inconsistent cell offsets");
        }
        cells.offsets = offsets;
        cells.types = vec![ty; n.saturating_sub(1)];
        return Ok(cells);
    }
    r.pos = save;
    let all = r.array(size, "int", |v| v as u32)?;
    let mut i = 0;
    for _ in 0..n {
        let Some(&k) = all.get(i) else { return err("cell list is cut short") };
        let k = k as usize;
        let Some(c) = all.get(i + 1..i + 1 + k) else { return err("cell list is cut short") };
        cells.conn.extend_from_slice(c);
        cells.offsets.push(cells.conn.len());
        cells.types.push(ty);
        i += 1 + k;
    }
    Ok(cells)
}

/// Faces (as local node indices) of the volume cell types.
pub(crate) fn volume_faces(ty: u8) -> Option<&'static [&'static [usize]]> {
    Some(match ty {
        10 => &[&[0, 1, 3], &[1, 2, 3], &[2, 0, 3], &[0, 2, 1]],
        12 | 11 => &[&[0, 4, 7, 3], &[1, 2, 6, 5], &[0, 1, 5, 4], &[3, 7, 6, 2], &[0, 3, 2, 1], &[4, 5, 6, 7]],
        13 => &[&[0, 2, 1], &[3, 4, 5], &[0, 1, 4, 3], &[1, 2, 5, 4], &[2, 0, 3, 5]],
        14 => &[&[0, 3, 2, 1], &[0, 1, 4], &[1, 2, 4], &[2, 3, 4], &[3, 0, 4]],
        _ => return None,
    })
}

#[derive(Default)]
pub(crate) struct Section {
    pub point: Vec<(String, Vec<f32>)>,
    pub cell: Vec<(String, Vec<f32>)>,
}

/// A component count a file may declare (a count beyond this is not a real attribute and would take forever to list).
fn components(n: usize) -> Result<usize, LoadError> {
    if n > 4096 { err("an attribute has too many components") } else { Ok(n) }
}

/// The name of component `c` of `ncomp` of the attribute `name`.
pub(crate) fn component_name(name: &str, ncomp: usize, c: usize) -> String {
    if ncomp == 1 {
        name.to_string()
    } else {
        format!("{name}_{}", if ncomp == 3 { ["x", "y", "z"][c].to_string() } else { c.to_string() })
    }
}

/// Whether any component of the attribute is wanted.
pub(crate) fn wanted(select: &crate::Select, name: &str, ncomp: usize) -> bool {
    select.is_all() || (0..ncomp).any(|c| select.wants(&component_name(name, ncomp, c)))
}

/// Split interleaved `ncomp`-component values into one attribute per component.
pub(crate) fn push_components(out: &mut Vec<(String, Vec<f32>)>, name: &str, ncomp: usize, values: Vec<f32>) {
    if ncomp == 1 {
        out.push((name.to_string(), values));
        return;
    }
    let n = values.len() / ncomp;
    // (A component count that the values cannot fill is no reason to make that many attributes of nothing.)
    if n == 0 {
        return;
    }
    for c in 0..ncomp {
        let suffix = if ncomp == 3 { ["x", "y", "z"][c].to_string() } else { c.to_string() };
        out.push((format!("{name}_{suffix}"), (0..n).map(|i| values[i * ncomp + c]).collect()));
    }
}

pub fn load(path: &Path, select: &crate::Select) -> Result<Geometry, LoadError> {
    let bytes = std::fs::read(path)?;
    let mut r = Reader { b: &bytes, pos: 0, binary: false };
    let magic = r.line();
    let Some(_version) = magic.strip_prefix("# vtk DataFile Version") else { return err("not a legacy VTK file") };
    r.line(); // title
    r.binary = match r.line().trim().to_ascii_uppercase().as_str() {
        "ASCII" => false,
        "BINARY" => true,
        other => return err(format!("expected ASCII or BINARY, found '{other}'")),
    };

    let mut dataset = String::new();
    let mut points: Vec<Vec3> = vec![];
    let mut cells = Cells::default();
    let (mut verts, mut lines, mut polys, mut strips) = (None, None, None, None);
    let mut cell_types: Vec<u8> = vec![];
    let mut data = Section { point: vec![], cell: vec![] };
    let mut in_cells = false; // CELL_DATA seen last
    let mut section_n = 0usize;
    let mut dims: Option<[usize; 3]> = None;
    let (mut origin, mut spacing) = ([0.0f64; 3], [1.0f64; 3]);
    let mut axes: [Vec<f32>; 3] = Default::default();

    while let Some(key) = r.token() {
        match key {
            "DATASET" => {
                dataset = r.word()?.to_ascii_uppercase();
                if !["UNSTRUCTURED_GRID", "POLYDATA", "STRUCTURED_POINTS", "STRUCTURED_GRID", "RECTILINEAR_GRID"].contains(&dataset.as_str()) {
                    return err(format!("dataset type {dataset} is not supported"));
                }
            }
            "DIMENSIONS" => dims = Some([r.number()?, r.number()?, r.number()?]),
            "ORIGIN" => origin = [r.float()?, r.float()?, r.float()?],
            "SPACING" | "ASPECT_RATIO" => spacing = [r.float()?, r.float()?, r.float()?],
            "X_COORDINATES" | "Y_COORDINATES" | "Z_COORDINATES" => {
                let n = r.number()?;
                let ty = r.word()?.to_string();
                axes[(key.as_bytes()[0] - b'X') as usize] = r.array(n, &ty, |v| v as f32)?;
            }
            "POINTS" => {
                let n = r.number()?;
                let ty = r.word()?.to_string();
                let v = r.array(n.checked_mul(3).ok_or_else(|| LoadError::Format("too many points".into()))?, &ty, |v| v as f32)?;
                points = v.as_chunks::<3>().0.iter().map(|c| Vec3::new(c[0], c[1], c[2])).collect();
            }
            "CELLS" => cells = read_cells(&mut r, 0)?,
            "CELL_TYPES" => {
                let n = r.number()?;
                cell_types = r.array(n, "int", |v| v as u8)?;
            }
            "VERTICES" => verts = Some(read_cells(&mut r, 1)?),
            "LINES" => lines = Some(read_cells(&mut r, 4)?),
            "POLYGONS" => polys = Some(read_cells(&mut r, 7)?),
            "TRIANGLE_STRIPS" => strips = Some(read_cells(&mut r, 6)?),
            "POINT_DATA" => {
                section_n = r.number()?;
                in_cells = false;
            }
            "CELL_DATA" => {
                section_n = r.number()?;
                in_cells = true;
            }
            "SCALARS" => {
                let name = r.word()?.to_string();
                let ty = r.word()?.to_string();
                // The optional component count comes before the LOOKUP_TABLE line.
                let mut ncomp = 1;
                let save = r.pos;
                if let Some(t) = r.token() {
                    if let Ok(c) = t.parse::<usize>() {
                        ncomp = components(c.max(1))?;
                    } else {
                        r.pos = save;
                    }
                }
                if r.word()? != "LOOKUP_TABLE" {
                    return err("LOOKUP_TABLE expected after SCALARS");
                }
                r.word()?;
                if !wanted(select, &name, ncomp) {
                    r.skip(section_n.saturating_mul(ncomp), &ty)?;
                    continue;
                }
                let values = r.array(section_n.saturating_mul(ncomp), &ty, |v| v as f32)?;
                push_components(if in_cells { &mut data.cell } else { &mut data.point }, &name, ncomp, values);
            }
            "COLOR_SCALARS" => {
                let name = r.word()?.to_string();
                let ncomp = components(r.number()?)?;
                if !wanted(select, &name, ncomp) {
                    r.skip(section_n.saturating_mul(ncomp), if r.binary { "unsigned_char" } else { "float" })?;
                    continue;
                }
                let values = r.array(section_n.saturating_mul(ncomp), if r.binary { "unsigned_char" } else { "float" }, |v| v as f32)?;
                let scale = if r.binary { 1.0 / 255.0 } else { 1.0 };
                push_components(if in_cells { &mut data.cell } else { &mut data.point }, &name, ncomp, values.into_iter().map(|v| v * scale).collect());
            }
            "LOOKUP_TABLE" => {
                r.word()?;
                let n = r.number()?;
                r.array(n.saturating_mul(4), if r.binary { "unsigned_char" } else { "float" }, |v| v)?;
            }
            "VECTORS" | "NORMALS" | "TENSORS" => {
                let name = r.word()?.to_string();
                let ty = r.word()?.to_string();
                let ncomp = if key == "TENSORS" { 9 } else { 3 };
                if !wanted(select, &name, ncomp) {
                    r.skip(section_n.saturating_mul(ncomp), &ty)?;
                    continue;
                }
                let values = r.array(section_n.saturating_mul(ncomp), &ty, |v| v as f32)?;
                push_components(if in_cells { &mut data.cell } else { &mut data.point }, &name, ncomp, values);
            }
            "FIELD" => {
                r.word()?;
                for _ in 0..r.number()? {
                    let name = r.word()?.to_string();
                    let ncomp = components(r.number()?.max(1))?;
                    let tuples = r.number()?;
                    let ty = r.word()?.to_string();
                    if !wanted(select, &name, ncomp) {
                        r.skip(tuples.saturating_mul(ncomp), &ty)?;
                        continue;
                    }
                    let values = r.array(tuples * ncomp, &ty, |v| v as f32)?;
                    push_components(if in_cells { &mut data.cell } else { &mut data.point }, &name, ncomp, values);
                }
            }
            other => return err(format!("unsupported keyword '{other}'")),
        }
    }
    // A structured data set: the points of a regular or rectilinear one follow from what it says, and the cells from its dimensions.
    let structured = matches!(dataset.as_str(), "STRUCTURED_POINTS" | "STRUCTURED_GRID" | "RECTILINEAR_GRID");
    let mut structured_cells = 0;
    if structured {
        let Some(d) = dims else { return err("a structured data set has no DIMENSIONS") };
        crate::grid::points_in(d)?;
        match dataset.as_str() {
            "STRUCTURED_POINTS" => points = crate::grid::regular_points(d, [0; 3], origin, spacing, None),
            "RECTILINEAR_GRID" => {
                if (0..3).any(|a| axes[a].len() != d[a]) {
                    return err("the coordinates do not fit DIMENSIONS");
                }
                points = crate::grid::axes_points(&axes[0], &axes[1], &axes[2]);
            }
            _ => {}
        }
        if points.len() != d[0] * d[1] * d[2] {
            return err(format!("{} points for the dimensions {} x {} x {}", points.len(), d[0], d[1], d[2]));
        }
        cells = crate::grid::block_grid(d);
        structured_cells = crate::grid::cell_count(d);
        if cells.len() != structured_cells {
            // (A line or a point has no cells to show, and so no use for their data.)
            data.cell.clear();
        }
    }
    if points.is_empty() {
        return err("the file has no points");
    }

    // The cells in VTK's order: an unstructured grid's as listed, polydata's verts, lines, polys, strips.
    if structured {
    } else if dataset == "POLYDATA" {
        for c in [verts, lines, polys, strips].into_iter().flatten() {
            cells.append(c);
        }
    } else if cell_types.len() == cells.len() {
        cells.types = cell_types;
    } else {
        return err("CELL_TYPES does not match CELLS");
    }
    if cells.offsets.is_empty() {
        cells.offsets.push(0);
    }
    for (name, v) in &data.point {
        if v.len() != points.len() {
            return err(format!("point data '{name}' has {} values for {} points", v.len(), points.len()));
        }
    }
    for (name, v) in &data.cell {
        if v.len() != if structured { structured_cells } else { cells.len() } {
            return err(format!("cell data '{name}' has {} values for {} cells", v.len(), cells.len()));
        }
    }
    crate::highorder::expand(&mut cells, &mut points, &mut data)?;
    Ok(build(points, &cells, data))
}

/// Triangles for the surface of `cells`, as a mesh, or the points alone if there are none.
pub(crate) fn build(points: Vec<Vec3>, cells: &Cells, data: Section) -> Geometry {
    if let Some(dims) = cells.grid {
        return crate::grid::structured(points, dims, data);
    }
    let npts = points.len() as u32;
    // Cells with the same cell data may share points; others get their own copy.
    let class: Vec<u64> = (0..cells.len())
        .map(|c| data.cell.iter().fold(0u64, |h, (_, v)| (h.rotate_left(7) ^ v[c].to_bits() as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15)))
        .collect();
    let mut remap: FxHashMap<(u32, u64), u32> = FxHashMap::default();
    let mut origin: Vec<(u32, u32)> = vec![]; // per output vertex: (point, cell)
    let mut indices: Vec<u32> = vec![];
    let mut vertex = |p: u32, cell: usize| -> u32 {
        *remap.entry((p, class[cell])).or_insert_with(|| {
            origin.push((p, cell as u32));
            origin.len() as u32 - 1
        })
    };
    let mut face = |f: &[u32], cell: usize, out: &mut Vec<u32>| {
        for i in 1..f.len() - 1 {
            for k in [f[0], f[i], f[i + 1]] {
                out.push(vertex(k, cell));
            }
        }
    };

    // Surface cells directly, volume cells by the faces no other cell shares.
    let (mut vol_types, mut vol_conn, mut vol_cells) = (vec![], vec![], vec![]);
    let mut open: FxHashMap<[u32; 4], (u32, u8)> = FxHashMap::default();
    for c in 0..cells.len() {
        let conn = cells.cell(c);
        if conn.iter().any(|&p| p >= npts) {
            continue;
        }
        match cells.types[c] {
            5 | 7 if conn.len() >= 3 => face(conn, c, &mut indices),
            9 if conn.len() == 4 => face(conn, c, &mut indices),
            8 if conn.len() == 4 => face(&[conn[0], conn[1], conn[3], conn[2]], c, &mut indices),
            6 if conn.len() >= 3 => {
                for i in 0..conn.len() - 2 {
                    let t = if i % 2 == 0 { [conn[i], conn[i + 1], conn[i + 2]] } else { [conn[i + 1], conn[i], conn[i + 2]] };
                    face(&t, c, &mut indices);
                }
            }
            ty => {
                let Some(faces) = volume_faces(ty) else { continue };
                let need = faces.iter().flat_map(|f| f.iter()).max().map_or(0, |m| m + 1);
                if conn.len() < need {
                    continue;
                }
                // A voxel lists its corners in a different order than a hexahedron.
                let node = |i: usize| if ty == 11 { conn[[0, 1, 3, 2, 4, 5, 7, 6][i]] } else { conn[i] };
                // The cells themselves are kept for cutting through them later.
                vol_types.push(if ty == 11 { 12 } else { ty });
                vol_conn.extend((0..nodes_of(ty).unwrap_or(0)).map(node));
                vol_cells.push(c);
                for (slot, f) in faces.iter().enumerate() {
                    let mut key = [u32::MAX; 4];
                    for (k, &i) in f.iter().enumerate() {
                        key[k] = node(i);
                    }
                    key[..f.len()].sort_unstable();
                    // The second cell to use a face closes it; what stays open is the surface.
                    if open.remove(&key).is_none() {
                        open.insert(key, (c as u32, slot as u8));
                    }
                }
            }
        }
    }
    let mut outer: Vec<(u32, u8)> = open.into_values().collect();
    outer.sort_unstable();
    let mut diagonals = FxHashSet::default();
    for (c, slot) in outer {
        let (c, conn) = (c as usize, cells.cell(c as usize));
        let ty = cells.types[c];
        let node = |i: usize| if ty == 11 { conn[[0, 1, 3, 2, 4, 5, 7, 6][i]] } else { conn[i] };
        let mut f: Vec<u32> = volume_faces(ty).unwrap()[slot as usize].iter().map(|&i| node(i)).collect();
        // Make the face point out of its cell.
        let at = |k: &[u32]| k.iter().map(|&p| points[p as usize]).sum::<Vec3>() / k.len() as f32;
        let normal = (points[f[1] as usize] - points[f[0] as usize]).cross(points[f[2] as usize] - points[f[0] as usize]);
        if normal.dot(at(&f) - at(conn)) < 0.0 {
            f.reverse();
        }
        for i in 2..f.len() - 1 {
            diagonals.insert((f[0].min(f[i]), f[0].max(f[i])));
        }
        face(&f, c, &mut indices);
    }

    assemble(points, data, origin, indices, diagonals, VolumeParts { types: vol_types, conn: vol_conn, cells: Some(vol_cells), grid: None })
}

/// What the surface does not hold of a volume: its cells, as listed (`conn`) or as a grid, and which cells of the file
/// they are (`None`: all, in order).
pub(crate) struct VolumeParts {
    pub types: Vec<u8>,
    pub conn: Vec<u32>,
    pub cells: Option<Vec<usize>>,
    pub grid: Option<[u32; 3]>,
}

/// The mesh of a surface (`indices` over the vertices `origin`, each a point and the cell it belongs to) with the data
/// of the points and cells, and the volume behind it if there is one.
pub(crate) fn assemble(
    points: Vec<Vec3>,
    data: Section,
    origin: Vec<(u32, u32)>,
    indices: Vec<u32>,
    diagonals: FxHashSet<(u32, u32)>,
    parts: VolumeParts,
) -> Geometry {
    if indices.is_empty() {
        let attrs = data.point.into_iter().map(|(n, v)| Attribute::new(n, v)).collect();
        return Geometry::Points(PointCloud { positions: points, colors: None, attrs });
    }
    // A cell attribute whose name a point attribute already has is told apart by "(cell)".
    let mut names: Vec<String> = data.point.iter().map(|(n, _)| n.clone()).collect();
    for (n, _) in &data.cell {
        names.push(if names.contains(n) { format!("{n} (cell)") } else { n.clone() });
    }
    let mut attrs: Vec<Attribute> = vec![];
    for ((_, v), name) in data.point.iter().zip(&names) {
        attrs.push(Attribute::new(name.clone(), origin.iter().map(|&(p, _)| v[p as usize]).collect()));
    }
    for ((_, v), name) in data.cell.iter().zip(&names[data.point.len()..]) {
        attrs.push(Attribute::new(name.clone(), origin.iter().map(|&(_, c)| v[c as usize]).collect()));
    }
    let VolumeParts { types: vol_types, conn: vol_conn, cells: vol_cells, grid } = parts;
    let volume = (!vol_types.is_empty()).then(|| {
        let np = data.point.len();
        let mut v = Volume {
            point_attrs: data.point.iter().zip(&names).map(|((_, v), n)| Attribute::new(n.clone(), v.clone())).collect(),
            cell_attrs: data
                .cell
                .iter()
                .zip(&names[np..])
                .map(|((_, v), n)| Attribute::new(n.clone(), vol_cells.as_ref().map_or_else(|| v.clone(), |cells| cells.iter().map(|&c| v[c]).collect())))
                .collect(),
            types: Arc::new(vol_types),
            conn: Arc::new(vol_conn),
            grid,
            positions: Arc::default(),
        };
        // The magnitudes of vectors too, so that they can be cut and thresholded by like the surface's.
        kf_core::add_vector_magnitudes(&mut v.point_attrs);
        kf_core::add_vector_magnitudes(&mut v.cell_attrs);
        Arc::new(v)
    });
    let mut mesh = TriMesh { positions: origin.iter().map(|&(p, _)| points[p as usize]).collect(), indices, attrs, ..Default::default() };
    mesh.compute_normals();
    if volume.is_some() {
        let point_of: Vec<u32> = origin.iter().map(|&(p, _)| p).collect();
        mesh.edges = kf_core::volume::polygon_edges(&mesh.indices, &point_of, &diagonals);
    }
    mesh.volume = volume.map(|mut v| {
        // Nothing else holds the original points any more, so the volume takes them.
        Arc::get_mut(&mut v).expect("just made").positions = Arc::new(points);
        v
    });
    Geometry::Mesh(mesh)
}

#[cfg(test)]
mod tests {
    use super::{load as load_selected, *};

    fn load(path: &Path) -> Result<Geometry, LoadError> {
        load_selected(path, &crate::Select::all())
    }

    fn write(name: &str, bytes: &[u8]) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("kf_vtk_{}_{name}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join(name);
        std::fs::write(&p, bytes).unwrap();
        p
    }

    fn mesh(g: Geometry) -> TriMesh {
        match g {
            Geometry::Mesh(m) => m,
            _ => panic!("expected a mesh"),
        }
    }
    fn attr<'a>(m: &'a TriMesh, n: &str) -> &'a Attribute {
        m.attrs.iter().find(|a| a.name == n).unwrap_or_else(|| panic!("no attribute {n}"))
    }

    const TWO_TETS: &str = "# vtk DataFile Version 3.0\ntwo\nASCII\nDATASET UNSTRUCTURED_GRID\n\
        POINTS 5 float\n0 0 0  1 0 0  0 1 0  0 0 1  1 1 1\n\
        CELLS 2 10\n4 0 1 2 3\n4 1 2 3 4\nCELL_TYPES 2\n10\n10\n\
        POINT_DATA 5\nSCALARS height float 1\nLOOKUP_TABLE default\n0 0 0 1 1\nVECTORS flow float\n1 0 0 0 1 0 0 0 1 1 1 0 2 2 2\n\
        CELL_DATA 2\nSCALARS id int 1\nLOOKUP_TABLE default\n7 9\n";

    #[test]
    fn two_tetrahedra_show_their_outer_faces_and_cell_values() {
        let m = mesh(load(&write("t.vtk", TWO_TETS.as_bytes())).unwrap());
        assert_eq!(m.indices.len() / 3, 6, "4 + 4 faces, the shared one is inside");
        // Cell values differ, so the points on the shared face exist once per cell.
        assert_eq!(m.positions.len(), 4 + 4);
        let id = attr(&m, "id");
        assert_eq!(id.values.iter().filter(|&&v| v == 7.0).count(), 4, "cell 0 has four points");
        assert_eq!(id.range, (7.0, 9.0));
        assert_eq!(attr(&m, "height").values.len(), m.positions.len());
        let v = m.volume.as_ref().expect("the cells are kept");
        assert_eq!((v.cell_count(), v.positions.len()), (2, 5));
        assert_eq!(v.cell_attrs[0].values, vec![7.0, 9.0]);
        for c in ["flow_x", "flow_y", "flow_z"] {
            attr(&m, c);
        }
        // Every face points away from its tetrahedron's centre.
        for t in m.indices.as_chunks::<3>().0 {
            let p = |i: u32| m.positions[i as usize];
            let n = (p(t[1]) - p(t[0])).cross(p(t[2]) - p(t[0]));
            let tet = if attr(&m, "id").values[t[0] as usize] == 7.0 { [0, 1, 2, 3] } else { [1, 2, 3, 4] };
            let pts = [Vec3::ZERO, Vec3::X, Vec3::Y, Vec3::Z, Vec3::ONE];
            let centre = tet.iter().map(|&i| pts[i]).sum::<Vec3>() / 4.0;
            assert!(n.dot((p(t[0]) + p(t[1]) + p(t[2])) / 3.0 - centre) > 0.0);
        }
    }

    #[test]
    fn without_cell_data_the_points_are_shared() {
        let text = TWO_TETS.split("CELL_DATA").next().unwrap();
        let m = mesh(load(&write("shared.vtk", text.as_bytes())).unwrap());
        assert_eq!(m.positions.len(), 5);
        assert_eq!(m.indices.len() / 3, 6);
    }

    #[test]
    fn binary_files_are_big_endian() {
        let mut b = b"# vtk DataFile Version 3.0\nbin\nBINARY\nDATASET UNSTRUCTURED_GRID\nPOINTS 4 float\n".to_vec();
        for v in [0f32, 0., 0., 1., 0., 0., 0., 1., 0., 0., 0., 1.] {
            b.extend(v.to_be_bytes());
        }
        b.extend(b"\nCELLS 1 5\n");
        for v in [4i32, 0, 1, 2, 3] {
            b.extend(v.to_be_bytes());
        }
        b.extend(b"\nCELL_TYPES 1\n");
        b.extend(10i32.to_be_bytes());
        b.extend(b"\nPOINT_DATA 4\nSCALARS s double 1\nLOOKUP_TABLE default\n");
        for v in [1.5f64, 2.5, 3.5, 4.5] {
            b.extend(v.to_be_bytes());
        }
        let m = mesh(load(&write("b.vtk", &b)).unwrap());
        assert_eq!((m.positions.len(), m.indices.len()), (4, 12));
        let mut s = attr(&m, "s").values.clone();
        s.sort_by(f32::total_cmp);
        assert_eq!(s, vec![1.5, 2.5, 3.5, 4.5]);
    }

    #[test]
    fn polydata_polygons_and_the_vtk5_layout() {
        let text = "# vtk DataFile Version 5.1\np\nASCII\nDATASET POLYDATA\nPOINTS 4 float\n0 0 0 1 0 0 1 1 0 0 1 0\n\
            POLYGONS 2 4\nOFFSETS vtktypeint64\n0 4\nCONNECTIVITY vtktypeint64\n0 1 2 3\n\
            CELL_DATA 1\nSCALARS q float 1\nLOOKUP_TABLE default\n3\n";
        let m = mesh(load(&write("p.vtk", text.as_bytes())).unwrap());
        assert_eq!((m.positions.len(), m.indices.len() / 3), (4, 2), "a quad is two triangles");
        assert_eq!(attr(&m, "q").values, vec![3.0; 4]);
    }

    #[test]
    fn a_file_without_faces_is_a_point_cloud() {
        let text = "# vtk DataFile Version 3.0\nc\nASCII\nDATASET POLYDATA\nPOINTS 3 float\n0 0 0 1 1 1 2 2 2\nVERTICES 1 4\n3 0 1 2\nPOINT_DATA 3\nSCALARS t float\nLOOKUP_TABLE default\n1 2 3\n";
        let Geometry::Points(p) = load(&write("pc.vtk", text.as_bytes())).unwrap() else { panic!("expected points") };
        assert_eq!(p.positions.len(), 3);
        assert_eq!(p.attrs[0].values, vec![1.0, 2.0, 3.0]);
    }

    #[test]
    fn broken_and_unsupported_files_give_errors() {
        for text in [
            "nothing",
            "# vtk DataFile Version 3.0\nx\nASCII\nDATASET STRUCTURED_POINTS\n",
            "# vtk DataFile Version 3.0\nx\nASCII\nDATASET POLYDATA\nPOINTS 2 float\n0 0 0 1\n",
        ] {
            assert!(load(&write("bad.vtk", text.as_bytes())).is_err(), "{text}");
        }
    }

    #[test]
    fn the_generated_cube_meshes_show_only_their_six_sides() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../vtk");
        for name in ["hex_1x1x1", "hex_10x10x10", "tet_1x1x1", "tet_10x10x10"] {
            let Ok(g) = load(&dir.join(format!("{name}.vtk"))) else { continue };
            let n: usize = name.split('x').next_back().unwrap().parse().unwrap();
            let m = mesh(g);
            assert_eq!(m.indices.len() / 3, 12 * n * n, "{name}: two triangles per boundary quad");
            // Cutting through the middle shows the whole square, with the data of the cells inside.
            let cut = m.volume.as_ref().unwrap().section(&[[1.0, 0.0, 0.0, -0.5]], None);
            let area: f32 = cut
                .indices
                .as_chunks::<3>()
                .0
                .iter()
                .map(|t| {
                    let p = |i: u32| cut.positions[i as usize];
                    (p(t[1]) - p(t[0])).cross(p(t[2]) - p(t[0])).length() * 0.5
                })
                .sum();
            assert!((area - 1.0).abs() < 1e-3 || n == 1 && area > 0.0, "{name}: area {area}");
            assert!(cut.attrs.iter().any(|a| a.name == "layer") && cut.attrs.iter().any(|a| a.name == "swirl magnitude"));
            for a in ["radius", "wave", "height", "swirl_x", "checker", "cell_index", "layer"] {
                attr(&m, a);
            }
        }
    }

    #[test]
    fn structured_points_and_rectilinear_grids_are_blocks_of_cells() {
        let p = write(
            "sp.vtk",
            b"# vtk DataFile Version 3.0\nx\nASCII\nDATASET STRUCTURED_POINTS\nDIMENSIONS 3 2 2\nORIGIN 1 0 0\nSPACING 0.5 1 2\n\
              POINT_DATA 12\nSCALARS f float 1\nLOOKUP_TABLE default\n0 1 2 0 1 2 0 1 2 0 1 2\nCELL_DATA 2\nSCALARS c float 1\nLOOKUP_TABLE default\n10 20\n",
        );
        let m = mesh(load(&p).unwrap());
        let v = m.volume.expect("cells");
        assert_eq!((v.types.to_vec(), v.positions.len(), v.positions[11]), (vec![12, 12], 12, Vec3::new(2.0, 1.0, 2.0)));
        assert_eq!(v.cell_attrs.iter().find(|a| a.name == "c").unwrap().values, vec![10.0, 20.0]);
        // The cells are the dimensions, not a list of points.
        assert_eq!((v.grid, v.conn.len(), v.cell(1).unwrap().1.to_vec()), (Some([3, 2, 2]), 0, vec![1, 2, 5, 4, 7, 8, 11, 10]));
        let r = write(
            "rg.vtk",
            b"# vtk DataFile Version 3.0\nx\nASCII\nDATASET RECTILINEAR_GRID\nDIMENSIONS 2 2 1\nX_COORDINATES 2 float\n0 4\nY_COORDINATES 2 float\n0 3\nZ_COORDINATES 1 float\n5\n",
        );
        let m = mesh(load(&r).unwrap());
        assert_eq!((m.indices.len() / 3, m.positions.iter().map(|p| p.z).sum::<f32>()), (2, 20.0));
    }

    #[test]
    fn a_quadratic_tetrahedron_is_cut_into_eight_and_a_cell_with_too_few_nodes_is_left_out() {
        let tet = "# vtk DataFile Version 3.0\nq\nASCII\nDATASET UNSTRUCTURED_GRID\nPOINTS 10 float\n\
            0 0 0  1 0 0  0 1 0  0 0 1  0.5 0 0  0.5 0.5 0  0 0.5 0  0 0 0.5  0.5 0 0.5  0 0.5 0.5\n\
            CELLS 2 15\n10 0 1 2 3 4 5 6 7 8 9\n3 0 1 2\nCELL_TYPES 2\n24\n24\n\
            POINT_DATA 10\nSCALARS h float 1\nLOOKUP_TABLE default\n0 1 2 3 4 5 6 7 8 9\nCELL_DATA 2\nSCALARS id float 1\nLOOKUP_TABLE default\n4 5\n";
        let m = mesh(load(&write("q.vtk", tet.as_bytes())).unwrap());
        let v = m.volume.expect("cells");
        assert_eq!((v.cell_count(), v.positions.len()), (8, 10), "the second cell has 3 nodes and is no quadratic tetrahedron");
        assert_eq!(v.cell_attrs.iter().find(|a| a.name == "id").unwrap().values, vec![4.0; 8]);
        // The eight pieces fill the tetrahedron (a sixth of the unit cube).
        let total: f32 = (0..8)
            .map(|c| {
                let (_, n) = v.cell(c).unwrap();
                let p = |i: usize| v.positions[n[i] as usize];
                (p(1) - p(0)).cross(p(2) - p(0)).dot(p(3) - p(0)) / 6.0
            })
            .sum();
        assert!((total - 1.0 / 6.0).abs() < 1e-6, "{total}");
    }

    #[test]
    fn attributes_that_are_not_wanted_are_gone_past_in_the_file_and_the_others_still_read_right() {
        let head = "# vtk DataFile Version 3.0\nc\nASCII\nDATASET POLYDATA\nPOINTS 3 float\n0 0 0 1 1 1 2 2 2\nVERTICES 1 4\n3 0 1 2\nPOINT_DATA 3\n";
        let text = format!(
            "{head}SCALARS a float 1\nLOOKUP_TABLE default\n1 2 3\nVECTORS v float\n1 0 0 0 1 0 0 0 1\nFIELD data 1\nj 2 3 float\n5 6 7 8 9 10\nSCALARS b float 1\nLOOKUP_TABLE default\n7 8 9\n"
        );
        let path = write("select.vtk", text.as_bytes());
        let names = |s: &crate::Select| -> Vec<(String, Vec<f32>)> {
            let Geometry::Points(p) = load_selected(&path, s).unwrap() else { panic!("points") };
            p.attrs.into_iter().map(|a| (a.name, a.values)).collect()
        };
        assert_eq!(names(&crate::Select::all()).len(), 1 + 3 + 2 + 1);
        assert_eq!(names(&crate::Select::only(["b".to_string()])), vec![("b".to_string(), vec![7.0, 8.0, 9.0])]);
        // (An attribute with some of its components wanted is read whole here; `crate::load_select` leaves out the others.)
        let some = names(&crate::Select::only(["a", "v_z"].map(String::from)));
        assert_eq!(some.iter().map(|s| s.0.as_str()).collect::<Vec<_>>(), ["a", "v_x", "v_y", "v_z"]);
        assert_eq!(some[3].1, vec![0.0, 0.0, 1.0]);
        // The same in binary: the skipped block is skipped by its size.
        let mut b = b"# vtk DataFile Version 3.0\nc\nBINARY\nDATASET POLYDATA\nPOINTS 3 float\n".to_vec();
        b.extend([0.0f32, 0.0, 0.0, 1.0, 1.0, 1.0, 2.0, 2.0, 2.0].iter().flat_map(|v| v.to_be_bytes()));
        b.extend(b"\nPOINT_DATA 3\n");
        b.extend(b"SCALARS a float 1\nLOOKUP_TABLE default\n");
        b.extend([1.0f32, 2.0, 3.0].iter().flat_map(|v| v.to_be_bytes()));
        b.extend(b"\nSCALARS b float 1\nLOOKUP_TABLE default\n");
        b.extend([7.0f32, 8.0, 9.0].iter().flat_map(|v| v.to_be_bytes()));
        let path = write("select_binary.vtk", &b);
        let Geometry::Points(p) = load_selected(&path, &crate::Select::only(["b".to_string()])).unwrap() else { panic!("points") };
        assert_eq!(p.attrs.len(), 1);
        assert_eq!(p.attrs[0].values, vec![7.0, 8.0, 9.0]);
    }
}
