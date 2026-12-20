# moshionly-agent

The tools that let an AI agent work in a Moshionly file as safely and capably as a person, and the Model Context Protocol (MCP) server that offers them to agents outside the app. The built-in chat, external agents such as Claude Code, and headless scripts all go through this crate.

It depends on `moshionly-core` and `moshionly-svg` (which reads SVG files for `import_svg`). Rendering, export, the list of fonts and reading media files belong to the app, which hands them in through traits (`FrameSource`, `Exporter`, `FontSource`, `MediaProbe`); without them the tools that need them say so, and everything else works.

## The tools

| Tool | What it does |
|---|---|
| `get_overview` | File name, artboards with size and duration, layer and animation counts, fonts in use (each marked unavailable when the machine lacks it), what the host can do |
| `query_nodes` | Find nodes by family, type, name, parent, artboard, target, component, time range (animations, sound and video clips) or ids; choose the fields; nest children; capped results that say how to narrow |
| `get_node` | One node in full, with its box in artboard coordinates, the animations on it, and its links to components: the component an instance shows, a component's instances, the component a layer is part of |
| `get_schema` | The node types, or the fields, defaults, value types and a ready-made operation for one type |
| `apply_edits` | An all-or-nothing batch of `add`, `update`, `remove`, `move`, `clone`, `set_duration`, `make_component`, `detach`, `align` and `distribute`, with temporary ids, as one undo step |
| `screenshot` | An artboard or a layer at rest or at chosen moments, as PNG images |
| `evaluate` | Property values of layers at chosen times, to check motion as numbers |
| `list_fonts` | The font families the host can draw, and those the file uses |
| `import_image` | Copies an image into the project's `assets` folder and returns the `source` to use |
| `import_svg` | Draws an SVG (a file, a `data:` URI or the code) as one group of layers inside a scene, as one undo step, and returns the group, the layers it made and what was left out (filters, pattern fills, dashes drawn solid); the reading is done by `moshionly-svg` |
| `import_media` | Copies a video or sound file into the project's `assets` folder and returns the `source`, its duration, picture size and whether it has sound, with a `video` layer or an `audio` item ready to add; needs the host's `MediaProbe` (the app reads media with `ffmpeg`) |
| `export` | Writes an artboard to a file in the project's `exports` folder through the host's exporter; `sound` puts the artboard's sound in mp4, webm and prores, and other formats say they hold none; the result's `warnings` say what was left out, such as sound that could not be read |
| `undo_last_agent_change` | Undoes the last agent change, never the person's own work |

Frames work through `apply_edits` like groups: `add` with `{"type":"frame","parent":…,"width":…,"height":…}` draws a box with its own `fill`, `stroke`, `corner_radius` and `clip` (on unless set to false) inside a scene or another frame, to any depth, and `move` puts layers into it. A group is only a way to move layers together and has no fill. `clone`, `remove`, `make_component` and the other operations treat both alike, and a scene cannot go inside a frame, which the refusal says. The person calls an artboard a scene.

Components work through `apply_edits` like everything else: `make_component` turns a group into a component in place or wraps layers in a new one, `add` with `{"type":"instance","component":…}` places a copy (the component may be a `temp_id` from the same call, and the copy takes the component's size and look unless they are given), `detach` turns an instance into a group (a frame, when the component has a fill, stroke, round corners or clipping) that looks the same, and `remove` on a component detaches its instances first and says so. Both warn when a group cannot look quite the same: an instance resized out of proportion keeps stroke widths and font sizes in its group, and one with a negative `time_offset` that starts while its component's animations are under way has them squeezed after 0 ms. `clone` with a `time_offset` also delays copied instances, which staggers copies of one animated component. A copy can have its own text and colours without being detached: `update` it with `{"overrides":{<id of a layer inside the component>:{"content":"Sell"}}}` (text and its font, fill, stroke, opacity, hidden and an image's `source`); the component and the other copies keep theirs, the component's animations still play on the overridden values, and `{"overrides":null}` takes them all off. Overrides that name a layer that is not inside the component are dropped with a warning, `remove` of a layer says which copies lose an override on it, and `detach` builds the overrides into the group.

Lining layers up works through `apply_edits` as well, with the rules the editor's Arrange commands use (`moshionly_core::build::align` and `distribute`). `align` takes `ids` (or `id`) and `to`: `left`, `horizontal_center`, `right`, `top`, `vertical_center` or `bottom`. Several layers line up on the box around all of them, one layer inside its parent, a group or the artboard. `distribute` takes three or more `ids` and an `axis`, `horizontal` or `vertical`, and makes the gaps equal while the outermost two stay put. Both go by the box seen on the artboard, so turned layers line up by their corners, and layers in different groups each move in their own group's space. Locked layers are never moved: they count in the box `align` uses and are left out by `distribute`. Text that sizes itself to its words is lined up by its stored box, which the result warns about, because a tool cannot measure the words as the editor does. Tidy up, the editor's third command, is not an operation yet.

Video and sound work through `apply_edits` too: a `video` is a layer like an `image`, and an `audio` item goes on the timeline of its `parent` (it has no target). Both have `start`, `end`, `trim_start` and `volume`; `clone` with a `time_offset` moves copied clips later like animations, and the warnings about running past the end of the timeline count clips.

Every edit goes through `Document::apply` and the undo history, labelled with who made it (`Origin::User`, `Agent` or `Import`). Errors come back as results a model can act on: the operation, the field, and what to do instead. `guide::GUIDE` is the advice the model gets about working in a file (look first, units, how animations combine, how to move one point of a path, durations and easing, checking with screenshots, keeping the person's work).

## Using it from the app

```rust
use std::sync::Arc;
use moshionly_agent::import::ImportSink;
use moshionly_agent::mcp::{McpServer, http::{HttpConfig, HttpServer}};
use moshionly_agent::{Host, SessionHandle, ToolBridge, Tools};

// The open document, shared by the window, the chat and the server.
let session = SessionHandle::open("Launch.moshi")?;
let _repaint = session.subscribe(|change| { /* ask the window to repaint */ });

// What the app can do for the tools.
let host = Host::new()
    .with_frames(Arc::new(my_renderer))
    .with_exporter(Arc::new(my_exporter))
    .with_fonts(Arc::new(my_fonts));
let tools = Tools::new(session.clone(), host);

// Agents outside the app: MCP at http://127.0.0.1:47821/mcp, and designs
// from the Figma plugin at /import, which the app adds as one undo step.
let (imports, inbox) = ImportSink::new();
let server = HttpServer::start_with_imports(McpServer::new(tools.clone()), HttpConfig::default(), imports)?;

// The built-in chat: the same tools as plain data, and its system prompt.
let bridge = ToolBridge::new(tools);
let prompt = bridge.system_prompt(None);

// Each frame: add what arrived. Layers that came over before are replaced
// and keep their animations; the rest are added.
if let Ok(pending) = inbox.try_recv() {
    pending.apply(&session, &ImportTarget::ReplaceMatching)?;
}
```

For `moshionly mcp`, serve the same tools on standard input and output with `moshionly_agent::mcp::stdio::serve(&McpServer::new(tools))`.

## MCP

The server speaks both eras of the protocol: the stateless `2026-07-28` revision, where each request carries its version in `params._meta` and `server/discover` describes the server, and the `2025-03-26` to `2025-11-25` revisions, which open with `initialize` and get a session id over HTTP. It offers tools only, with read-only and destructive hints, and gives the agent guide as its instructions. Responses are plain JSON; the server never needs to stream.

Connect Claude Code to a running app or the example below:

```text
claude mcp add --transport http moshionly http://127.0.0.1:47821/mcp
```

### Safety

- The HTTP server listens on `127.0.0.1` only.
- `/mcp` refuses any request with an `Origin` other than its own address, and any `Host` other than this machine, so a web page cannot drive it. Agent tools send no `Origin`.
- `/import` and `/health` also answer the Figma plugin panel, whose origin is `null`, including the private-network preflight Chromium sends. Since any sandboxed page looks the same, an import is size-capped, checked through core, must carry images as `data:` URIs and may not hold video or sound (which always refer to files), and is handed to the app as a `PendingImport`; at most four wait for the app at once. The Moshionly app adds it without asking, as one undo step the person can take back, and stops adding more once six designs, or 32 MB of them, came in within the last minute (the one that crosses 32 MB is still added whole): that slows down a page posting designs in a loop, and turning off "Let agents on this computer connect" in the app stops it.
- Tools write files only into the project's `assets` and `exports` folders, never over an existing file (a host can allow other export paths with `ToolsConfig::export_anywhere`).

## The Figma import envelope

```json
{ "format": "moshionly-import", "version": 1,
  "source": { "app": "figma", "file_name": "Launch", "file_key": "abc" },
  "nodes": [ "...layers in Moshionly's node JSON..." ],
  "notes": [ { "source_id": "figma:abc:1:2", "layer_name": "Blob", "message": "..." } ] }
```

`POST http://localhost:47821/import` answers `202` with `{ "ok": true, "status": "pending", "layers": 2, "notes": 0 }`, or an error with `{ "ok": false, "error": "..." }`: `400` for a design that cannot be used, `413` for one that is too large, and `429` while four designs are already waiting for the app to take them. An optional `"mode"` of `"new_artboards"` or `"replace_matching"` is still read into `PendingImport::mode`; the Moshionly app ignores it and always replaces what came over before.

## Trying it

```text
cargo run -p moshionly-agent --example serve -- [file.moshi] [--port N] [--save]
```

serves a file (or a small demo) over HTTP MCP, prints the URL and every change, and with `--save` writes changes back to the file. It has no renderer, so screenshots and exports are not available there.

## Tests

`cargo test -p moshionly-agent` runs everything that needs no network, display or installed program: every tool against small documents including failures and atomicity, the protocol in both eras, the HTTP and stdio transports with an in-process client on a free port, and the import endpoint.

`tests/live_claude.rs` is a check with the real `claude` CLI: it serves a small document, asks Claude Code in one short turn to fade in a named layer, and checks the change is one undo step that restores the file. It is ignored by default because it spends the account's usage:

```text
cargo test -p moshionly-agent --test live_claude -- --ignored --nocapture
```
