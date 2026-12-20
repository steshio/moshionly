//! The Edit commands that work on the selected layers: copy, cut, paste,
//! duplicate, group, ungroup, masks and the stacking order. With actions selected
//! (see [`Shell::copies_actions`]) copy, cut and paste work on those instead,
//! and the commands for actions and easing copy and paste them onto other
//! layers and actions.

use std::collections::HashSet;

use egui::{Context, Pos2};
use moshionly_core::build::{self, GroupKind, Place, Reorder};
use moshionly_core::model::LayerProps;
use moshionly_core::{Document, Easing, Edit, Family, Node, NodeId, NodeType};

use super::{LayersTab, Shell, files::sentence};
use crate::{
    commands::{CommandId, CommandRegistry},
    editor::{
        Editor, actions as action_rules, assets,
        clipboard::{self, ActionsClipboard, Kind, Pasted},
        convert::convert_reason,
        describe::display_name,
        tree::is_mask,
    },
    key::Key,
    timeline::BarCommand,
    widgets::Toast,
};

/// Said when there is no easing on the clipboard to paste.
pub(super) const COPY_EASING_FIRST: &str = "Copy an easing first.";

/// Said when there is no action to copy.
const NO_ACTION_TO_COPY: &str =
    "There is no action to copy. Select an action, or a layer that has actions.";

impl Shell {
    /// Carries out an Edit command on the selection. Returns false for
    /// commands that are not about the selection.
    pub(super) fn edit_command(&mut self, ctx: &Context, id: CommandId) -> bool {
        match id {
            // Selected actions are copied and cut instead of layers, when
            // they were touched after the layers.
            CommandId::Copy if self.copies_actions() => {
                self.copy_actions(ctx);
            }
            CommandId::Cut if self.copies_actions() => {
                if self.copy_actions(ctx) {
                    // Only what went on the clipboard is cut: sound is
                    // not copied, so it stays.
                    let document = std::sync::Arc::clone(self.editor.document());
                    let copied = clipboard::copied_actions(&document, self.editor.actions());
                    self.editor
                        .set_actions(copied.into_iter().map(|node| node.id));
                    self.action_command(BarCommand::Delete);
                }
            }
            CommandId::Copy => {
                self.copy(ctx);
            }
            CommandId::Cut => {
                if self.copy(ctx) {
                    self.delete_selection();
                }
            }
            CommandId::Paste => {
                let text = self.paste_text();
                self.paste(ctx, text.as_deref(), None);
            }
            CommandId::PasteHere => {
                let text = self.paste_text();
                let at = self.paste_point();
                self.paste(ctx, text.as_deref(), Some(at));
            }
            CommandId::CopyActions => {
                self.copy_actions(ctx);
            }
            CommandId::PasteActions => {
                let text = self.paste_text();
                self.paste_of_kind(text.as_deref(), Kind::Actions);
            }
            CommandId::CopyEasing => self.copy_easing(ctx),
            CommandId::PasteEasing => {
                let text = self.paste_text();
                self.paste_of_kind(text.as_deref(), Kind::Easing);
            }
            CommandId::ToggleHidden => self.toggle_hidden(),
            CommandId::ToggleLocked => self.toggle_locked(),
            CommandId::RenameLayer => self.start_rename(),
            CommandId::Duplicate => self.duplicate(),
            CommandId::Group => self.group(),
            CommandId::Ungroup => self.ungroup(),
            CommandId::FrameSelection => self.frame_selection(),
            CommandId::FrameToGroup => self.frame_to_group(),
            CommandId::UseAsMask => self.use_as_mask(),
            CommandId::RemoveMask => self.remove_mask(),
            CommandId::EditPoints => self.toggle_point_edit(),
            CommandId::ConvertToPath => self.convert_to_path(),
            CommandId::ClosePath => self.close_or_open_path(true),
            CommandId::OpenPath => self.close_or_open_path(false),
            CommandId::BringToFront => self.reorder(Reorder::ToFront),
            CommandId::BringForward => self.reorder(Reorder::Forward),
            CommandId::SendBackward => self.reorder(Reorder::Backward),
            CommandId::SendToBack => self.reorder(Reorder::ToBack),
            _ => return false,
        }
        true
    }

    /// Turns the selected shapes and text into paths, as one undo step, and
    /// says what it could not do or had to take away.
    fn convert_to_path(&mut self) {
        match self.editor.convert_to_path() {
            Ok(converted) => {
                let document = std::sync::Arc::clone(self.editor.document());
                // What was left alone is named from the document as it was
                // asked about: the same layers are still there.
                for message in converted.messages(&document) {
                    self.toasts.push(Toast::info(message));
                }
            }
            Err(error) => self.toasts.push(Toast::error(error.problem.message)),
        }
    }

    /// Puts the selected layers on the clipboard as Moshionly's JSON.
    /// Returns whether there was anything to copy.
    fn copy(&mut self, ctx: &Context) -> bool {
        let Some(text) = clipboard::copy(
            self.editor.document(),
            self.editor.selection.ids(),
            self.editor.project_file(),
        ) else {
            return false;
        };
        self.put_on_clipboard(ctx, text, Kind::Layers);
        true
    }

    /// Puts `text`, which is a clipboard of `kind`, on the system's
    /// clipboard and keeps it for pastes chosen from menus.
    fn put_on_clipboard(&mut self, ctx: &Context, text: String, kind: Kind) {
        ctx.copy_text(text.clone());
        self.clipboard = Some(text);
        self.clipboard_kind = Some(kind);
    }

    /// The text to paste: what the platform brought with ⌘V, or else what
    /// was last copied in this window.
    fn paste_text(&mut self) -> Option<String> {
        self.commands
            .take_pasted()
            .or_else(|| self.clipboard.clone())
    }

    /// Puts the selected actions on the clipboard, or when none is
    /// selected the actions of the selected layers. Returns whether there
    /// was anything to copy.
    fn copy_actions(&mut self, ctx: &Context) -> bool {
        let document = std::sync::Arc::clone(self.editor.document());
        let ids = match self.editor.actions() {
            [] => action_rules::actions_of(&document, self.editor.selection.ids()),
            selected => selected.to_vec(),
        };
        let Some(text) = clipboard::copy_actions(&document, &ids) else {
            self.toasts.push(Toast::info(NO_ACTION_TO_COPY));
            return false;
        };
        self.put_on_clipboard(ctx, text, Kind::Actions);
        true
    }

    /// Puts the easing of the selected action on the clipboard.
    fn copy_easing(&mut self, ctx: &Context) {
        let document = std::sync::Arc::clone(self.editor.document());
        let Some(easing) = action_rules::easing_of(&document, self.editor.actions()) else {
            self.toasts
                .push(Toast::info("Select an action to copy its easing."));
            return;
        };
        self.put_on_clipboard(ctx, clipboard::copy_easing(&easing), Kind::Easing);
    }

    /// Pastes `text` for a command that wants a clipboard of `kind`: says
    /// so when the text is another kind.
    fn paste_of_kind(&mut self, text: Option<&str>, kind: Kind) {
        let Some(text) = text else {
            self.toasts.push(Toast::info(match kind {
                Kind::Easing => COPY_EASING_FIRST,
                _ => "Copy some actions first.",
            }));
            return;
        };
        match clipboard::read_any(text) {
            Ok(Pasted::Actions(actions)) if kind == Kind::Actions => {
                self.paste_actions(&actions);
            }
            Ok(Pasted::Easing(easing)) if kind == Kind::Easing => self.paste_easing(&easing),
            Ok(other) => self
                .toasts
                .push(Toast::info(wrong_kind(other.kind(), kind))),
            Err(error) => self.toasts.push(Toast::info(error.to_string())),
        }
    }

    /// The layers actions are pasted onto: the selected layers, or when
    /// only actions are selected the layers they animate.
    fn layers_to_paste_onto(&self) -> Vec<NodeId> {
        let document = self.editor.document();
        let layers: Vec<NodeId> = self
            .editor
            .selection
            .ids()
            .iter()
            .filter(|id| document.get(id).is_some_and(Node::is_layer))
            .cloned()
            .collect();
        if layers.is_empty() {
            action_rules::targets_of(document, self.editor.actions())
        } else {
            layers
        }
    }

    /// Pastes copied actions onto each layer chosen by
    /// [`layers_to_paste_onto`](Self::layers_to_paste_onto), at the
    /// playhead, and says what was left out.
    fn paste_actions(&mut self, copied: &ActionsClipboard) {
        let layers = self.layers_to_paste_onto();
        if layers.is_empty() {
            self.toasts.push(Toast::info(
                "Select a layer to paste the actions onto, or an action to paste next to.",
            ));
            return;
        }
        match self.editor.paste_actions(copied, &layers) {
            Ok(pasted) if pasted.pasted == 0 => self
                .toasts
                .push(Toast::warning(nothing_fits(copied.len(), layers.len()))),
            Ok(pasted) => {
                // What was pasted is shown with its settings.
                self.show_actions();
                if pasted.skipped > 0 {
                    self.toasts
                        .push(Toast::info(skipped(pasted.skipped, layers.len())));
                }
            }
            Err(error) => self.toasts.push(Toast::warning(error.to_string())),
        }
    }

    /// Gives a copied easing to the selected actions.
    fn paste_easing(&mut self, easing: &Easing) {
        if self.editor.actions().is_empty() {
            self.toasts
                .push(Toast::info("Select the actions to give that easing to."));
            return;
        }
        match self.editor.paste_easing(easing) {
            Ok(0) => self
                .toasts
                .push(Toast::info("Those actions have no easing to change.")),
            Ok(_) => {}
            Err(error) => self.toasts.push(Toast::error(error.to_string())),
        }
    }

    /// Pastes Moshionly layers from `text`. Without `at` they go into the
    /// selected artboard or group, or next to the selected layer, or into
    /// the current artboard. With `at`, a point on the canvas, the layers
    /// go on top of the scene there, their middle on that point. Off every
    /// scene they go into the nearest one, their middle on the nearest
    /// point of it: layers outside a scene are not drawn.
    fn paste(&mut self, ctx: &Context, text: Option<&str>, at: Option<Pos2>) {
        let Some(text) = text else {
            // Nothing was copied in the app, and the system's clipboard has
            // nothing for it: a menu line that did nothing would look broken.
            self.toasts.push(Toast::info(NOTHING_COPIED));
            return;
        };
        // A design copied with the Figma plugin's Copy button is added at
        // once, as one sent to the app is.
        if self.paste_envelope(text) {
            return;
        }
        // SVG code, from a browser or a vector editor, is drawn as layers.
        if moshionly_svg::looks_like_svg(text) {
            self.import_svg_text(ctx, text, at);
            return;
        }
        let copied = match clipboard::read_any(text) {
            Ok(Pasted::Layers(copied)) => copied,
            // Actions and easing go onto the selection, as the commands
            // made for them do.
            Ok(Pasted::Actions(actions)) => {
                self.paste_actions(&actions);
                return;
            }
            Ok(Pasted::Easing(easing)) => {
                self.paste_easing(&easing);
                return;
            }
            Err(error) => {
                self.toasts.push(Toast::info(error.to_string()));
                return;
            }
        };
        let document = std::sync::Arc::clone(self.editor.document());
        // Instances whose main is not in this document come detached.
        let mut nodes = copied.nodes_for(&document);
        // Images, videos and sound from another project are copied into
        // this one.
        for problem in assets::adopt_files(&mut nodes, self.editor.project_file()) {
            self.toasts.push(Toast::warning(problem));
        }
        // A scene that is pasted onto a scene, with a layer of it selected
        // or the pointer over it, goes in as a frame; otherwise it is a new
        // scene beside the others, so that copying a scene and pasting
        // makes a copy of it.
        let into_a_scene = match at {
            Some(world) => self.editor.artboard_at(world).is_some(),
            None => a_layer_is_selected(&document, &self.editor),
        };
        let pasted_scenes = nodes
            .iter()
            .any(|node| node.node_type() == NodeType::Artboard);
        if into_a_scene && pasted_scenes {
            nodes = clipboard::scenes_as_frames(&nodes);
            self.toasts.push(Toast::info(SCENE_PASTED_AS_FRAME));
        }
        let (parent, place, beside_own_main) = match at {
            Some(world) => {
                let mut holder = self.editor.artboard_near(world);
                if let Some((frame, inside)) = self.editor.frame_home(world) {
                    // Over a frame, the layers go into the deepest one there.
                    centre_on(&mut nodes, inside);
                    holder = Some(frame);
                } else if let Some(board) =
                    holder.as_ref().and_then(|id| self.editor.artboard_rect(id))
                {
                    let middle = world.clamp(board.min, board.max);
                    centre_on(&mut nodes, middle - board.min.to_vec2());
                }
                (holder, Place::Last, false)
            }
            None => {
                let (parent, place) = paste_target(&document, &self.editor, &nodes);
                let beside = shows_its_target_main(&document, &self.editor, &nodes);
                (parent, place, beside)
            }
        };
        let result = clipboard::paste(&document, &nodes, parent.as_ref(), &place);
        match result {
            Ok((edits, roots)) => {
                let summary = if at.is_some() { "Paste here" } else { "Paste" };
                if self.apply_or_toast(summary, &edits) {
                    self.editor.selection.set(roots);
                    if beside_own_main {
                        self.toasts.push(Toast::info(BESIDE_OWN_MAIN));
                    }
                }
            }
            Err(error) => self.toasts.push(Toast::warning(error.to_string())),
        }
    }

    /// Where "Paste here" pastes when it was not chosen from the canvas's
    /// menu, which says where: the middle of what the canvas shows.
    fn paste_point(&mut self) -> Pos2 {
        if let Some(at) = self.paste_at.take() {
            return at;
        }
        match (self.canvas, self.clear) {
            (Some(canvas), clear) => self
                .camera
                .screen_to_world(canvas, clear.unwrap_or(canvas).center()),
            (None, _) => self
                .editor
                .content_bounds()
                .map_or(Pos2::ZERO, |bounds| bounds.center()),
        }
    }

    /// Hides the selected layers, or shows them when they are all hidden
    /// already, as one undo step. Scenes are always shown.
    fn toggle_hidden(&mut self) {
        let document = std::sync::Arc::clone(self.editor.document());
        let layers = flag_targets(&document, self.editor.selection.ids(), |node| {
            node.node_type() != NodeType::Artboard
        });
        let hide = !layers.iter().all(|id| flag_of(&document, id, |l| l.hidden));
        let edits = flag_edits(&document, &layers, "hidden", hide, |l| l.hidden);
        let summary = if hide { "Hide layer" } else { "Show layer" };
        self.apply_or_toast(summary, &edits);
    }

    /// Locks the selected layers and scenes, or unlocks them when they are
    /// all locked already, as one undo step.
    fn toggle_locked(&mut self) {
        let document = std::sync::Arc::clone(self.editor.document());
        let layers = flag_targets(&document, self.editor.selection.ids(), |_| true);
        let lock = !layers.iter().all(|id| flag_of(&document, id, |l| l.locked));
        let edits = flag_edits(&document, &layers, "locked", lock, |l| l.locked);
        let summary = if lock { "Lock layer" } else { "Unlock layer" };
        self.apply_or_toast(summary, &edits);
    }

    /// Starts renaming the one selected layer in the layers panel, or the
    /// one selected scene above it on the canvas.
    fn start_rename(&mut self) {
        let Some(id) = self.editor.selection.single().cloned() else {
            return;
        };
        let document = std::sync::Arc::clone(self.editor.document());
        let Some(node) = document.get(&id) else {
            return;
        };
        if node.node_type() == NodeType::Artboard {
            self.start_scene_rename(&Key::new(id.as_str()));
        } else {
            // The name is typed in the layers panel: it comes back if it was
            // hidden, or the rename could not be seen.
            self.interface_hidden = false;
            self.renaming = Some((id.clone(), display_name(node)));
            self.layers_tab = LayersTab::Layers;
            // The field is drawn in the layer's row, so the row must show:
            // not hidden by what is typed in the search, nor by a folded
            // group around it. A rename nobody can see would also keep
            // Escape from deselecting, which an open rename has first.
            self.layer_query.clear();
            self.tree.reveal(&document, &id);
            self.reveal_row = Some(id);
        }
    }

    /// Copies the selected layers in place, just in front of themselves.
    fn duplicate(&mut self) {
        let ids = self.editor.selection.ids().to_vec();
        if ids.is_empty() {
            return;
        }
        match build::duplicate(self.editor.document(), &ids) {
            Ok((edits, copies)) => {
                if self.apply_or_toast("Duplicate", &edits) {
                    self.editor
                        .selection
                        .set(ids.iter().filter_map(|id| copies.get(id).cloned()));
                }
            }
            Err(error) => self
                .toasts
                .push(Toast::warning(sentence(&error.to_string()))),
        }
    }

    /// Puts the selected layers in a new group and selects it.
    fn group(&mut self) {
        let ids = self.editor.selection.ids().to_vec();
        self.make_group(&ids, GroupKind::Group, "Group");
    }

    /// Puts the selected layers in a new frame and selects it. The frame has
    /// no fill and does not clip, so what is drawn looks exactly as it did,
    /// even a shadow or an outline that reaches past a layer's box; Clip
    /// content in the Design tab turns clipping on.
    fn frame_selection(&mut self) {
        let ids = self.editor.selection.ids().to_vec();
        self.make_group(&ids, GroupKind::Frame, "Frame selection");
    }

    /// Turns the selected frames into plain groups, in place and keeping
    /// what is in them: the frame's fill, outline, rounded corners and
    /// clipping are given up, as a group has none. Selects them again.
    fn frame_to_group(&mut self) {
        let document = std::sync::Arc::clone(self.editor.document());
        let frames: Vec<NodeId> = self
            .editor
            .selection
            .ids()
            .iter()
            .filter(|id| is_frame(&document, id))
            .cloned()
            .collect();
        let mut working = (*document).clone();
        let mut edits = Vec::new();
        for frame in &frames {
            if let Ok(more) = build::frame_to_group(&working, frame)
                && working.apply(&more).is_ok()
            {
                edits.extend(more);
            }
        }
        if edits.is_empty() {
            return;
        }
        // The same layers stay selected: a frame turned into a group keeps
        // its id.
        self.apply_or_toast("Frame to group", &edits);
    }

    /// Makes the selection a mask group and selects it: the backmost layer
    /// is the mask, and shows the others only where it is opaque.
    fn use_as_mask(&mut self) {
        let document = std::sync::Arc::clone(self.editor.document());
        // When the command is greyed out this finds nothing to do too, so a
        // stray call cannot make a mask of what is no use to it.
        if let Ok(ids) = mask_plan(&document, self.editor.selection.ids())
            && let Some(group) = self.make_group(&ids, GroupKind::Mask, "Use as mask")
        {
            // Opened, so that the layers panel shows which layer is the mask.
            let document = std::sync::Arc::clone(self.editor.document());
            self.tree.set_expanded(&document, &group, true);
        }
    }

    /// Wraps `ids` in a new group of `kind` as one undo step, and selects
    /// it. Returns the group, or `None` when nothing was grouped.
    fn make_group(&mut self, ids: &[NodeId], kind: GroupKind, summary: &str) -> Option<NodeId> {
        // Text that hugs its words is given the box it is drawn in first,
        // in the same step, so that the group is made around the words.
        let settle = self.editor.settle_edits(ids, false);
        let mut working = (**self.editor.document()).clone();
        if let Err(error) = working.apply(&settle) {
            self.toasts.push(Toast::error(error.problem.to_string()));
            return None;
        }
        match build::group(&working, ids, kind) {
            Ok((group, edits)) => {
                if self.apply_or_toast(summary, &[settle, edits].concat()) {
                    self.editor.selection.select(group.clone());
                    return Some(group);
                }
            }
            Err(error) => self
                .toasts
                .push(Toast::warning(sentence(&error.to_string()))),
        }
        None
    }

    /// Dissolves the selected groups and selects what was in them.
    fn ungroup(&mut self) {
        let document = std::sync::Arc::clone(self.editor.document());
        let groups: Vec<NodeId> = self
            .editor
            .selection
            .ids()
            .iter()
            .filter(|id| is_group(&document, id))
            .cloned()
            .collect();
        self.dissolve(&groups, "Ungroup");
    }

    /// Turns the mask groups of the selection back into plain layers, and
    /// selects them: a selected mask group, or the group of a selected mask.
    fn remove_mask(&mut self) {
        let document = std::sync::Arc::clone(self.editor.document());
        let groups = mask_groups(&document, self.editor.selection.ids());
        self.dissolve(&groups, "Remove mask");
    }

    /// Takes `groups` apart in one undo step called `summary` and selects
    /// what was in them.
    fn dissolve(&mut self, groups: &[NodeId], summary: &str) {
        let document = std::sync::Arc::clone(self.editor.document());
        let mut working = (*document).clone();
        let mut edits = Vec::new();
        let mut freed = Vec::new();
        for group in groups {
            freed.extend(working.children(group, Family::Layer).iter().cloned());
            match build::ungroup(&working, group) {
                Ok(more) => {
                    if working.apply(&more).is_ok() {
                        edits.extend(more);
                    }
                }
                Err(error) => self
                    .toasts
                    .push(Toast::warning(sentence(&error.to_string()))),
            }
        }
        if self.apply_or_toast(summary, &edits) {
            // A group freed from a selected group may itself have been
            // dissolved: select only what is left.
            let document = std::sync::Arc::clone(self.editor.document());
            self.editor
                .selection
                .set(freed.into_iter().filter(|id| document.contains(id)));
        }
    }

    /// Moves the selected layers in the stacking order.
    fn reorder(&mut self, step: Reorder) {
        let document = std::sync::Arc::clone(self.editor.document());
        let edits = reorder_edits(&document, self.editor.selection.ids(), step);
        let summary = match step {
            Reorder::ToFront => "Bring to front",
            Reorder::Forward => "Bring forward",
            Reorder::Backward => "Send backward",
            Reorder::ToBack => "Send to back",
        };
        self.apply_or_toast(summary, &edits);
    }
}

/// The edits that move `ids` one step or all the way in the stacking
/// order. The selected layers move as a block: one step forward moves each
/// in front of the next layer that is not selected, and a block already at
/// the front stays as it is, so selected layers never swap with each
/// other. Backward is the same the other way.
pub(super) fn reorder_edits(document: &Document, ids: &[NodeId], step: Reorder) -> Vec<Edit> {
    let mut ids = ids.to_vec();
    // Front first when moving forward, so that each layer moves into a
    // place the one before it left; back first when moving backward.
    let order = |id: &NodeId| {
        document
            .siblings(id)
            .iter()
            .position(|sibling| sibling == id)
            .unwrap_or(0)
    };
    ids.sort_by_key(order);
    if matches!(step, Reorder::Forward | Reorder::ToBack) {
        ids.reverse();
    }
    let mut working = document.clone();
    let mut edits: Vec<Edit> = Vec::new();
    for id in &ids {
        // One step never passes another selected layer.
        let siblings = working.siblings(id);
        let at = siblings.iter().position(|sibling| sibling == id);
        let next = match (step, at) {
            (Reorder::Forward, Some(at)) => siblings.get(at + 1),
            (Reorder::Backward, Some(at)) => at.checked_sub(1).and_then(|at| siblings.get(at)),
            _ => None,
        };
        if next.is_some_and(|next| ids.contains(next)) {
            continue;
        }
        if let Ok(more) = build::reorder(&working, id, step)
            && working.apply(&more).is_ok()
        {
            edits.extend(more);
        }
    }
    edits
}

/// Whether `id` is a layer that holds layers and can be dissolved: a group,
/// a mask group or a frame.
fn is_group(document: &Document, id: &NodeId) -> bool {
    document.get(id).is_some_and(|node| {
        matches!(
            node.node_type(),
            NodeType::Group | NodeType::MaskGroup | NodeType::Frame
        )
    })
}

/// Whether `id` is a frame.
fn is_frame(document: &Document, id: &NodeId) -> bool {
    document
        .get(id)
        .is_some_and(|node| node.node_type() == NodeType::Frame)
}

/// The layers a mask group is made of for the selection: the selected
/// layers that are not inside another selected one, or, when just one layer
/// is selected, that layer and the layers in front of it in its parent,
/// which it will mask, as in Figma. Empty when a scene is selected. The
/// backmost layer is the mask (see [`build::group`]).
fn mask_layers(document: &Document, selected: &[NodeId]) -> Vec<NodeId> {
    let top: Vec<NodeId> = selected
        .iter()
        .filter(|id| !selected.iter().any(|other| document.is_ancestor(other, id)))
        .cloned()
        .collect();
    let scene = |id: &NodeId| {
        document
            .get(id)
            .is_none_or(|node| node.node_type() == NodeType::Artboard)
    };
    if top.iter().any(scene) {
        return Vec::new();
    }
    match top.as_slice() {
        // A group and a layer inside it are two selected layers, though
        // `top` keeps one: that is not "one layer alone".
        [only] if selected.len() == 1 => {
            let siblings = document.siblings(only);
            let at = siblings.iter().position(|sibling| sibling == only);
            at.map_or(top, |at| siblings[at..].to_vec())
        }
        _ => top,
    }
}

/// The layers Use as mask makes a mask group of for the selection, or what
/// to tell the person when it cannot run.
fn mask_plan(document: &Document, selected: &[NodeId]) -> Result<Vec<NodeId>, &'static str> {
    let layers = mask_layers(document, selected);
    // A layer that already is the mask of its group would be taken out of
    // it: the new group becomes that group's mask, and when it takes all
    // the layers of the group, nothing is left for it to mask and the whole
    // group stops showing.
    if layers.iter().any(|id| is_mask(document, id)) {
        return Err(if selected.len() == 1 {
            ALREADY_A_MASK
        } else {
            A_SELECTED_LAYER_IS_A_MASK
        });
    }
    match layers.as_slice() {
        [_, _, ..] => Ok(layers),
        // One layer with nothing in front of it has nothing to mask: say
        // so, rather than the general advice.
        [_] if selected.len() == 1 => Err(NOTHING_TO_MASK),
        _ => Err(SELECT_A_MASK),
    }
}

/// The mask groups Remove mask takes apart for the selection: the selected
/// mask groups, and the group of each selected mask layer.
fn mask_groups(document: &Document, selected: &[NodeId]) -> Vec<NodeId> {
    let mut groups: Vec<NodeId> = Vec::new();
    for id in selected {
        let group = if document
            .get(id)
            .is_some_and(|node| node.node_type() == NodeType::MaskGroup)
        {
            Some(id)
        } else if is_mask(document, id) {
            document.get(id).and_then(|node| node.parent.as_ref())
        } else {
            None
        };
        if let Some(group) = group
            && !groups.contains(group)
        {
            groups.push(group.clone());
        }
    }
    groups
}

/// What is said when Paste or Paste here finds nothing to paste.
const NOTHING_COPIED: &str = "Copy something first.";

/// What is said when a copied scene was pasted into a scene: it comes in as
/// a frame there. A scene is only a scene on its own.
const SCENE_PASTED_AS_FRAME: &str = "The scene went into this scene as a frame.";

/// What is said when a pasted instance of a main component, which cannot
/// show inside that main, is put next to it instead.
const BESIDE_OWN_MAIN: &str =
    "An instance can't go inside a main component it shows, so it was pasted next to it.";

/// Where pasted `nodes` go: into a selected artboard or group, just in
/// front of a selected layer, or on top of the current artboard. Nodes
/// that cannot go inside the main component they would land in go just in
/// front of that main instead, in its own parent: a copied main pastes
/// beside the main it was copied from.
fn paste_target(document: &Document, editor: &Editor, nodes: &[Node]) -> (Option<NodeId>, Place) {
    let (parent, place) = selected_paste_target(document, editor);
    if let Some(main) = main_around(document, parent.as_ref())
        && let Some(holder) = &main.parent
        && !fit_inside(document, nodes, &main.id)
    {
        return (Some(holder.clone()), Place::After(main.id.clone()));
    }
    (parent, place)
}

/// The main component `target` is or is inside, if any.
fn main_around<'d>(document: &'d Document, target: Option<&NodeId>) -> Option<&'d Node> {
    // Components are never nested, so this is the only main around.
    target.and_then(|target| {
        document
            .get(target)
            .filter(|node| node.node_type() == NodeType::Component)
            .or_else(|| document.enclosing_component(target))
    })
}

/// Whether an instance among `nodes` shows the main component the
/// selection would paste them into, directly or through other components:
/// [`paste_target`] then puts them beside it, which is worth saying. Not
/// when a main is pasted: a main always goes beside the one it lands in,
/// which is where a paste puts a copy anyway.
fn shows_its_target_main(document: &Document, editor: &Editor, nodes: &[Node]) -> bool {
    let (parent, _) = selected_paste_target(document, editor);
    let Some(main) = main_around(document, parent.as_ref()) else {
        return false;
    };
    // Pasted scenes go in a row of their own, wherever the selection is:
    // only the layers outside them land at the target.
    let nodes = outside_pasted_scenes(nodes);
    if nodes
        .iter()
        .any(|node| node.node_type() == NodeType::Component)
    {
        return false;
    }
    nodes.iter().any(|node| {
        node.component()
            .is_some_and(|shown| *shown == main.id || document.component_shows(shown, &main.id))
    })
}

/// The nodes among `nodes` that are not a pasted scene or inside one.
fn outside_pasted_scenes(nodes: &[Node]) -> Vec<&Node> {
    let by_id: std::collections::HashMap<&NodeId, &Node> =
        nodes.iter().map(|node| (&node.id, node)).collect();
    let in_scene = |node: &Node| {
        let mut at = Some(node);
        while let Some(node) = at {
            if node.node_type() == NodeType::Artboard {
                return true;
            }
            at = node
                .parent
                .as_ref()
                .and_then(|parent| by_id.get(parent).copied());
        }
        false
    };
    nodes.iter().filter(|node| !in_scene(node)).collect()
}

/// Whether `nodes` may go inside the main component `main`: none of them
/// is a main, and no instance among them shows `main`, directly or
/// through other components.
fn fit_inside(document: &Document, nodes: &[Node], main: &NodeId) -> bool {
    nodes.iter().all(|node| match node.component() {
        _ if node.node_type() == NodeType::Component => false,
        Some(shown) => shown != main && !document.component_shows(shown, main),
        None => true,
    })
}

/// Where pasted layers go for the selection alone: into a selected
/// artboard or group, just in front of a selected layer, or on top of the
/// current artboard.
fn selected_paste_target(document: &Document, editor: &Editor) -> (Option<NodeId>, Place) {
    if let Some(selected) = editor.selection.ids().last()
        && let Some(node) = document.get(selected)
    {
        if node.node_type().holds_layers() {
            return (Some(selected.clone()), Place::Last);
        }
        if let Some(parent) = &node.parent {
            return (Some(parent.clone()), Place::After(selected.clone()));
        }
    }
    (editor.artboard().cloned(), Place::Last)
}

/// Whether the selection ends in a layer inside a scene rather than a scene
/// or nothing: what a paste goes into, as a frame when it brings a scene.
fn a_layer_is_selected(document: &Document, editor: &Editor) -> bool {
    editor
        .selection
        .ids()
        .last()
        .and_then(|id| document.get(id))
        .is_some_and(|node| node.is_layer() && node.node_type() != NodeType::Artboard)
}

/// Says that what was copied is not what the command pastes.
fn wrong_kind(found: Kind, wanted: Kind) -> String {
    let copied = match found {
        Kind::Layers => "layers",
        Kind::Actions => "actions",
        Kind::Easing => "an easing",
    };
    let first = match wanted {
        Kind::Easing => COPY_EASING_FIRST,
        _ => "Copy some actions first.",
    };
    format!("What you copied is {copied}. {first}")
}

/// Which layers the words say: "that layer" or "those layers".
fn those(layers: usize) -> &'static str {
    if layers == 1 {
        "that layer"
    } else {
        "those layers"
    }
}

/// Says that none of the copied actions work on the layers chosen.
fn nothing_fits(actions: usize, layers: usize) -> String {
    match actions {
        1 => format!("That action doesn't work on {}.", those(layers)),
        _ => format!("None of those actions work on {}.", those(layers)),
    }
}

/// Says how many pasted actions were left out because they do not work on
/// a layer.
fn skipped(count: usize, layers: usize) -> String {
    match count {
        1 => format!(
            "1 action was left out: it doesn't work on {}.",
            those(layers)
        ),
        count => format!(
            "{count} actions were left out: they don't work on {}.",
            those(layers)
        ),
    }
}

/// Whether any of `layers` has an action, anywhere in its scene.
fn layers_have_actions(document: &Document, layers: &[NodeId]) -> bool {
    let wanted: HashSet<&NodeId> = layers.iter().collect();
    document.artboards().iter().any(|artboard| {
        document
            .walk(artboard, Family::Animation)
            .any(|(_, node)| node.target().is_some_and(|target| wanted.contains(target)))
    })
}

/// Enables the commands for copying and pasting actions and easing: those
/// that have something selected to work on, and for the pasting ones
/// something of their kind on the clipboard (`copied`, what was last
/// copied in this window). A disabled command says why.
pub(super) fn enable_action_commands(
    registry: &mut CommandRegistry,
    editor: &Editor,
    copied: Option<Kind>,
) {
    let document = editor.document();
    let actions = editor.actions();
    let aimed = action_rules::leaf_actions(document, actions)
        .iter()
        .any(|id| document.get(id).is_some_and(|node| node.target().is_some()));
    let layers: Vec<NodeId> = editor
        .selection
        .ids()
        .iter()
        .filter(|id| document.get(id).is_some_and(Node::is_layer))
        .cloned()
        .collect();
    let eased = !action_rules::eased_actions(document, actions).is_empty();
    let rows = [
        (
            CommandId::CopyActions,
            aimed || (actions.is_empty() && layers_have_actions(document, &layers)),
            "Select an action, or a layer that has actions.",
        ),
        (
            CommandId::PasteActions,
            copied == Some(Kind::Actions) && (!layers.is_empty() || aimed),
            if copied == Some(Kind::Actions) {
                "Select the layers to paste the actions onto."
            } else {
                "Copy some actions first."
            },
        ),
        (
            CommandId::CopyEasing,
            eased,
            "Select an action to copy its easing.",
        ),
        (
            CommandId::PasteEasing,
            copied == Some(Kind::Easing) && eased,
            if copied == Some(Kind::Easing) {
                "Select the actions to give the easing to."
            } else {
                COPY_EASING_FIRST
            },
        ),
    ];
    for (id, enabled, reason) in rows {
        registry.set_enabled(id, enabled);
        registry.set_disabled_reason(id, (!enabled).then(|| reason.to_owned()));
    }
}

/// The selected layers that `wanted` accepts, for a command that sets a
/// yes-or-no property of each.
fn flag_targets(
    document: &Document,
    ids: &[NodeId],
    wanted: impl Fn(&Node) -> bool,
) -> Vec<NodeId> {
    ids.iter()
        .filter(|id| {
            document
                .get(id)
                .is_some_and(|node| node.layer().is_some() && wanted(node))
        })
        .cloned()
        .collect()
}

/// A yes-or-no property of a layer, or no when it is not one.
fn flag_of(document: &Document, id: &NodeId, flag: impl Fn(&LayerProps) -> bool) -> bool {
    document.get(id).and_then(Node::layer).is_some_and(flag)
}

/// The edits that set the property `field` of `layers` to `value`, leaving
/// out those that have it already.
fn flag_edits(
    document: &Document,
    layers: &[NodeId],
    field: &str,
    value: bool,
    flag: impl Fn(&LayerProps) -> bool + Copy,
) -> Vec<Edit> {
    layers
        .iter()
        .filter(|id| flag_of(document, id, flag) != value)
        .map(|id| Edit::set(id.clone(), field, value))
        .collect()
}

/// Moves the layers among `nodes` that were not copied inside another so
/// that the box around them is centred on `centre`, a point in the
/// coordinates of the scene or frame they are pasted into. Scenes are not moved:
/// they are pasted in a row of their own.
fn centre_on(nodes: &mut [Node], centre: Pos2) {
    let ids: std::collections::HashSet<NodeId> = nodes.iter().map(|node| node.id.clone()).collect();
    let loose = |node: &Node| {
        node.is_layer()
            && node.node_type() != NodeType::Artboard
            && node
                .parent
                .as_ref()
                .is_none_or(|parent| !ids.contains(parent))
    };
    let mut around: Option<egui::Rect> = None;
    for node in nodes.iter().filter(|node| loose(node)) {
        if let Some(layer) = node.layer() {
            let frame = egui::Rect::from_min_size(
                egui::pos2(layer.x as f32, layer.y as f32),
                egui::vec2(layer.width as f32, layer.height as f32),
            );
            around = Some(around.map_or(frame, |sum| sum.union(frame)));
        }
    }
    let Some(around) = around else {
        return;
    };
    // Whole pixels, so that layers keep landing on them.
    let shift = (centre - around.center()).round();
    let roots: Vec<NodeId> = nodes
        .iter()
        .filter(|node| loose(node))
        .map(|node| node.id.clone())
        .collect();
    for node in nodes.iter_mut().filter(|node| roots.contains(&node.id)) {
        if let Some(layer) = node.data.layer_mut() {
            layer.x += f64::from(shift.x);
            layer.y += f64::from(shift.y);
        }
    }
}

/// Enables the Edit commands that make sense for the selection.
pub(super) fn enable_edit_commands(registry: &mut CommandRegistry, editor: &Editor) {
    let document = editor.document();
    let ids = editor.selection.ids();
    let selected = !ids.is_empty();
    let layers = ids
        .iter()
        .any(|id| document.get(id).is_some_and(|node| node.parent.is_some()));
    for id in [CommandId::Copy, CommandId::Cut, CommandId::Duplicate] {
        registry.set_enabled(id, selected);
    }
    // Scenes are locked and renamed like layers; only layers are hidden.
    registry.set_enabled(CommandId::ToggleLocked, selected);
    registry.set_enabled(
        CommandId::ToggleHidden,
        !flag_targets(document, ids, |node| node.node_type() != NodeType::Artboard).is_empty(),
    );
    registry.set_enabled(
        CommandId::RenameLayer,
        editor
            .selection
            .single()
            .is_some_and(|id| document.get(id).is_some()),
    );
    name_edit_commands(registry, editor);
    for id in [
        CommandId::Group,
        CommandId::FrameSelection,
        CommandId::BringToFront,
        CommandId::BringForward,
        CommandId::SendBackward,
        CommandId::SendToBack,
    ] {
        registry.set_enabled(id, layers);
    }
    registry.set_enabled(
        CommandId::Ungroup,
        ids.iter().any(|id| is_group(document, id)),
    );
    registry.set_enabled(
        CommandId::FrameToGroup,
        ids.iter().any(|id| is_frame(document, id)),
    );
    let mask = mask_plan(document, ids);
    registry.set_enabled(CommandId::UseAsMask, mask.is_ok());
    let reason = mask.err().unwrap_or(SELECT_A_MASK);
    registry.set_disabled_reason(CommandId::UseAsMask, Some(reason.to_owned()));
    registry.set_enabled(
        CommandId::RemoveMask,
        !mask_groups(document, ids).is_empty(),
    );
    enable_point_commands(registry, editor);
    let convert = convert_reason(document, ids);
    registry.set_enabled(CommandId::ConvertToPath, convert.is_ok());
    registry.set_disabled_reason(
        CommandId::ConvertToPath,
        Some(convert.err().unwrap_or(CONVERT_NEEDS_A_SHAPE).to_owned()),
    );
}

/// Why Convert to path cannot run when nothing says better.
const CONVERT_NEEDS_A_SHAPE: &str =
    "Select a rectangle, ellipse, star or text to turn it into a path.";

/// Enables the commands for the points of a path: Edit points when one path
/// is selected (it leaves again while points are edited, and is named so),
/// and Close path and Open path while points are edited and one would do
/// something.
fn enable_point_commands(registry: &mut CommandRegistry, editor: &Editor) {
    let editing = editor.point_edit().is_some();
    let target = editor.points_target();
    registry.set_enabled(CommandId::EditPoints, editing || target.is_ok());
    registry.set_disabled_reason(
        CommandId::EditPoints,
        Some(target.err().unwrap_or(SELECT_A_PATH).to_owned()),
    );
    registry.set_label(
        CommandId::EditPoints,
        editing.then(|| "Finish editing points".to_owned()),
    );
    registry.set_enabled(CommandId::ClosePath, editor.can_close_path());
    registry.set_enabled(CommandId::OpenPath, editor.can_open_path());
    let (close, open) = if editing {
        (
            "Select a point of an open path with three points or more to close it.",
            "Select a point of a closed path, or two points next to each other, to open it.",
        )
    } else {
        (
            "Edit the points of a path to close it.",
            "Edit the points of a path to open it.",
        )
    };
    registry.set_disabled_reason(CommandId::ClosePath, Some(close.to_owned()));
    registry.set_disabled_reason(CommandId::OpenPath, Some(open.to_owned()));
}

/// Why Edit points cannot run when nothing says better.
const SELECT_A_PATH: &str = "Select one path to edit its points.";

/// Why Use as mask cannot run for a selection of no use to it.
const SELECT_A_MASK: &str = "Select the shape to use as the mask and the layers it should mask.";

/// Why Use as mask cannot run for a layer that already is a mask.
const ALREADY_A_MASK: &str = "This layer is already a mask. Use Remove mask to take it off.";

/// Why Use as mask cannot run when a mask is among the selected layers.
const A_SELECTED_LAYER_IS_A_MASK: &str =
    "One of the selected layers is already a mask. Use Remove mask to take it off.";

/// Why Use as mask cannot run for one layer that nothing is in front of.
const NOTHING_TO_MASK: &str = "Nothing is in front of this layer. The layer furthest back becomes the mask, so select it with the layers in front of it, or send it backward first.";

/// Names the commands that switch something after what they do to the
/// selection now: "Hide layer" or "Show layer", "Lock scene", "Rename
/// scene", and says why Rename cannot run in the same words. The command's
/// own name says it in general.
fn name_edit_commands(registry: &mut CommandRegistry, editor: &Editor) {
    let document = editor.document();
    let ids = editor.selection.ids();
    let scenes = !ids.is_empty()
        && ids.iter().all(|id| {
            document
                .get(id)
                .is_some_and(|node| node.node_type() == NodeType::Artboard)
        });
    let noun = match (scenes, ids.len() > 1) {
        (true, true) => "scenes",
        (true, false) => "scene",
        (false, true) => "layers",
        (false, false) => "layer",
    };
    let hideable = flag_targets(document, ids, |node| node.node_type() != NodeType::Artboard);
    let hidden = !hideable.is_empty()
        && hideable
            .iter()
            .all(|id| flag_of(document, id, |l| l.hidden));
    let held = flag_targets(document, ids, |_| true);
    let locked = !held.is_empty() && held.iter().all(|id| flag_of(document, id, |l| l.locked));
    registry.set_label(
        CommandId::ToggleHidden,
        Some(format!("{} {noun}", if hidden { "Show" } else { "Hide" })),
    );
    registry.set_label(
        CommandId::ToggleLocked,
        Some(format!("{} {noun}", if locked { "Unlock" } else { "Lock" })),
    );
    // Only one can be renamed, which is said for scenes as for layers.
    let (name, reason) = if scenes {
        ("Rename scene", "Select one scene to rename.")
    } else {
        ("Rename layer", "Select one layer to rename.")
    };
    registry.set_label(CommandId::RenameLayer, scenes.then(|| name.to_owned()));
    registry.set_disabled_reason(CommandId::RenameLayer, Some(reason.to_owned()));
}

/// Why the Edit commands cannot run when they cannot, for the tooltip of
/// their greyed-out lines in menus.
pub(super) fn explain_edit_commands(registry: &mut CommandRegistry) {
    for (id, reason) in [
        (CommandId::Cut, "Select something to cut."),
        (CommandId::Copy, "Select something to copy."),
        (CommandId::Duplicate, "Select something to duplicate."),
        (CommandId::Delete, "Select something to delete."),
        (CommandId::Group, "Select layers to put in a group."),
        (
            CommandId::Ungroup,
            "Select a group or a frame to take apart.",
        ),
        (
            CommandId::FrameSelection,
            "Select layers to put in a frame.",
        ),
        (
            CommandId::FrameToGroup,
            "Select a frame to turn into a group.",
        ),
        (CommandId::UseAsMask, SELECT_A_MASK),
        (
            CommandId::RemoveMask,
            "Select a mask, or the group it is in, to remove it.",
        ),
        (CommandId::BringToFront, "Select a layer to move."),
        (CommandId::BringForward, "Select a layer to move."),
        (CommandId::SendBackward, "Select a layer to move."),
        (CommandId::SendToBack, "Select a layer to move."),
        (CommandId::ToggleHidden, "Select a layer to hide or show."),
        (CommandId::ToggleLocked, "Select a layer to lock or unlock."),
        (CommandId::RenameLayer, "Select one layer to rename."),
        (CommandId::EditPoints, SELECT_A_PATH),
        (CommandId::ConvertToPath, CONVERT_NEEDS_A_SHAPE),
        (
            CommandId::ClosePath,
            "Edit the points of a path to close it.",
        ),
        (CommandId::OpenPath, "Edit the points of a path to open it."),
        (CommandId::SelectAll, "Add a scene first."),
        (CommandId::ZoomToFit, "Add a scene first."),
    ] {
        registry.set_disabled_reason(id, Some(reason.to_owned()));
    }
}

#[cfg(test)]
mod tests {
    use moshionly_core::io;

    use super::*;

    /// A scene with a backdrop, a card group (a sticker, a label, a
    /// spotlight mask group of a lamp and a floor, and a badge), a reveal
    /// mask group of a window and a photo, and a caption, back to front.
    fn masks() -> Document {
        io::parse(
            r##"{"format":"moshionly","version":1,"name":"Test","nodes":[
            {"id":"ab","parent":null,"index":"a0","type":"artboard","width":1000,"height":1000},
            {"id":"backdrop","parent":"ab","index":"a0","type":"rect"},
            {"id":"card","parent":"ab","index":"a1","type":"group"},
            {"id":"sticker","parent":"card","index":"a0","type":"rect"},
            {"id":"label","parent":"card","index":"a1","type":"ellipse"},
            {"id":"spotlight","parent":"card","index":"a2","type":"mask_group"},
            {"id":"lamp","parent":"spotlight","index":"a0","type":"ellipse"},
            {"id":"floor","parent":"spotlight","index":"a1","type":"rect"},
            {"id":"badge","parent":"card","index":"a3","type":"rect"},
            {"id":"reveal","parent":"ab","index":"a2","type":"mask_group"},
            {"id":"window","parent":"reveal","index":"a0","type":"ellipse"},
            {"id":"photo","parent":"reveal","index":"a1","type":"rect"},
            {"id":"caption","parent":"ab","index":"a3","type":"rect"}
            ]}"##,
        )
        .unwrap()
    }

    fn ids(names: &[&str]) -> Vec<NodeId> {
        names.iter().map(|name| NodeId::from(*name)).collect()
    }

    #[test]
    fn one_selected_layer_takes_the_layers_in_front_of_it_in_its_own_group() {
        let document = masks();
        let layers = |selected: &[&str]| mask_layers(&document, &ids(selected));
        // At the scene, and inside a group, and inside a mask group: what
        // is in front of it in the same parent, and nothing of other groups.
        assert_eq!(
            layers(&["backdrop"]),
            ids(&["backdrop", "card", "reveal", "caption"])
        );
        assert_eq!(layers(&["reveal"]), ids(&["reveal", "caption"]));
        assert_eq!(
            layers(&["sticker"]),
            ids(&["sticker", "label", "spotlight", "badge"])
        );
        assert_eq!(layers(&["label"]), ids(&["label", "spotlight", "badge"]));
        assert_eq!(layers(&["lamp"]), ids(&["lamp", "floor"]));
        // The front layer of its parent has nothing in front of it.
        assert_eq!(layers(&["caption"]), ids(&["caption"]));
        assert_eq!(layers(&["badge"]), ids(&["badge"]));
        assert_eq!(layers(&["floor"]), ids(&["floor"]));
    }

    #[test]
    fn several_selected_layers_are_the_mask_group_without_what_is_in_front() {
        let document = masks();
        let layers = |selected: &[&str]| mask_layers(&document, &ids(selected));
        // Just what was selected, from one parent or from several.
        assert_eq!(layers(&["label", "badge"]), ids(&["label", "badge"]));
        assert_eq!(layers(&["label", "caption"]), ids(&["label", "caption"]));
        // A layer inside a selected group goes with the group, and is no
        // layer alone: nothing in front of the group is taken.
        assert_eq!(layers(&["card", "label"]), ids(&["card"]));
        assert_eq!(layers(&["label", "card"]), ids(&["card"]));
        assert_eq!(
            layers(&["card", "sticker", "caption"]),
            ids(&["card", "caption"])
        );
        // A scene is no layer, alone or among layers, and nor is nothing.
        assert!(layers(&["ab"]).is_empty());
        assert!(layers(&["ab", "backdrop"]).is_empty());
        assert!(layers(&["backdrop", "ab"]).is_empty());
        assert!(layers(&["ghost"]).is_empty());
        assert!(layers(&[]).is_empty());
    }

    #[test]
    fn use_as_mask_runs_for_layers_to_mask_and_says_why_it_cannot_otherwise() {
        let document = masks();
        let plan = |selected: &[&str]| mask_plan(&document, &ids(selected));
        assert_eq!(plan(&["label"]), Ok(ids(&["label", "spotlight", "badge"])));
        assert_eq!(plan(&["label", "badge"]), Ok(ids(&["label", "badge"])));
        // A mask group is a layer like another: it is no mask layer.
        assert_eq!(plan(&["spotlight"]), Ok(ids(&["spotlight", "badge"])));
        assert_eq!(plan(&["reveal"]), Ok(ids(&["reveal", "caption"])));
        // Nothing in front: one layer alone says so, nothing else does.
        assert_eq!(plan(&["badge"]), Err(NOTHING_TO_MASK));
        assert_eq!(plan(&["floor"]), Err(NOTHING_TO_MASK));
        assert_eq!(plan(&["card", "label"]), Err(SELECT_A_MASK));
        assert_eq!(plan(&["ab"]), Err(SELECT_A_MASK));
        assert_eq!(plan(&[]), Err(SELECT_A_MASK));
        // A mask is not made a mask again, with the layers it masks or not.
        assert_eq!(plan(&["window"]), Err(ALREADY_A_MASK));
        assert_eq!(plan(&["lamp"]), Err(ALREADY_A_MASK));
        assert_eq!(plan(&["window", "photo"]), Err(A_SELECTED_LAYER_IS_A_MASK));
        assert_eq!(plan(&["lamp", "caption"]), Err(A_SELECTED_LAYER_IS_A_MASK));
    }

    #[test]
    fn remove_mask_finds_the_mask_group_of_a_group_or_of_its_mask() {
        let document = masks();
        let groups = |selected: &[&str]| mask_groups(&document, &ids(selected));
        // The mask group itself, or its mask, wherever it is.
        assert_eq!(groups(&["reveal"]), ids(&["reveal"]));
        assert_eq!(groups(&["window"]), ids(&["reveal"]));
        assert_eq!(groups(&["spotlight"]), ids(&["spotlight"]));
        assert_eq!(groups(&["lamp"]), ids(&["spotlight"]));
        // What the mask shows is no mask, nor is a plain group or its first
        // layer, nor a scene.
        assert!(groups(&["photo"]).is_empty());
        assert!(groups(&["floor"]).is_empty());
        assert!(groups(&["card"]).is_empty());
        assert!(groups(&["sticker"]).is_empty());
        assert!(groups(&["ab"]).is_empty());
        assert!(groups(&[]).is_empty());
        // A group once, though its mask and the group are both selected;
        // two groups when two are asked for; the others are let be.
        assert_eq!(groups(&["window", "photo"]), ids(&["reveal"]));
        assert_eq!(groups(&["reveal", "window"]), ids(&["reveal"]));
        assert_eq!(groups(&["window", "lamp"]), ids(&["reveal", "spotlight"]));
        assert_eq!(groups(&["caption", "reveal"]), ids(&["reveal"]));
    }

    #[test]
    fn selected_layers_move_in_the_stacking_order_as_a_block() {
        let document = io::parse(
            r##"{"format":"moshionly","version":1,"name":"Test","nodes":[
            {"id":"ab","parent":null,"index":"a0","type":"artboard"},
            {"id":"a","parent":"ab","index":"a0","type":"rect"},
            {"id":"b","parent":"ab","index":"a1","type":"rect"},
            {"id":"c","parent":"ab","index":"a2","type":"rect"},
            {"id":"d","parent":"ab","index":"a3","type":"rect"}
            ]}"##,
        )
        .unwrap();
        let order = |selected: &[&str], step: Reorder| -> Vec<String> {
            let ids: Vec<NodeId> = selected.iter().map(|id| NodeId::from(*id)).collect();
            let mut moved = document.clone();
            moved.apply(&reorder_edits(&document, &ids, step)).unwrap();
            moved
                .children(&NodeId::from("ab"), Family::Layer)
                .iter()
                .map(|id| id.to_string())
                .collect()
        };
        // Already at the front or the back: nothing changes.
        assert_eq!(order(&["c", "d"], Reorder::Forward), ["a", "b", "c", "d"]);
        assert_eq!(order(&["a", "b"], Reorder::Backward), ["a", "b", "c", "d"]);
        // A block moves one step together.
        assert_eq!(order(&["a", "b"], Reorder::Forward), ["c", "a", "b", "d"]);
        assert_eq!(order(&["c", "d"], Reorder::Backward), ["a", "c", "d", "b"]);
        // Apart, each moves one step; the front one stays at the front.
        assert_eq!(order(&["b", "d"], Reorder::Forward), ["a", "c", "b", "d"]);
        assert_eq!(order(&["a", "c"], Reorder::Backward), ["a", "c", "b", "d"]);
        // All the way keeps their order.
        assert_eq!(order(&["a", "c"], Reorder::ToFront), ["b", "d", "a", "c"]);
        assert_eq!(order(&["b", "d"], Reorder::ToBack), ["b", "d", "a", "c"]);
    }

    /// An editor on a scene with a few layers, one hidden and one locked.
    fn small_editor() -> Editor {
        let document = io::parse(
            r##"{"format":"moshionly","version":1,"name":"Test","nodes":[
            {"id":"ab","parent":null,"index":"a0","type":"artboard","width":1000,"height":1000},
            {"id":"a","parent":"ab","index":"a0","type":"rect","x":10,"y":20,"width":100,"height":50},
            {"id":"b","parent":"ab","index":"a1","type":"rect","x":210,"y":20,"width":100,"height":50,
             "hidden":true},
            {"id":"g","parent":"ab","index":"a2","type":"group","x":0,"y":200,"width":40,"height":40,
             "locked":true},
            {"id":"c","parent":"g","index":"a0","type":"rect","x":5,"y":5,"width":10,"height":10}
            ]}"##,
        )
        .unwrap();
        Editor::new(
            moshionly_agent::SessionHandle::from_document(document),
            moshionly_render::Renderer::new(
                moshionly_render::FontLibrary::bundled(),
                moshionly_render::AssetLoader::default(),
            ),
        )
    }

    #[test]
    fn pasted_layers_are_centred_on_the_point_as_one_block() {
        let editor = small_editor();
        let ids: Vec<NodeId> = ["a", "b", "g", "c"].map(NodeId::from).to_vec();
        let mut nodes = clipboard::copied_nodes(editor.document(), &ids);
        // The box around a, b and g is 0 to 310 across and 20 to 240 down,
        // centred on (155, 130): it moves by (345, 270) to centre on this.
        centre_on(&mut nodes, Pos2::new(500.2, 399.8));
        let at = |id: &str| {
            let node = nodes.iter().find(|node| node.id.as_str() == id).unwrap();
            let layer = node.layer().unwrap();
            (layer.x, layer.y)
        };
        assert_eq!(at("a"), (355.0, 290.0));
        assert_eq!(at("b"), (555.0, 290.0));
        assert_eq!(at("g"), (345.0, 470.0));
        // What is inside a copied group stays where it is inside it.
        assert_eq!(at("c"), (5.0, 5.0));
    }

    #[test]
    fn scenes_are_left_for_the_row_they_are_pasted_in() {
        let editor = small_editor();
        let mut nodes = clipboard::copied_nodes(editor.document(), &[NodeId::from("ab")]);
        let before: Vec<(f64, f64)> = nodes
            .iter()
            .map(|node| (node.layer().unwrap().x, node.layer().unwrap().y))
            .collect();
        centre_on(&mut nodes, Pos2::new(900.0, 900.0));
        let after: Vec<(f64, f64)> = nodes
            .iter()
            .map(|node| (node.layer().unwrap().x, node.layer().unwrap().y))
            .collect();
        // Only the scene's layers could move, and they are inside it.
        assert_eq!(before, after);
    }

    #[test]
    fn hide_lock_and_rename_follow_the_selection() {
        let mut editor = small_editor();
        let mut registry = CommandRegistry::new();
        let mut check = |editor: &mut Editor, ids: &[&str]| {
            editor.selection.set(ids.iter().map(|id| NodeId::from(*id)));
            enable_edit_commands(&mut registry, editor);
            let on = |id| registry.is_enabled(id);
            (
                on(CommandId::ToggleHidden),
                on(CommandId::ToggleLocked),
                on(CommandId::RenameLayer),
                registry.label(CommandId::ToggleHidden).to_owned(),
                registry.label(CommandId::ToggleLocked).to_owned(),
                registry.label(CommandId::RenameLayer).to_owned(),
            )
        };
        let line = |hide: &str, lock: &str, rename: &str, enabled: (bool, bool, bool)| {
            (
                enabled.0,
                enabled.1,
                enabled.2,
                hide.to_owned(),
                lock.to_owned(),
                rename.to_owned(),
            )
        };
        // Nothing selected: nothing to do, the names say it in general.
        assert_eq!(
            check(&mut editor, &[]),
            line(
                "Hide layer",
                "Lock layer",
                "Rename layer",
                (false, false, false)
            )
        );
        // One shown, unlocked layer.
        assert_eq!(
            check(&mut editor, &["a"]),
            line(
                "Hide layer",
                "Lock layer",
                "Rename layer",
                (true, true, true)
            )
        );
        // A hidden one is shown again; a locked one unlocked.
        assert_eq!(
            check(&mut editor, &["b"]),
            line(
                "Show layer",
                "Lock layer",
                "Rename layer",
                (true, true, true)
            )
        );
        assert_eq!(
            check(&mut editor, &["g"]),
            line(
                "Hide layer",
                "Unlock layer",
                "Rename layer",
                (true, true, true)
            )
        );
        // Several are named in the plural, and switch off only when all are.
        assert_eq!(
            check(&mut editor, &["a", "b"]),
            line(
                "Hide layers",
                "Lock layers",
                "Rename layer",
                (true, true, false)
            )
        );
        // A scene is locked and renamed but never hidden.
        assert_eq!(
            check(&mut editor, &["ab"]),
            line(
                "Hide scene",
                "Lock scene",
                "Rename scene",
                (false, true, true)
            )
        );
    }

    #[test]
    fn rename_is_about_scenes_when_only_scenes_are_selected() {
        let document = io::parse(
            r##"{"format":"moshionly","version":1,"name":"Test","nodes":[
            {"id":"one","parent":null,"index":"a0","type":"artboard","width":100,"height":100},
            {"id":"two","parent":null,"index":"a1","type":"artboard","width":100,"height":100},
            {"id":"a","parent":"one","index":"a0","type":"rect"},
            {"id":"b","parent":"one","index":"a1","type":"rect"}
            ]}"##,
        )
        .unwrap();
        let mut editor = Editor::new(
            moshionly_agent::SessionHandle::from_document(document),
            moshionly_render::Renderer::new(
                moshionly_render::FontLibrary::bundled(),
                moshionly_render::AssetLoader::default(),
            ),
        );
        let mut registry = CommandRegistry::new();
        explain_edit_commands(&mut registry);
        let mut says = |ids: &[&str]| {
            editor.selection.set(ids.iter().map(|id| NodeId::from(*id)));
            enable_edit_commands(&mut registry, &editor);
            (
                registry.is_enabled(CommandId::RenameLayer),
                registry.label(CommandId::RenameLayer).to_owned(),
                registry
                    .disabled_reason(CommandId::RenameLayer)
                    .map(str::to_owned),
            )
        };
        let reason = |text: &str| Some(text.to_owned());
        // One scene can be renamed.
        assert_eq!(says(&["one"]), (true, "Rename scene".to_owned(), None));
        // Several cannot, and it is the scenes that are too many.
        assert_eq!(
            says(&["one", "two"]),
            (
                false,
                "Rename scene".to_owned(),
                reason("Select one scene to rename.")
            )
        );
        // Layers, alone or with a scene, are layers.
        for ids in [&["a", "b"][..], &["one", "a"][..], &[][..]] {
            assert_eq!(
                says(ids),
                (
                    false,
                    "Rename layer".to_owned(),
                    reason("Select one layer to rename.")
                ),
                "{ids:?}"
            );
        }
    }

    #[test]
    fn layers_are_pasted_beside_the_selection_or_into_a_container() {
        let document = io::parse(
            r##"{"format":"moshionly","version":1,"name":"Test","nodes":[
            {"id":"ab","parent":null,"index":"a0","type":"artboard"},
            {"id":"g","parent":"ab","index":"a0","type":"group"},
            {"id":"r","parent":"g","index":"a0","type":"rect"}
            ]}"##,
        )
        .unwrap();
        let session = moshionly_agent::SessionHandle::from_document(document.clone());
        let mut editor = Editor::new(
            session,
            moshionly_render::Renderer::new(
                moshionly_render::FontLibrary::bundled(),
                moshionly_render::AssetLoader::default(),
            ),
        );
        assert_eq!(
            paste_target(&document, &editor, &[]),
            (Some(NodeId::from("ab")), Place::Last)
        );
        editor.selection.select(NodeId::from("r"));
        assert_eq!(
            paste_target(&document, &editor, &[]),
            (Some(NodeId::from("g")), Place::After(NodeId::from("r")))
        );
        editor.selection.select(NodeId::from("g"));
        assert_eq!(
            paste_target(&document, &editor, &[]),
            (Some(NodeId::from("g")), Place::Last)
        );
        let mut registry = CommandRegistry::new();
        enable_edit_commands(&mut registry, &editor);
        assert!(registry.is_enabled(CommandId::Ungroup));
        editor.selection.select(NodeId::from("ab"));
        enable_edit_commands(&mut registry, &editor);
        assert!(!registry.is_enabled(CommandId::Ungroup));
        assert!(
            !registry.is_enabled(CommandId::Group),
            "artboards are not grouped"
        );
        assert!(registry.is_enabled(CommandId::Copy));
    }

    #[test]
    fn what_cannot_go_inside_a_main_is_pasted_beside_it() {
        // Badge holds an instance of Card; "chip" is an instance of Badge,
        // so it shows Card too.
        let document = io::parse(
            r##"{"format":"moshionly","version":2,"name":"Test","nodes":[
            {"id":"ab","parent":null,"index":"a0","type":"artboard"},
            {"id":"card","parent":"ab","index":"a0","type":"component"},
            {"id":"r","parent":"card","index":"a0","type":"rect"},
            {"id":"badge","parent":"ab","index":"a1","type":"component"},
            {"id":"inner","parent":"badge","index":"a0","type":"instance","component":"card"},
            {"id":"chip","parent":"ab","index":"a2","type":"instance","component":"badge"},
            {"id":"ab2","parent":null,"index":"a1","type":"artboard"},
            {"id":"far","parent":"ab2","index":"a0","type":"instance","component":"card"}
            ]}"##,
        )
        .unwrap();
        let session = moshionly_agent::SessionHandle::from_document(document.clone());
        let mut editor = Editor::new(
            session,
            moshionly_render::Renderer::new(
                moshionly_render::FontLibrary::bundled(),
                moshionly_render::AssetLoader::default(),
            ),
        );
        let copied = |ids: &[&str]| -> Vec<Node> {
            let ids: Vec<NodeId> = ids.iter().map(|id| NodeId::from(*id)).collect();
            clipboard::copied_nodes(&document, &ids)
        };
        let beside_card = (Some(NodeId::from("ab")), Place::After(NodeId::from("card")));
        let beside_badge = (
            Some(NodeId::from("ab")),
            Place::After(NodeId::from("badge")),
        );
        for selected in ["card", "r"] {
            editor.selection.select(NodeId::from(selected));
            // A main, or an instance that shows the card, directly or
            // through the badge, would show the card inside itself.
            for clash in [
                &["card"][..],
                &["badge"],
                &["inner"],
                &["chip"],
                &["r", "chip"],
            ] {
                assert_eq!(
                    paste_target(&document, &editor, &copied(clash)),
                    beside_card,
                    "{clash:?} with {selected} selected"
                );
            }
        }
        // Anything else goes where the selection says.
        editor.selection.select(NodeId::from("card"));
        assert_eq!(
            paste_target(&document, &editor, &copied(&["r"])),
            (Some(NodeId::from("card")), Place::Last)
        );
        editor.selection.select(NodeId::from("r"));
        assert_eq!(
            paste_target(&document, &editor, &copied(&["r"])),
            (Some(NodeId::from("card")), Place::After(NodeId::from("r")))
        );
        // An instance of the card may go inside the badge, but not one of
        // the badge itself.
        editor.selection.select(NodeId::from("badge"));
        assert_eq!(
            paste_target(&document, &editor, &copied(&["inner"])),
            (Some(NodeId::from("badge")), Place::Last)
        );
        assert_eq!(
            paste_target(&document, &editor, &copied(&["chip"])),
            beside_badge
        );
        // Only instances that show the main are worth a word.
        assert!(shows_its_target_main(
            &document,
            &editor,
            &copied(&["chip"])
        ));
        assert!(!shows_its_target_main(
            &document,
            &editor,
            &copied(&["inner"])
        ));
        assert!(!shows_its_target_main(
            &document,
            &editor,
            &copied(&["badge"])
        ));
        editor.selection.select(NodeId::from("r"));
        assert!(shows_its_target_main(
            &document,
            &editor,
            &copied(&["inner"])
        ));
        assert!(shows_its_target_main(
            &document,
            &editor,
            &copied(&["r", "chip"])
        ));
        assert!(!shows_its_target_main(&document, &editor, &copied(&["r"])));
        // A whole scene holding an instance of the card goes in the row of
        // scenes, not next to the card: nothing to say.
        assert!(!shows_its_target_main(
            &document,
            &editor,
            &copied(&["ab2"])
        ));
        assert!(shows_its_target_main(&document, &editor, &copied(&["far"])));
        assert!(!shows_its_target_main(
            &document,
            &editor,
            &copied(&["card"])
        ));
        assert!(!shows_its_target_main(
            &document,
            &editor,
            &copied(&["badge"])
        ));
    }
}
