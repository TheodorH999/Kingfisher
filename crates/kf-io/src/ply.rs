//! Fast PLY reader: ascii, binary little/big endian. Reads x/y/z, optional
//! red/green/blue/alpha, and face lists (triangulated by fan).
use crate::LoadError;
use glam::Vec3;
use kf_core::{Attribute, Geometry, PointCloud, TriMesh};
use std::path::Path;

fn err<T>(s: impl Into<String>) -> Result<T, LoadError> {
    Err(LoadError::Format(s.into()))
}

#[derive(Clone, Copy, PartialEq)]
enum Ty {
    I8,
    U8,
    I16,
    U16,
    I32,
    U32,
    F32,
    F64,
}

impl Ty {
    fn parse(s: &str) -> Option<Ty> {
        Some(match s {
            "char" | "int8" => Ty::I8,
            "uchar" | "uint8" => Ty::U8,
            "short" | "int16" => Ty::I16,
            "ushort" | "uint16" => Ty::U16,
            "int" | "int32" => Ty::I32,
            "uint" | "uint32" => Ty::U32,
            "float" | "float32" => Ty::F32,
            "double" | "float64" => Ty::F64,
            _ => return None,
        })
    }
    fn size(self) -> usize {
        match self {
            Ty::I8 | Ty::U8 => 1,
            Ty::I16 | Ty::U16 => 2,
            Ty::I32 | Ty::U32 | Ty::F32 => 4,
            Ty::F64 => 8,
        }
    }
    /// `b` must hold at least `self.size()` bytes.
    #[inline]
    fn read(self, b: &[u8], be: bool) -> f64 {
        macro_rules! rd {
            ($t:ty, $n:expr) => {{
                let a: [u8; $n] = b[..$n].try_into().unwrap();
                (if be { <$t>::from_be_bytes(a) } else { <$t>::from_le_bytes(a) }) as f64
            }};
        }
        match self {
            Ty::I8 => b[0] as i8 as f64,
            Ty::U8 => b[0] as f64,
            Ty::I16 => rd!(i16, 2),
            Ty::U16 => rd!(u16, 2),
            Ty::I32 => rd!(i32, 4),
            Ty::U32 => rd!(u32, 4),
            Ty::F32 => rd!(f32, 4),
            Ty::F64 => rd!(f64, 8),
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Role {
    X,
    Y,
    Z,
    R,
    G,
    B,
    A,
    Index,
    Skip,
    Other,
}

struct Prop {
    name: String,
    ty: Ty,
    list_count: Option<Ty>,
    role: Role,
}
struct Element {
    name: String,
    count: usize,
    props: Vec<Prop>,
}
#[derive(Clone, Copy, PartialEq)]
enum Format {
    Ascii,
    Le,
    Be,
}

fn role_of(element: &str, name: &str) -> Role {
    match (element, name) {
        ("vertex", "x") => Role::X,
        ("vertex", "y") => Role::Y,
        ("vertex", "z") => Role::Z,
        ("vertex", "red" | "r" | "diffuse_red") => Role::R,
        ("vertex", "green" | "g" | "diffuse_green") => Role::G,
        ("vertex", "blue" | "b" | "diffuse_blue") => Role::B,
        ("vertex", "alpha" | "a" | "diffuse_alpha") => Role::A,
        ("vertex", "nx" | "ny" | "nz") => Role::Skip,
        ("face", "vertex_indices" | "vertex_index") => Role::Index,
        _ => Role::Other,
    }
}

fn parse_header(data: &[u8]) -> Result<(Format, Vec<Element>, usize), LoadError> {
    let marker = b"end_header";
    let at = data.windows(marker.len()).position(|w| w == marker).ok_or_else(|| LoadError::Format("missing end_header".into()))?;
    let mut body = at + marker.len();
    if data.get(body) == Some(&b'\r') {
        body += 1;
    }
    if data.get(body) == Some(&b'\n') {
        body += 1;
    }
    let text = String::from_utf8_lossy(&data[..at]);
    let mut lines = text.lines();
    if lines.next().map(str::trim) != Some("ply") {
        return err("not a PLY file");
    }
    let (mut format, mut elements) = (None, Vec::<Element>::new());
    for line in lines {
        let t: Vec<&str> = line.split_whitespace().collect();
        match t.as_slice() {
            ["format", f, _] => {
                format = Some(match *f {
                    "ascii" => Format::Ascii,
                    "binary_little_endian" => Format::Le,
                    "binary_big_endian" => Format::Be,
                    other => return err(format!("unknown PLY format {other}")),
                })
            }
            ["element", name, n] => {
                if *name == "vertex" && elements.iter().any(|e| e.name == "vertex") {
                    return err("more than one vertex element");
                }
                elements.push(Element { name: name.to_string(), count: n.parse().map_err(|_| LoadError::Format("bad element count".into()))?, props: vec![] })
            }
            ["property", "list", ct, it, name] => {
                let el = elements.last_mut().ok_or_else(|| LoadError::Format("property before element".into()))?;
                let (Some(ct), Some(it)) = (Ty::parse(ct), Ty::parse(it)) else { return err("bad list type") };
                el.props.push(Prop { name: name.to_string(), ty: it, list_count: Some(ct), role: role_of(&el.name, name) });
            }
            ["property", ty, name] => {
                let el = elements.last_mut().ok_or_else(|| LoadError::Format("property before element".into()))?;
                let Some(ty) = Ty::parse(ty) else { return err(format!("bad property type {ty}")) };
                el.props.push(Prop { name: name.to_string(), ty, list_count: None, role: role_of(&el.name, name) });
            }
            _ => {} // comment, obj_info, blank
        }
    }
    Ok((format.ok_or_else(|| LoadError::Format("missing format line".into()))?, elements, body))
}

#[derive(Default)]
struct Out {
    positions: Vec<Vec3>,
    colors: Vec<[u8; 4]>,
    has_color: bool,
    indices: Vec<u32>,
    saw_vertex: bool,
    /// Extra numeric vertex properties (name, values), in file order.
    attrs: Vec<(String, Vec<f32>)>,
    /// Which of them are read at all.
    select: crate::Select,
}

#[inline]
fn color_byte(v: f64, ty: Ty) -> u8 {
    if matches!(ty, Ty::F32 | Ty::F64) { (v * 255.0).round().clamp(0.0, 255.0) as u8 } else { v.clamp(0.0, 255.0) as u8 }
}

/// Offset and type of red, green, blue and (if there) alpha.
type Colour = ((usize, Ty), (usize, Ty), (usize, Ty), Option<(usize, Ty)>);

/// Where in a record of the vertex element each thing is.
struct Layout {
    x: (usize, Ty),
    y: (usize, Ty),
    z: (usize, Ty),
    color: Option<Colour>,
    /// The other numeric properties that are read: name, offset, type.
    cols: Vec<(String, usize, Ty)>,
}

impl Layout {
    fn of(el: &Element, select: &crate::Select) -> Result<Layout, LoadError> {
        let mut offs = [None; 7]; // x y z r g b a -> (offset, ty)
        let mut cols = vec![];
        let mut o = 0;
        for p in &el.props {
            let slot = match p.role {
                Role::X => 0,
                Role::Y => 1,
                Role::Z => 2,
                Role::R => 3,
                Role::G => 4,
                Role::B => 5,
                Role::A => 6,
                _ => 9,
            };
            if slot < 7 {
                offs[slot] = Some((o, p.ty));
            }
            // Every other scalar property becomes an attribute.
            if p.role == Role::Other && select.wants(&p.name) {
                cols.push((p.name.clone(), o, p.ty));
            }
            o += p.ty.size();
        }
        let (Some(x), Some(y), Some(z)) = (offs[0], offs[1], offs[2]) else { return err("vertex lacks x/y/z") };
        let color = if let (Some(r), Some(g), Some(b)) = (offs[3], offs[4], offs[5]) { Some((r, g, b, offs[6])) } else { None };
        Ok(Layout { x, y, z, color, cols })
    }

    #[inline]
    fn position(&self, rec: &[u8], be: bool) -> Vec3 {
        Vec3::new(self.x.1.read(&rec[self.x.0..], be) as f32, self.y.1.read(&rec[self.y.0..], be) as f32, self.z.1.read(&rec[self.z.0..], be) as f32)
    }

    #[inline]
    fn color_of(&self, rec: &[u8], be: bool) -> Option<[u8; 4]> {
        let (r, g, b, a) = self.color?;
        Some([
            color_byte(r.1.read(&rec[r.0..], be), r.1),
            color_byte(g.1.read(&rec[g.0..], be), g.1),
            color_byte(b.1.read(&rec[b.0..], be), b.1),
            a.map_or(255, |a| color_byte(a.1.read(&rec[a.0..], be), a.1)),
        ])
    }
}

fn fan(out: &mut Vec<u32>, poly: &[u32]) {
    for i in 1..poly.len().saturating_sub(1) {
        out.extend_from_slice(&[poly[0], poly[i], poly[i + 1]]);
    }
}

pub fn load(path: &Path, select: &crate::Select) -> Result<Geometry, LoadError> {
    parse_with(&std::fs::read(path)?, select)
}

/// How much of the start of a file is looked at for the header.
const HEAD: u64 = 1 << 20;
/// How many bytes of records are read at a time.
const CHUNK: usize = 4 << 20;

/// Reads only the part of a binary point cloud that the subset keeps, without the rest of the file ever being in
/// memory: the records are read in chunks, and the ones that are kept are all that is held. `None` if this file is not
/// one for that (ascii, or with faces) and the whole of it is to be read.
pub fn load_part(path: &Path, select: &crate::Select) -> Result<Option<Geometry>, LoadError> {
    use std::io::{Read, Seek, SeekFrom};
    if select.subset.is_all() {
        return Ok(None);
    }
    let mut file = std::fs::File::open(path)?;
    let len = file.metadata()?.len();
    let mut head = vec![0u8; len.min(HEAD) as usize];
    file.read_exact(&mut head)?;
    let Ok((format, elements, body)) = parse_header(&head) else { return Ok(None) };
    drop(head);
    if format == Format::Ascii || elements.iter().any(|e| e.name == "face" && e.count > 0) {
        return Ok(None);
    }
    let be = format == Format::Be;
    // The vertex element, and where it starts: what is before it must be records of a fixed size.
    let mut start = body as u64;
    let mut found = None;
    for el in &elements {
        if el.name == "vertex" {
            found = Some(el);
            break;
        }
        if el.props.iter().any(|p| p.list_count.is_some()) {
            return Ok(None);
        }
        let stride: usize = el.props.iter().map(|p| p.ty.size()).sum();
        start = (stride as u64).checked_mul(el.count as u64).and_then(|n| n.checked_add(start)).ok_or_else(|| LoadError::Format("size overflow".into()))?;
    }
    let Some(el) = found else { return Ok(None) };
    if el.props.iter().any(|p| p.list_count.is_some()) {
        return Ok(None);
    }
    let layout = Layout::of(el, select)?;
    let stride: usize = el.props.iter().map(|p| p.ty.size()).sum();
    let total = (stride as u64).checked_mul(el.count as u64).ok_or_else(|| LoadError::Format("size overflow".into()))?;
    if start.checked_add(total).is_none_or(|end| end > len) {
        return err("truncated 'vertex' data");
    }

    // Visits the records numbered by `keep` (ascending; all if `None`), a chunk of records at a time; the chunks with
    // none of them are not read.
    let mut visit = |keep: Option<&[u32]>, f: &mut dyn FnMut(&[u8])| -> Result<(), LoadError> {
        let per = (CHUNK / stride).max(1);
        let mut buf = vec![0u8; per * stride];
        let (mut first, mut next) = (0usize, 0usize);
        while first < el.count {
            let n = per.min(el.count - first);
            let wanted = match keep {
                None => true,
                Some(k) => k.get(next).is_some_and(|&i| (i as usize) < first + n),
            };
            if wanted {
                file.seek(SeekFrom::Start(start + (first * stride) as u64))?;
                file.read_exact(&mut buf[..n * stride])?;
                match keep {
                    None => buf[..n * stride].chunks_exact(stride).for_each(&mut *f),
                    Some(k) => {
                        while let Some(&i) = k.get(next).filter(|&&i| (i as usize) < first + n) {
                            let at = (i as usize - first) * stride;
                            f(&buf[at..at + stride]);
                            next += 1;
                        }
                    }
                }
            }
            first += n;
        }
        Ok(())
    };

    let keep = select.subset.keep(el.count, "points", || {
        let mut places = Vec::with_capacity(el.count);
        visit(None, &mut |rec| places.push(layout.position(rec, be)))?;
        Ok(places)
    })?;
    let mut positions = Vec::with_capacity(keep.len());
    let mut colors = Vec::with_capacity(if layout.color.is_some() { keep.len() } else { 0 });
    let mut columns: Vec<Vec<f32>> = layout.cols.iter().map(|_| Vec::with_capacity(keep.len())).collect();
    visit(Some(&keep), &mut |rec| {
        positions.push(layout.position(rec, be));
        colors.extend(layout.color_of(rec, be));
        for (column, &(_, off, ty)) in columns.iter_mut().zip(&layout.cols) {
            column.push(ty.read(&rec[off..], be) as f32);
        }
    })?;
    let attrs = layout.cols.iter().zip(columns).map(|((name, _, _), values)| Attribute::new(name.clone(), values)).collect();
    Ok(Some(Geometry::Points(PointCloud { positions, colors: layout.color.is_some().then_some(colors), attrs })))
}

#[cfg(test)]
pub(crate) fn parse(data: &[u8]) -> Result<Geometry, LoadError> {
    parse_with(data, &crate::Select::all())
}

fn parse_with(data: &[u8], select: &crate::Select) -> Result<Geometry, LoadError> {
    let (format, elements, body) = parse_header(data)?;
    let mut out = Out { select: select.clone(), ..Default::default() };
    if format == Format::Ascii {
        read_ascii(&data[body..], &elements, &mut out)?;
    } else {
        read_binary(&data[body..], format == Format::Be, &elements, &mut out)?;
    }
    if !out.saw_vertex {
        return err("no vertex element");
    }
    let attrs: Vec<Attribute> = std::mem::take(&mut out.attrs).into_iter().map(|(n, v)| Attribute::new(n, v)).collect();
    if out.indices.is_empty() {
        let colors = out.has_color.then_some(out.colors);
        return Ok(Geometry::Points(PointCloud { positions: out.positions, colors, attrs }));
    }
    let n = out.positions.len() as u32;
    if out.indices.iter().any(|&i| i >= n) {
        return err("face index out of range");
    }
    let mut mesh = TriMesh { positions: out.positions, normals: vec![], indices: out.indices, attrs, edges: vec![], volume: None };
    mesh.compute_normals();
    Ok(Geometry::Mesh(mesh))
}

fn read_binary(d: &[u8], be: bool, elements: &[Element], out: &mut Out) -> Result<(), LoadError> {
    let mut pos = 0usize;
    for el in elements {
        let has_list = el.props.iter().any(|p| p.list_count.is_some());
        if !has_list {
            let stride: usize = el.props.iter().map(|p| p.ty.size()).sum();
            let total = stride.checked_mul(el.count).ok_or_else(|| LoadError::Format("size overflow".into()))?;
            if d.len() - pos < total {
                return err(format!("truncated '{}' data", el.name));
            }
            if el.name == "vertex" {
                out.saw_vertex = true;
                let layout = Layout::of(el, &out.select)?;
                let base = out.attrs.len();
                for (name, _, _) in &layout.cols {
                    out.attrs.push((name.clone(), Vec::with_capacity(el.count)));
                }
                out.positions.reserve(el.count);
                if layout.color.is_some() {
                    out.colors.reserve(el.count);
                    out.has_color = true;
                }
                for i in 0..el.count {
                    let rec = &d[pos + i * stride..pos + (i + 1) * stride];
                    out.positions.push(layout.position(rec, be));
                    for (k, &(_, off, ty)) in layout.cols.iter().enumerate() {
                        out.attrs[base + k].1.push(ty.read(&rec[off..], be) as f32);
                    }
                    if let Some(c) = layout.color_of(rec, be) {
                        out.colors.push(c);
                    }
                }
            }
            pos += total;
        } else {
            if el.name == "vertex" {
                return err("list properties in vertex element unsupported");
            }
            let mut poly = Vec::new();
            for _ in 0..el.count {
                for p in &el.props {
                    match p.list_count {
                        None => {
                            if d.len() - pos < p.ty.size() {
                                return err("truncated data");
                            }
                            pos += p.ty.size();
                        }
                        Some(ct) => {
                            if d.len() - pos < ct.size() {
                                return err("truncated data");
                            }
                            let n = ct.read(&d[pos..], be) as usize;
                            pos += ct.size();
                            let bytes = n * p.ty.size();
                            if d.len() - pos < bytes {
                                return err("truncated data");
                            }
                            if el.name == "face" && p.role == Role::Index {
                                poly.clear();
                                for k in 0..n {
                                    poly.push(p.ty.read(&d[pos + k * p.ty.size()..], be) as u32);
                                }
                                fan(&mut out.indices, &poly);
                            }
                            pos += bytes;
                        }
                    }
                }
            }
        }
    }
    Ok(())
}

fn read_ascii(d: &[u8], elements: &[Element], out: &mut Out) -> Result<(), LoadError> {
    let text = std::str::from_utf8(d).map_err(|_| LoadError::Format("ascii body is not UTF-8".into()))?;
    let mut lines = text.lines();
    let mut poly = Vec::new();
    for el in elements {
        let mut attr_of: Vec<Option<usize>> = vec![None; el.props.len()];
        if el.name == "vertex" {
            out.saw_vertex = true;
            for (pi, p) in el.props.iter().enumerate() {
                if p.role == Role::Other && p.list_count.is_none() && out.select.wants(&p.name) {
                    attr_of[pi] = Some(out.attrs.len());
                    out.attrs.push((p.name.clone(), Vec::with_capacity(crate::reserve(el.count, d.len()))));
                }
            }
        }
        for _ in 0..el.count {
            let line = lines.next().ok_or_else(|| LoadError::Format(format!("truncated '{}' data", el.name)))?;
            let mut tok = line.split_ascii_whitespace();
            let (mut xyz, mut rgba) = ([0f32; 3], [255u8; 4]);
            let mut got_color = [false; 3];
            for (pi, p) in el.props.iter().enumerate() {
                let mut next = || -> Result<f64, LoadError> {
                    tok.next().and_then(|t| t.parse::<f64>().ok()).ok_or_else(|| LoadError::Format(format!("bad token in '{}'", el.name)))
                };
                if p.list_count.is_some() {
                    let n = next()? as usize;
                    poly.clear();
                    for _ in 0..n {
                        poly.push(next()? as u32);
                    }
                    if p.role == Role::Index {
                        fan(&mut out.indices, &poly);
                    }
                    continue;
                }
                let v = next()?;
                match p.role {
                    Role::X => xyz[0] = v as f32,
                    Role::Y => xyz[1] = v as f32,
                    Role::Z => xyz[2] = v as f32,
                    Role::R => {
                        rgba[0] = color_byte(v, p.ty);
                        got_color[0] = true
                    }
                    Role::G => {
                        rgba[1] = color_byte(v, p.ty);
                        got_color[1] = true
                    }
                    Role::B => {
                        rgba[2] = color_byte(v, p.ty);
                        got_color[2] = true
                    }
                    Role::A => rgba[3] = color_byte(v, p.ty),
                    Role::Other => {
                        if let Some(k) = attr_of[pi] {
                            out.attrs[k].1.push(v as f32);
                        }
                    }
                    _ => {}
                }
            }
            if el.name == "vertex" {
                out.saw_vertex = true;
                out.positions.push(Vec3::from(xyz));
                if got_color.iter().all(|&c| c) {
                    out.has_color = true;
                }
                out.colors.push(rgba);
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn points(g: Geometry) -> PointCloud {
        match g {
            Geometry::Points(p) => p,
            _ => panic!("expected points"),
        }
    }

    #[test]
    fn ascii_points_with_colors() {
        let src = b"ply\nformat ascii 1.0\ncomment hi\nelement vertex 2\nproperty float x\nproperty float y\nproperty float z\nproperty uchar red\nproperty uchar green\nproperty uchar blue\nend_header\n1 2 3 255 0 0\n4 5 6 0 255 0\n";
        let p = points(parse(src).unwrap());
        assert_eq!(p.positions, vec![Vec3::new(1., 2., 3.), Vec3::new(4., 5., 6.)]);
        assert_eq!(p.colors.unwrap(), vec![[255, 0, 0, 255], [0, 255, 0, 255]]);
    }

    #[test]
    fn binary_be_and_le_agree() {
        let mut le = b"ply\nformat binary_little_endian 1.0\nelement vertex 1\nproperty float x\nproperty double y\nproperty int z\nend_header\n".to_vec();
        le.extend(1.5f32.to_le_bytes());
        le.extend(2.5f64.to_le_bytes());
        le.extend((-3i32).to_le_bytes());
        let mut be = b"ply\nformat binary_big_endian 1.0\nelement vertex 1\nproperty float x\nproperty double y\nproperty int z\nend_header\n".to_vec();
        be.extend(1.5f32.to_be_bytes());
        be.extend(2.5f64.to_be_bytes());
        be.extend((-3i32).to_be_bytes());
        let want = vec![Vec3::new(1.5, 2.5, -3.0)];
        assert_eq!(points(parse(&le).unwrap()).positions, want);
        assert_eq!(points(parse(&be).unwrap()).positions, want);
    }

    #[test]
    fn quad_faces_are_triangulated() {
        let mut d = b"ply\nformat binary_little_endian 1.0\nelement vertex 4\nproperty float x\nproperty float y\nproperty float z\nelement face 1\nproperty list uchar int vertex_indices\nend_header\n".to_vec();
        for v in [[0f32, 0., 0.], [1., 0., 0.], [1., 1., 0.], [0., 1., 0.]] {
            for c in v {
                d.extend(c.to_le_bytes());
            }
        }
        d.push(4);
        for i in 0..4i32 {
            d.extend(i.to_le_bytes());
        }
        match parse(&d).unwrap() {
            Geometry::Mesh(m) => {
                assert_eq!(m.indices, vec![0, 1, 2, 0, 2, 3]);
                assert_eq!(m.normals.len(), 4);
                assert!((m.normals[0] - Vec3::Z).length() < 1e-5);
            }
            _ => panic!("expected mesh"),
        }
    }

    #[test]
    fn extra_properties_become_attributes() {
        // ascii: two scalars plus normals and colors that must NOT become attributes
        let src = b"ply\nformat ascii 1.0\nelement vertex 2\nproperty float x\nproperty float y\nproperty float z\nproperty float nx\nproperty float ny\nproperty float nz\nproperty uchar red\nproperty uchar green\nproperty uchar blue\nproperty float speed\nproperty int id\nend_header\n0 0 0 0 0 1 1 2 3 2.5 7\n1 1 1 0 0 1 4 5 6 -0.5 9\n";
        let p = points(parse(src).unwrap());
        let names: Vec<_> = p.attrs.iter().map(|a| a.name.as_str()).collect();
        assert_eq!(names, vec!["speed", "id"]);
        assert_eq!(p.attrs[0].values, vec![2.5, -0.5]);
        assert_eq!(p.attrs[0].range, (-0.5, 2.5));
        assert_eq!(p.attrs[1].values, vec![7.0, 9.0]);
        // binary: double + short attributes
        let mut d = b"ply\nformat binary_big_endian 1.0\nelement vertex 1\nproperty float x\nproperty float y\nproperty float z\nproperty double t\nproperty short k\nend_header\n".to_vec();
        for v in [1f32, 2., 3.] {
            d.extend(v.to_be_bytes());
        }
        d.extend(0.25f64.to_be_bytes());
        d.extend((-4i16).to_be_bytes());
        let p = points(parse(&d).unwrap());
        assert_eq!(p.attrs.len(), 2);
        assert_eq!((p.attrs[0].values[0], p.attrs[1].values[0]), (0.25, -4.0));
    }

    #[test]
    fn empty_cloud_is_valid() {
        let a = b"ply\nformat ascii 1.0\nelement vertex 0\nproperty float x\nproperty float y\nproperty float z\nend_header\n";
        assert!(points(parse(a).unwrap()).positions.is_empty());
        let b = b"ply\nformat binary_little_endian 1.0\nelement vertex 0\nproperty float x\nproperty float y\nproperty float z\nend_header\n";
        assert!(points(parse(b).unwrap()).positions.is_empty());
        assert!(parse(b"ply\nformat ascii 1.0\nend_header\n").is_err());
    }

    #[test]
    fn rejects_bad_input() {
        assert!(parse(b"not a ply file end_header\n").is_err());
        // Truncated binary body.
        let d = b"ply\nformat binary_little_endian 1.0\nelement vertex 10\nproperty float x\nproperty float y\nproperty float z\nend_header\n\0\0\0\0";
        assert!(parse(d).is_err());
        // Face index out of range.
        let src = b"ply\nformat ascii 1.0\nelement vertex 3\nproperty float x\nproperty float y\nproperty float z\nelement face 1\nproperty list uchar int vertex_indices\nend_header\n0 0 0\n1 0 0\n0 1 0\n3 0 1 7\n";
        assert!(parse(src).is_err());
    }
}
