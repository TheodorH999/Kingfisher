//! Files that lie about themselves, as a bad or a malicious file would: huge counts in tiny files, data that inflates
//! far beyond what is said, paths that lead out of the folder. Each must end in an error, quickly, and not in a
//! machine out of memory. (A test that fails here by being killed is the very failure that these guard against.)
use crate::*;
use std::path::PathBuf;

fn write(name: &str, bytes: &[u8]) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("kf_hostile_{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join(name);
    std::fs::write(&path, bytes).unwrap();
    path
}

fn fails(name: &str, bytes: &str) -> String {
    let started = std::time::Instant::now();
    let r = load(&write(name, bytes.as_bytes()));
    assert!(started.elapsed().as_secs() < 5, "{name} took {:?}", started.elapsed());
    match r {
        Err(e) => {
            eprintln!("{name}: {e}");
            e.to_string()
        }
        Ok(_) => panic!("{name} was read"),
    }
}

#[test]
fn counts_in_a_header_that_the_file_cannot_hold_are_an_error() {
    // The same few bytes, saying that billions of things follow.
    fails(
        "count.ply",
        "ply\nformat ascii 1.0\nelement vertex 4000000000\nproperty float x\nproperty float y\nproperty float z\nproperty float p\nend_header\n1 2 3 4\n",
    );
    fails("count.vtk", "# vtk DataFile Version 3.0\nx\nASCII\nDATASET POLYDATA\nPOINTS 4000000000 float\n1 2 3\n");
    fails("count_binary.vtk", "# vtk DataFile Version 3.0\nx\nBINARY\nDATASET POLYDATA\nPOINTS 4000000000 float\n1234");
    fails(
        "count.vtu",
        "<VTKFile type=\"UnstructuredGrid\"><UnstructuredGrid><Piece NumberOfPoints=\"4000000000\" NumberOfCells=\"0\"><Points>\
         <DataArray type=\"Float32\" NumberOfComponents=\"3\" format=\"ascii\">1 2 3</DataArray></Points></Piece></UnstructuredGrid></VTKFile>",
    );
}

#[test]
fn a_grid_that_is_only_sizes_cannot_ask_for_any_number_of_points() {
    let image = |extent: &str| {
        format!(
            "<VTKFile type=\"ImageData\"><ImageData WholeExtent=\"{extent}\" Origin=\"0 0 0\" Spacing=\"1 1 1\"><Piece Extent=\"{extent}\">\
             <PointData></PointData><CellData></CellData></Piece></ImageData></VTKFile>"
        )
    };
    let message = fails("huge.vti", &image("0 100000 0 100000 0 100000"));
    assert!(message.contains("too large"), "{message}");
    // The same in the legacy format, and with a product that does not fit a number.
    let message =
        fails("huge.vtk", "# vtk DataFile Version 3.0\nx\nASCII\nDATASET STRUCTURED_POINTS\nDIMENSIONS 100000 100000 100000\nORIGIN 0 0 0\nSPACING 1 1 1\n");
    assert!(message.contains("too large"), "{message}");
    fails(
        "overflow.vtk",
        "# vtk DataFile Version 3.0\nx\nASCII\nDATASET STRUCTURED_POINTS\nDIMENSIONS 4000000000 4000000000 4000000000\nORIGIN 0 0 0\nSPACING 1 1 1\n",
    );
    // A small grid is still a grid.
    assert!(
        load(&write("small.vtk", b"# vtk DataFile Version 3.0\nx\nASCII\nDATASET STRUCTURED_POINTS\nDIMENSIONS 3 3 3\nORIGIN 0 0 0\nSPACING 1 1 1\n")).is_ok()
    );
}

#[test]
fn gzip_and_zlib_data_does_not_inflate_past_its_limit() {
    // 20 MB of zeros is a few kilobytes compressed.
    let zeros = vec![0u8; 20_000_000];
    let mut gz = vec![0x1f, 0x8b, 8, 0, 0, 0, 0, 0, 0, 255];
    gz.extend(miniz_oxide::deflate::compress_to_vec(&zeros, 6));
    gz.extend([0u8; 8]);
    assert!(gz.len() < 100_000);
    assert_eq!(foam::gunzip_limited(&gz, 20_000_000).unwrap().len(), 20_000_000);
    assert!(foam::gunzip_limited(&gz, 1_000_000).is_err(), "inflated past the limit");
}

#[test]
fn a_collection_names_only_files_next_to_it_or_below() {
    let dir = PathBuf::from("/data/run");
    for (name, ok) in [
        ("a.vtu", true),
        ("sub/a.vtu", true),
        ("./a.vtu", true),
        ("sub/../a.vtu", true),
        ("../a.vtu", false),
        ("sub/../../a.vtu", false),
        ("/etc/passwd", false),
        ("", false),
        (".", false),
    ] {
        assert_eq!(inside(&dir, name).is_some(), ok, "{name}");
    }
    assert_eq!(inside(&dir, "sub/a.vtu"), Some(dir.join("sub/a.vtu")));
    // A .pvd that points out of its folder gets nothing from there.
    let outside = write("outside.vtu", b"x");
    let pvd = write(
        "escape.pvd",
        format!(
            "<VTKFile type=\"Collection\"><Collection><DataSet timestep=\"0\" file=\"../{}/outside.vtu\"/><DataSet timestep=\"1\" file=\"{}\"/></Collection></VTKFile>",
            outside.parent().unwrap().file_name().unwrap().to_string_lossy(),
            outside.display()
        )
        .as_bytes(),
    );
    assert!(vtu::collection(&pvd).unwrap().is_empty());
}

#[test]
fn a_reader_that_fails_is_an_error_of_the_file() {
    let r = guarded(|| -> Result<Geometry, LoadError> { panic!("a bug in a reader") });
    assert!(matches!(r, Err(LoadError::Format(m)) if m.contains("could not be read")));
}

#[test]
fn a_cell_number_that_no_faces_account_for_is_an_error() {
    let dir = std::env::temp_dir().join(format!("kf_hostile_foam_{}", std::process::id()));
    let mesh = dir.join("constant").join("polyMesh");
    std::fs::create_dir_all(&mesh).unwrap();
    let file = |name: &str, class: &str, body: &str| {
        std::fs::write(mesh.join(name), format!("FoamFile\n{{\n    version 2.0;\n    format ascii;\n    class {class};\n    object {name};\n}}\n{body}\n"))
            .unwrap();
    };
    file("points", "vectorField", "4\n(\n(0 0 0)\n(1 0 0)\n(0 1 0)\n(0 0 1)\n)");
    file("faces", "faceList", "4\n(\n3(0 2 1)\n3(0 1 3)\n3(0 3 2)\n3(1 2 3)\n)");
    file("owner", "labelList", "4\n(\n0\n0\n0\n4000000000\n)");
    file("neighbour", "labelList", "0\n(\n)");
    let started = std::time::Instant::now();
    assert!(load(&dir).is_err());
    assert!(started.elapsed().as_secs() < 5);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_limits_follow_the_memory_of_the_machine_and_stay_within_what_can_be_set() {
    let gb = |n: u64| n << 30;
    assert_eq!(Limits::for_memory(gb(16)), Limits { inflated: 4 << 30, grid_points: (4usize << 30) / 48 });
    let (small, big) = (Limits::for_memory(gb(1)), Limits::for_memory(gb(1024)));
    assert_eq!(small.inflated, 256 << 20, "no lower than a real file needs");
    assert_eq!(big.inflated, 16 << 30, "no higher than is wise, however much memory there is");
    assert!(small.grid_points < Limits::for_memory(gb(16)).grid_points && Limits::for_memory(gb(16)).grid_points < big.grid_points);
    // Whatever is asked for is brought into range.
    let wild = Limits { inflated: 0, grid_points: usize::MAX }.clamped();
    assert_eq!((wild.inflated, wild.grid_points), (Limits::INFLATED_RANGE.0, Limits::GRID_POINTS_RANGE.1));
    assert_eq!(Limits::default().clamped(), Limits::default());
}

/// Found by the fuzz run: inputs that made a reader panic (an index past the end, an overflowing size). They must be
/// an error, or read, but not a panic: they run without the net `load` has.
#[test]
fn inputs_found_by_fuzzing_do_not_panic() {
    let msh: &[u8] = b"$MeshFormat\x0a2.2 0 8\x0e\xee\xfe\xff\xff\xff\xff\xff\xff\xff\xee\xca\xca\xca\xca\xca\xca\xca\xca\x0a$\xca\xca\xca\xca\xee2 1 0 0\x0a3 001 0*$EndNo$de";
    let vtk: &[u8] = b"# vtk DataFile Version 3.00001603011364165517523\x0aseed\x0aASCII\x0aDATASET POlYDATA\x0aPOINTS 0000016030113641655175230\x0a\x8f\x8f\x8f\x8f\x8f\x8f\x8f\x8f\x8f\x8f\x8f\x8f\x8f\x8f\x8f\x8f\x8f\x8f\x8f\x8f\x8f\x8f\x8f\x8f\x8f\x8f\x8f\x8f\x8f\x8f\x8f\x8f\x8f\x8f\x8f\x8f\x8f\x8f\x8f\x8f\x8f\x8f\x8f\x8f\x8f\x8f\x8f\x8f\x8f\x8f\x8f";
    for (name, bytes) in [("fuzz_a.msh", msh), ("fuzz_b.vtk", vtk)] {
        let _ = load_unguarded(&write(name, bytes));
    }
}

#[test]
fn a_vtk_component_count_no_data_fills_makes_no_attributes() {
    // Found by fuzzing: a count of components in the millions, over no values, made that many empty attributes.
    let started = std::time::Instant::now();
    let _ = load_unguarded(&write("many_components.vtk", b"# vtk DataFile Version \x0aseed\xff\xff\xff\xff\xff\xff\xff\xff\x0aASCII\x0aSCALARS p\xe4oat 1\x0aLOOKUP_TABLE ANCII\x0aSCALARS p\x00\x00\xe7\x00\x00\x00\x00\x00\x00\x00 oat\xff\xff\xff\xff\xff\xff\xff\xff\xff\xff\xff\xff\xff\xff1\x0aLOOKUP_TABLE ASCII\x0aSCALARS p\x00\x00\xe7\x00\x00\x00\x00\x00\x00\x00 oatoat\xff\xff\xff\xff\xff\xff\xff\xff\xff\xff\xff\xff\xff\xff\xff\xff\xff\xff\xff\xff1\x0aLOOKUP_TABLE ASCII\x0aSCALARS p\x00\x00\xe7\x00\x00\x00\x00\x00\x00\x00 oatoat\xff\xff\xff\xff\xff\xff\xff\xff\xff\xff\xff\xff\xff\xff\xff\xff\xff\xff\xff\xff\xff\xff\xff\xff\xff\xff\xff\xff\xff\xff\xff\xff\xff\xff\xff\xff\xff\xff\xff\xffLOOKUP_TABLE 44444444\x0aLOOKUP_TABLE ASCII\x0aSCALARS p\x00\x00\xe7\x00\x00\x00\x00\x00\x00\x00 oatoat\xff\xff\xff\xff\xff\xff\xff\xff\xff\xff\xff\xff\xff\xff\xff444444d 3\x0a"));
    assert!(started.elapsed().as_secs() < 5, "{:?}", started.elapsed());
}

#[test]
fn a_ply_with_two_vertex_elements_is_an_error_not_points_without_values() {
    let path = write("two-vertex.ply", b"ply\nformat ascii 1.0\nelement vertex 2\nproperty float x\nproperty float y\nproperty float z\nproperty float t\nelement vertex 2\nproperty float x\nproperty float y\nproperty float z\nend_header\n0 0 0 1\n1 1 1 2\n0 0 0\n1 1 1\n");
    let part = Select::all().with_subset(Subset::new(None, Thin::Every(2)));
    assert!(load(&path).is_err());
    assert!(load_select(&path, &part).is_err());
}

#[test]
fn a_piece_with_a_count_of_points_beyond_counting_is_an_error() {
    let xml = "<VTKFile type=\"UnstructuredGrid\" version=\"0.1\" byte_order=\"LittleEndian\"><UnstructuredGrid><Piece NumberOfPoints=\"18446744073709551615\" NumberOfCells=\"0\"><Points><DataArray type=\"Float32\" NumberOfComponents=\"3\" format=\"ascii\">0 0 0</DataArray></Points></Piece></UnstructuredGrid></VTKFile>";
    assert!(load(&write("huge-count.vtu", xml.as_bytes())).is_err());
}

#[test]
fn a_legacy_vtk_attribute_with_a_component_count_beyond_counting_is_an_error_when_only_some_are_chosen() {
    let vtk = "# vtk DataFile Version 3.0\nx\nASCII\nDATASET POLYDATA\nPOINTS 3 float\n0 0 0 1 0 0 0 1 0\nPOLYGONS 1 4\n3 0 1 2\nPOINT_DATA 3\nSCALARS p float 2222222222222\nLOOKUP_TABLE default\n1 2 3\n";
    let path = write("many-components.vtk", vtk.as_bytes());
    let started = std::time::Instant::now();
    assert!(load(&path).is_err());
    assert!(load_select(&path, &Select::only(["q".to_string()])).is_err());
    assert!(started.elapsed().as_secs() < 5);
}

#[test]
fn a_binary_cloud_that_claims_more_points_than_it_holds_is_an_error_when_part_of_it_is_read() {
    let mut bytes =
        b"ply\nformat binary_little_endian 1.0\nelement vertex 4000000000\nproperty float x\nproperty float y\nproperty float z\nend_header\n".to_vec();
    bytes.extend([0u8; 48]);
    let path = write("claims-more.ply", &bytes);
    let part = Select::all().with_subset(Subset::new(None, Thin::Every(10)));
    assert!(load(&path).is_err());
    assert!(load_select(&path, &part).is_err());
    assert!(load_select(&path, &Select::all().with_subset(Subset::new(None, Thin::Spaced(10)))).is_err());
}
