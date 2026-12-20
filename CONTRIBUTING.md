# Contributing to Moshionly

Thanks for helping. This guide covers how to build, what a good change looks like, and where things live.

## Build and run

```bash
cargo run                 # debug build of the editor
cargo run --release       # optimised build
cargo test --workspace    # all tests
cargo fmt --all           # format before you commit
cargo clippy --workspace --all-targets
```

Before you open a pull request, run every check in one go:

```bash
scripts/check.sh          # format, build with warnings as errors, tests, clippy
scripts/check.sh --app    # on a Mac, also build Moshionly.app and check it
scripts/check.sh --post   # also record the result on GitHub, on the commit
```

GitHub checks each pull request on one of its Macs with the "Mac checks" workflow (format, build, tests, clippy and the Figma plugin's tests), so the script is optional: run it to find problems before you push, and `--post` shows its result on the pull request as "Mac checks (run locally)". The app and its .dmg are built on GitHub only for pushes to main and when the workflow is started by hand (Actions > Mac checks > Run workflow); `scripts/check.sh --app` builds them here. GitHub's Linux checks (`.github/workflows/ci.yml`) are switched off.

macOS needs the Xcode command line tools. Linux needs development packages for fontconfig, freetype, xkbcommon, wayland, GTK 3 and ALSA (sound output); the list is in `.github/workflows/ci.yml`.

The tests of video, sound, WebM and ProRes need [ffmpeg](https://ffmpeg.org) (5.1 or newer); where it is not installed they say they were skipped and pass, so install it to run them (CI does).

## Ground rules

- **Read [docs/architecture.md](docs/architecture.md) first.** It defines how the crates relate and how documents, edits and evaluation work. A change that alters those rules updates that document in the same pull request.
- **Small commits that build.** Every commit should compile and pass tests on its own. Prefer several focused commits over one large one.
- **One way to change a document.** All changes go through `Document::apply` with `Edit` batches. Do not mutate nodes directly from the app or from tools.
- **Keep the engine headless.** Only `moshionly-app` may depend on a windowing or UI library.
- **Test the rule, not the pixels, where you can.** Evaluation and edits are pure functions and cheap to test. Renderer tests compare against reference images in `crates/moshionly-render/tests`.
- **No new required system dependencies.** Optional tools such as `ffmpeg` must be detected at run time and the feature hidden when they are missing.

## Commit messages

Use a short imperative subject with the area as a prefix:

```
core: add fractional index generation
render: draw gradient strokes
app: snap timeline bars to 10 ms
```

## Adding things

| To add | Start in |
|---|---|
| A layer type | `moshionly-core` node definitions, then the scene builder, then `moshionly-render` |
| A field that names another node | `moshionly-core` validation, then every helper that copies nodes (`build::clone_subtree`, `import`), which must remap it |
| A field that is a time on the timeline (like a clip's `start` and `end`) | `moshionly-core`, then everything that moves times: detaching an instance (`build::detach`), the agents' `clone` with `time_offset`, and the warnings about running past the end of the timeline |
| Something an SVG draws that a layer cannot show yet | `moshionly-svg`: the `convert`, `paint`, `shape` and `text` modules turn what `usvg` gives into layers; count what is still left out in `LeftOut`, and add a fixture and a reference picture under `crates/moshionly-svg/tests` |
| Reading another kind of media | usually nothing: `ffmpeg` reads it (`moshionly-export::media`); the app's file filters list the extensions |
| An action or preset | `moshionly-core` animation definitions and its evaluation rule |
| A layer effect (like `glow`) | `moshionly-core`: a value type in `model/effect.rs`, a field on `LayerProps`, its animation, its scene field; then `moshionly-render` `draw/effects.rs` (the filter and how far it reaches), a reference scene, and the Lottie mapping or warning in `moshionly-export` |
| An easing | `moshionly-core` easing module |
| An export format | a new module in `moshionly-export` |
| An agent tool | `moshionly-agent` tools |
| An AI provider | a new file in `moshionly-ai` |
| A change to the look | the theme module in `moshionly-app` |

## Reporting bugs

Include your operating system, the steps, and if possible the `.moshi` file. A frame is a pure function of the file and a time, so a file plus a timestamp is usually enough to reproduce a rendering bug.

## Conduct

Be kind and assume good intent. Critique the work, not the person.
