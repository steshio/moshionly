//! `import_svg`: draw an SVG as layers.
//!
//! The SVG is read by [`moshionly_svg`], which turns it into one group of
//! layers; this tool adds that group to the document as one undo step and
//! says which layers it made.

use std::path::Path;

use moshionly_core::import::{self, Destination};
use moshionly_core::io::{self, Asset};
use moshionly_core::{NodeId, NodeType};
use moshionly_svg::Options;
use serde_json::{Value, json};

use super::args::Args;
use super::common;
use super::{Context, ToolDef, input_schema};
use crate::session::Origin;
use crate::tool::{ToolError, ToolOutput};

pub(crate) static IMPORT_SVG: ToolDef = ToolDef {
    name: "import_svg",
    title: "Import an SVG",
    description: "Draws an SVG as editable layers, as one undo step: a group named after the file \
        and as big as the SVG's view box, with its shapes, paths, text, gradients, clip paths and \
        masks as layers inside it (rectangles and ellipses where the SVG draws them, text layers \
        for plain text, path layers for the rest). Give a file path, a \"data:image/svg+xml\" URI \
        or the SVG code itself. Returns the group's id, its size and the layers made. Filters, \
        pattern fills, mask cut-outs and dashes cannot be brought in, and the result says how many were left \
        out. Pictures inside the SVG become image layers. Web addresses are not fetched; \
        download the file first.",
    read_only: false,
    destructive: false,
    schema: || {
        input_schema(
            json!({
                "source": {
                    "type": "string",
                    "description": "An absolute file path, a path relative to the project file, a \"data:image/svg+xml\" URI, or the SVG code (starting with <svg or <?xml)."
                },
                "parent": {
                    "type": "string",
                    "description": "The id of the artboard, frame or group to put the SVG in. Default: the artboard, when there is only one."
                },
                "x": {
                    "type": "number",
                    "description": "Where the SVG's left edge goes, in pixels from the left of the parent. Default 0."
                },
                "y": {
                    "type": "number",
                    "description": "Where the SVG's top edge goes, in pixels from the top of the parent. Default 0."
                },
                "name": {
                    "type": "string",
                    "description": "The name of the group. Default: the file's name, or \"SVG\"."
                }
            }),
            &["source"],
        )
    },
    run,
};

/// The most layers listed in the answer.
const MAX_LISTED: usize = 40;

fn run(context: &Context<'_>, args: &Args) -> Result<ToolOutput, ToolError> {
    let source = args.required_string(
        "source",
        "the SVG's file path, a \"data:\" URI or the SVG code",
    )?;
    let (data, file) = read_source(context, &source)?;
    let name = args
        .string("name")?
        .map(|name| name.trim().to_owned())
        .filter(|name| !name.is_empty())
        .or_else(|| {
            file.as_deref()
                .and_then(Path::file_name)
                .map(|name| name.to_string_lossy().into_owned())
        })
        .unwrap_or_default();
    let options = Options {
        name,
        folder: file.as_deref().and_then(Path::parent).map(Path::to_owned),
        ..Options::default()
    };
    let mut svg = moshionly_svg::import(&data, &options)
        .map_err(|error| ToolError::argument("source", capitalised(&error.to_string())))?;
    svg.place(
        args.number("x")?.unwrap_or(0.0),
        args.number("y")?.unwrap_or(0.0),
    );

    context.session.write(|session| {
        let document = session.document().clone();
        let parent = match args.string("parent")? {
            Some(id) => common::node(&document, &id, "parent")?.id.clone(),
            None => only_artboard(&document)?,
        };
        let imported = import::insert(&document, &svg.nodes, &Destination::Into(parent))
            .map_err(|error| ToolError::argument("parent", capitalised(&error.to_string())))?;
        session
            .apply(Origin::Agent, "Import SVG", &imported.edits)
            .map_err(|error| ToolError::Rejected(error.problem.message))?;

        let new_id = |old: &NodeId| {
            imported
                .ids
                .get(old)
                .cloned()
                .unwrap_or_else(|| old.clone())
        };
        let layers: Vec<Value> = svg
            .nodes
            .iter()
            .skip(1)
            .map(|node| {
                json!({
                    "id": new_id(&node.id),
                    "type": node.node_type().to_string(),
                    "name": node.name(),
                    "parent": node.parent.as_ref().map(new_id),
                })
            })
            .collect();
        let mut result = json!({
            "group": imported.roots.first(),
            "name": svg.nodes.first().map(|node| node.name()),
            "width": svg.width,
            "height": svg.height,
            "layers": layers.len(),
            "created": layers.iter().take(MAX_LISTED).collect::<Vec<_>>(),
            "revision": session.revision(),
        });
        if layers.len() > MAX_LISTED {
            result["created_note"] = json!(format!(
                "The first {MAX_LISTED} of {} layers. query_nodes with the group's id as parent \
                 finds the rest.",
                layers.len()
            ));
        }
        if let Some(sentence) = svg.left_out.message() {
            result["left_out"] = json!(sentence);
        }
        Ok(ToolOutput::json(&result))
    })
}

/// The SVG's bytes, and the file they came from when there is one.
fn read_source(
    context: &Context<'_>,
    source: &str,
) -> Result<(Vec<u8>, Option<std::path::PathBuf>), ToolError> {
    if moshionly_svg::looks_like_svg(source) {
        return Ok((source.as_bytes().to_vec(), None));
    }
    let project_file = context.session.path();
    let asset = io::resolve_asset(source.trim(), project_file.as_deref()).map_err(|error| {
        ToolError::argument(
            "source",
            format!(
                "{}. To use an SVG from the web, ask the person to download it and give its path.",
                capitalised(&error.to_string())
            ),
        )
    })?;
    match asset {
        Asset::Data { bytes, .. } => Ok((bytes, None)),
        Asset::File(path) => {
            let shown = path.display();
            let metadata = std::fs::metadata(&path).map_err(|error| {
                ToolError::argument(
                    "source",
                    format!("\"{shown}\" cannot be read: {error}. Check the path."),
                )
            })?;
            if !metadata.is_file() {
                return Err(ToolError::argument(
                    "source",
                    format!("\"{shown}\" is a folder, not an SVG file."),
                ));
            }
            if metadata.len() > moshionly_svg::MAX_BYTES as u64 {
                return Err(ToolError::argument(
                    "source",
                    format!(
                        "\"{shown}\" is {} MB; SVGs up to {} MB can be imported.",
                        metadata.len() / (1024 * 1024),
                        moshionly_svg::MAX_BYTES / (1024 * 1024)
                    ),
                ));
            }
            let bytes = std::fs::read(&path).map_err(|error| {
                ToolError::argument("source", format!("\"{shown}\" cannot be read: {error}."))
            })?;
            Ok((bytes, Some(path)))
        }
    }
}

/// The artboard the SVG goes in when none was named: the only one.
fn only_artboard(document: &moshionly_core::Document) -> Result<NodeId, ToolError> {
    match document.artboards() {
        [only] => Ok(only.clone()),
        [] => Err(ToolError::Rejected(
            "The document has no artboard to put the SVG in. Add one with apply_edits first."
                .to_owned(),
        )),
        several => Err(ToolError::argument(
            "parent",
            format!(
                "The document has {} artboards, so say which one the SVG goes in with \
                 \"parent\": {}.",
                several.len(),
                several
                    .iter()
                    .filter(|id| {
                        document
                            .get(id)
                            .is_some_and(|node| node.node_type() == NodeType::Artboard)
                    })
                    .map(|id| format!("\"{id}\""))
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
        )),
    }
}

fn capitalised(text: &str) -> String {
    let mut chars = text.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().chain(chars).collect(),
        None => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use crate::tools::testing::{TempDir, call, call_error, demo_tools};

    const BADGE: &str = "<svg xmlns='http://www.w3.org/2000/svg' width='100' height='60'>\
        <rect id='Plate' width='100' height='60' rx='8' fill='#0D99FF'/>\
        <circle id='Dot' cx='50' cy='30' r='10' fill='#FFFFFF'/></svg>";

    #[test]
    fn svg_code_becomes_a_group_of_layers_and_one_undo_step() {
        let tools = demo_tools();
        let before = tools.call("get_overview", json!({}));
        assert!(!before.is_error);
        let result = call(
            &tools,
            "import_svg",
            json!({ "source": BADGE, "parent": "scene", "x": 40, "y": 30, "name": "Badge" }),
        );
        assert_eq!(result["name"], "Badge");
        assert_eq!(result["width"], 100.0);
        assert_eq!(result["layers"], 2);
        let types: Vec<&str> = result["created"]
            .as_array()
            .unwrap()
            .iter()
            .map(|layer| layer["type"].as_str().unwrap())
            .collect();
        assert_eq!(types, ["rect", "ellipse"]);
        assert_eq!(result["created"][0]["parent"], result["group"]);
        assert!(result.get("left_out").is_none());

        // The group is where it was asked to be, inside the artboard.
        let group = call(&tools, "get_node", json!({ "id": result["group"] }));
        let group = &group["node"];
        assert_eq!(group["type"], "group");
        assert_eq!(
            (group["x"].clone(), group["y"].clone()),
            (json!(40), json!(30))
        );
        assert_eq!(group["parent"], "scene");

        // One undo step takes it all away again.
        let undone = call(&tools, "undo_last_agent_change", json!({}));
        assert_eq!(undone["undone"], "Import SVG");
        let gone = tools.call("get_node", json!({ "id": result["group"] }));
        assert!(gone.is_error);
    }

    #[test]
    fn a_file_a_data_uri_and_a_relative_path_are_all_read() {
        let dir = TempDir::new("svg-file");
        std::fs::write(dir.path().join("badge.svg"), BADGE).unwrap();
        let tools = demo_tools();
        let from_file = call(
            &tools,
            "import_svg",
            json!({ "source": dir.path().join("badge.svg"), "parent": "scene" }),
        );
        assert_eq!(from_file["name"], "badge.svg", "named after the file");

        let uri = moshionly_core::io::data_uri("image/svg+xml", BADGE.as_bytes());
        let from_uri = call(
            &tools,
            "import_svg",
            json!({ "source": uri, "parent": "scene" }),
        );
        assert_eq!(from_uri["layers"], 2);
        assert_eq!(from_uri["name"], "SVG");
    }

    #[test]
    fn the_only_artboard_is_the_default_parent_and_several_must_be_chosen() {
        // The demo has two scenes: the call has to say which.
        let error = call_error(&demo_tools(), "import_svg", json!({ "source": BADGE }));
        assert!(
            error.contains("\"parent\": \"scene\", \"second\""),
            "{error}"
        );

        let mut document = moshionly_core::Document::new("One scene");
        let (scene, edits) =
            moshionly_core::build::add_artboard(&document, "Scene", 400.0, 300.0).unwrap();
        document.apply(&edits).unwrap();
        let tools = crate::Tools::new(
            crate::SessionHandle::from_document(document),
            crate::Host::new(),
        );
        let result = call(&tools, "import_svg", json!({ "source": BADGE }));
        let group = call(&tools, "get_node", json!({ "id": result["group"] }));
        assert_eq!(group["node"]["parent"], scene.as_str());
    }

    #[test]
    fn what_cannot_come_along_is_told() {
        let tools = demo_tools();
        let result = call(
            &tools,
            "import_svg",
            json!({ "parent": "scene", "source": "<svg xmlns='http://www.w3.org/2000/svg' width='20' height='20'>\
                <defs><filter id='f'><feGaussianBlur stdDeviation='1'/></filter></defs>\
                <rect width='10' height='10' filter='url(#f)'/></svg>" }),
        );
        assert_eq!(result["left_out"], "1 filter was left out.");
    }

    #[test]
    fn what_is_not_an_svg_or_not_there_is_refused() {
        let dir = TempDir::new("svg-bad");
        let notes = dir.path().join("notes.txt");
        std::fs::write(&notes, "hello").unwrap();
        let tools = demo_tools();
        let error = call_error(&tools, "import_svg", json!({ "source": notes }));
        assert!(error.contains("not an SVG"), "{error}");
        let error = call_error(
            &tools,
            "import_svg",
            json!({ "source": dir.path().join("missing.svg") }),
        );
        assert!(error.contains("cannot be read"), "{error}");
        let error = call_error(
            &tools,
            "import_svg",
            json!({ "source": "https://example.com/a.svg" }),
        );
        assert!(error.contains("download"), "{error}");
        let error = call_error(
            &tools,
            "import_svg",
            json!({ "source": BADGE, "parent": "nowhere" }),
        );
        assert!(error.contains("no node with the id"), "{error}");
    }

    #[test]
    fn a_picture_that_the_svg_points_to_outside_its_folder_is_not_read() {
        let dir = TempDir::new("svg-escape");
        std::fs::write(dir.path().join("secret.png"), b"not really a picture").unwrap();
        std::fs::create_dir_all(dir.path().join("art")).unwrap();
        std::fs::write(
            dir.path().join("art/a.svg"),
            "<svg xmlns='http://www.w3.org/2000/svg' width='10' height='10'>\
             <image width='10' height='10' href='../secret.png'/>\
             <rect width='5' height='5'/></svg>",
        )
        .unwrap();
        let tools = demo_tools();
        let result = call(
            &tools,
            "import_svg",
            json!({ "source": dir.path().join("art/a.svg"), "parent": "scene" }),
        );
        assert_eq!(result["layers"], 1, "only the rectangle");
    }
}
