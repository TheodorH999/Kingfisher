//! What the targets share: a file of the fuzzer's bytes in a folder of its own, read by the program's own reader.
#![allow(dead_code)]
use std::path::{Path, PathBuf};

/// A folder for this process (the fuzzer runs one process per job).
pub fn scratch() -> PathBuf {
    let dir = std::env::temp_dir().join(format!("kf-fuzz-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// Read `bytes` as a file called `name`. The result does not matter: a reader may refuse the file, but it must not
/// panic, run out of memory or hang. (`load_unguarded` lets a panic through; the program itself catches it.)
pub fn read(name: &str, bytes: &[u8]) {
    let path = scratch().join(name);
    std::fs::write(&path, bytes).unwrap();
    let _ = kf_io::load_unguarded(&path);
}

/// `data` cut into parts, each led by two bytes that say how long it is (the last takes what is left).
pub fn parts(data: &[u8], count: usize) -> Vec<&[u8]> {
    let mut out = vec![];
    let mut rest = data;
    for i in 0..count {
        if i + 1 == count || rest.len() < 2 {
            out.push(rest);
            rest = &[];
            continue;
        }
        let n = (u16::from_le_bytes([rest[0], rest[1]]) as usize).min(rest.len() - 2);
        out.push(&rest[2..2 + n]);
        rest = &rest[2 + n..];
    }
    out
}

pub fn write(dir: &Path, name: &str, bytes: &[u8]) {
    let path = dir.join(name);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, bytes).unwrap();
}
