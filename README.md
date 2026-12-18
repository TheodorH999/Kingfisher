# Kingfisher

[![CI](https://github.com/TheodorH999/Kingfisher/actions/workflows/ci.yml/badge.svg)](https://github.com/TheodorH999/Kingfisher/actions/workflows/ci.yml) [![Latest release](https://img.shields.io/github/v/release/TheodorH999/Kingfisher)](https://github.com/TheodorH999/Kingfisher/releases) [![License: MIT](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)

A desktop viewer for meshes, point clouds and file sequences, built for looking at simulation results such as SPH particle data, CFD cases (OpenFOAM, EnSight) or structural analyses. It borrows from ParaView (data, attributes, a stack of modifiers) and Blender (viewport navigation and shortcuts). It is written in Rust with [wgpu](https://wgpu.rs) and [egui](https://github.com/emilk/egui).

![Playing back a sequence of 101 frames of particles, with the timeline at the bottom](docs/images/screencap.gif)

## Download

Prebuilt programs for macOS (Apple silicon), Linux (x86-64) and Windows (x86-64) are on the [Releases](https://github.com/TheodorH999/Kingfisher/releases) page, with a `SHA256SUMS.txt`. Unpack the archive and run `Kingfisher`. They are not signed, so the system asks before opening them the first time:

- **macOS (Apple silicon):** try to open it once, then go to System Settings → Privacy & Security and press "Open Anyway" next to the message about Kingfisher. Or run `xattr -d com.apple.quarantine Kingfisher` in the folder, which skips the message.
- **Windows (x86-64):** choose "More info", then "Run anyway".
- **Linux (x86-64):** needs a Vulkan driver.
- **Intel Macs:** build from source (see [Build and run](#build-and-run)).

## Build and run

You need a recent stable Rust (1.95 or newer). The video encoder has assembly code for speed, so you also need [NASM](https://www.nasm.us) on x86-64 machines (`brew install nasm`, `apt install nasm`, or `choco install nasm`), and a C compiler on ARM ones (on macOS: the Xcode command line tools).

```sh
cargo run --release                          # start with the welcome window
cargo run --release -- result.vtk            # open files
cargo run --release -- path/to/frames/       # open every supported file in a folder
```

The program ends up at `target/release/Kingfisher`. Files, folders and session files can also be dropped on the window.

Use release builds: debug builds are much slower with large data.

## Data

| Format | What is read |
| --- | --- |
| PLY | ASCII and binary (little and big endian): points or faces, vertex colors, any further vertex properties as attributes |
| STL | ASCII and binary |
| Wavefront OBJ | Vertices (with colors if given) and faces of any size (cut into triangles); without faces a point cloud. Normals, textures and materials are not used |
| VTK (legacy `.vtk`) | ASCII and binary unstructured grids, polydata, structured points, structured and rectilinear grids (these are shown as hexahedra, or quadrilaterals if flat): surface cells and volume cells (tetrahedra, hexahedra, voxels, wedges, pyramids; quadratic and Lagrange cells up to degree 32 are cut into linear ones), point and cell data. The same for the XML formats |
| VTK XML (`.vtu`, `.vtp`, `.vti`, `.vts`, `.vtr`, `.pvtu`, `.pvtp`, `.pvti`, `.pvts`, `.pvtr`, `.pvd`) | Unstructured grids, polydata, image data, structured and rectilinear grids (the last three as hexahedra, or quadrilaterals if flat), with the data as text, base64 or appended (raw or base64), zlib-compressed or not, in one or several pieces. A parallel file (`.pvtu`, `.pvtp`, `.pvti`, `.pvts`, `.pvtr`) is its piece files joined, points at the same place with the same values welded; cells marked as ghost cells (`vtkGhostType`, the copies of a neighbouring piece's cells) are left out, so pieces written with ghost layers show each cell once. A ParaView collection (`.pvd`) opens as a sequence with one frame for each time; if a time lists several files, only the first is read |
| Gmsh (`.msh`) | Versions 2.2 and 4.1, text or binary: nodes, elements (points, lines, triangles, quadrilaterals, tetrahedra, hexahedra, prisms, pyramids; elements of order 2 to 10 are cut into linear ones) and the `$NodeData` and `$ElementData` views. Only the elements of the highest dimension are shown; their tags become `physical` (2.2) and `entity` cell data |
| SU2 (`.su2`) | The solver's mesh format, 2D and 3D: lines, triangles, quadrilaterals, tetrahedra, hexahedra, prisms and pyramids. The boundary markers are not drawn but become cell data (`marker <name>`: 1 for the cells that touch it; `marker`: the number of the first one a cell touches, in file order), and of a mesh with several zones only the first is read. Solution files are read too: the restart file written as text (`RESTART_ASCII`, `.dat`) and the `.csv` results, shown on the `.su2` mesh next to them (the one with as many points as the table has rows, the `PointID` column numbering them), or as points where there is none. Numbered files make a sequence. Binary restart files are not read |
| EnSight Gold (`.case`) | Text or C Binary geometry with unstructured parts (triangles, quadrilaterals, tetrahedra, pyramids, prisms, hexahedra, polygons, polyhedra) and structured blocks; scalars, vectors and tensors per node and per element; the time steps of the case are its frames. Only the elements of the highest dimension are shown. Elements with edge nodes are cut into linear ones. Fortran Binary files and moving parts that change their number of nodes inside one file are not read |
| OpenFOAM (a case folder, or the `.foam` file in it) | `constant/polyMesh` and the cell fields of the time folders (`volScalarField`, `volVectorField`, symmetric and full tensors), ASCII or binary, also gzipped. Each time folder is a frame. Hexahedra, prisms, pyramids and tetrahedra stay what they are; other polyhedra are cut into tetrahedra and pyramids. Boundary patches, point fields and decomposed (`processor*`) cases are not read |

- **Sequences:** these open as one animated dataset: files that differ only in a trailing number (`frame_0001.ply`, `frame_0002.ply`, ...), a ParaView collection (`.pvd`, one frame for each time), the time steps of an EnSight case, and the time folders of an OpenFOAM case. A point cloud may change its number of points. For meshes, PLY, STL, OBJ and Gmsh frames must keep their vertex count and connectivity (only the positions and data change). VTK, VTK XML, EnSight and OpenFOAM meshes may change completely from frame to frame (a solver that remeshes).
- **Tensors:** components named `stress_xx`, `stress_xy`, ... or numbered `stress_0` ... (as VTK files load) are understood by the calculator's `von_mises` (symmetric or full) and `q_criterion` (a velocity gradient with all 9; it is not derived from the velocity).
- **Vectors:** three attributes ending in `x`, `y`, `z` (`vx vy vz`, `force_x force_y force_z`) are treated as one vector and get a magnitude.

## Features

**Viewing**
- Color by any attribute or coordinate, with built-in colormaps, ones you make (picked colors, flat steps, custom colors below and above the range) or load from a file (any can be deleted; Settings brings the built-in ones back), log and reversed scales, a histogram and a movable color bar
- Points drawn as discs, outlined discs or spheres; meshes with edges and flat or smooth shading; transparency
- Volume rendering of volume meshes (representation "Volume"): the colored value as see-through fog, with density, an opacity ramp over the color range and a choice of grid resolution
- Several datasets at once, arranged in groups
- Read only some of the data in a file (Display ▸ Data to load): a mesh with a hundred fields on it often needs a few. The others are left unread (PLY, VTK, VTK XML, OpenFOAM, EnSight), so it loads faster and takes less memory (60 fields on 500 000 cells: 1.8 s and 570 MB, with one field 0.45 s and 280 MB). It is saved with the session
- Read only part of the points or cells (the same panel): every Nth, or one in N chosen at random but evenly spread (no two close together, which a plain random pick does not give), and/or only those inside a box. A mesh keeps the cells that are left and the points they use. A sequence takes the same ones from every frame, chosen from the first. 10 million points, one in 10 spread out: 2 s. A binary PLY point cloud is read in chunks and only the points that are kept are held: every 10th of 10 million points takes 70 MB instead of 380 MB (one in 10 spread out: 320 MB instead of 530 MB)
- Copy the display settings of one dataset and paste them on others
- Timeline with playback for sequences
- A layout of tiles: extra 3D views, plot over time can be dragged, split, stacked and resized. Sessions keep the layout

**Modifiers** (press `M`; only those that fit the selected data are offered. On a group, what fits any member is offered, and it acts on the members that can use it. They can be copied and pasted on other datasets and groups)

| Modifier | What it does |
| --- | --- |
| Axes | A box with numbered ticks around the data, also in renders |
| Calculator | New attributes from expressions such as ``sqrt(vx^2 + vy^2)`` or `` `v magnitude` * 2 ``, with `von_mises(stress)` and `q_criterion(grad_u)` for tensors |
| Clip | Cuts away one side of a plane, what is outside a box, or what is outside a closed mesh |
| Compare | Compares an attribute with the same attribute of another dataset: two sequences frame by frame (same frame numbers), or two single files. Works on particles and surfaces. The difference (and optionally the other dataset's values) become new attributes. The other dataset's values are mapped onto this one's points by a smooth average of nearby particles, by interpolation on the surface under the point, or by the nearest point. Points with no match within reach can be hidden, colored, or given a difference of 0 |
| Displace | Moves points by a vector times a factor, e.g. a structural displacement |
| Element quality | How good the elements are: edge ratio, smallest and largest angle, and the scaled Jacobian (below 0: turned inside out). Volume meshes get them for every cell as data to color or threshold by; a surface mesh gets the worst value of the triangles at each vertex. A summary is shown, with the number of inverted elements |
| Face orientation | Shows which side of each triangle you see |
| Glyphs | Arrows for a vector attribute |
| Gradient | The gradient of a field in every cell of a volume mesh (Green–Gauss, or least squares). For a velocity it makes the vorticity, the Q-criterion and λ₂ that show vortices (and optionally the divergence and the whole gradient tensor), for a scalar such as the pressure its gradient as a vector. The results are cell data: color by them, threshold on them, or cut iso-surfaces through them (Q above 0, λ₂ below 0). Works on the data in the files, so a case does not need `grad(U)` written out |
| Integral | The integral of a field (a scalar, or the three components of a vector) over the cells of a volume mesh, the area of a surface, a plane through a volume mesh, or an iso-surface in it: the volume or area, the integral of each component, the mean weighted by it, and for a vector the integral of its length and its flux through a plane or an iso-surface (the volume or mass flow rate of a velocity). A threshold limits the cells counted. "Copy numbers" puts the results on the clipboard as text for a spreadsheet |
| Iso-surface | The surface inside a volume mesh where an attribute (also a calculated one, such as `q_criterion`) has a value, for up to 16 levels at once, each with its own opacity. It carries the mesh's data, so it can be colored by any of it |
| Mirror | A mirror image of the data in a plane, for models that were cut in half by their symmetry. The image shows what the data shows (clips, thresholds, colors); it cannot be clicked, and one mirror is used per dataset |
| Outliers | Marks broken values, stray particles and values (a speed, a pressure, any attribute) that are too high or too low |
| Pathlines | The recent paths of some particles |
| Size | Bounding box, area, volume and element sizes |
| Slice | The line where a plane cuts a surface, or the cut face of a volume mesh |
| Streaklines | Lines for the particles that pass through a box |
| Streamlines | Lines that follow a vector (a velocity, say) through a volume mesh, from seed points spread through a box, forward and optionally backward. They end at the walls and where the flow stops, and can be colored by the mesh's data or by the vector's magnitude |
| Threshold | Keeps only what has an attribute value in a range, or what lies outside it |
| Transform | Translates, rotates and scales |

**Analysis**
- Click a particle of the selected dataset to read its values, and plot them over time
- Click a volume mesh to read the cell you see (on its surface, a cut face or a slice): its data, the average over its points, and the values at the nearest point
- Click a surface mesh to read a triangle: area, edge lengths, normal, the average over its corners, and the values at the nearest one
- Plot the minimum, mean, maximum, sum and quantiles of an attribute over a whole sequence, for several datasets and probed particles in one plot
- Save the plotted curves as a CSV table
- Rulers for measuring distances, and protractors for angles
- Plot over line: sample attributes along a ruler (volume meshes where the line runs through them, particles and surfaces by nearest or averaged values), draw them over the distance, set them against a reference table (csv, txt or dat) with an optional shift and scale, and save them as CSV. Open it from the A menu, the palette or the "Plot over this line" button of a ruler (which turns it into a line, a ruler that shows no length): it is a tile under the main view that you can drag, split or stack like the others, and you can have several. Over time it shows the earlier times fading under the curves or in a 3D view, and the minimum, mean and maximum over all the times. It is kept with the session, with its settings and the reference file (read again)

**Output and workflow**
- PNG screenshots at any size, optionally with a transparent background
- Text on renders and videos: frame number, time, custom labels and the color bar (drag it to move it, drag its corner to resize it), previewed in the view
- Export of a sequence as PNG frames or as an MP4 video (AV1, which some older players cannot show)
- Reload (`R`) files that were written again (settings and modifiers stay), pick up the new frames of sequences and new files in opened folders
- Sessions: save and reopen the whole setup; the last session is saved automatically
- Undo and redo of changes to datasets, groups, modifiers, rulers and plots over a line, with a history list to jump to any step
- A command palette (`Cmd/Ctrl+Shift+P`) for nearly everything in the app
- Recently opened files

## Controls

| Mouse | |
| --- | --- |
| Drag | Orbit |
| Right or middle drag, `Shift` + drag | Pan |
| Scroll, pinch | Zoom |
| `Shift` + scroll | Pan |
| Click | Select a dataset; on the selected one, pick the particle (point cloud), cell (volume mesh) or triangle (surface mesh) |
| Double click | Fit everything in view |

Floating windows (Render, shortcuts, background, history, the add menus) close on a click anywhere else; dragging leaves them open, so you can turn the view with the Render window up.

| Key | |
| --- | --- |
| `↑` `↓` | Select the previous or next row of the list (with `Shift`: extend the selection) |
| `Cmd/Ctrl+O`, `Cmd/Ctrl+Shift+O` | Open files, open a folder |
| `Cmd/Ctrl+Shift+P` | Command palette: lists the commands used so far; type to search every action (representation, color, view mode, camera, layout, modifiers and their settings, session, ...) and run it |
| `A` | Add data, a plot over time, a 3D view, a ruler or a protractor |
| `R` | Reload everything that changed on disk |
| `M` | Add a modifier |
| `H` | Hide or show the selected rows |
| `X`, `Delete` | Remove the selection |
| `Space` | Play or pause |
| `←` `→` | Previous or next frame (with `Shift`: first or last) |
| `1` `2` `3` | View along the Z, Y or X axis; press again for the opposite side |
| `5` | Switch between perspective and orthographic view |
| `.` | Zoom to the picked particle, cell or triangle, else to the selection |
| `?`, `F1` | Show all shortcuts |
| `Cmd/Ctrl` + `C`, `V` | Copy the selected modifier, paste it on the selected dataset or group |
| `Esc` | Close the last window or menu, then deselect the picked particle |
| `Cmd/Ctrl` + `S` | Save the session |
| `Cmd/Ctrl` + `Z` | Undo |
| `Cmd/Ctrl` + `Shift` + `Z`, `Cmd/Ctrl` + `Y` | Redo |

## Status and limits

- Used day to day on macOS. The Linux and Windows builds pass the tests in CI but have seen little real use, so reports from those systems are especially welcome.
- Pathlines and streaklines follow a particle by its place in the file, so all frames must list the particles in the same order.
- Clipping to a mesh needs a closed surface, and samples it on a 128³ grid.
- Volume rendering samples the cells on a regular grid (256 along the longest side by default), so smaller cells are lost; every new frame of a sequence is sampled again. Translucent surfaces and overlapping volumes do not blend exactly with it, and a click picks the cell on the outer surface.
- There is no HDF5 support yet, and of the VTK XML family `.vtu`, `.vtp`, `.vti`, `.vts`, `.vtr`, `.pvtu`, `.pvtp`, `.pvti`, `.pvts` and `.pvtr` are read (LZ4 and LZMA compression are not understood). Structured grids are kept as their dimensions and drawn as cells (200³ points load in 0.15 s and 290 MB).

- Reading files you did not make: the readers are written in Rust without `unsafe`, check the sizes a file declares against what it holds, and limit what they inflate, but a single honest file can still be larger than your memory. See the [security overview](docs/security-overview.md).

## Development

| Crate | Contents |
| --- | --- |
| [`kf-core`](crates/kf-core) | Geometry types, volume cells, expressions, measurements |
| [`kf-io`](crates/kf-io) | File loaders and sequence detection |
| [`kf-render`](crates/kf-render) | The wgpu renderer and camera |
| [`kf-app`](crates/kf-app) | The application: interface, modifiers, sessions, export |

Inside `kf-app/src`:

| Where | Contents |
| --- | --- |
| `main.rs` | Startup |
| `app.rs`, `app/` | The application's state and frame loop, the 3D view, keyboard, floating windows, sessions and undo |
| `ui.rs`, `ui/` | The side panel, the list, modifier panels, the probe and plot panels, overlays, icons and small widgets |
| `session.rs`, `session/` | The open data apart from the interface: datasets, modifiers, frames, probing, plotting, saving |
| `session/sync/` | Keeping what is drawn in step with the modifiers |
| `probe.rs`, `plot.rs`, `streaks.rs`, `outliers.rs`, `displace.rs`, ... | The calculations behind those, on their own |
| `tests.rs`, `tests/`, `session/tests/` | Tests of the interface and of the session |

The readers have fuzz targets, see [fuzz/README.md](fuzz/README.md).

Many tests need sample data and a GPU, and pass without doing anything if either is missing. Generate the data (about 750 MB) and point `KF_TESTDATA` at it:

```sh
cargo run --release -p kf-io --example gen_testdata -- /tmp/kf-testdata
KF_TESTDATA=/tmp/kf-testdata cargo test --release --workspace
cargo clippy --all-targets
cargo fmt --all
```

With `KF_REQUIRE_GPU=1` a missing GPU is a failure instead; the [CI workflow](.github/workflows/ci.yml) sets it and runs on Linux and Windows.

## Feedback

Bug reports and datasets that break it are welcome as [issues](https://github.com/TheodorH999/Kingfisher/issues).

## License

[MIT](LICENSE). Some colormaps come from others and keep their own terms: see [THIRD_PARTY.md](THIRD_PARTY.md).

Video is encoded as AV1 with [rav1e](https://github.com/xiph/rav1e) (BSD-2-Clause), which is free of royalties, unlike H.264. AV1 files play in VLC, browsers and recent QuickTime; older players, and some editors and presentation programs, need an AV1 extension. Encoding can be slow.
