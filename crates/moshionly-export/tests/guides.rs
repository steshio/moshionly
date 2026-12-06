//! An artboard's guides are marks for the person editing: no export carries
//! them, and none says anything about them.

mod common;

use std::fs;
use std::sync::Arc;

use moshionly_core::{Document, Edit};
use moshionly_export::{ExportJob, Format, Settings};
use serde_json::json;

/// The demo, with guides on its artboard.
fn guided() -> Arc<Document> {
    let mut document = (*common::demo()).clone();
    let artboard = common::artboard(&document);
    document
        .apply(&[Edit::set(
            artboard,
            "guides",
            json!([
                { "axis": "vertical", "position": 54 },
                { "axis": "vertical", "position": 1026 },
                { "axis": "horizontal", "position": 54 },
                { "axis": "horizontal", "position": 540.5 },
                { "axis": "horizontal", "position": -30 }
            ]),
        )])
        .unwrap();
    Arc::new(document)
}

/// Exports `document` as `format` and returns the file's bytes and the
/// warnings.
fn export(document: Arc<Document>, format: Format, file: &str) -> (Vec<u8>, Vec<String>) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join(file);
    let artboard = common::artboard(&document);
    let job = ExportJob::new(document, artboard, format, &path)
        .with_project_file(common::demo_path())
        .with_settings(Settings::default().with_still(Some(1200.0)))
        .with_renderer(common::renderer());
    let (result, _) = common::run(&job);
    let exported = result.expect("the export works");
    (fs::read(&path).unwrap(), exported.warnings)
}

#[test]
fn a_picture_has_no_guides_in_it() {
    let (plain, _) = export(common::demo(), Format::Png, "still.png");
    let (with_guides, warnings) = export(guided(), Format::Png, "still.png");
    assert!(plain == with_guides, "the PNG differs because of guides");
    assert!(warnings.is_empty(), "{warnings:?}");
}

#[test]
fn a_lottie_file_has_no_guides_and_no_warning_about_them() {
    let (plain, plain_warnings) = export(common::demo(), Format::Lottie, "animation.json");
    let (with_guides, warnings) = export(guided(), Format::Lottie, "animation.json");
    assert!(
        plain == with_guides,
        "the Lottie file differs because of guides"
    );
    assert_eq!(warnings, plain_warnings);
    assert!(
        warnings
            .iter()
            .all(|warning| !warning.to_lowercase().contains("guide")),
        "{warnings:?}"
    );
    assert!(!String::from_utf8(with_guides).unwrap().contains("guide"));
}
