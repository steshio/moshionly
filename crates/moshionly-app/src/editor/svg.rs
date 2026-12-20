//! Placing an imported SVG on an artboard.
//!
//! [`moshionly_svg`] turns the file into one group of layers; this puts that
//! group where the person meant it and adds it to the document, as one undo
//! step. Reading the file is not done here: it can take long, so the shell
//! does it on another thread.

use egui::{Pos2, Vec2, vec2};
use moshionly_core::NodeId;
use moshionly_core::import::{self, Destination};
use moshionly_svg::Import;

use super::Editor;
use super::create::{CreateError, IMAGE_SHARE, fitted};
use super::inspect::tidy;

impl Editor {
    /// Adds `svg` to the artboard under `at`, or else to the current one,
    /// with its middle on `at` or on the middle of the artboard, and moved by
    /// `offset` (so that several files added together do not pile up). Off
    /// every artboard the nearest one is used, with the middle on the nearest
    /// point of it: layers outside an artboard are not drawn. A drawing that
    /// is too big for the artboard is scaled down to fit, as images are. The
    /// group is selected.
    ///
    /// Returns the group, or why it could not be added.
    pub fn add_svg(
        &mut self,
        mut svg: Import,
        at: Option<Pos2>,
        offset: Vec2,
    ) -> Result<NodeId, String> {
        let artboard = at
            .and_then(|at| self.artboard_near(at))
            .or_else(|| self.artboard.clone())
            .ok_or_else(|| CreateError::NoArtboard.to_string())?;
        let board = self
            .artboard_rect(&artboard)
            .ok_or_else(|| CreateError::NoArtboard.to_string())?;
        let size = vec2(svg.width as f32, svg.height as f32);
        let shown = fitted(size, board.size() * IMAGE_SHARE);
        let middle = (at.unwrap_or(board.center()) + offset).clamp(board.min, board.max)
            - board.min.to_vec2();
        svg.place(
            tidy(f64::from(middle.x - size.x / 2.0)),
            tidy(f64::from(middle.y - size.y / 2.0)),
        );
        // The group turns and scales about its middle, so scaling it does
        // not move that.
        if let Some(group) = svg.nodes.first_mut().and_then(|n| n.data.layer_mut()) {
            group.scale = f64::from(shown.x / size.x);
        }
        let imported = import::insert(&self.document, &svg.nodes, &Destination::Into(artboard))
            .map_err(|error| error.to_string())?;
        self.apply("Add SVG", &imported.edits)
            .map_err(|error| error.problem.message)?;
        self.selection.set(imported.roots.clone());
        imported
            .roots
            .into_iter()
            .next()
            .ok_or_else(|| "the SVG made no layers".to_owned())
    }
}
