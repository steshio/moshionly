//! The selection, and the rules that decide what a click selects.
//!
//! Groups behave as in Figma. A click selects the outermost group below the
//! artboard; once something inside a group is selected, clicks pick among
//! that group's children. A double-click goes one level into the selected
//! group, and ⌘-click picks the deepest layer under the pointer at once.
//! Locked layers, and everything inside them, cannot be picked on the
//! canvas: a click passes through them to what is behind.
//!
//! A copy of a component (an instance) is one layer, like a group, until it
//! is gone into: a double-click on a selected copy selects the layer inside
//! it under the pointer, and the selection is then *inside* the copy
//! ([`Selection::inside`]). The ids selected there are the layers of the
//! main component; edits to them are changes of this copy only (its
//! overrides), and clicks pick among the main's layers the way they pick
//! among a group's.

use moshionly_core::{Document, Family, NodeId};

/// The selected nodes, in the order they were selected.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Selection {
    ids: Vec<NodeId>,
    /// The copy of a component the selected layers are inside of, when they
    /// are the main's layers seen through one of its copies.
    inside: Option<NodeId>,
}

/// What a click found: a layer, and the copy of a component it is a layer
/// of when the click went into one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Picked {
    /// The layer.
    pub id: NodeId,
    /// The instance whose main the layer is in, when it was picked inside
    /// an instance.
    pub inside: Option<NodeId>,
}

impl Picked {
    /// A layer outside every copy being gone into.
    pub fn plain(id: NodeId) -> Self {
        Self { id, inside: None }
    }
}

impl Selection {
    /// Nothing selected.
    pub fn new() -> Self {
        Self::default()
    }

    /// The selected ids, oldest first.
    pub fn ids(&self) -> &[NodeId] {
        &self.ids
    }

    /// Whether nothing is selected.
    pub fn is_empty(&self) -> bool {
        self.ids.is_empty()
    }

    /// How many nodes are selected.
    pub fn len(&self) -> usize {
        self.ids.len()
    }

    /// Whether `id` is selected.
    pub fn contains(&self, id: &NodeId) -> bool {
        self.ids.contains(id)
    }

    /// The one selected node, when exactly one is.
    pub fn single(&self) -> Option<&NodeId> {
        match self.ids.as_slice() {
            [only] => Some(only),
            _ => None,
        }
    }

    /// The copy of a component the selected layers are inside of: they are
    /// layers of its main, and what is changed on them is changed in this
    /// copy only. `None` for an ordinary selection.
    pub fn inside(&self) -> Option<&NodeId> {
        self.inside.as_ref()
    }

    /// Lets go of a selection that was inside a copy: what is selected
    /// next is not.
    fn leave(&mut self) {
        if self.inside.take().is_some() {
            self.ids.clear();
        }
    }

    /// Selects exactly these nodes. Repeats are dropped.
    pub fn set(&mut self, ids: impl IntoIterator<Item = NodeId>) {
        self.inside = None;
        self.ids.clear();
        for id in ids {
            if !self.ids.contains(&id) {
                self.ids.push(id);
            }
        }
    }

    /// Selects exactly these layers of the main component of `instance`,
    /// seen inside that copy. Repeats are dropped.
    pub fn select_inside(&mut self, instance: NodeId, ids: impl IntoIterator<Item = NodeId>) {
        self.set(ids);
        self.inside = Some(instance);
    }

    /// Selects what a click found.
    pub fn select_picked(&mut self, picked: Picked) {
        match picked.inside {
            Some(instance) => self.select_inside(instance, [picked.id]),
            None => self.select(picked.id),
        }
    }

    /// Adds what a click found when it is not selected and removes it when
    /// it is, as shift-click does. Layers inside a copy only go with other
    /// layers of the same copy.
    pub fn toggle_picked(&mut self, picked: Picked) {
        match picked.inside {
            Some(instance) if self.inside.as_ref() == Some(&instance) => {
                self.toggle_id(picked.id);
            }
            Some(instance) => self.select_inside(instance, [picked.id]),
            None => self.toggle(picked.id),
        }
    }

    /// Selects only `id`.
    pub fn select(&mut self, id: NodeId) {
        self.set([id]);
    }

    /// Adds `id` when it is not selected and removes it when it is: what
    /// shift-click does. A selection inside a copy is let go of first.
    pub fn toggle(&mut self, id: NodeId) {
        self.leave();
        self.toggle_id(id);
    }

    fn toggle_id(&mut self, id: NodeId) {
        if let Some(at) = self.ids.iter().position(|selected| *selected == id) {
            self.ids.remove(at);
        } else {
            self.ids.push(id);
        }
    }

    /// Adds nodes that are not selected yet. A selection inside a copy is
    /// let go of first.
    pub fn extend(&mut self, ids: impl IntoIterator<Item = NodeId>) {
        self.leave();
        for id in ids {
            if !self.ids.contains(&id) {
                self.ids.push(id);
            }
        }
    }

    /// Selects nothing.
    pub fn clear(&mut self) {
        self.inside = None;
        self.ids.clear();
    }

    /// Drops nodes that are not in `document` any more, or are not layers,
    /// and, inside a copy, those that are not layers of its main
    /// component any more. Going into a copy that is gone, or is not one
    /// any more, ends too. Returns whether anything was dropped.
    pub fn retain_existing(&mut self, document: &Document) -> bool {
        let before = (self.ids.len(), self.inside.clone());
        self.ids
            .retain(|id| document.get(id).is_some_and(|node| node.is_layer()));
        if let Some(instance) = &self.inside {
            let main = document.get(instance).and_then(|node| node.component());
            match main {
                Some(main) => self
                    .ids
                    .retain(|id| id != main && document.is_ancestor(main, id)),
                None => self.ids.clear(),
            }
            if main.is_none() || self.ids.is_empty() {
                self.inside = None;
            }
        }
        (self.ids.len(), self.inside.clone()) != before
    }

    /// Whether `id` is a layer inside the main component of the copy being
    /// gone into.
    pub fn is_inside_layer(&self, document: &Document, id: &NodeId) -> bool {
        let Some(instance) = &self.inside else {
            return false;
        };
        let main = document.get(instance).and_then(|node| node.component());
        main.is_some_and(|main| id != main && document.is_ancestor(main, id))
    }
}

/// How a click on a layer chooses what to select.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pick {
    /// A plain click: the outermost group, or a sibling of the selection
    /// inside a group that is already open.
    Normal,
    /// A ⌘-click: the deepest layer under the pointer.
    Deep,
    /// A double-click: one level into the selected group.
    EnterGroup,
}

/// The nodes from the artboard down to `leaf`: artboard first, `leaf` last.
pub fn path_to(document: &Document, leaf: &NodeId) -> Vec<NodeId> {
    let mut path: Vec<NodeId> = document
        .ancestors(leaf)
        .map(|node| node.id.clone())
        .collect();
    path.reverse();
    path.push(leaf.clone());
    path
}

/// Whether `id` or anything above it below the artboard is locked, which
/// keeps it from being picked on the canvas.
pub fn is_locked(document: &Document, id: &NodeId) -> bool {
    let locked = |id: &NodeId| {
        document
            .get(id)
            .and_then(|node| node.layer())
            .is_some_and(|layer| layer.locked)
    };
    path_to(document, id)
        .iter()
        .skip(1) // An artboard's lock does not stop picking its layers.
        .any(locked)
}

/// Whether `id` stays where it is when the selection is moved, resized or
/// turned: it is locked itself (an artboard too), or something above it
/// below the artboard is. A locked artboard holds only itself: its layers
/// can still be picked and moved.
pub fn is_held(document: &Document, id: &NodeId) -> bool {
    let own = document
        .get(id)
        .and_then(|node| node.layer())
        .is_some_and(|layer| layer.locked);
    own || is_locked(document, id)
}

/// Whether `id` or anything above it below the artboard is hidden: it is
/// not drawn, so nothing on the canvas picks it.
pub fn is_hidden(document: &Document, id: &NodeId) -> bool {
    let hidden = |id: &NodeId| {
        document
            .get(id)
            .and_then(|node| node.layer())
            .is_some_and(|layer| layer.hidden)
    };
    path_to(document, id).iter().skip(1).any(hidden)
}

/// Whether the canvas may pick `id` (by a marquee, or with select all):
/// it is neither locked nor hidden.
pub fn is_pickable(document: &Document, id: &NodeId) -> bool {
    !is_locked(document, id) && !is_hidden(document, id)
}

/// What a click on the layer `leaf` selects, given what is selected now.
///
/// `leaf` is the frontmost layer drawn under the pointer, as hit testing
/// finds it. The result is never the artboard itself: artboards are
/// selected by their name or in the layer list. `None` when `leaf` is not a
/// layer in the document or cannot be picked because it is locked.
pub fn pick(
    document: &Document,
    leaf: &NodeId,
    selection: &[NodeId],
    mode: Pick,
) -> Option<NodeId> {
    let node = document.get(leaf)?;
    if !node.is_layer() || node.parent.is_none() || is_locked(document, leaf) {
        return None;
    }
    pick_on(document, &path_to(document, leaf), selection, mode)
}

/// What a click on the layer `leaf` of the main component `main` selects,
/// as [`pick`] does for a layer on an artboard, with the main in the
/// place of the artboard: `selection` is the layers of the main selected
/// now. `None` when `leaf` is not inside `main` or is locked, or is below
/// a layer that is.
pub fn pick_inside(
    document: &Document,
    main: &NodeId,
    leaf: &NodeId,
    selection: &[NodeId],
    mode: Pick,
) -> Option<NodeId> {
    let node = document.get(leaf)?;
    if !node.is_layer() || leaf == main || !document.is_ancestor(main, leaf) {
        return None;
    }
    // From the main (standing in for the artboard) down to the leaf.
    let mut path: Vec<NodeId> = document
        .ancestors(leaf)
        .take_while(|above| above.id != *main)
        .map(|above| above.id.clone())
        .collect();
    path.push(main.clone());
    path.reverse();
    path.push(leaf.clone());
    let locked = |id: &NodeId| {
        document
            .get(id)
            .and_then(|node| node.layer())
            .is_some_and(|layer| layer.locked)
    };
    if path.iter().skip(1).any(locked) {
        return None;
    }
    pick_on(document, &path, selection, mode)
}

/// What a click picks along `path`, the nodes from the artboard (or the
/// main component) down to the layer that was hit.
fn pick_on(
    document: &Document,
    path: &[NodeId],
    selection: &[NodeId],
    mode: Pick,
) -> Option<NodeId> {
    let leaf = path.last()?;
    // `path[0]` is the artboard, `path[1]` the outermost layer.
    let after = |at: usize| path.get(at + 1).cloned();
    match mode {
        Pick::Deep => Some(leaf.clone()),
        Pick::EnterGroup => {
            // The selected node on the path that is nearest the leaf.
            let entered = path
                .iter()
                .enumerate()
                .skip(1)
                .rev()
                .find(|(_, id)| selection.contains(id) && *id != leaf)
                .map(|(at, _)| at);
            match entered {
                Some(at) => after(at),
                None => pick_on(document, path, selection, Pick::Normal),
            }
        }
        Pick::Normal => {
            // The containers the selection is in are open: a click picks
            // the child of the deepest open container on the path.
            let open = |id: &NodeId| {
                selection
                    .iter()
                    .any(|selected| document.is_ancestor(id, selected))
            };
            let deepest = path
                .iter()
                .enumerate()
                .take(path.len() - 1)
                .rev()
                .find(|(at, id)| *at == 0 || open(id))
                .map_or(0, |(at, _)| at);
            after(deepest)
        }
    }
}

/// The layers a marquee picks among: the children of the artboard, front
/// to back. Locked and hidden layers are left out.
pub fn marquee_candidates(document: &Document, artboard: &NodeId) -> Vec<NodeId> {
    document
        .children(artboard, Family::Layer)
        .iter()
        .rev()
        .filter(|id| is_pickable(document, id))
        .cloned()
        .collect()
}

/// The layers directly in `artboard` that can be picked, back to front.
pub fn top_level(document: &Document, artboard: &NodeId) -> Vec<NodeId> {
    document
        .children(artboard, Family::Layer)
        .iter()
        .filter(|id| is_pickable(document, id))
        .cloned()
        .collect()
}

/// What "select all" selects: the siblings of the selection, or the top
/// level of `artboard` when nothing below an artboard is selected.
pub fn select_all(
    document: &Document,
    selection: &[NodeId],
    artboard: Option<&NodeId>,
) -> Vec<NodeId> {
    let parent = selection
        .first()
        .and_then(|id| document.get(id))
        .and_then(|node| node.parent.clone());
    match parent {
        Some(parent) => document
            .children(&parent, Family::Layer)
            .iter()
            .filter(|id| is_pickable(document, id))
            .cloned()
            .collect(),
        None => match (selection.is_empty(), artboard) {
            // Artboards selected: select every artboard.
            (false, _) => document.artboards().to_vec(),
            (true, Some(artboard)) => top_level(document, artboard),
            (true, None) => Vec::new(),
        },
    }
}

#[cfg(test)]
mod tests {
    use moshionly_core::io;

    use super::*;

    /// An artboard holding a card group (with a nested badge group) and a
    /// loose rect; a second artboard with one rect.
    fn document() -> Document {
        io::parse(
            r##"{"format":"moshionly","version":1,"name":"Test","nodes":[
            {"id":"ab","parent":null,"index":"a0","type":"artboard"},
            {"id":"card","parent":"ab","index":"a0","type":"group"},
            {"id":"bg","parent":"card","index":"a0","type":"rect"},
            {"id":"badge","parent":"card","index":"a1","type":"group"},
            {"id":"dot","parent":"badge","index":"a0","type":"ellipse"},
            {"id":"loose","parent":"ab","index":"a1","type":"rect"},
            {"id":"ab2","parent":null,"index":"a1","type":"artboard","x":2000},
            {"id":"other","parent":"ab2","index":"a0","type":"rect"}
            ]}"##,
        )
        .unwrap()
    }

    /// An artboard with a loose rect, a main component with a title and a
    /// group holding a locked rect, and a copy of the main.
    fn document_with_a_copy() -> Document {
        io::parse(
            r##"{"format":"moshionly","version":6,"name":"Test","nodes":[
            {"id":"ab","parent":null,"index":"a0","type":"artboard"},
            {"id":"loose","parent":"ab","index":"a1","type":"rect"},
            {"id":"main","parent":"ab","index":"a2","type":"component","width":100,"height":100},
            {"id":"title","parent":"main","index":"a0","type":"text","content":"Hi"},
            {"id":"stack","parent":"main","index":"a1","type":"group"},
            {"id":"lid","parent":"stack","index":"a0","type":"rect","locked":true},
            {"id":"copy","parent":"ab","index":"a3","type":"instance","component":"main","width":100,"height":100}
            ]}"##,
        )
        .unwrap()
    }

    fn id(text: &str) -> NodeId {
        NodeId::from(text)
    }

    fn ids(texts: &[&str]) -> Vec<NodeId> {
        texts.iter().map(|text| id(text)).collect()
    }

    #[test]
    fn a_click_picks_the_outermost_group() {
        let doc = document();
        assert_eq!(pick(&doc, &id("dot"), &[], Pick::Normal), Some(id("card")));
        assert_eq!(pick(&doc, &id("bg"), &[], Pick::Normal), Some(id("card")));
        assert_eq!(
            pick(&doc, &id("loose"), &[], Pick::Normal),
            Some(id("loose"))
        );
        // Selecting the group itself does not open it.
        assert_eq!(
            pick(&doc, &id("dot"), &ids(&["card"]), Pick::Normal),
            Some(id("card"))
        );
    }

    #[test]
    fn inside_an_open_group_clicks_pick_siblings() {
        let doc = document();
        // With the background of the card selected, the card is open.
        assert_eq!(
            pick(&doc, &id("dot"), &ids(&["bg"]), Pick::Normal),
            Some(id("badge"))
        );
        // With the dot selected, both the card and the badge are open.
        assert_eq!(
            pick(&doc, &id("dot"), &ids(&["dot"]), Pick::Normal),
            Some(id("dot"))
        );
        assert_eq!(
            pick(&doc, &id("bg"), &ids(&["dot"]), Pick::Normal),
            Some(id("bg"))
        );
        // Something outside the open group is picked from the top again.
        assert_eq!(
            pick(&doc, &id("loose"), &ids(&["dot"]), Pick::Normal),
            Some(id("loose"))
        );
        assert_eq!(
            pick(&doc, &id("other"), &ids(&["dot"]), Pick::Normal),
            Some(id("other"))
        );
    }

    #[test]
    fn a_double_click_goes_one_level_in() {
        let doc = document();
        assert_eq!(
            pick(&doc, &id("dot"), &ids(&["card"]), Pick::EnterGroup),
            Some(id("badge"))
        );
        assert_eq!(
            pick(&doc, &id("dot"), &ids(&["badge"]), Pick::EnterGroup),
            Some(id("dot"))
        );
        // At the bottom it stays on the leaf.
        assert_eq!(
            pick(&doc, &id("dot"), &ids(&["dot"]), Pick::EnterGroup),
            Some(id("dot"))
        );
        // With nothing selected it acts as a click.
        assert_eq!(
            pick(&doc, &id("dot"), &[], Pick::EnterGroup),
            Some(id("card"))
        );
    }

    #[test]
    fn command_click_picks_the_deepest_layer() {
        let doc = document();
        assert_eq!(pick(&doc, &id("dot"), &[], Pick::Deep), Some(id("dot")));
        assert_eq!(pick(&doc, &id("ab"), &[], Pick::Normal), None);
        assert_eq!(pick(&doc, &id("nothing"), &[], Pick::Normal), None);
    }

    #[test]
    fn locked_layers_and_their_contents_cannot_be_picked() {
        let mut doc = document();
        doc.apply(&[moshionly_core::Edit::set("badge", "locked", true)])
            .unwrap();
        assert!(is_locked(&doc, &id("dot")));
        assert!(!is_locked(&doc, &id("bg")));
        assert_eq!(pick(&doc, &id("dot"), &[], Pick::Normal), None);
        assert_eq!(pick(&doc, &id("dot"), &[], Pick::Deep), None);
        assert_eq!(pick(&doc, &id("bg"), &[], Pick::Normal), Some(id("card")));
        // A locked artboard still lets its layers be picked, but holds
        // itself in place.
        doc.apply(&[moshionly_core::Edit::set("ab2", "locked", true)])
            .unwrap();
        assert_eq!(
            pick(&doc, &id("other"), &[], Pick::Normal),
            Some(id("other"))
        );
        assert!(is_held(&doc, &id("ab2")));
        assert!(!is_held(&doc, &id("other")));
        assert!(is_held(&doc, &id("dot")), "inside the locked badge");
    }

    #[test]
    fn hidden_layers_are_not_picked_by_select_all_or_a_marquee() {
        let mut doc = document();
        doc.apply(&[moshionly_core::Edit::set("loose", "hidden", true)])
            .unwrap();
        assert!(is_hidden(&doc, &id("loose")));
        assert!(!is_pickable(&doc, &id("loose")));
        assert_eq!(select_all(&doc, &[], Some(&id("ab"))), ids(&["card"]));
        assert_eq!(select_all(&doc, &ids(&["card"]), None), ids(&["card"]));
        assert_eq!(marquee_candidates(&doc, &id("ab")), ids(&["card"]));
        // Inside a hidden group, too.
        doc.apply(&[moshionly_core::Edit::set("badge", "hidden", true)])
            .unwrap();
        assert!(is_hidden(&doc, &id("dot")));
        assert_eq!(select_all(&doc, &ids(&["bg"]), None), ids(&["bg"]));
    }

    #[test]
    fn the_selection_toggles_and_forgets_removed_nodes() {
        let mut selection = Selection::new();
        selection.set(ids(&["card", "loose", "card"]));
        assert_eq!(selection.ids(), ids(&["card", "loose"]));
        selection.toggle(id("card"));
        assert_eq!(selection.single(), Some(&id("loose")));
        selection.toggle(id("bg"));
        assert_eq!(selection.len(), 2);

        let mut doc = document();
        doc.apply(&[moshionly_core::Edit::remove("loose")]).unwrap();
        assert!(selection.retain_existing(&doc));
        assert_eq!(selection.ids(), ids(&["bg"]));
        assert!(!selection.retain_existing(&doc));
        selection.clear();
        assert!(selection.is_empty());
    }

    #[test]
    fn select_all_takes_the_siblings_of_the_selection() {
        let doc = document();
        assert_eq!(select_all(&doc, &ids(&["dot"]), None), ids(&["dot"]));
        assert_eq!(select_all(&doc, &ids(&["bg"]), None), ids(&["bg", "badge"]));
        assert_eq!(
            select_all(&doc, &[], Some(&id("ab"))),
            ids(&["card", "loose"])
        );
        assert_eq!(select_all(&doc, &ids(&["ab"]), None), ids(&["ab", "ab2"]));
        assert!(select_all(&doc, &[], None).is_empty());
        assert_eq!(marquee_candidates(&doc, &id("ab")), ids(&["loose", "card"]));
    }

    #[test]
    fn going_into_a_copy_selects_layers_of_its_main_and_leaving_ends_it() {
        let mut selection = Selection::new();
        selection.select_inside(id("copy"), ids(&["title", "title"]));
        assert_eq!(selection.inside(), Some(&id("copy")));
        assert_eq!(selection.ids(), ids(&["title"]));
        // A click that found a layer of the same copy adds to it.
        selection.toggle_picked(Picked {
            id: id("stack"),
            inside: Some(id("copy")),
        });
        assert_eq!(selection.ids(), ids(&["title", "stack"]));
        // A click outside any copy starts over, outside.
        selection.toggle_picked(Picked::plain(id("loose")));
        assert_eq!(selection.inside(), None);
        assert_eq!(selection.ids(), ids(&["loose"]));
        // Picking inside a copy while something else is selected starts over.
        selection.select_picked(Picked {
            id: id("title"),
            inside: Some(id("copy")),
        });
        assert_eq!(selection.inside(), Some(&id("copy")));
        selection.set(ids(&["card"]));
        assert_eq!(selection.inside(), None);
        // Extending or toggling by id lets go of the copy first.
        selection.select_inside(id("copy"), ids(&["title"]));
        selection.extend(ids(&["loose"]));
        assert_eq!(
            (selection.inside(), selection.ids()),
            (None, &ids(&["loose"])[..])
        );
        selection.select_inside(id("copy"), ids(&["title"]));
        selection.toggle(id("loose"));
        assert_eq!(
            (selection.inside(), selection.ids()),
            (None, &ids(&["loose"])[..])
        );
        selection.select_inside(id("copy"), ids(&["title"]));
        selection.clear();
        assert_eq!(selection.inside(), None);
    }

    #[test]
    fn a_selection_inside_a_copy_forgets_layers_that_are_gone_and_ends_with_the_copy() {
        let mut doc = document_with_a_copy();
        let mut selection = Selection::new();
        selection.select_inside(id("copy"), ids(&["title", "stack"]));
        assert!(!selection.retain_existing(&doc));
        assert!(selection.is_inside_layer(&doc, &id("stack")));
        assert!(!selection.is_inside_layer(&doc, &id("loose")));
        assert!(!selection.is_inside_layer(&doc, &id("main")));
        doc.apply(&[moshionly_core::Edit::remove("title")]).unwrap();
        assert!(selection.retain_existing(&doc));
        assert_eq!(selection.ids(), ids(&["stack"]));
        assert_eq!(selection.inside(), Some(&id("copy")));
        // A layer that is not of the main any more is let go of.
        selection.select_inside(id("copy"), ids(&["loose"]));
        assert!(selection.retain_existing(&doc));
        assert!(selection.is_empty());
        assert_eq!(selection.inside(), None);
        // A copy that is gone ends going into it.
        selection.select_inside(id("copy"), ids(&["stack"]));
        doc.apply(&[moshionly_core::Edit::remove("copy")]).unwrap();
        assert!(selection.retain_existing(&doc));
        assert!(selection.is_empty());
        assert_eq!(selection.inside(), None);
        // Outside a copy, nothing is "inside".
        assert!(!Selection::new().is_inside_layer(&doc, &id("stack")));
    }

    #[test]
    fn a_click_inside_a_copy_picks_among_the_layers_of_its_main() {
        let doc = document_with_a_copy();
        let main = id("main");
        // The outermost layer of the main first, like a group.
        assert_eq!(
            pick_inside(&doc, &main, &id("title"), &[], Pick::Normal),
            Some(id("title"))
        );
        // A locked layer cannot be picked, nor can the main itself.
        assert_eq!(
            pick_inside(&doc, &main, &id("lid"), &[], Pick::Normal),
            None
        );
        assert_eq!(pick_inside(&doc, &main, &main, &[], Pick::Normal), None);
        // A layer that is not in the main cannot be picked there.
        assert_eq!(
            pick_inside(&doc, &main, &id("loose"), &[], Pick::Normal),
            None
        );
        // A group in the main is picked whole, and a double-click goes in.
        let mut doc = doc;
        doc.apply(&[moshionly_core::Edit::set("lid", "locked", false)])
            .unwrap();
        assert_eq!(
            pick_inside(&doc, &main, &id("lid"), &[], Pick::Normal),
            Some(id("stack"))
        );
        assert_eq!(
            pick_inside(&doc, &main, &id("lid"), &ids(&["stack"]), Pick::EnterGroup),
            Some(id("lid"))
        );
        assert_eq!(
            pick_inside(&doc, &main, &id("lid"), &[], Pick::Deep),
            Some(id("lid"))
        );
    }
}
