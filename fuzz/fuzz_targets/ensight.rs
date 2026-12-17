#![no_main]
//! An EnSight case with a geometry file and a variable file: the input is the two files, the first led by its length.
mod common;
use libfuzzer_sys::fuzz_target;

const CASE: &str = "FORMAT\ntype: ensight gold\nGEOMETRY\nmodel: g.geo\nVARIABLE\nscalar per node: 1 T v.scl\n";

fuzz_target!(|data: &[u8]| {
    let dir = common::scratch();
    let parts = common::parts(data, 2);
    common::write(&dir, "f.case", CASE.as_bytes());
    common::write(&dir, "g.geo", parts[0]);
    common::write(&dir, "v.scl", parts[1]);
    let _ = kf_io::load_unguarded(&dir.join("f.case"));
});
