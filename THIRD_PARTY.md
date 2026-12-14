# Third-party material

Kingfisher is under the MIT license (see [LICENSE](LICENSE)). The following material in its source comes from others and keeps its own terms. The libraries it is built with are listed in `Cargo.lock` and have their own licenses.

All of it is in [`crates/kf-render/src/colormap.rs`](crates/kf-render/src/colormap.rs).

## Turbo colormap

Polynomial approximation of the Turbo colormap. Copyright 2019 Google LLC. Licensed under the [Apache License 2.0](licenses/Apache-2.0.txt).

- Colormap design: Anton Mikhailov. Polynomial approximation: Ruofei Du.
- Source: <https://gist.github.com/mikhailov-work/0d177465a8151eb6ede1768d51d476c7>
- Changed here: translated from GLSL to Rust, with the coefficients arranged by power.

## ColorBrewer schemes (RdBu, Spectral, BrBG)

This product includes color specifications and designs developed by Cynthia Brewer (<http://colorbrewer.org/>).

Copyright (c) 2002 Cynthia Brewer, Mark Harrower, and The Pennsylvania State University. Licensed under the [Apache License 2.0](licenses/Apache-2.0.txt).

## Viridis, Plasma, Inferno

Colormaps by Nathaniel Smith, Stéfan van der Walt and (Viridis) Eric Firing, released under [CC0](https://creativecommons.org/publicdomain/zero/1.0/): <https://bids.github.io/colormap/>. The polynomial fits are from <https://www.shadertoy.com/view/WlfXRN>, also CC0.

## Cool-warm

The end and middle colors come from the cool-to-warm diverging colormap by Kenneth Moreland, "Diverging Color Maps for Scientific Visualization", Proceedings of the 5th International Symposium on Visual Computing, 2009: <https://www.kennethmoreland.com/color-maps/>. Only the three colors are taken; between them Kingfisher interpolates linearly in RGB, which is not Moreland's method (he interpolates in the Msh color space), so the result differs slightly.
