# Architecture

This document is the contract between the parts of Moshionly. If code and this document disagree, fix one of them in the same pull request.

## Principles

1. **Design first, then actions.** A layer's properties describe how it looks at rest. Animations are separate objects that say "between these two moments, take this property of that layer to this value". There are no keyframes.
2. **A frame is a pure function.** `frame = evaluate(document, artboard, time)`. Nothing depends on the previous frame, so scrubbing, playback, export and agent screenshots all produce the same pixels.
3. **One way to change a document.** Every change, whether it comes from a mouse drag, undo, a file import or an AI agent, is a batch of three edits: add a node, update a node, remove a node.
4. **One schema.** Node types are defined once in Rust. The file format, the validator, the JSON Schema given to agents and the docs are derived from those definitions.
5. **Local first.** Projects are files on disk. No account, no server. Network access is used only when the user turns on an AI provider or sends a design from Figma.
6. **The engine does not know about the window.** Everything except `moshionly-app` runs headless, which is what makes the command line, the MCP server and tests possible.

## Crates

| Crate | Depends on | Responsibility |
|---|---|---|
| `moshionly-core` | nothing heavy | Document model, edits, undo, file format, schema, easing, and evaluation of a document at a time into a `Scene` |
| `moshionly-render` | core, Skia | Turns a `Scene` into pixels. Fonts, text layout, images, effects; video frames come from a provider it is given |
| `moshionly-export` | core, render | PNG, PNG sequence, GIF, MP4, WebM, ProRes and Lottie, as one export job with progress and cancellation; reading video and sound files with `ffmpeg` |
| `moshionly-agent` | core | The tool surface for AI agents and the MCP server that exposes it. Rendering and export are supplied by the host through traits |
| `moshionly-ai` | none of the above | Chat providers: subscriptions through installed agent CLIs, and API keys |
| `moshionly-app` | all | The desktop editor (egui) and the `moshionly` command |

`plugins/figma` is a Figma plugin written in plain JavaScript. It converts a Figma selection into Moshionly nodes.

## Document

A document is a flat list of nodes. The tree is assembled from `parent`.

```json
{
  "format": "moshionly",
  "version": 4,
  "name": "Launch teaser",
  "nodes": [
    { "id": "ab12", "parent": null,   "index": "a0", "type": "artboard", "name": "Scene 1",
      "x": 0, "y": 0, "width": 1080, "height": 1080, "duration": 4000, "fill": "#FFFFFF" },
    { "id": "cd34", "parent": "ab12", "index": "a0", "type": "rect", "name": "Card",
      "x": 240, "y": 340, "width": 600, "height": 400, "fill": "#0D99FF", "corner_radius": 32 },
    { "id": "ef56", "parent": "ab12", "index": "a0", "type": "fade_in",
      "target": "cd34", "start": 0, "end": 600, "easing": { "type": "smooth", "intensity": 50 } }
  ]
}
```

Rules:

- `id` is a 12 character URL-safe random string, unique in the document.
- Every node belongs to one of two families: **layers** and **animations**. The `type` decides the family. Timeline rows that change no layer (`animation_group` and `audio`) are in the animation family.
- Artboards are the roots (`parent: null`). A layer's parent is an artboard, a `group`, a `mask_group` or a `component`. An animation's parent is an artboard or an `animation_group` in the same artboard, and its `target` is a layer (or the artboard) in that artboard; `animation_group` and `audio` have no target.
- Nodes refer to each other in exactly three ways: `parent`, an animation's `target`, and an instance's `component`, which names a `component` layer in any artboard. A component is never inside another component, and never shows itself (it holds no instance of itself, directly or through other components). Code that copies nodes remaps all three.
- `index` is a fractional index string. Siblings of the same family sort by `index` using plain string comparison. For layers, a larger index is drawn later, so it is in front. For animations the order is only the row order in the timeline.
- Lengths are in pixels. Angles are in degrees, clockwise positive. Times are in milliseconds from the start of the artboard. Opacity is 0 to 100. Colours are `#RRGGBB` or `#RRGGBBAA`.
- A layer's `x`, `y` is the position of its top-left corner in its parent's coordinate space. Rotation and scale happen around the centre of the layer's box.
- Unknown fields are rejected on edit and preserved nowhere. Unknown node types make a file fail to load with a clear message. The `version` number increases when the format changes, with a migration for every step.

### Layers

`artboard`, `group`, `mask_group`, `rect`, `ellipse`, `star`, `path`, `text`, `image`, `component`, `instance`, `video`.

A `mask_group` uses its first child (lowest index) as an alpha mask for the rest. `group` can clip its children to its box.

A `component` is a main component: it has the fields of a `group` and is drawn like one where it is. An `instance` shows it again: what the component draws itself (fill, stroke, corner radius, clip) and its layers, with the animations that target those layers, as the component looks `time_offset` milliseconds earlier, scaled to the instance's box. The component's own placement, effects and animations belong to where it is placed; the instance has its own. Instances hold no layers and have no per-instance changes yet. A `group` and a `component` can turn into each other by an update of `type`, which is how a group becomes a component in place.

A `video` is drawn like an `image` while its clip plays (see [Video and sound](#video-and-sound)).

Shared layer properties: `name`, `x`, `y`, `width`, `height`, `rotation`, `scale`, `opacity`, `hidden`, `locked`, `blend_mode`, `blur`, `shadow`, `glow`, `noise`, `directional_blur`, `source_id`. Shapes add `fill`, `stroke` and, where it applies, `corner_radius`. A paint is a colour string or a linear or radial gradient object. The effects (`blur`, `shadow`, `glow`, `noise`, `directional_blur`) are set on any layer but an artboard; each optional one is a single value rather than an item in a list, so a merge patch or an animation can change one without touching the others. `source_id` records where an imported layer came from (for example `figma:<file key>:<node id>`) so a design can be re-imported without losing its animations.

### Animations

Every animation has `target`, `start`, `end` and, unless it is instantaneous, `easing`. Optional `from` and `to` values mean "whatever the value is at that moment" when omitted.

| Family | Types |
|---|---|
| Property | `move`, `rotate`, `scale`, `opacity`, `resize`, `fill`, `stroke`, `corner_radius`, `blur`, `shadow`, `glow`, `noise`, `directional_blur` |
| Instant | `show`, `hide` |
| Presets | `fade_in`/`fade_out`, `slide_in`/`slide_out`, `grow_in`/`grow_out`, `shrink_in`/`shrink_out`, `spin_in`/`spin_out`, `blur_in`/`blur_out`, `reveal_in`/`reveal_out` |
| Text | `text_in`, `text_out`, `counter` |
| Sound | `audio` (no target) |
| Structure | `animation_group` |

Presets are stored as one node with a few settings and are expanded into property animations during evaluation, so they stay easy to edit.

### Combining animations

For one property of one layer, animations are sorted by `start` and combined by one of two rules.

- **Additive** (`move`, `rotate`): each animation contributes a delta that is added to the resting value. Two moves add up. A missing `from` is a delta of zero.
- **Replacing** (everything else): the value is the resting value until the first animation, and from then on the most recently started animation decides. A missing `from` is the value at the moment the animation starts. A missing `to` is the resting value. If the first animation has a `from`, that value also applies before it starts, which is how "fade in" keeps a layer invisible until its cue.

`scale` values are multipliers of the layer's resting scale. `opacity`, sizes, colours, radii and blur are absolute. The `from` and `to` of `shadow`, `glow`, `noise` and `directional_blur` name only the parts that change; the rest is the value at that moment (for `from`) or at rest (for `to`), and a layer without the effect counts as having an invisible one, so it can fade in.

### Video and sound

A `video` layer and an `audio` item are *clips*: between `start` and `end` on the artboard's timeline they play their file from `trim_start` on, so at time `t` a clip is at `trim_start + (t - start)` in its file, and their sound plays at `volume` (0 to 1). A video is drawn like an image while its clip plays and not at all outside it; at rest it shows the frame at `trim_start`. An `audio` item draws nothing and has no target. `source` is a file path, never a `data:` URI. Core does not read files, so it never checks a clip against its file's length.

Media is read with the `ffmpeg` program (and the `ffprobe` beside it), run as a separate process, exactly as the WebM and ProRes exports use it. No decoding library is linked: one that reads every format people drop in (H.264 and HEVC from phones, ProRes, WebM, MP3, AAC, WAV...) would be large, platform-specific or GPL, and would break the rule that the app links only system libraries. Like those exports, media is an optional feature: without `ffmpeg` the app hides importing media and says how to install it, video layers in a file draw a placeholder with a warning, and exports are written without sound, saying so.

### Easing

```json
{ "type": "smooth", "intensity": 50 }
{ "type": "bezier", "x1": 0.2, "y1": 0, "x2": 0, "y2": 1 }
```

Types: `linear`, `smooth`, `natural`, `slow_down`, `accelerate`, `overshoot`, `elastic`, `bounce`, `bezier`. `intensity` is 0 to 100 and shapes the curve. Every easing maps a progress of 0 to 1 onto a value that starts at 0 and ends at 1.

## Edits and undo

```rust
enum Edit {
    Add { node: Node },
    Update { id: NodeId, patch: Map<String, Value> },   // null removes an optional field
    Remove { id: NodeId },                              // removes descendants and animations that target them
}
```

`Document::apply(&[Edit]) -> Result<Vec<Edit>, EditError>` validates the whole batch, applies it atomically and returns the inverse batch. Moving or reordering a node is an `Update` of `parent` and `index`. `id` and `type` are fixed, except that a `group` and a `component` can switch. The rules that span several nodes (the component rules above) are checked over the whole document at the end of a batch that touches a component or an instance or moves a node, so removing a component that instances still show is refused; `build::remove` detaches those instances first, into groups that look the same, in the same batch. Detaching cannot keep the look exactly in two cases, which `build::detach_losses` names: an instance resized out of proportion, and a negative `time_offset` while the component's animations are under way. `History` keeps undo and redo stacks of inverse batches. Interactive drags apply edits continuously and are merged into one undo step when the gesture ends.

## Evaluation and the scene

`evaluate(&Document, artboard_id, time_ms, &dyn TextMeasurer) -> Scene`

The `Scene` is a plain data tree with every value resolved for that instant: transforms, opacity, clip and mask, paints, shape geometry, text broken into drawable units, images and effects. It has no dependency on a graphics library and can be serialised. The renderer, the Lottie exporter and hit testing all read it.

A video layer becomes `Content::Video` with the moment of its file to show (`media_time_ms`), resolved in core so the renderer stays clock-free. Sound is not part of a scene, which is one frame: `eval::sounds(document, artboard, from, to)` lists every audio item and every audible video (including those inside the components instances show, later by their offsets) that plays in a stretch of the timeline, with where it starts on the timeline and in its file, how long it plays and how loud. The editor's playback and the exporters both mix from it.

An instance is evaluated in place: its component's subtree is evaluated with the animations of the component's artboard at the instance's time minus its `time_offset` (not limited to 0, so an instance whose offset has not passed shows the component before its animations start), scaled to the instance's resting box (a `resize` animation on the instance changes its box like a group's, not the content's scale), and every scene node of it carries the instance's id, so hit testing, bounds and selection treat it as one layer. Nested instances are evaluated the same way, with a depth limit as a guard.

Text needs fonts to be measured, and fonts belong to the renderer. Core therefore asks a `TextMeasurer` for line and glyph-cluster boxes when it needs to split text for per-letter, per-word or per-line animation.

## Rendering

`moshionly-render` draws a `Scene` with Skia on a CPU raster surface into premultiplied RGBA. The same call serves the editor preview (at screen resolution), export (at output resolution) and agent screenshots. A GPU surface is a later optimisation and must not change results.

The renderer decodes no video. A `VideoFrames` provider, carried by the `AssetLoader` (`AssetLoader::with_video`), gives the frame of a file at a moment of it, and the frame is drawn like an image, without mipmaps. The request names the file resolved next to the project and the size the box is drawn at, so a provider can read smaller frames for small boxes. The provider in `moshionly-export::media`, `VideoDecoder`, reads frames through long-lived `ffmpeg` processes, one or two per file and size, streaming forward and starting again a little before a moment they have passed or that is far ahead, and keeps recent frames within a memory budget. The frame shown at a moment is the last one whose timestamp (as written in the file) is at or before it, so the same request gives the same frame in any order and from any thread, as export's parallel rendering needs. Without a provider, or a frame, a placeholder is drawn with a `MissingVideo` warning.

Effect order for a layer, innermost first: content, film grain (`noise`), then the shadow and the glow behind it (the glow over the shadow), the blur, the directional blur, then mask and clip, blend mode, opacity. Grain comes first so that the glow and the shadow, which follow the shape's alpha, stay smooth; the blurs come after them so that they soften everything the layer shows, as a camera would. Text gets its effects as a whole layer, not letter by letter.

How the effects are drawn on the CPU, each about 30 to 60 ms on a whole 1920 by 1080 layer on an Apple M-series machine (`cargo run --release -p moshionly-render --example benchmark -- effects`):

- **Glow**: one blur of the layer's alpha and an alpha curve that grows it by the spread (for a straight edge the blurred alpha tells how far the edge is), painted in the glow's colour and merged behind the layer. Skia's exact dilate costs about 55 ms per pixel of spread on such a layer; this costs one blur whatever the spread, and grows very thin parts a little less.
- **Grain**: an SkSL shader gives each grain cell (`size` in the layer's units) a value, and the painter draws it over the layer's content with `SrcATop`, moving pixels toward white or black and keeping their alpha. The value is a hash of the cell, the layer's id and, when `animated`, the scene's time, in exact integer arithmetic held in floats (squares modulo 4093, no `sin`), so the same frame gets the same grain on every machine and every export gives the same bytes.
- **Directional blur**: the painter turns the canvas so that the direction is across, blurs a layer across only and draws the content turned back into it.

Every offscreen layer is bounded by what the layer draws plus how far its effects reach (`hit.rs` and `draw/effects.rs`), which also gives `bounds_of`.

## Export

Export steps through an artboard at `1000 / fps` millisecond intervals, renders each frame and feeds an encoder. PNG, PNG sequences and GIF are encoded in-process, and MP4 (H.264) with OpenH264 built from source. Formats that need a system encoder (WebM with VP9, ProRes 4444 with alpha) use `ffmpeg` when it is installed; `available_formats()` says which formats can be written right now and why one cannot.

Video exports carry sound. When the artboard has sound in the stretch exported and the settings ask for it (`Settings::sound`, on by default), the job mixes it with `media::SoundDecoder` (48 kHz stereo float samples, each clip read once and kept) and hands the mix to `ffmpeg` as a second input: Opus in WebM, 24-bit PCM in ProRes, and AAC added to the in-process MP4 by copying its video once more. Without `ffmpeg` the file is written without sound and the job says so; GIF, PNG and PNG sequences hold no sound and say so, and Lottie leaves video and sound out, naming each. Video frames in every raster export come from the renderer's frame provider, or a `VideoDecoder` of the job's own.

Every format runs as the same `ExportJob`: `plan()` checks the settings without writing anything, `run()` reports progress and stops when its `CancelToken` is cancelled, and the file is written under a temporary name and renamed into place only when it is complete. The editor's Export dialog, the agents' `export` tool and `moshionly export` all use it.

Lottie export converts the scene model, not pixels. It works on a copy of the document in which every instance is detached (`build::without_instances`), since Lottie has no instances. Layers become Lottie layers, text becomes outlines made with the renderer's own fonts, and animations become keyframes: linear and Bézier-shaped easings exactly, others fitted with a few curve pieces and checked against core's values. Shadows, glows, blurs and directional blurs become Lottie effects; film grain has none and is left out. Anything Lottie cannot show exactly is reported as a warning that names the layer. `crates/moshionly-export/README.md` has the details.

## Agents

`moshionly-agent` defines a small set of tools over a document handle:

| Tool | Purpose |
|---|---|
| `get_overview` | Artboards, sizes, durations, layer and animation counts, fonts in use |
| `query_nodes` | Find nodes by type, name, parent or target and return chosen fields |
| `get_node` | One node in full, with its box on the artboard and the animations that target it |
| `get_schema` | The JSON Schema for a node type, with defaults |
| `apply_edits` | An atomic batch of add, update, remove, move, clone, set-duration, make-component, detach, align and distribute operations |
| `screenshot` | Render an artboard or layer at a time, as a small PNG |
| `evaluate` | The values of chosen properties of chosen layers at chosen times, as numbers |
| `list_fonts` | The font families the renderer can use |
| `import_image` | Copy an image into the project's `assets/` folder and return the source to use |
| `import_media` | Copy a video or sound file into the project's `assets/` folder and return the source, its duration, size and whether it has sound |
| `export` | Render a file to disk |
| `undo_last_agent_change` | Undo the most recent change an agent made, never the person's own |

Agent edits go through the same validator and the same undo history as manual edits. A batch either applies completely or not at all, and errors come back as messages that say what to fix.

The tools are exposed three ways: to the built-in chat, over MCP on a local HTTP port (`http://127.0.0.1:47821/mcp`) while the app is open, and over MCP on stdio through `moshionly mcp` for headless use (which writes changes back to its file only with `--save`). The same local port accepts designs sent by the Figma plugin (`POST /import`); a design is checked and then added to the open document as one undo step: layers that came from the same Figma layers before are replaced and keep their animations, and the rest are added. The server listens on `127.0.0.1` only, and can be turned off in the app.

Screenshots, fonts, exports and reading media files are supplied by the host through the agent crate's `FrameSource`, `FontSource`, `Exporter` and `MediaProbe` traits. In the app they are the renderer, the renderer's font library and `moshionly-export` (its `media::probe` for media); agents' exports go to the project's `exports` folder. Designs sent to `/import` may not hold video or sound, which always refer to files on the computer.

## AI providers

`moshionly-ai` offers two kinds of provider behind one chat interface.

- **Subscription providers** run an agent CLI the user has already installed and signed in to (for example Claude Code). Moshionly starts the CLI in non-interactive mode with the Moshionly MCP server attached and streams its output. Moshionly never reads or stores the CLI's credentials.
- **API providers** call a model API directly with a key the user supplies (Anthropic, or any OpenAI-compatible endpoint including local models). Moshionly runs the tool loop itself. Keys are stored in the operating system keychain.

A provider can be asked for a *thinking level* (`ProviderSettings::effort`: low, medium, high, extra high, max), and only where something can honour it. Claude Code gets `--effort <level>` when its own `--help` lists the flag; the readiness check reads the help once for each installed copy of the CLI and keeps the answer (`Readiness::effort`), and a turn never passes the flag to a CLI that does not list it. The Anthropic API sends the level for the models that take adaptive thinking. `offers_effort` says, for a provider's status and a model, whether the chat may offer the choice; for every other AI the chat says it has none and sends nothing. "Default" sends nothing at all. The models the person starred are kept in the same settings file (`favorite_models`, at most 20; an older file without them loads as before).

## The app

`moshionly-app` is an egui application. Layout: a canvas that fills the window, the layers panel on the left, a right panel with three tabs (Design, Animate and Vibe, the chat), a timeline across the whole width at the bottom, and a tool bar floating over the bottom of the canvas. By default the panels are docked: they tile the window edge to edge, with the timeline under all three columns and a hairline between the parts. The floating layout (View menu) puts them over a full-bleed canvas instead, 12 points from the window's edges and from each other, with rounded corners, and the layers panel and the right panel stop above the timeline; what a floating panel draws is kept inside its rounded corners (`shell::parts::floating_panel`). Settings saved before docked became the default (`Settings::revision` 0) switch to it once. The tool bar holds tools only, in groups (`ToolGroup`): a group with more than one entry has a caret that opens its menu above the bar, so the shapes share one tile, and the image tool and Import video or sound… are in its menu. Those two open a file chooser at once and never become the active tool, so the tile keeps showing the last shape. The person reads "scene" wherever the code says artboard. Design and Animate are the editing mode (`InspectorTab`): the canvas and the timeline behave by the one chosen last, also while Vibe shows. The right panel has one width for all three tabs (`PanelSizes::right`), so its edge never moves when the tab changes, and dragging it on any tab sets it for all. Settings saved when Vibe had a width of its own (`chat`) still load: that number is read once, and the panel takes the larger of the two widths; it is never written again. Whether Vibe was showing is saved as `PanelSizes::chat_open`, a name from when the chat had a panel of its own.

The chat (`chat/`) is drawn by `Chat::show` into the Vibe tab and hands the editor a `ChatOutput`; it asks the editor for the agents' light (`ChatInputs::agents`) and for the "Connect an agent" window (`ChatOutput::connect_agent`). Its parts: `header` (title, the agents light, New chat, a menu), `messages` (the conversation, with copy, try again and a jump-to-latest pill), `composer` (the message box), `picker` and `catalog` (the model button and the sheet it opens; `catalog` turns statuses, model lists and settings into the rows, with no window), `empty` (the welcome, the connect-an-AI screen, the wait; the connect-an-AI list keeps each row on one line when every row fits, otherwise stacks the reason under the name and, in a list too narrow for it, puts the Sign in button below the words, and the Set up AI button is reserved its own space below the list), `controller` (turns and checks in the background) and `settings_view` (the AI settings window, which opens only from a button the person presses: nothing in `Chat::show` opens it, however the check for AIs ends). The message box is sized once a frame by `ComposerLayout` from the text laid out with the same function the text field uses, between two lines and a cap (eight, fewer on a short tab), and scrolls inside itself past the cap with the caret in view. It stays open while the AI works: Enter then holds one message back until the answer ends well, and Stop, Escape or a failed answer leave it waiting. While another tab shows, the window calls `Chat::poll_hidden` with the same inputs as `Chat::show`, so a held message still goes out when the answer ends well. The model sheet is drawn inside the panel in one frame (no popup, so it never covers the canvas) and grows the box upward. The chat's own keys (⌘⇧M model, ⌘L the box, Enter, Escape, ⌘1 to ⌘9 in the sheet) work only while Vibe shows and, where they would type, only while the box or the sheet's search has the keyboard; they follow the keyboard rule above. The sheet takes its keys only while its search field, or nothing, has the keyboard, so a button in the sheet takes Enter itself. While an answer arrives, Escape stops it wherever the keyboard is, unless a field, a menu, a dialog or the command palette has it (`ChatInputs::keyboard_elsewhere` says whether one of the last three does).

The open document lives in one `SessionHandle` from `moshionly-agent`, which holds the `Document` and its `History`. The editor, the built-in chat and the MCP server all work through that one handle, so an agent's edit appears on the canvas at once and the person can undo it. Around it the editor keeps view state: selection, current artboard, playhead, tool, zoom. The editor's rules (what a click selects, how a drag becomes edits, how an action is added) are plain functions tested without a window. A click on the canvas selects the outermost group under the pointer; ⌘-click (Ctrl-click on Linux and Windows) picks the deepest layer, and Shift adds to the selection or takes away from it.
The open document lives in one `SessionHandle` from `moshionly-agent`, which holds the `Document` and its `History`. The editor, the built-in chat and the MCP server all work through that one handle, so an agent's edit appears on the canvas at once and the person can undo it. Around it the editor keeps view state: selection, current artboard, playhead, tool, zoom. The editor's rules (what a click selects, how a drag becomes edits, how an action is added) are plain functions tested without a window. On the canvas, a drag on the empty part of a scene with layers draws a selection box; a scene moves by its name, or by its body once it is selected or while it is empty, and lands on whole pixels. Keys go to one place at a time: `commands::Keyboard` says whether a text or number field or the command palette has the keyboard, and the shortcuts, the arrow keys, Space and the pen's Enter all ask it before they act.

The canvas's right-click menu (`shell/canvas_menu.rs`) is made of commands, as the main menu and the layers panel's menu are: a line is a `CommandId`, so it shows the command's name, icon and shortcut and is greyed out, with the reason from `CommandRegistry::disabled_reason` as its tooltip, when the command is disabled. What a right click landed on is a `MenuTarget` (`Layers`, `Canvas` or `Scene`), and each target has one list of `Entry`s (`LAYERS`, `CANVAS`, `SCENE`): a command that belongs in the menu is one line added to the list it fits, with a `Separator` between groups, and a command that needs a reason when it is disabled gets one in `explain_edit_commands` (a test checks that every line has one). `Named` lists a command under a name that fits the target better (Delete is "Delete scene" on a scene), `OneScene` is one that works on a single scene (Export this scene…) and is greyed out with a reason of its own while several are selected, and `AddAction`, which only the Animate tab shows, opens the same list as the tab's Add action (`inspector::add_menu_items`) in a submenu. `Arrange` opens a submenu with the nine Arrange commands in four groups (`ARRANGE_GROUPS`), and is greyed out, with the reason, when none can run. The menu is drawn by `widgets::menu_at` (a popup at a point, scrolling when taller than the window) and `widgets::submenu` (`submenu_of_width` for the Arrange list, which is `arrange_commands::LIST_WIDTH` wide, as the menu under the Design tab's ⋯ button is: its lines are longer than a menu is wide, and a line wider than its list sticks out while the hairlines and the other lines stop short; the main menu's command column, `COMMAND_WIDTH`, is likewise as wide as its longest line); the shell holds it in `Shell::canvas_menu`, draws it after the panels, and runs the command chosen like one from any other menu. Escape closes it without deselecting because the menu counts as an overlay for the "Escape spent" rule (`Shell::overlay_open`); a press outside it closes it and is not passed on to the canvas until the button is let go (`menu_swallow`), and a press on a panel or the tool bar is stopped by layers laid over everything but the canvas while the menu is open (`cover_all_but_the_canvas`). While it is open the arrow keys are the menu's, not the selection's (`Shell::nudge`). A right click on the empty canvas is about the scene under the pointer: it becomes the current one, and a selection outside it is let go of. Actions selected in the Animate tab are kept until a line of the layers' or a scene's menu is chosen, which lets go of them first; while the menu is open `update_commands` enables the lines for the layers, not for the actions. The menu came with four Edit commands, none with a shortcut yet: Paste here (`PasteHere`, which pastes with the middle of the layers on the point the menu opened at, or on the middle of the view from the palette, into the scene there or, off every scene, the nearest one at its nearest point: `Editor::artboard_near`; Paste and Paste here say "Copy something first." when nothing was copied), Show or hide layer, Lock or unlock layer and Rename layer (which first clears the layers search and opens the groups above the row, so that its field is in sight); the last three are renamed for what they will do (`Hide layer`, `Unlock scene`) by `edit_commands::name_edit_commands`.

Gradients are edited with the same rows in two places: the Fill section of the Design tab and the From and To of a fill action's Values (`shell::inspector::gradient`). The rows are a kind menu, a bar of the stops (a click adds a stop in the colour the gradient has there, a drag moves one between its neighbours, Delete or the − button removes the selected one, and two always stay; a stop selected by a click on the bar or by + or − gives its marker the keyboard, so Delete is for the stop and not the layer), the angle, Rotate 90° and Flip colours, and a row of position and colour for each stop. The rows only report what was done as steps, and the steps of a frame are folded into one new paint and one edit, so a typed position that loses focus on the click that turns the gradient loses neither. The rules (stops, direction, changing kind, the maths of dragging a handle) are plain functions in `editor::gradient`. They work in the layer's box as drawn, in pixels, not in the unit square the file keeps: an angle looks the same in a box of any shape, and Rotate 90° on a line from edge to edge still goes from edge to edge. Layers that share a gradient share one unit-square geometry, so with layers of different shapes the angle is judged on the first selected layer's box, and the Fill section says so. Changing between linear and radial keeps the direction (a line becomes a circle round its middle that reaches its ends, turned the way it ran, and back). While the Fill section is on screen (not behind Vibe) and open, and the selected layers share one gradient, the canvas shows its handles (`Overlays::gradient`): the two ends of a line, or the centre and the ends of the two radii of a radial gradient, the first of which also turns it. The viewport grabs them before the selection box's own handles (`Handle::Gradient`), except where a handle of the box is nearer to the pointer, so a thin or small layer keeps its corners and sides (`hit_gradient`), Shift holds a direction at a multiple of 45°, and a drag is one undo step (`CanvasDrag::Gradient`). Strokes and a scene's background still take a colour only.

Artboards are drawn by evaluating and rendering on worker threads and showing the result as a texture; while playing, the canvas may draw less sharp to keep up and returns to full sharpness when stopped. Exports run on their own thread with a progress bar and Cancel. A design sent from Figma, or pasted from the plugin's Copy button, is added at once as one undo step, with a toast saying what arrived: layers that came from the same Figma layers before are replaced and keep their animations, and the rest are added. Once six sent designs, or 32 MB of them, were added in the last minute, the rest wait (the one that crosses 32 MB is still added whole).

Lining layers up has one set of rules, in core (`build/arrange.rs`), which the editor and the agents share: `build::align`, `build::distribute` and `build::tidy_up` read the document and return edits, and `build::check_arrange` says without working out the edits whether a selection is fit for one (the answer behind a greyed-out line). Layers are lined up by the box seen on the scene (`Document::world_bounds`: the upright box around the layer with its own turn and scale and those of the groups above it), and what changes is each layer's `x` and `y` in its own parent, by the amount that makes it move the right way on the scene, so turned groups and layers in different groups line up as seen. Several layers line up on the box around all of them and one layer inside its parent's own box; layers inside another listed layer move with it; locked layers, and layers inside a locked group, are never moved, count in the box `align` uses and are left out of `distribute` and `tidy_up`; layers of several scenes are refused, and so are scenes. `distribute` keeps the outermost two where they are, the layer that starts first and the layer that ends last (a wide layer that overlaps the others stays, even when its middle is not the last), and spaces the others between them in the order of their middles; when one layer is both, because it holds all the others, they are spaced across it. `tidy_up` finds rows (a layer whose middle is not below the bottom of the row's first layer is in that row), takes each row from left to right, and puts the layers in a grid whose columns are as wide as their widest layer and rows as tall as their tallest, at the top left of the box around the layers, with the average gap rounded to whole pixels. A layer moves in hundredths of a pixel, and one that is in its place has no edit, so a command that changes nothing records no undo step. In the editor the nine commands are the `Arrange` category (`shell/arrange_commands.rs`): the shell settles text that sizes itself to its words first (`Editor::settle_edits`), in the same undo step, so layers line up by the words they show, runs the rule, and enables each command from `check_arrange` with the reason in plain words. Their shortcuts are Figma's: ⌥A, ⌥H, ⌥D, ⌥W, ⌥V and ⌥S align, ⌃⌥H and ⌃⌥V distribute, ⌃⌥T tidies up (Ctrl+Alt for the last three off a Mac). They never run while a field is typed into, as the Edit commands do. `CommandRegistry::hint` gives an enabled command a tooltip, which the Animate tab uses to say that these commands change the layers at rest and add no action. The agents' `align` and `distribute` operations (`tools/apply/arrange.rs`) call the same functions; they cannot measure text, so text that sizes itself to its words gets a warning instead of being settled first.

Masks are made with core's `build::group(.., GroupKind::Mask)`, which makes the backmost of the layers the first child of a `mask_group`, in the place of the frontmost, without moving any of them on the scene. In the editor Use as mask (⌃⌘M, Ctrl+Alt+M off a Mac) and Remove mask are Edit commands (`shell/edit_commands.rs`). `mask_layers` picks the layers: the selected layers that are not inside another selected one, or, when just one layer is selected, that layer and the layers in front of it in its parent, as in Figma; none when a scene is selected. The group is made as Group makes one (text that hugs its words is settled first, in the same undo step), then selected and opened in the layers panel. `mask_plan` decides whether Use as mask runs and, if not, what the greyed-out line says: it needs two or more layers to go in, and none of them may already be the mask of a group, since the new group would take that group's mask and, with all its layers, leave nothing to show; one layer that nothing is in front of has a reason of its own. Remove mask takes apart the selected mask groups and the mask groups of selected mask layers (`mask_groups`) with the code Ungroup uses, so the animations that target the group go with it and the layers keep theirs. A layer is the mask when it is the first layer of a mask group (`editor::tree::is_mask`), and the layers panel draws `icons::MASK_HAPPY` on its row in place of its shape's icon. The agents' guide gives the recipe for a reveal: a `move` on the mask layer.

Components work like the rest of the editor, through core's build helpers. Create component (⌥⌘K) turns the selection into a main component; Insert instance, or a row of the Components tab beside Layers (click, or drag it onto the canvas), places an instance, which is drawn by core and selected, moved and resized as one layer. Editing the main redraws every artboard that shows it, and resizing it resizes the instances that were its size in the same undo step (`build::instances_follow_mains`, which the agents' `update` uses too). Detach instance (⌥⌘B) turns an instance into a plain group, and deleting a main detaches its instances first and says how many. Instances play the actions of the layers inside the main but not those on the main itself, which would pull every copy onto the main; the Animate tab of a main says so.

Video and sound come in through Import video or sound… (⌥⌘I) or by dropping files on the canvas, only when ffmpeg is found: each file is copied into `assets/` (the agents' `import_media`), probed, and added as a `video` layer or an `audio` item starting at the playhead, growing the artboard if needed, in one undo step. The canvas gets frames from the export crate's ffmpeg frame provider, installed on the editor's asset loader. While playing, the artboard's sound is mixed in the background (the export crate's `SoundDecoder`) and played through the speakers (`cpal`, behind a small `AudioOut` trait with a silent stand-in for tests); while sound is heard, the playhead follows the sound so picture and sound stay together. Clips show as bars on the timeline: dragging moves a clip, its left edge trims the file's start and its right edge moves its end.

The Design tab's Effects section lists a layer's shadow, blur, glow, noise and directional blur as blocks, each with its settings and a remove button, and a + menu offers the effects the selection does not have yet. Edits go to each selected layer's own value (`editor::effects`), so several layers keep their own colours and sizes; artboards get no effects. The Animate tab's Add action menu offers Glow, Noise and Directional blur actions beside Shadow.

The window opens on Home (`home/`) unless it is given a project (`Shell::start`). Home is a page of its own, drawn by `home::home_page` in place of the editor when `Shell::show` finds it showing; the project stays open behind it, the editor's shortcuts are not read while it shows (only New, Open and Escape, which goes back, are Home's), and the window's title is the app's name. It lists, newest first, every `.moshi` file in the Projects folder and the recent files that still exist (`home::list_projects`, which reads the folder and each file's details once, and tells one file from another by what it already knows of it, so a long list costs no more than its length). Each card's picture is the first scene at the middle of its length, rendered by `home::Thumbnails` on a thread of its own, one at a time, only for cards on screen (a queued picture whose card has left the screen when its turn comes is skipped), without video, and kept as PNG files in the app's cache folder under a name made from the file's path and its last-changed time, so a saved project is drawn again and the pictures of projects no longer listed are removed. At most 64 pictures stay in memory as textures; the ones shown least recently are let go and come back from the cache. The same thread reads the project's own name, which the card shows as the editor does (the file's name until it is read). A card without a picture says "No preview" and why, in plain words. Where the Projects folder and the cache are, the file manager, the Trash and the clock come from a `home::Desktop` the app gives the shell (`Shell::set_desktop`, as `set_dialogs` gives the file dialogs); tests give folders of their own.

A new project gets its file at once: New (`FileAction::New`) saves a one-scene document as the first free of "Untitled", "Untitled 2"… in the Projects folder (made when first needed) and opens it, so it is on Home and Save asks nothing. The shell remembers its revision and what the file held (`home::Written`: its length, its last change and a hash of its bytes); if the project is left (another opened, a new one made, the app closed) still at that revision and the file still holds exactly that, the file is removed again; a file that anything else wrote to is kept. Saving the project as another file removes the empty one the same way. When the file cannot be made, or without a Projects folder (`Shell::untitled`, the command line and tests), the project is new and unsaved as before, with a message saying why.

A project's name is its document's `name`, or its file's when that is empty, and Home shows the same name (`home::display_name`). Renaming (double-clicking the name in the top bar, File › Rename…, or a card's Rename) renames the file in its folder and writes the new name into it, from the file on disk, so changes not saved stay in the window and stay unsaved; the recent list and the title follow. A project without a file only takes the name, offered when it is first saved. Duplicate saves a copy beside the file under the next free name; for the open project the copy is what is in the window, unsaved changes included, and the file is left as it is. A field for a name (the top bar's, a card's, a scene's) belongs to the project or scene it was opened on, so `Shell::close_name_fields` closes them whenever the document is replaced and when Home's list is made again. Move to Trash asks the system's Trash on a thread of its own and reports with a message when it is done (`Shell::finish_trashing`); the Windows Recycle Bin is given the path as data, never as part of its script, and only from a fixed drive. Files a project uses live in the shared `assets` folder beside it and are named relative to that folder, so renaming and duplicating move none of them and Move to Trash leaves them for the other projects there. A scene is renamed by double-clicking its name on the canvas: the viewport draws a field in its place (`Viewport::rename`) and the shell applies the name as one undo step.

The `moshionly` binary is the editor and the command line: `moshionly [file]` opens the window, `moshionly export` and `moshionly mcp` work without one.

All colours, spacing and type sizes come from one theme module so the look can be changed in one place.

## Packaging

`scripts/release-mac.sh` turns a release build into `Moshionly.app` and `Moshionly-<version>.dmg` in `dist/`. The bundle is assembled outside cargo: the script builds the `moshionly` binary for Apple silicon and macOS 11 or later, checks that it links only system libraries, draws `AppIcon.icns` with the app crate's `app_icon` example (the same mark as the window icon, on Apple's icon grid) and fills in `packaging/macos/Info.plist`. It then signs the app with the hardened runtime and no entitlements, has Apple notarize it, staples the ticket, and does the same for the `.dmg` that holds it. The signing identity and the `notarytool` profile come from the keychain and the environment (`MOSHIONLY_SIGN_IDENTITY`, `MOSHIONLY_NOTARY_PROFILE`), never from the repository. `--ad-hoc` makes the same bundle without an Apple account; `scripts/check.sh --app` builds it that way on a Mac, and so does the "Mac checks" workflow when it is started by hand.
