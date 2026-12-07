//! The Moshionly desktop editor.
//!
//! This crate is the only part of Moshionly that knows about a window. It is
//! split into a library, so that every visual piece can be rendered headless
//! in tests, and a thin binary (`moshionly`) that opens the window.
//!
//! The pieces, from the look inwards:
//!
//! - [`theme`]: every colour, size and typeface, for light and dark.
//! - [`widgets`]: the controls the editor is built from.
//! - [`timeline`] and [`viewport`]: the two large widgets. Both are driven by
//!   plain data and report what the user did as events, so they can be bound
//!   to the document engine without knowing about it. They name things with
//!   a [`key::Key`].
//! - [`commands`]: every command with its name and shortcut, and how typed
//!   words find them (the Actions panel, in [`shell`], is where they are
//!   chosen from).
//! - [`editor`]: the open document, held in a shared session, and the
//!   editor's state around it: selection, current artboard, playhead, tool.
//!   Its rules (what a click selects, how a drag becomes edits) are plain
//!   functions that are tested without a window.
//! - [`canvas`]: pictures of the artboards, rendered on worker threads.
//! - [`audio`]: sound while playing: the scene's sound mixed off the UI
//!   thread and played through the speakers in step with the playhead.
//! - [`connect`]: the MCP server agents and the Figma plugin reach the open
//!   document through, and the choices for designs sent from Figma.
//! - [`chat`]: the AI chat panel and the AI settings, over `moshionly-ai`
//!   and the agent tools.
//! - [`export`]: the Export dialog's choices as an export job, run off the
//!   UI thread.
//! - [`host`]: what the app does for the agent tools: screenshots, fonts
//!   and exports.
//! - [`media`]: reading video and sound with an installed `ffmpeg`.
//! - [`shell`]: the window's layout and its panels.
//! - [`home`]: the home screen with the person's projects, and what it
//!   does to project files.
//! - [`recovery`]: the copies autosave keeps in the app's own folder, and
//!   finding them again after a crash.
//! - [`app`]: the `eframe` application, with [`settings`] and [`dialogs`].
//! - [`cli`]: the `moshionly` command's arguments, and its headless `mcp`
//!   and `export` modes.
//!
//! See "The app" in `docs/architecture.md` for how the editor is laid out.

pub mod app;
pub mod audio;
pub mod canvas;
pub mod chat;
pub mod cli;
pub mod commands;
pub mod connect;
pub mod dialogs;
pub mod editor;
pub mod export;
pub mod home;
pub mod host;
pub mod key;
pub mod media;
pub mod raster;
pub mod recovery;
pub mod settings;
pub mod shell;
pub mod theme;
pub mod timeline;
pub mod viewport;
pub mod widgets;

/// The name shown in the window title and used for the app's settings folder.
pub const APP_NAME: &str = "Moshionly";
