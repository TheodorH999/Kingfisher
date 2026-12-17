#![no_main]
//! The XML formats: the first byte chooses which of them the rest is read as.
mod common;
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let Some((&k, rest)) = data.split_first() else { return };
    let ext = ["vtu", "vtp", "vti", "vts", "vtr", "pvtu", "pvd"][k as usize % 7];
    common::read(&format!("f.{ext}"), rest);
});
