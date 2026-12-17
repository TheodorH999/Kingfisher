#![no_main]
//! An OpenFOAM case: the mesh files and a field, each led by its length. The first byte chooses ASCII or binary, and the
//! `FoamFile` header (which a file needs to be read at all) is put in front of each.
mod common;
use libfuzzer_sys::fuzz_target;

fn file(class: &str, object: &str, binary: bool, body: &[u8]) -> Vec<u8> {
    let format = if binary { "binary" } else { "ascii" };
    let mut out = format!("FoamFile\n{{\n    version 2.0;\n    format {format};\n    class {class};\n    object {object};\n}}\n").into_bytes();
    out.extend(body);
    out
}

fuzz_target!(|data: &[u8]| {
    let Some((&flag, rest)) = data.split_first() else { return };
    let binary = flag & 1 == 1;
    let dir = common::scratch().join("case");
    let _ = std::fs::remove_dir_all(&dir);
    let p = common::parts(rest, 5);
    let mesh = |name: &str, class: &str, body: &[u8]| common::write(&dir, &format!("constant/polyMesh/{name}"), &file(class, name, binary, body));
    mesh("points", "vectorField", p[0]);
    mesh("faces", "faceList", p[1]);
    mesh("owner", "labelList", p[2]);
    mesh("neighbour", "labelList", p[3]);
    common::write(&dir, "0/p", &file("volScalarField", "p", binary, p[4]));
    let _ = kf_io::load_unguarded(&dir);
});
