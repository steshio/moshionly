# Moshionly

**Open-source motion design for the desktop.** Animate with simple actions instead of keyframes, bring your designs in from Figma, export video, GIF and Lottie, and let the AI you already pay for work in the same file as you.

Moshionly is a native app written in Rust. It runs on macOS first, with Linux and Windows to follow. Your projects are files on your own disk.

> **Status: early, and usable end to end.** You can design and animate in the editor, play it back, export video, GIF, PNG and Lottie, chat with the AI you choose, let outside agents work in the open file, and bring designs in from Figma. It is young software: expect rough edges, and keep copies of work that matters (autosave keeps a recovery copy of unsaved work, but only Save writes your project's file). See [the roadmap](#roadmap) for what works today and what is next.

![The Moshionly editor](docs/images/editor-light.png)

## Why another motion tool

Most animation software asks you to think in keyframes and curves. That is powerful, and it is also why a ten-second product animation can take an afternoon.

Moshionly works the other way round:

1. **Design the scene** the way it should look at rest.
2. **Add actions** to layers: fade in, slide, scale, move, change colour. Each action has a start, an end and an easing.
3. **Play.** The design is the resting state and the actions play on top of it.

There is nothing to keyframe and nothing breaks when you change the design later. Because every animation is a small, readable object, an AI agent can read your file, add or adjust animations, look at a rendered frame, and hand the result back fully editable.

## What it is built to do

- **Canvas and layers**: scenes, frames, rectangles, ellipses, stars, pen paths, text, images, video, groups and masks, with align, distribute and tidy up, and rulers and guides to line things up. A path's points can be edited after it is drawn: double-click it or press Enter, then select, drag, nudge, add and delete points, make them smooth or sharp, and close or open the path, with the rest of the canvas faded until you press Enter or Escape. Convert to path turns a rectangle, ellipse, star or text into such a path, looking just the same, with its fill, stroke, effects and actions.
- **Video and sound**: drop in video clips and sound files, place and trim them on the timeline, hear them in sync while playing, and get the sound in MP4, WebM and ProRes exports (needs [ffmpeg](https://ffmpeg.org)).
- **Components**: make a reusable piece once, place copies of it anywhere, and edit the main one to change every copy, animations included. Each copy can play the motion a little later, for staggered effects. Copies play the actions of the layers inside the main, not actions on the main itself, because each copy keeps its own place. A copy can also differ from its main in a few ways, called overrides: double-click a selected copy to go into it, click a layer inside, and change its text, font, fill, stroke, opacity or visibility, or an image's picture, in the Design panel. Only that copy changes; a small grey dot beside each changed property says so, and clicking it (or "Reset changes", or "Reset all changes" on the copy) makes the property follow the main again. A selected copy lists the layers it changes, so even a layer it hides can be picked and reset. Everything else in the main still reaches every copy, and the main's animations still play in a copy, starting from the changed values. Escape comes back out. A copy's position, size and effects, adding or deleting its layers, and changing a copy's actions belong to the main: Go to main takes you to the same layer there.
- **Styling**: solid and gradient fills, strokes with arrowheads on their ends, corner radius, shadow, blur, blend modes.
- **Effects**: glow, film grain and directional (motion-style) blur on any layer, each with an action to animate it. Video, GIF and PNG exports draw them all; Lottie keeps the glow and the blur. Film grain changes every pixel, which GIF can't pack small, so a GIF with grain is large: MP4 or WebM stay much smaller, and the Export window says so.
- **Actions**: move, scale, rotate, opacity, resize, colour, effects and more, plus ready-made presets (fade, slide, grow, shrink, spin, blur, reveal) and text animations by letter, word or line.
- **Loops**: make any action play a number of times, forever, or back and forth, with a pause between if you like. A spinner, a pulse or a floating icon is one action, not ten copies. The timeline shows each play as a faint copy of the bar, and Lottie, video and GIF exports include the repeats.
- **Easing with one slider**: smooth, natural, slow down, accelerate, overshoot, elastic, bounce, or your own curve.
- **Timeline** where each row is an action you can drag and stretch.
- **Export** to MP4, GIF, PNG sequence, transparent video and Lottie, with sound in the video formats.
- **Figma import** through a plugin that keeps layers editable and lets you re-import a changed design without losing its animations.
- **SVG import**: open an SVG file, drop one on the canvas or paste SVG code, and it becomes editable layers: groups, shapes, paths, text, gradients, clip paths and masks. What cannot come along (filters, pattern fills) is told in one message.
- **AI chat with the provider you choose**: use a subscription you already have through its command-line agent (Claude Code and others), or an API key for Anthropic, OpenAI or any OpenAI-compatible endpoint, including local models.
- **Agent-ready**: a built-in MCP server gives any agent the same tools the built-in chat uses: read the file, apply edits atomically, take a screenshot, export.

## Install on a Mac

1. Get `Moshionly-<version>.dmg` from the [releases page](https://github.com/steshio/moshionly/releases), or from whoever shared it with you.
2. Open it, and drag Moshionly onto the Applications folder next to it.
3. Open Moshionly from Applications, Launchpad or Spotlight. The first time, macOS checks that you want to open an app from the internet: choose Open.

Signed releases are not published yet. Until they are, a `.dmg` someone shares with you is not signed by Apple, and macOS refuses to open it at first: see [Without an Apple account](#without-an-apple-account) for how to open it anyway.

Moshionly runs on Macs with Apple silicon (M1 and later). It is built for macOS 11 or later and tested on the latest macOS. Intel Macs are not supported (macOS 27 itself runs only on Apple silicon).

Double-clicking a `.moshi` file does not open it in Moshionly yet: open projects from Home, or from File, Open… in the Actions panel (⌘P).

The `moshionly` command line comes inside the app, for agents and scripts:

```bash
# Serve a project to an agent over MCP, for example with Claude Code
claude mcp add moshionly -- /Applications/Moshionly.app/Contents/MacOS/moshionly mcp --save /path/to/project.moshi

# Export without opening the window
/Applications/Moshionly.app/Contents/MacOS/moshionly export project.moshi --out project.mp4
```

The Connect an agent window in the app shows the same command, with the full path.

## Getting started

To build and run Moshionly from the source code, you need [Rust](https://rustup.rs) (stable). On macOS you also need the Xcode command line tools (`xcode-select --install`).

```bash
git clone https://github.com/steshio/moshionly.git
cd moshionly
cargo run --release
```

The first build downloads and compiles dependencies and takes a few minutes. Later builds are fast. This opens Moshionly on Home, the page with your projects. To open the demo project instead:

```bash
cargo run --release -- crates/moshionly-core/examples/demo.moshi
```

On Home:

- **Your projects** are cards with a picture of each project's first scene, its name (the one the editor shows) and when it was last edited, newest first. They are every project in the Projects folder, which is `Moshionly` in your Documents folder, and the projects you opened lately from anywhere else (with their folder's name on the card). Type in the search field to find one by name; the arrow keys move between cards and Enter opens one.
- **New project** (⌘N, Ctrl+N on Linux and Windows) makes the project's file in the Projects folder straight away, named "Untitled", "Untitled 2" and so on, so ⌘S saves without asking where; Save as moves it anywhere (and clears away the empty "Untitled" it started from). A new project you leave without changing anything is removed again, but only while its file is still exactly what New wrote: a file anything else saved to is never removed. **Open…** (⌘O) opens a project file from anywhere.
- **A card's menu** (the ⋯ button, or a right click): Open, Rename, Duplicate (a copy of what is in the window when the project is open, unsaved changes included; the file itself is left as it is), Show in Finder, Remove from this list (for projects outside the Projects folder; the file stays), and Move to Trash, which asks first and can be undone from the Trash. On Windows a project is only moved to the Recycle Bin from a drive that has one, and otherwise nothing is deleted. The ⋯ button is reached with Tab. A project's pictures, videos and sound live in the `assets` folder next to it, which every project in that folder shares: renaming and duplicating move none of them, and moving a project to the Trash leaves them for the other projects.
- **Back to the editor**: going Home keeps your project open. "Back to …" at the top, or Escape, returns to it, unsaved changes and all; opening another project asks about unsaved changes first.

In the editor:

- **Home**: the Moshionly mark at the top left (also File, All projects) shows all your projects.
- **Autosave and recovery**: a moment after your last change (and at least every half minute while you keep working) Moshionly keeps a recovery copy of the open project in its own folder (`recovery` in `Library/Application Support/org.moshionly.app` on a Mac). Your project's file is only ever written by Save (⌘S), which also removes the copy, so the dot beside the project's name and "(edited)" in the window's title still mean "not saved to its file yet". It never writes in the middle of a drag, never holds the window up, and covers what you do by hand, what agents do over MCP and what comes in from Figma. If Moshionly closes unexpectedly, the next launch asks, for each project, "Recover the unsaved changes to …?": **Recover** opens the project with the changes in it, still unsaved, and **Discard** throws them away. The close button and Escape put the question off without losing anything (File, Recover unsaved changes… asks again, and so does the next launch); a click beside it does nothing. A copy is not offered when the project's file was saved after it. If two crashes left work on one project, both are asked about. It also keeps going while the window is minimized. Turn autosave off in the Actions panel (under File, or type "autosave" there) switches it off; the settings window will also set how often (not built yet). The `moshionly mcp --save` command is a choice you make for an agent and writes the file itself, as before.
- **Rename** the project by double-clicking its name at the top left, which is plain text (or Rename… under File in the Actions panel). The file is renamed in its folder, and changes you have not saved stay unsaved. Rename a scene by double-clicking its name above it on the canvas; Enter or a click elsewhere keeps the name, Escape keeps the old one, and ⌘Z undoes it.
- **Layout**: the layers panel sits along the left edge and the right panel (Design, Animate and Vibe) along the right edge, with the timeline across the whole width below them. Drag a panel's edge to make it wider or narrower; the right panel is as wide on one tab as on the others. View, Layout: floating panels floats them over the canvas instead, with rounded corners.
- **Actions** (⌘P, Ctrl+P on Linux and Windows; ⌘K works too) opens a panel just above the tool bar with every command of the app and the projects you opened lately, and so does the Actions tile at the right end of the bar. The search field is ready for typing: type part of a name ("tidy", "dark", a project's file name), move through what matches with the arrow keys, best match first, and press Enter to run the one that is lit. With nothing typed it is a menu: File, Edit, Arrange, View, Playback, Tools and Help on the left, and on the right the commands of the one the pointer is on, with their icons and shortcuts. A check mark shows what is on (the theme, the layout, the rulers, the guides, loop playback), a command that cannot run is greyed out and says why when you rest the pointer on it, and the recent projects are under File. It scrolls when the window is short. Escape, a click outside it, or choosing a line closes it. The project's name at the top left has no menu of its own now.
- **Tools** are in the bar at the bottom of the canvas: Select (V), Scene (S), the shapes, Pen (P) and Text (T). The small arrow beside the scene opens a menu with Scene (S) and Frame (F), and the tile shows the one you used last. The small arrow beside the shape opens a menu with Rectangle (R), Ellipse (O), Line (L), Arrow (⇧L) and Star (no key), and below them Image (⇧⌘K) and Import video or sound…. Drag to draw a line or an arrow; Shift holds it to steps of 45°. A selected line has a handle on each end instead of a box, and the Design tab shows its length and angle and what is drawn at its start and end (arrowheads, a dot, a diamond). The bar shows the shape you used last. The tile at the right end of the bar, after a hairline, is Actions (⌘P). Ask AI is in the Vibe tab and in the Actions panel, under Tools.
- **Keyboard shortcuts** follow Figma's. Help, Keyboard shortcuts (⌃⇧?, Ctrl+Shift+? on Linux and Windows) opens a list of every command by category with its key; type in its search field to narrow it by name, category or key. A few keys are not Figma's on purpose, and the list marks them and says why: S picks the Scene tool (Figma's S is Slice), M switches between Design and Animate, and loop playback is ⌥L (Alt+L) because L is the Line tool. The rest of the keys that are new: ⇧⌘H shows or hides the selected layers, ⇧⌘L locks or unlocks them, ⌘R renames the selected layer in the layers panel, ⌥⌘G puts the selection in a frame, ⇧0 zooms to 100% (⌘0 still does), and `⌘\` hides the panels, the timeline and the tool bar together so the canvas has the window (press it again to bring them back; Rename layer and the Actions panel bring them back too, and nothing about it is saved). The number keys set the opacity of the selected layers: 1 to 9 are 10% to 90%, 0 is 100%, and two keys pressed quickly make 15%, 25% and so on, each one undo step. While you type in a field, only the ⌘ keys of the File, View, Playback and Tools menus work (Save, Actions, Show or hide interface and the like); the Edit and Arrange keys, ⌘Z and ⇧⌘H among them, are left to the text.
- **Design** in the Design tab: draw shapes and text, style them in the inspector, arrange layers.
- **Rulers and guides**: Shift+R (View, Show rulers) shows rulers along the top and left of the canvas. They count in pixels from the top-left corner of the scene you are working on and mark where the selection is. Drag out of a ruler to pull a guide into the scene under the pointer; its distance from the scene's edges shows while you drag. Drag a guide to move it, or let go of it on a ruler to remove it; clicking a guide and pressing Delete removes it too. Layers snap to guides as they move, resize and are drawn (hold ⌘, Ctrl on Linux and Windows, to skip snapping; Ctrl still does it on a Mac for now, and ⌘ is the key that does it on the timeline too). Guides belong to their scene, move with it and are saved in the project file, but they never show in exports or in the pictures an agent sees. View, Show guides (⌘;, Ctrl+; on Linux and Windows), Lock guides and Clear guides hide, freeze and remove them. Shift+R hides only the rulers: the guides stay drawn, can still be grabbed and still catch layers until Show guides hides them. When the panels float, the rulers sit in the gap between them.
- **Frames** are boxes inside a scene that have a fill, a stroke, rounded corners and a size of their own, hold other layers and cut off what sticks out of them (turn **Clip content** off in the Design tab to let it show), and nest to any depth: a frame can hold frames. Press F and drag to draw one (light grey like a shape, so it shows on a white scene): it goes into the scene under the pointer, inside the frame that is deepest at that spot. On the empty canvas, where there is no scene, it draws nothing and a note says frames go inside a scene. Rectangles, ellipses, stars, text, lines and arrows drawn over a frame go into it the same way, and Paste here puts the copied layers in the deepest frame under the pointer (Pen and images still go straight into the scene). The Scene tool always draws a scene on the canvas, and scenes never go inside anything. Frame selection (⌥⌘G, or Edit in the Actions panel and both right-click menus) wraps the selected layers in a frame in one undo step (a frame with no fill that does not clip, so nothing looks different; switch Clip content on when you want it to), and Frame to group turns a frame back into a group, which has no fill of its own. Ungroup takes a frame apart like a group. A group never has a background, a stroke or round corners of its own. Copying a scene and pasting it with a layer selected, or with Paste here over a scene, puts it into that scene as a frame with its layers nested in it and its timeline added to the scene's; with the scene itself or nothing selected it is pasted as a new scene. A design pasted from the Figma plugin with a layer selected goes in as a frame there too. Projects saved before frames existed open with their clipping and painted groups as frames, looking exactly as before.
- **Select** on the canvas: a click on a layer inside a group or frame selects the whole group or the outermost frame; a double click goes one level in. ⌘-click (Ctrl-click on Linux and Windows) picks the layer inside instead, and Shift-click adds a layer to the selection or takes it away, so ⌘⇧-click (Ctrl+Shift-click) adds a layer from inside a group. The Layers panel reaches every layer too.
- **Right-click** on the canvas opens a menu at the pointer. On a layer (one that is not selected is selected first; one that is selected keeps the whole selection) it has Cut, Copy, Paste, Paste here, Duplicate and Delete; Group selection, Frame selection, Ungroup and Frame to group; Use as mask and Remove mask; Bring to front, Bring forward, Send backward and Send to back; Hide or Show and Lock or Unlock; Arrange (a list with the commands below); Create component, Go to main component, Detach instance and Reset changes; and Rename layer. In the Animate tab it starts with Add action, the same list as the tab's. Paste here puts the copied layers on the scene under the pointer, their middle where you clicked (off every scene, on the nearest one, at its nearest edge, so they are drawn). On the empty canvas the menu has Paste here, Select all and Zoom to fit, all for the scene under the pointer; on a scene's name, Rename scene, Duplicate scene, Export this scene… and Delete scene (Rename and Export are for one scene, and are greyed out while several are selected). Every line shows its shortcut, and one that cannot run is greyed out and says why when the pointer rests on it. Paste and Paste here say "Copy something first." when nothing was copied. Escape or a click elsewhere, on the canvas, a panel or the tool bar, closes the menu and changes nothing, and actions selected in the Animate tab stay selected until you choose a line.
- **Align, distribute and tidy up** from Arrange in the Actions panel, the row of buttons at the top of the Design tab (the last button, ⋯, opens Distribute and Tidy up), the panel's search and the right-click menu. Align left (⌥A), Align horizontal center (⌥H), Align right (⌥D), Align top (⌥W), Align vertical center (⌥V) and Align bottom (⌥S) line the selected layers up on the box around all of them; one layer lines up inside its group, or its scene. Distribute horizontal spacing (⌃⌥H) and Distribute vertical spacing (⌃⌥V) make the gaps between three or more layers equal and keep the outer two (the layer that starts first and the layer that ends last) where they are. Tidy up (⌃⌥T) arranges two or more layers that sit in a rough grid into an even one: the layers that share a row stay in it, and the space between rows and between columns becomes the same (on Linux and Windows the shortcuts are Alt+A and so on, and Ctrl+Alt+H, V and T). A turned layer is lined up by the box you see around it, and layers in different groups end up on one line. Locked layers are never moved: they still count when lining up, and are left out when spacing out and tidying up. Each command is one undo step. In the Animate tab they move layers at rest and never add an action, which the tooltips say. The agents have `align` and `distribute` too (see [crates/moshionly-agent/README.md](crates/moshionly-agent/README.md)).
- **Masks** from Edit in the Actions panel (or its search) and the right-click menus of the canvas and of the layers panel. Use as mask (⌃⌘M, Ctrl+Alt+M on Linux and Windows) makes the selected layers a mask group: the layer furthest back is the mask, and the others show only where it is opaque. With one layer selected it masks the layers in front of it in the same group or scene, as in Figma. A layer that already is a mask cannot be made one again: the line is greyed out and says to use Remove mask. The new group is selected and open in the layers panel, where the mask has a mask icon in place of its shape's. Remove mask turns the group back into plain layers, from the group or from its mask layer. Each is one undo step, and the layers keep their animations. Animating the mask layer, for example a move, makes a reveal: the window slides across layers that stay where they are (the agents' guide says so too).
- **Animate** in the Animate tab (press M): pick a layer, choose "Add action", then drag its bar on the timeline. Space plays. The Add action menu groups actions under In, Out, Change, Show and hide, and Text; Change has Move, Rotate, Scale, Opacity, Resize, Fill, Stroke, Corner radius, Blur, Shadow, Glow, Noise and Directional blur. To loop an action, set Repeat to Times (with how many plays) or Forever, and turn Back & forth on to play every other time in reverse. The first bar is the first play, so dragging its end changes how long every play lasts.
- **Copy motion to other layers**: click an action on the timeline (Shift or ⌘ adds more, and a folder comes with its actions), press ⌘C, select one or more other layers, move the playhead and press ⌘V. Each layer gets a copy, the earliest at the playhead and the others the same distance after it, in one step you can undo. Actions that do not work on a layer (a text animation on a shape) are left out, and a message says how many. It works between scenes and between projects. Copy actions and Paste actions under Edit in the Actions panel and in the layers and timeline right-click menus do the same, and Copy actions on a layer takes all of its actions. **Copy easing** (⌥⇧⌘C, or the icon in the Animate tab's Easing section) and **Paste easing** (⌥⇧⌘V) give one action's curve to other actions.
- **Fonts**: click the Font field in the Text section to open the font picker. The search box is ready for typing and finds what you type anywhere in a name ("mono" finds Space Mono and Roboto Mono). Below it come the fonts you chose lately, the fonts this project uses, then every font on your computer, each name drawn in its own typeface. The up and down arrow keys move through the list and show each font on the selected text without adding undo steps; Enter keeps the one you are on as a single undo step, and Escape (or a click away) puts everything back. When the project uses fonts this computer does not have, a notice just above the tool bar says how many; **Replace fonts…** in the notice (also Replace fonts… under Edit in the Actions panel) lists each missing font and weight, lets you choose a font for each, and replaces them everywhere in one undo step. The ✕ in the notice hides it until different fonts are missing. Agents see the same: `get_overview` marks each font in use that is not installed.
- **Times** are typed in seconds or milliseconds: `1.5s`, `250ms` or a sum like `0.5+0.2` all work in Start, End, Length and the other time fields.
- **Design** in the Design tab: draw shapes and text, style them in the inspector, arrange layers. In a scene that has layers, dragging an empty spot draws a selection box. To move the scene, drag its name above it, or select the scene and then drag anywhere inside it. A scene with no layers yet moves when you drag it.
- **Gradients**: in the Fill section of the Design tab, choose Linear or Radial gradient. Click the bar to add a colour stop, drag a stop to move it, and select one and press Delete (or the − button) to remove it; two always stay. Type an angle, or use Rotate 90° and Flip colours. With several layers selected that share a gradient, the angle fits the first layer's shape. The gradient's handles show on the canvas while the Fill section is open: drag the two ends of a line, or the centre and the two radii of a circle, and hold Shift to keep a direction at a multiple of 45°. Changing from Linear to Radial and back keeps the colours and the direction. A fill action's From and To have the same controls. Strokes and a scene's background take a colour only for now.
- **Animate** in the Animate tab (press M): pick a layer, choose "Add action", then drag its bar on the timeline. Space plays.
- **Export** with the Export button or ⌘E: PNG, PNG sequence, GIF, MP4, WebM, ProRes or Lottie.
- **Chat** in the Vibe tab, the third tab of the right panel next to Design and Animate. ⌘J (Ctrl+J on Linux and Windows) shows it, and pressing it again goes back to the tab you were on. Its settings let you pick a subscription you already have (Claude Code and other command-line agents) or an API key. With no AI ready, the tab lists the AIs it knows about, each with what it still needs (sign in, install, add a key), and a Set up AI button below the list; the settings open only when you press a button.
- **Connect an agent** from the Actions panel (⌘P, under Tools). It shows the exact setup for Claude Code, Cursor, VS Code and other MCP clients, which then work in the open file while you watch, and every change they make can be undone.
- **Bring an SVG in** with File, Import image or SVG… (⇧⌘I), by dropping an `.svg` file on the canvas, or by pasting SVG code (⌘V). It becomes one group named after the file ("Pasted SVG" for code), as big as the SVG's view box and in the middle of the scene, or under the pointer when dropped, with the shapes, paths, text, gradients, clip paths and masks inside as layers you can edit and animate. Rectangles and circles stay rectangles and circles. A group that is turned or scaled evenly keeps that as the layer's rotation and scale; one that is stretched or leaned has the change applied to what is inside. Each file is one undo step, and a big drawing is read in the background with a message while it takes long. Filters, pattern fills, pictures that are SVGs, pictures that are skewed and the holes a dark shape cuts in a light one inside a luminance mask are left out, and dashed strokes are drawn solid; one message says how many. Agents do the same with `import_svg`. The reading is [`moshionly-svg`](crates/moshionly-svg/README.md).
- **Bring a design in from Figma** with the plugin, loaded in Figma's desktop app as [plugins/figma/README.md](plugins/figma/README.md) explains. A design sent from Figma, or pasted after the plugin's Copy button, is added at once as one step you can undo; sending it again later updates it and keeps its animations. Frames inside frames come over as frames, nested the way they are in Figma, with their fill, stroke, corner radius and Clip content setting.

The same `moshionly` command also works without a window:

```bash
# Export a scene (the format comes from the file extension, or --format)
cargo run --release -- export crates/moshionly-core/examples/demo.moshi --out demo.mp4

# Serve a file to an agent over MCP on standard input and output
cargo run --release -- mcp --save crates/moshionly-core/examples/demo.moshi
```

`moshionly --help`, `moshionly export --help` and `moshionly mcp --help` list every option.

An agent that starts `moshionly mcp --save path/to/project.moshi` itself needs the program's full path, because a build from source is not on your `PATH`: `cargo build --release` puts it at `target/release/moshionly` in the repository, so write it out in full, as in `/home/you/moshionly/target/release/moshionly mcp --save /path/to/project.moshi`. For the Mac app the program is `/Applications/Moshionly.app/Contents/MacOS/moshionly`. Use the bare `moshionly` only if it is on your `PATH`. The Connect an agent window in the editor shows the exact command for the program you are running.

Optional: install [ffmpeg](https://ffmpeg.org) (`brew install ffmpeg`, version 5.1 or newer) to unlock video and sound layers, sound in exports, and ProRes and WebM export. Without it everything else works, and the app says where ffmpeg is needed.

## What changed in the keys

If you used Moshionly before its keys were made to match Figma's:

| Key | It was | It is now |
|---|---|---|
| S | Star tool | Scene tool (Star has no key; it is in the shapes menu) |
| A | Scene tool | nothing (⌥A still aligns left) |
| L | Loop playback | Line tool; loop playback is ⌥L, and its button's tooltip says so |
| I | Image tool | nothing for now (Figma's I is the eyedropper, which Moshionly does not have yet) |
| ⇧⌘K | nothing | Image tool (Import image or SVG… is still ⇧⌘I) |
| ⇧0 | nothing | Zoom to 100% (⌘0 still works) |
| ⌘ while dragging | the timeline snapped, the canvas did not care | turns snapping off on the canvas and the timeline (Ctrl still works on the canvas for now) |
| 1 to 9, 0 | nothing | opacity 10% to 90%, and 100% |
| ⇧⌘H, ⇧⌘L, ⌘R, ⌥⌘G | nothing | hide, lock, rename, frame selection |
| `⌘\` | nothing | hide or show the panels, the timeline and the tool bar |
| ⌃⇧? | nothing | the list of keyboard shortcuts |

Outline view (⌘Y) is not built yet.

## Build the Mac app yourself

One command builds `Moshionly.app` and its installer, signs them, has Apple check them, and staples Apple's approval to both, so the app opens on other people's Macs without a warning:

```bash
scripts/release-mac.sh
```

It needs the same tools as [Getting started](#getting-started) (Rust and the Xcode command line tools), works from any folder, and takes a few minutes the first time. Apple's check usually takes a few minutes too, but Apple can take hours over your first submissions; leave the script running until it finishes. You get two things in `dist/` at the top of the repository:

- `dist/Moshionly.app`, the app itself;
- `dist/Moshionly-<version>.dmg`, the installer to give to people.

Running it again replaces them. Before it builds anything, the script checks that everything it needs is in place and says in plain words what is missing. `scripts/release-mac.sh --help` lists the options:

- `--skip-notarize` signs with your Developer ID but does not send the app to Apple. macOS will still warn people who download it.
- `--ad-hoc` needs no Apple account at all (see below).
- `--out <folder>` puts the results in another folder.

### One-time signing setup

This is for the maintainer who publishes releases. It needs a paid [Apple Developer Program](https://developer.apple.com/programs/) membership, and the certificate can only be created by the team's Account Holder.

1. **Create a Developer ID Application certificate.** In Xcode: Xcode › Settings › Accounts, select your team, choose Manage Certificates, then + › Developer ID Application. (Or create it on [developer.apple.com](https://developer.apple.com/account/resources/certificates/list) with a certificate signing request from Keychain Access.) To check that it is in your keychain:

   ```bash
   security find-identity -v -p codesigning
   ```

   The list should include a line with `Developer ID Application: <your name> (<your Team ID>)`.

2. **Make an app-specific password** at [account.apple.com](https://account.apple.com), under Sign-In and Security › App-Specific Passwords. Apple's notary service uses it instead of your real password.

3. **Save it for the notary tool**, once:

   ```bash
   xcrun notarytool store-credentials moshionly-notary --apple-id <your Apple ID> --team-id <your Team ID>
   ```

   It asks for the app-specific password and keeps it in your login keychain. Nothing goes into the repository. Your Team ID is the ten-character code shown in the certificate's name and under Membership details on developer.apple.com.

The first time the script signs, macOS may ask for your login password so that `codesign` can use the certificate: choose Always Allow. If the script says Xcode's licence has not been accepted, run `sudo xcodebuild -license accept` once.

The script finds the Developer ID certificate on its own. Two settings, from the environment, change what it uses:

- `MOSHIONLY_SIGN_IDENTITY`: which certificate to sign with, by name or by the SHA-1 hash `security find-identity` shows. Needed only when your keychain has more than one Developer ID Application certificate.
- `MOSHIONLY_NOTARY_PROFILE`: the name you gave `notarytool store-credentials`, if it is not `moshionly-notary`.

### Without an Apple account

Contributors who want to try the Mac app without a developer membership can build it with an ad-hoc signature, which needs no account:

```bash
scripts/release-mac.sh --ad-hoc
```

The app runs normally on the Mac that built it. On another Mac, macOS refuses to open it at first, because Apple has not checked it. To open it anyway: try to open it once, then go to System Settings › Privacy & Security, scroll down to the message about Moshionly, and choose Open Anyway.

## How the project is organised

```
crates/
  moshionly-core     document model, edits, undo, easing, evaluation at a time
  moshionly-render   draws a scene with Skia
  moshionly-export   PNG, GIF, video, Lottie
  moshionly-svg      reads an SVG and makes layers of it
  moshionly-agent    tools for AI agents and the MCP server
  moshionly-ai       chat providers: subscriptions and API keys
  moshionly-app      the desktop editor
plugins/figma        the Figma plugin
packaging/macos      the Mac app's Info.plist template
scripts/             release-mac.sh, which builds the Mac app and its installer
docs/                architecture and file format
```

Read [docs/architecture.md](docs/architecture.md) for how the pieces fit and [docs/file-format.md](docs/file-format.md) for the `.moshi` file format. The short version: a document is a flat list of layers and actions, a frame is a pure function of the document and a time, and every change is one of three edits.

## Make it yours

Moshionly is MIT licensed. Fork it, rename it, change the look, add your own actions and exporters, build a product on it.

- The whole look lives in one theme module in `moshionly-app`.
- A new action is one type in `moshionly-core` plus its evaluation rule.
- A new export format is one module in `moshionly-export`.
- A new AI provider is one file in `moshionly-ai`.

## Roadmap

Done:

- [x] Document model, edits, undo, the `.moshi` file format
- [x] Animation engine: actions, presets, easing, text animation, counters
- [x] AI providers: Claude Code, Cursor Agent, Codex, Gemini and Grok Build command-line agents, the Anthropic API and any OpenAI-compatible API
- [x] Editor window: theme, controls, canvas with pan and zoom, timeline, Actions panel
- [x] Skia renderer: shapes, gradients, strokes, masks, shadows, blur, images, text with bundled Inter
- [x] Agent tools and MCP server, and the endpoint the Figma plugin sends to
- [x] Figma plugin and re-import (tested against sample designs; not yet run inside Figma)
- [x] The editor on real files: open, save, layers, canvas editing, Design inspector, undo
- [x] Animate tab, editable timeline and playback
- [x] Export: PNG, PNG sequence, GIF, MP4, WebM and ProRes (with ffmpeg), and Lottie
- [x] Chat (the Vibe tab) and AI settings in the editor
- [x] Connect an agent to the open file, take in designs from Figma, and the `moshionly export` and `moshionly mcp` commands
- [x] SVG import: by dialog, drop and paste, and the agents' `import_svg`
- [x] The Mac app: `Moshionly.app` and a `.dmg` from one command, which can also sign, notarize and staple them

Next:

- [ ] Run the Figma plugin inside Figma and polish the round trip
- [ ] Publish the signed `.dmg` with each release, and open `.moshi` files by double-clicking them
- [x] Components: reusable pieces whose copies follow the main one, animations included
- [x] Video and audio layers: clips on the timeline, played in sync, with sound in MP4, WebM and ProRes exports (with ffmpeg)
- [x] Shader effects: glow, film grain and directional blur, animatable and in every raster export
- [ ] Linux and Windows builds

## Contributing

Issues and pull requests are welcome. Start with [CONTRIBUTING.md](CONTRIBUTING.md).

## License

[MIT](LICENSE)
