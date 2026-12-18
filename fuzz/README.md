# Fuzzing the file readers

These targets feed random bytes to the program's readers. A reader may refuse a file, but it must not panic, run out of
memory or hang. They use [cargo-fuzz](https://rust-fuzz.github.io/book/cargo-fuzz.html), which needs the nightly
compiler:

```sh
rustup toolchain install nightly
cargo install cargo-fuzz --locked
```

Run one target from the repository folder (`ply`, `vtk`, `vtu`, `msh`, `su2`, `stl`, `obj`, `ensight`, `foam`, `expr`, `select`, `spaced`):

```sh
mkdir -p fuzz/corpus/ply && cp fuzz/seeds/ply/* fuzz/corpus/ply/
cargo +nightly fuzz run ply -- -max_len=65536 -rss_limit_mb=2048 -timeout=10
```

- `fuzz/seeds/` holds a few tiny valid files to start from (the fuzzer changes what is in `fuzz/corpus/`, which is not
  kept). Files of your own, as small as you have, make better seeds; put them in the corpus folder of the target.
- `-rss_limit_mb` makes a reader that asks for too much memory a finding, which is what the limits in `kf_io::Limits`
  are for. Leave it on.
- A finding is written to `fuzz/artifacts/<target>/`. Run it again with
  `cargo +nightly fuzz run ply fuzz/artifacts/ply/crash-…`, and make a test of it in `crates/kf-io/src/hostile.rs`.
- The targets call `kf_io::load_unguarded`, which is `load_lite` without the net that turns a panic into a load error,
  so that panics are seen.

How the input is read:

| Target | The input is |
|---|---|
| `ply`, `vtk`, `msh`, `su2`, `stl`, `obj` | the file |
| `vtu` | one byte that chooses `.vtu .vtp .vti .vts .vtr .pvtu .pvd`, then the file |
| `ensight` | a case with a geometry file and a variable file: two parts, the first led by two bytes of length |
| `foam` | one byte (ASCII or binary), then the `points`, `faces`, `owner`, `neighbour` and a field, each led by its length, with the `FoamFile` header put in front of each |
| `expr` | text for the calculator: parsed, then evaluated on a few numbers |
| `select` | three bytes that choose the format, the part of the points or cells that is read (every Nth, one in N spread out, a box, and which attributes), then the file |
| `spaced` | two bytes for N, then positions of twelve bytes each (any numbers): the evenly spread random pick of points |

The targets build with the stable compiler too (`cd fuzz && cargo build --bins`), and then run without coverage
guidance, which only makes them a smoke test. Not covered: the session and settings files (they are read in the
program's own crate, which is not a library) and the reference tables of plot over line.
