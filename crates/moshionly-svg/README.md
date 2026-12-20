# moshionly-svg

Turns an SVG file, or SVG code, into Moshionly layers. The editor's
Import image or SVG... command, drag and drop and paste, and the agents'
`import_svg` tool all use it.

```rust
use moshionly_core::import::{self, Destination};
use moshionly_svg::Options;

let svg = std::fs::read("logo.svg")?;
let imported = moshionly_svg::import(&svg, &Options {
    name: "logo.svg".into(),
    folder: Some("assets".into()), // where pictures the SVG points to are
    ..Options::default()
})?;
// One group, named after the file, with everything inside it.
let edits = import::insert(&document, &imported.nodes, &Destination::Into(artboard))?;
document.apply(&edits.edits)?;
if let Some(sentence) = imported.left_out.message() {
    println!("{sentence}"); // "3 filters were left out."
}
```

The SVG is read with [`usvg`](https://crates.io/crates/usvg) (MIT or
Apache-2.0), which resolves styles, `use`, transforms and units, and reads a
compressed `.svgz` as well. Nothing
here touches a document: the result is a list of nodes for
`moshionly_core::import::insert`, so adding it is one undo step.

## What becomes what

| In the SVG | In Moshionly |
|---|---|
| The file | A group named after it, as big as the view box, cutting off what is outside |
| `<g>` | A group layer. A transform that only moves, turns and scales evenly becomes the layer's position, rotation and scale; one that stretches or leans is applied to what is inside |
| `<rect>`, `<circle>`, `<ellipse>`, or a path that draws one | A rectangle (with its corner radius) or an ellipse layer |
| Other shapes and paths | A path layer with curves, normalised to its box |
| Fill, stroke, opacity, fill rule, caps, joins | The same on the layer. Strokes are as wide as they are drawn |
| Linear and radial gradients | Gradients, with their stops and stop opacity |
| Clip paths and masks | Mask groups: the shape first, then what shows through it. A luminance mask becomes the alpha mask that lets the same through |
| `<text>` | A text layer when it is one style on straight lines in a named font; otherwise a group of outlines |
| `<image>` with PNG, JPEG, GIF or WebP | An image layer (the picture is kept inside the file) |
| `visibility="hidden"` | A hidden layer |

Pictures are only brought in when they are inside the SVG (a `data:`
address) or, when the SVG's folder is given, below that folder. A path that
goes up with `..`, an absolute path and a web address are not followed.

## What is left out

`LeftOut` counts what has no equivalent, so that the editor can say it in
one sentence ("3 filters were left out.").

- Filters (blur, shadow, colour matrix and so on): the layers are drawn without.
- Pattern fills: the shape is not filled.
- Pictures that are SVGs, and pictures that are skewed.
- Dashes: the stroke is drawn solid, and counted.
- In a luminance mask, a shape that is darker than a shape it is drawn over
  (a black dot over a white square, which should cut a hole): the mask only
  adds, so the hole is not cut, and it is counted as a mask cut-out. Where
  shapes overlap is judged by their boxes.

Also not carried over, and not counted: a radial gradient's focal point and
its spread (padding is always used).

Files are limited to `MAX_BYTES` (64 MB), drawings to `MAX_LAYERS`
(100,000 layers) and groups inside groups (clip paths and masks count too)
to `MAX_DEPTH` (200 levels, which the import's small thread stack can take);
larger ones are refused with an error. Thousands of shapes are read in about
a second.

## Tests

`tests/import.rs` checks the layers an SVG becomes. `tests/render.rs` draws
the fixtures in `tests/fixtures/` with the renderer and compares them with
the pictures in `tests/reference/` (the same way as `moshionly-render`;
`MOSHIONLY_UPDATE_REFERENCES=1` writes them again, after which every
changed picture must be looked at). The fixtures are drawn for this crate.
