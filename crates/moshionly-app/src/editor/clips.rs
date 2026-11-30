//! Video and sound clips on the timeline: moving them and trimming their
//! ends.
//!
//! A clip is a video layer or an audio item: between `start` and `end` on
//! the timeline it plays its file from `trim_start` on. Its bar on the
//! timeline is that stretch, and dragging it follows three rules:
//!
//! - Dragging the bar moves the clip: `start` and `end` together.
//! - Dragging its left edge trims the clip's beginning: `start` and
//!   `trim_start` move together, so what plays stays where it was on the
//!   timeline and only more or less of the file's beginning is heard. It
//!   cannot reach before the file's first moment.
//! - Dragging its right edge changes `end`. When the file's length is
//!   known, the clip ends where the file does at the latest.
//!
//! A video layer's bar is keyed by the layer's id and `/clip`, so that it
//! is not taken for an action; an audio item's bar is keyed by its own id,
//! as it is a row of the timeline like an action.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use moshionly_agent::MediaProbe;
use moshionly_core::model::ClipTiming;
use moshionly_core::{Document, Edit, EditError, NodeId, NodeType};
use serde_json::{Map, Value};

use super::Editor;
use crate::{key::Key, timeline::Edge};

/// What ends the key of a video layer's clip bar.
const CLIP_SUFFIX: &str = "/clip";

/// The shortest a clip can be trimmed to, in milliseconds.
pub const SHORTEST_CLIP: f64 = 10.0;

/// The key of the bar of the clip of `node`, a video layer or an audio
/// item.
pub fn clip_key(node: &NodeId, ty: NodeType) -> Key {
    match ty {
        NodeType::Video => Key::new(format!("{node}{CLIP_SUFFIX}")),
        _ => Key::new(node.as_str()),
    }
}

/// The video layer or audio item whose clip the bar `key` is, if it is a
/// clip's bar.
pub fn clip_of(document: &Document, key: &Key) -> Option<NodeId> {
    let (id, ty) = match key.as_str().strip_suffix(CLIP_SUFFIX) {
        Some(layer) => (NodeId::from(layer), NodeType::Video),
        None => (NodeId::from(key.as_str()), NodeType::Audio),
    };
    (document.get(&id)?.node_type() == ty).then_some(id)
}

/// How the bar of a clip was dragged.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClipDrag {
    /// The whole bar: the clip moves.
    Move,
    /// One end: the clip is trimmed there.
    Trim(Edge),
}

/// The timing of `clip` once its bar was dragged so that it runs from
/// `start` to `end`, by the rules above. Nothing starts before 0.
pub fn dragged(clip: &ClipTiming, drag: ClipDrag, start: f64, end: f64) -> ClipTiming {
    match drag {
        ClipDrag::Move => {
            let start = start.max(0.0);
            ClipTiming {
                start,
                end: start + clip.duration(),
                ..*clip
            }
        }
        ClipDrag::Trim(Edge::Start) => {
            // Where the file's first moment sits on the timeline.
            let first = (clip.start - clip.trim_start).max(0.0);
            let start = start.max(first).min(clip.end - SHORTEST_CLIP);
            ClipTiming {
                start,
                trim_start: (clip.trim_start + (start - clip.start)).max(0.0),
                ..*clip
            }
        }
        ClipDrag::Trim(Edge::End) => ClipTiming {
            end: end.max(clip.start + SHORTEST_CLIP),
            ..*clip
        },
    }
}

/// `clip` ending where its file, `length` milliseconds long, runs out at
/// the latest: it plays `trim_start + (end - start)` of the file. It is
/// never made shorter than [`SHORTEST_CLIP`].
pub fn within_file(clip: &ClipTiming, length: f64) -> ClipTiming {
    let last = (clip.start + length - clip.trim_start).max(clip.start + SHORTEST_CLIP);
    ClipTiming {
        end: clip.end.min(last),
        ..*clip
    }
}

/// How long the video and sound files that clips play are, each read once
/// with a [`MediaProbe`] when it is first needed, or known from importing
/// it.
#[derive(Default)]
pub struct FileLengths {
    /// Reads a file's length; without one, lengths are only known from
    /// imports.
    probe: Option<Arc<dyn MediaProbe>>,
    /// The length of each file read so far, in milliseconds; `None` when
    /// it could not be read.
    known: HashMap<PathBuf, Option<f64>>,
}

impl FileLengths {
    /// Reads files with `probe` from now on. Files that could not be read
    /// are tried again.
    pub fn set_probe(&mut self, probe: Option<Arc<dyn MediaProbe>>) {
        self.probe = probe;
        self.known.retain(|_, length| length.is_some());
    }

    /// Notes that `file` is `length` milliseconds long, as importing it
    /// found.
    pub fn remember(&mut self, file: PathBuf, length: Option<f64>) {
        if let Some(length) = length.filter(|ms| ms.is_finite() && *ms > 0.0) {
            self.known.insert(file, Some(length));
        }
    }

    /// How long `file` is, in milliseconds, or `None` when that is not
    /// known: there is nothing to read it with, or it could not be read.
    pub fn length(&mut self, file: &Path) -> Option<f64> {
        if let Some(known) = self.known.get(file) {
            return *known;
        }
        let probe = self.probe.as_ref()?;
        let length = probe
            .probe(file)
            .ok()
            .and_then(|info| info.duration_ms)
            .filter(|ms| ms.is_finite() && *ms > 0.0);
        self.known.insert(file.to_owned(), length);
        length
    }
}

/// The edit that gives the clip of `id` the timing `next`, or `None` when
/// it has it already or is not a clip.
pub fn clip_edit(document: &Document, id: &NodeId, next: &ClipTiming) -> Option<Edit> {
    let clip = document.get(id)?.data.clip()?;
    let mut patch = Map::new();
    for (field, now, wanted) in [
        ("start", clip.start, next.start),
        ("end", clip.end, next.end),
        ("trim_start", clip.trim_start, next.trim_start),
        ("volume", clip.volume, next.volume),
    ] {
        if now != wanted {
            patch.insert(field.to_owned(), Value::from(wanted));
        }
    }
    (!patch.is_empty()).then(|| Edit::update(id.clone(), patch))
}

impl Editor {
    /// Reads the lengths of video and sound files with `probe` from now on,
    /// so that a clip's end stops where its file does. Without a probe a
    /// file's length is known only from importing it.
    pub fn set_media_probe(&mut self, probe: Option<Arc<dyn MediaProbe>>) {
        self.lengths.set_probe(probe);
    }

    /// How long the file the video layer or audio item `id` plays is, in
    /// milliseconds, when that is known. The file is read the first time
    /// it is asked about.
    pub fn file_length(&mut self, id: &NodeId) -> Option<f64> {
        let source = self.document.get(id)?.data.source()?;
        let file = super::assets::asset_file(source, self.project.as_deref())?;
        self.lengths.length(&file)
    }

    /// Notes how long the file `source` names is, as importing it found.
    pub(super) fn remember_length(&mut self, source: &str, length: Option<f64>) {
        if let Some(file) = super::assets::asset_file(source, self.project.as_deref()) {
            self.lengths.remember(file, length);
        }
    }

    /// Retimes the clip of `id` as a drag of its bar to `start`..`end`
    /// asks. Inside a gesture this is one more step of it; otherwise it is
    /// an undo step of its own. Its right edge stops where the file ends,
    /// when the file's length is known. Returns whether anything changed.
    pub fn drag_clip(
        &mut self,
        summary: &str,
        id: &NodeId,
        drag: ClipDrag,
        start: f64,
        end: f64,
    ) -> Result<bool, EditError> {
        let Some(clip) = self.document.get(id).and_then(|node| node.data.clip()) else {
            return Ok(false);
        };
        let mut next = dragged(clip, drag, start, end);
        if drag == ClipDrag::Trim(Edge::End)
            && let Some(length) = self.file_length(id)
        {
            next = within_file(&next, length);
        }
        match clip_edit(&self.document, id, &next) {
            Some(edit) => self.apply(summary, &[edit]),
            None => Ok(false),
        }
    }
}

#[cfg(test)]
mod tests {
    use moshionly_core::io;

    use super::*;

    fn clip(start: f64, end: f64, trim_start: f64) -> ClipTiming {
        ClipTiming {
            trim_start,
            ..ClipTiming::new(start, end)
        }
    }

    #[test]
    fn dragging_the_bar_moves_the_whole_clip() {
        let moved = dragged(&clip(1000.0, 3000.0, 500.0), ClipDrag::Move, 1500.0, 3500.0);
        assert_eq!(moved, clip(1500.0, 3500.0, 500.0));
        // Not before the start of the scene, and never shorter.
        let early = dragged(&clip(1000.0, 3000.0, 0.0), ClipDrag::Move, -400.0, 1600.0);
        assert_eq!(early, clip(0.0, 2000.0, 0.0));
    }

    #[test]
    fn the_left_edge_trims_the_beginning_of_the_file() {
        let start = ClipDrag::Trim(Edge::Start);
        // Later: less of the file's beginning plays; the rest stays put.
        let later = dragged(&clip(1000.0, 3000.0, 500.0), start, 1300.0, 3000.0);
        assert_eq!(later, clip(1300.0, 3000.0, 800.0));
        assert_eq!(later.media_time(2000.0), 1500.0);
        // Earlier: more of it, down to the file's first moment.
        let earlier = dragged(&clip(1000.0, 3000.0, 500.0), start, 200.0, 3000.0);
        assert_eq!(earlier, clip(500.0, 3000.0, 0.0));
        // Never past the end.
        let short = dragged(&clip(1000.0, 3000.0, 0.0), start, 5000.0, 3000.0);
        assert_eq!(
            short,
            clip(3000.0 - SHORTEST_CLIP, 3000.0, 2000.0 - SHORTEST_CLIP)
        );
        // A clip moved to before the scene starts its file late; its
        // beginning stays out of reach.
        let at_zero = dragged(&clip(0.0, 1000.0, 300.0), start, -100.0, 1000.0);
        assert_eq!(at_zero, clip(0.0, 1000.0, 300.0));
    }

    #[test]
    fn the_right_edge_changes_the_end() {
        let end = ClipDrag::Trim(Edge::End);
        let longer = dragged(&clip(1000.0, 3000.0, 500.0), end, 1000.0, 4200.0);
        assert_eq!(longer, clip(1000.0, 4200.0, 500.0));
        let none = dragged(&clip(1000.0, 3000.0, 500.0), end, 1000.0, 400.0);
        assert_eq!(none, clip(1000.0, 1000.0 + SHORTEST_CLIP, 500.0));
    }

    #[test]
    fn a_clip_ends_where_its_file_does_at_the_latest() {
        // 4.2 s of file, played from 0.5 s in, starting at 1 s.
        let clamped = within_file(&clip(1000.0, 6000.0, 500.0), 4200.0);
        assert_eq!(clamped, clip(1000.0, 4700.0, 500.0));
        // Shorter than the file: as it is.
        let inside = clip(1000.0, 2000.0, 500.0);
        assert_eq!(within_file(&inside, 4200.0), inside);
        // Started past the file's end: still the shortest clip.
        let past = within_file(&clip(1000.0, 3000.0, 5000.0), 4200.0);
        assert_eq!(past, clip(1000.0, 1000.0 + SHORTEST_CLIP, 5000.0));
    }

    /// Says every file is 4.2 s long, and counts how often it was asked.
    #[derive(Default)]
    struct FourPointTwo(std::sync::atomic::AtomicUsize);

    impl MediaProbe for FourPointTwo {
        fn probe(
            &self,
            path: &Path,
        ) -> Result<moshionly_agent::MediaInfo, moshionly_agent::HostError> {
            self.0.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            if path.ends_with("broken.mp4") {
                return Err(moshionly_agent::HostError::Failed("unreadable".into()));
            }
            Ok(moshionly_agent::MediaInfo {
                duration_ms: Some(4200.0),
                width: 0,
                height: 0,
                has_video: false,
                has_sound: true,
            })
        }
    }

    #[test]
    fn file_lengths_are_read_once() {
        let probe = Arc::new(FourPointTwo::default());
        let mut lengths = FileLengths::default();
        assert_eq!(lengths.length(Path::new("/a/song.mp3")), None, "no probe");
        lengths.remember(PathBuf::from("/a/known.mp3"), Some(1500.0));
        lengths.set_probe(Some(probe.clone()));
        assert_eq!(lengths.length(Path::new("/a/known.mp3")), Some(1500.0));
        assert_eq!(lengths.length(Path::new("/a/song.mp3")), Some(4200.0));
        assert_eq!(lengths.length(Path::new("/a/song.mp3")), Some(4200.0));
        assert_eq!(lengths.length(Path::new("/a/broken.mp4")), None);
        assert_eq!(lengths.length(Path::new("/a/broken.mp4")), None);
        assert_eq!(probe.0.load(std::sync::atomic::Ordering::Relaxed), 2);
    }

    #[test]
    fn dragging_the_right_edge_stops_at_the_end_of_the_file() {
        let session = moshionly_agent::SessionHandle::from_document(document());
        let renderer = moshionly_render::Renderer::new(
            moshionly_render::FontLibrary::bundled(),
            moshionly_render::AssetLoader::default(),
        );
        let mut editor = Editor::new(session, renderer);
        let film = NodeId::from("film");
        let end = ClipDrag::Trim(Edge::End);
        // Not known: as far as it is dragged.
        editor
            .drag_clip("Trim clip", &film, end, 1000.0, 6000.0)
            .unwrap();
        assert_eq!(
            editor
                .document()
                .get(&film)
                .unwrap()
                .data
                .clip()
                .unwrap()
                .end,
            6000.0
        );
        editor.set_media_probe(Some(Arc::new(FourPointTwo::default())));
        editor
            .drag_clip("Trim clip", &film, end, 1000.0, 7000.0)
            .unwrap();
        // 4.2 s of file from 0.5 s in, starting at 1 s: it ends at 4.7 s.
        assert_eq!(
            editor
                .document()
                .get(&film)
                .unwrap()
                .data
                .clip()
                .unwrap()
                .end,
            4700.0
        );
        assert_eq!(editor.file_length(&film), Some(4200.0));
        // Moving it keeps its length.
        editor
            .drag_clip("Move clip", &film, ClipDrag::Move, 2000.0, 5700.0)
            .unwrap();
        let moved = *editor.document().get(&film).unwrap().data.clip().unwrap();
        assert_eq!((moved.start, moved.end), (2000.0, 5700.0));
    }

    fn document() -> Document {
        io::parse(
            r##"{"format":"moshionly","version":3,"name":"Clips","nodes":[
            {"id":"ab","parent":null,"index":"a0","type":"artboard","duration":5000},
            {"id":"film","parent":"ab","index":"a0","type":"video","source":"a.mp4",
             "start":1000,"end":3000,"trim_start":500},
            {"id":"song","parent":"ab","index":"a0","type":"audio","source":"a.mp3",
             "start":0,"end":2000},
            {"id":"fade","parent":"ab","index":"a1","type":"fade_in","target":"film",
             "start":0,"end":500}
            ]}"##,
        )
        .unwrap()
    }

    #[test]
    fn clip_bars_are_told_from_actions_by_their_keys() {
        let doc = document();
        let film = NodeId::from("film");
        let key = clip_key(&film, NodeType::Video);
        assert_eq!(key.as_str(), "film/clip");
        assert_eq!(clip_of(&doc, &key), Some(film.clone()));
        let song = NodeId::from("song");
        assert_eq!(clip_of(&doc, &clip_key(&song, NodeType::Audio)), Some(song));
        // An action's bar, a layer's own id and things that are gone are
        // not clips.
        assert_eq!(clip_of(&doc, &Key::new("fade")), None);
        assert_eq!(clip_of(&doc, &Key::new("film")), None);
        assert_eq!(clip_of(&doc, &Key::new("gone/clip")), None);
    }

    #[test]
    fn a_drag_becomes_one_edit_of_what_changed() {
        let doc = document();
        let film = NodeId::from("film");
        let next = clip(1300.0, 3000.0, 800.0);
        let edit = clip_edit(&doc, &film, &next).unwrap();
        let mut after = doc.clone();
        after.apply(&[edit]).unwrap();
        assert_eq!(after.get(&film).unwrap().data.clip(), Some(&next));
        let same = *doc.get(&film).unwrap().data.clip().unwrap();
        assert!(clip_edit(&doc, &film, &same).is_none());
        assert!(clip_edit(&doc, &NodeId::from("fade"), &next).is_none());
    }
}
