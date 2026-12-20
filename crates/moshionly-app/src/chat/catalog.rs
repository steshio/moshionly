//! What the model picker lists, and in what order.
//!
//! Everything here is plain data in and plain data out: the providers'
//! statuses, their models and the person's settings go in, and the rows
//! the picker draws come out. No window is needed to test any of it.

use std::collections::BTreeSet;

use moshionly_ai::{AiSettings, ProviderKind, ProviderStatus, ReadyState, openai_preset};

use super::controller::ModelList;

/// The models a group shows before "Show N more".
pub const GROUP_ROWS: usize = 5;
/// The most model rows a search lists.
pub const SEARCH_ROWS: usize = 50;
/// The most AIs listed as not ready: the five that run on this computer and
/// Anthropic, which is how a key is added.
pub const NOT_READY_ROWS: usize = 6;
/// How many rows have a number key, ⌘1 to ⌘9.
pub const NUMBERED: usize = 9;

/// The id the list of a command-line AI gives its own default entry.
const DEFAULT_ID: &str = "default";

/// Which AIs the list shows.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum Pill {
    /// Every AI that is ready.
    #[default]
    All,
    /// Only the starred models.
    Favourites,
    /// Only the models of one AI.
    Provider(String),
}

/// What the picker is asked to list.
#[derive(Debug, Clone, Copy)]
pub struct Query<'a> {
    /// What was typed in the search field.
    pub search: &'a str,
    /// Which AIs to show.
    pub pill: &'a Pill,
    /// The groups that were opened with "Show N more".
    pub expanded: &'a BTreeSet<String>,
}

/// What the picker draws its rows from.
pub struct Catalog<'a> {
    /// Every provider, once they were checked.
    pub statuses: Option<&'a [ProviderStatus]>,
    /// The id of the AI the next message goes to.
    pub selected: Option<&'a str>,
    /// What the person chose.
    pub settings: &'a AiSettings,
    /// The models of a provider, as far as they are known.
    pub models: &'a dyn Fn(&str) -> Option<&'a ModelList>,
}

/// A model that can be picked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModelRow {
    /// The id of the AI that offers it.
    pub provider: String,
    /// That AI's name.
    pub provider_name: String,
    /// The model's id, or `None` for the AI's own default.
    pub model: Option<String>,
    /// The name it is shown under.
    pub name: String,
    /// A word after the name, such as "as set in Claude Code".
    pub tag: Option<String>,
    /// It is the one in use.
    pub current: bool,
    /// It is starred.
    pub favourite: bool,
    /// It is listed among the starred models, where each row shows the AI
    /// it belongs to.
    pub in_favourites: bool,
    /// The number key that picks it, 1 to 9.
    pub number: Option<u8>,
}

/// An AI that cannot be used yet, and what to do about it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NotReady {
    /// The AI's id.
    pub provider: String,
    /// Its name.
    pub name: String,
    /// Why it cannot be used, in a few words.
    pub reason: &'static str,
    /// What the button says, when there is one.
    pub button: Option<&'static str>,
}

/// One row of the picker.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Row {
    /// The heading of a group.
    Group {
        /// What the group is called in code: an AI's id, or `favourites`.
        key: String,
        /// The AI the group belongs to, for its tile. `None` for the stars.
        provider: Option<String>,
        /// The heading.
        name: String,
        /// A word at the right of it.
        note: Option<String>,
    },
    /// A model that can be picked.
    Model(ModelRow),
    /// "Show N more".
    ShowMore {
        /// The group that opens.
        group: String,
        /// How many models are hidden.
        hidden: usize,
    },
    /// The models are being asked for.
    Loading,
    /// The models could not be listed.
    Failed {
        /// The AI.
        provider: String,
    },
    /// "Default still works.", above the default row of a failed list.
    DefaultStillWorks,
    /// Nothing matches the search.
    NoMatch(String),
    /// More matches than are listed.
    KeepTyping,
    /// The AIs are being checked.
    Checking,
    /// The heading of the AIs that cannot be used yet.
    NotReadyGroup,
    /// An AI that cannot be used yet.
    NotReady(NotReady),
    /// "Add another AI…".
    AddAnother,
}

impl Row {
    /// The row's height in points.
    pub fn height(&self) -> f32 {
        match self {
            Self::Group { .. } | Self::Model(_) | Self::NotReadyGroup | Self::AddAnother => 28.0,
            Self::ShowMore { .. } | Self::KeepTyping | Self::Checking => 26.0,
            Self::Loading => 40.0,
            Self::Failed { .. } => 30.0,
            Self::DefaultStillWorks => 22.0,
            Self::NoMatch(_) => 56.0,
            Self::NotReady(_) => 36.0,
        }
    }

    /// Whether the arrow keys stop on the row.
    pub fn selectable(&self) -> bool {
        matches!(self, Self::Model(_) | Self::ShowMore { .. })
    }
}

/// The AIs that are ready, the one in use first and the rest in the usual
/// order.
fn ready<'a>(catalog: &Catalog<'a>) -> Vec<&'a ProviderStatus> {
    let all = catalog.statuses.unwrap_or_default();
    let mut ready: Vec<&ProviderStatus> = all.iter().filter(|status| status.is_usable()).collect();
    if let Some(selected) = catalog.selected
        && let Some(position) = ready.iter().position(|status| status.info.id == selected)
    {
        let current = ready.remove(position);
        ready.insert(0, current);
    }
    ready
}

/// The pills above the list, in order. None when there is nothing to
/// choose between: one AI is ready and nothing is starred.
pub fn pills(catalog: &Catalog<'_>) -> Vec<Pill> {
    let ready = ready(catalog);
    let starred = !starred(catalog, &ready).is_empty();
    if ready.len() < 2 && !starred {
        return Vec::new();
    }
    let mut pills = Vec::new();
    if starred {
        pills.push(Pill::Favourites);
    }
    pills.push(Pill::All);
    // In the order of the providers, not with the current AI first.
    let all = catalog.statuses.unwrap_or_default();
    pills.extend(
        all.iter()
            .filter(|status| status.is_usable())
            .map(|status| Pill::Provider(status.info.id.clone())),
    );
    pills
}

/// The starred models of the AIs that are ready, in the order they were
/// starred.
fn starred<'a>(
    catalog: &Catalog<'a>,
    ready: &[&ProviderStatus],
) -> Vec<(&'a moshionly_ai::FavoriteModel, String)> {
    catalog
        .settings
        .favorite_models
        .iter()
        .filter_map(|favourite| {
            let status = ready
                .iter()
                .find(|status| status.info.id == favourite.provider)?;
            Some((favourite, status.info.name.clone()))
        })
        .collect()
}

/// The word in brackets of a default entry such as `Default (as set in
/// Claude Code)`.
fn default_tag(name: &str) -> Option<String> {
    let rest = name.strip_prefix("Default (")?;
    Some(rest.strip_suffix(')')?.to_owned())
}

/// A model's name as the picker and the chip show it: without a leading
/// "Claude ", and a command-line AI's default entry as plain "Default".
pub fn short_name(name: &str) -> String {
    if default_tag(name).is_some() {
        return "Default".to_owned();
    }
    name.strip_prefix("Claude ").unwrap_or(name).to_owned()
}

/// The model the settings name for `provider`, with the command-line AIs'
/// own `default` entry counted as no choice.
fn chosen<'a>(settings: &'a AiSettings, provider: &str) -> Option<&'a str> {
    settings
        .provider(provider)
        .model()
        .filter(|model| *model != DEFAULT_ID)
}

/// The words after the group's name: where the AI runs, or that its
/// models are on the way.
fn group_note(status: &ProviderStatus, list: Option<&ModelList>) -> Option<String> {
    if matches!(list, None | Some(ModelList::Loading)) {
        return Some("Loading models…".to_owned());
    }
    if status.info.kind == ProviderKind::Subscription
        || openai_preset(&status.info.id).is_some_and(|preset| preset.local)
    {
        return Some("On this computer".to_owned());
    }
    status.key_stored.then(|| "Key saved".to_owned())
}

/// The name of the model `id` of a provider, as its list gives it.
pub fn model_name(list: Option<&ModelList>, id: &str) -> Option<String> {
    match list {
        Some(ModelList::Loaded(models)) => models
            .iter()
            .find(|model| model.id == id)
            .map(|model| short_name(&model.name)),
        _ => None,
    }
}

/// Whether `text` is in the model's name, its id or its AI's name, in any
/// case.
fn matches(search: &str, row: &ModelRow) -> bool {
    if search.is_empty() {
        return true;
    }
    let has = |text: &str| text.to_lowercase().contains(search);
    has(&row.name)
        || has(&row.provider_name)
        || row.model.as_deref().is_some_and(has)
        || row.tag.as_deref().is_some_and(has)
}

/// The rows of one AI: the default first, then its models.
fn items(catalog: &Catalog<'_>, status: &ProviderStatus) -> Vec<ModelRow> {
    let id = status.info.id.as_str();
    let wanted = chosen(catalog.settings, id);
    let base = |model: Option<String>, name: String, tag: Option<String>| ModelRow {
        provider: id.to_owned(),
        provider_name: status.info.name.clone(),
        current: catalog.selected == Some(id) && wanted == model.as_deref(),
        favourite: catalog.settings.is_favorite(id, model.as_deref()),
        in_favourites: false,
        model,
        name,
        tag,
        number: None,
    };
    let list = (catalog.models)(id);
    let mut items = Vec::new();
    // A command-line AI lists its own default entry, which is this row.
    let own_default = match list {
        Some(ModelList::Loaded(models)) => models.iter().find(|model| model.id == DEFAULT_ID),
        _ => None,
    };
    items.push(base(
        None,
        "Default".to_owned(),
        own_default.and_then(|model| default_tag(&model.name)),
    ));
    if let Some(ModelList::Loaded(models)) = list {
        for model in models.iter().filter(|model| model.id != DEFAULT_ID) {
            items.push(base(Some(model.id.clone()), short_name(&model.name), None));
        }
    }
    items
}

/// The rows of the picker for `query`, numbered.
pub fn rows(catalog: &Catalog<'_>, query: Query<'_>) -> Vec<Row> {
    let search = query.search.trim().to_lowercase();
    let searching = !search.is_empty();
    let ready = ready(catalog);
    let mut rows: Vec<Row> = Vec::new();
    let mut listed = 0;
    // Some AI's models are on their way or could not be listed.
    let mut unresolved = false;

    // The starred models first.
    if matches!(query.pill, Pill::All | Pill::Favourites) {
        let mut stars = Vec::new();
        for (favourite, provider_name) in starred(catalog, &ready) {
            let id = favourite.provider.as_str();
            let list = (catalog.models)(id);
            let wanted = chosen(catalog.settings, id);
            let model = favourite.model.clone();
            let name = match &model {
                Some(model) => {
                    model_name(list, model).unwrap_or_else(|| short_name(&favourite.name))
                }
                None => "Default".to_owned(),
            };
            let row = ModelRow {
                provider: id.to_owned(),
                provider_name,
                current: catalog.selected == Some(id) && wanted == model.as_deref(),
                favourite: true,
                in_favourites: true,
                model,
                name,
                tag: None,
                number: None,
            };
            if matches(&search, &row) {
                stars.push(row);
            }
        }
        if !stars.is_empty() {
            rows.push(Row::Group {
                key: "favourites".to_owned(),
                provider: None,
                name: "Favourites".to_owned(),
                note: None,
            });
            listed += stars.len();
            rows.extend(stars.into_iter().map(Row::Model));
        }
    }

    // Then each AI that is ready.
    if matches!(query.pill, Pill::All | Pill::Provider(_)) {
        for status in &ready {
            let id = status.info.id.as_str();
            if matches!(query.pill, Pill::Provider(wanted) if wanted != id) {
                continue;
            }
            let list = (catalog.models)(id);
            let group = |note: Option<String>| Row::Group {
                key: id.to_owned(),
                provider: Some(id.to_owned()),
                name: status.info.name.clone(),
                note,
            };
            match list {
                // A list that is on its way or failed stays in sight while
                // searching: what it holds is not known, so nothing can be
                // said about a search that finds nothing yet.
                None | Some(ModelList::Loading) => {
                    unresolved = true;
                    rows.push(group(Some("Loading models…".to_owned())));
                    rows.push(Row::Loading);
                }
                Some(ModelList::Failed(_)) => {
                    unresolved = true;
                    rows.push(group(group_note(status, list)));
                    rows.push(Row::Failed {
                        provider: id.to_owned(),
                    });
                    if !searching {
                        rows.push(Row::DefaultStillWorks);
                        rows.extend(items(catalog, status).into_iter().take(1).map(Row::Model));
                    }
                }
                Some(ModelList::Loaded(_)) => {
                    let mut items: Vec<ModelRow> = items(catalog, status)
                        .into_iter()
                        .filter(|row| matches(&search, row))
                        .collect();
                    if items.is_empty() {
                        continue;
                    }
                    rows.push(group(group_note(status, list)));
                    if searching {
                        let room = SEARCH_ROWS.saturating_sub(listed);
                        items.truncate(room);
                        listed += items.len();
                        rows.extend(items.into_iter().map(Row::Model));
                        continue;
                    }
                    if items.len() > GROUP_ROWS && !query.expanded.contains(id) {
                        let hidden = items.len() - GROUP_ROWS;
                        // The model in use is always in sight.
                        if let Some(current) = items.iter().position(|row| row.current)
                            && current >= GROUP_ROWS
                        {
                            items.swap(GROUP_ROWS - 1, current);
                        }
                        items.truncate(GROUP_ROWS);
                        rows.extend(items.into_iter().map(Row::Model));
                        rows.push(Row::ShowMore {
                            group: id.to_owned(),
                            hidden,
                        });
                    } else {
                        rows.extend(items.into_iter().map(Row::Model));
                    }
                }
            }
        }
    }
    if searching && listed >= SEARCH_ROWS {
        rows.push(Row::KeepTyping);
    }
    if searching && !unresolved && !rows.iter().any(|row| matches!(row, Row::Model(_))) {
        rows.push(Row::NoMatch(query.search.trim().to_owned()));
    }

    // The AIs that cannot be used yet.
    if matches!(query.pill, Pill::All) && !searching {
        rows.extend(not_ready_rows(catalog));
    }

    // The first nine models have a number key.
    let mut next = 1;
    for row in &mut rows {
        if let Row::Model(model) = row
            && next <= NUMBERED as u8
        {
            model.number = Some(next);
            next += 1;
        }
    }
    rows
}

/// The AIs that cannot be used yet, each with the reason and what to do.
pub fn not_ready_rows(catalog: &Catalog<'_>) -> Vec<Row> {
    let Some(statuses) = catalog.statuses else {
        return vec![Row::Checking];
    };
    let mut rows: Vec<Row> = statuses
        .iter()
        .filter(|status| !status.is_usable())
        .filter(|status| {
            status.info.kind == ProviderKind::Subscription || status.info.id == "anthropic"
        })
        .take(NOT_READY_ROWS)
        .map(|status| {
            let (reason, button) = not_ready_reason(status);
            Row::NotReady(NotReady {
                provider: status.info.id.clone(),
                name: status.info.name.clone(),
                reason,
                button,
            })
        })
        .collect();
    if !rows.is_empty() {
        rows.insert(0, Row::NotReadyGroup);
        rows.push(Row::AddAnother);
    }
    rows
}

/// Why an AI cannot be used, in a few plain words, and the button that
/// leads to the settings for it.
pub fn not_ready_reason(status: &ProviderStatus) -> (&'static str, Option<&'static str>) {
    if status.readiness.is_ready() && !status.enabled {
        return ("Turned off", Some("Turn on"));
    }
    match status.readiness.state {
        ReadyState::NotInstalled => ("Not installed", Some("How to install")),
        ReadyState::NotSignedIn => ("Installed. Sign-in needed", Some("Sign in")),
        ReadyState::MissingKey => ("No key yet", Some("Add a key")),
        ReadyState::Ready
        | ReadyState::InvalidKey
        | ReadyState::Unreachable
        | ReadyState::Unknown => ("Not working", Some("Open settings")),
    }
}

/// The index, among the rows the arrow keys stop on, of the model in use.
pub fn current_index(rows: &[Row]) -> Option<usize> {
    rows.iter()
        .filter(|row| row.selectable())
        .position(|row| matches!(row, Row::Model(model) if model.current))
}

/// The rows the arrow keys stop on, in order.
pub fn selectable(rows: &[Row]) -> Vec<&Row> {
    rows.iter().filter(|row| row.selectable()).collect()
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::time::Duration;

    use moshionly_ai::{MemoryKeyStore, ModelInfo, ProviderRegistry};

    use super::*;
    use crate::chat::controller::Controller;
    use crate::chat::testing::{ScriptedProvider, ScriptedSource, statuses};

    fn controller(ready_ids: &[&str], providers: Vec<ScriptedProvider>) -> Controller {
        let mut source = ScriptedSource::new(statuses(ready_ids));
        for provider in providers {
            source = source.with_provider(provider);
        }
        let registry =
            ProviderRegistry::new(AiSettings::default(), Arc::new(MemoryKeyStore::new()));
        let mut controller = Controller::new(registry, Arc::new(source), None);
        controller.ensure_checked();
        assert!(controller.settle(Duration::from_secs(10)));
        controller
    }

    fn claude_models() -> Vec<ModelInfo> {
        vec![
            ModelInfo::new("default", "Default (as set in Claude Code)"),
            ModelInfo::new("opus", "Opus"),
            ModelInfo::new("sonnet", "Sonnet"),
        ]
    }

    fn api_models() -> Vec<ModelInfo> {
        vec![
            ModelInfo::new("claude-opus-5-5", "Claude Opus 5.5"),
            ModelInfo::new("claude-sonnet-5-5", "Claude Sonnet 5.5"),
            ModelInfo::new("claude-haiku-5-5", "Claude Haiku 5.5"),
        ]
    }

    fn both() -> Controller {
        let mut controller = controller(
            &["claude-code", "anthropic"],
            vec![
                ScriptedProvider::new("claude-code", Vec::new()).with_models(claude_models()),
                ScriptedProvider::new("anthropic", Vec::new()).with_models(api_models()),
            ],
        );
        controller.ensure_models("anthropic");
        assert!(controller.settle(Duration::from_secs(10)));
        controller
    }

    fn list(controller: &Controller, search: &str, pill: &Pill) -> Vec<Row> {
        let lookup = |id: &str| controller.models(id);
        let catalog = Catalog {
            statuses: controller.statuses(),
            selected: controller.selected().map(|status| status.info.id.as_str()),
            settings: controller.settings(),
            models: &lookup,
        };
        rows(
            &catalog,
            Query {
                search,
                pill,
                expanded: &BTreeSet::new(),
            },
        )
    }

    fn names(rows: &[Row]) -> Vec<String> {
        rows.iter()
            .map(|row| match row {
                Row::Group { name, .. } => format!("# {name}"),
                Row::Model(model) => format!("{}/{}", model.provider, model.name),
                Row::ShowMore { hidden, .. } => format!("more {hidden}"),
                Row::NotReady(row) => format!("not ready {}", row.name),
                other => format!("{other:?}")
                    .split([' ', '(', '{'])
                    .next()
                    .unwrap()
                    .to_owned(),
            })
            .collect()
    }

    #[test]
    fn the_ai_in_use_comes_first_then_the_others_each_with_one_default_row() {
        let controller = both();
        let rows = list(&controller, "", &Pill::All);
        let names = names(&rows);
        assert_eq!(
            &names[..9],
            [
                "# Claude Code",
                "claude-code/Default",
                "claude-code/Opus",
                "claude-code/Sonnet",
                "# Anthropic",
                "anthropic/Default",
                "anthropic/Opus 5.5",
                "anthropic/Sonnet 5.5",
                "anthropic/Haiku 5.5",
            ]
        );
        // The command-line AI's own default entry is the Default row: one.
        let defaults = rows
            .iter()
            .filter(|row| matches!(row, Row::Model(model) if model.provider == "claude-code" && model.name == "Default"))
            .count();
        assert_eq!(defaults, 1);
        // Its tag is the part in brackets; the API's default has none.
        let Row::Model(default) = &rows[1] else {
            panic!("{:?}", rows[1]);
        };
        assert_eq!(default.tag.as_deref(), Some("as set in Claude Code"));
        let Row::Model(api_default) = &rows[5] else {
            panic!();
        };
        assert_eq!(api_default.tag, None);
        // The AIs that are not ready close the list.
        assert!(names.iter().any(|name| name == "not ready Codex"));
        assert_eq!(names.last().unwrap(), "AddAnother");
    }

    #[test]
    fn the_model_in_use_is_checked_and_the_default_counts_when_none_is_chosen() {
        let mut controller = both();
        let current = |controller: &Controller| -> Vec<String> {
            list(controller, "", &Pill::All)
                .iter()
                .filter_map(|row| match row {
                    Row::Model(model) if model.current => {
                        Some(format!("{}/{}", model.provider, model.name))
                    }
                    _ => None,
                })
                .collect()
        };
        assert_eq!(current(&controller), ["claude-code/Default"]);
        controller.select("anthropic", Some("claude-sonnet-5-5".into()));
        assert_eq!(current(&controller), ["anthropic/Sonnet 5.5"]);
        // The default entry of a command-line AI counts as no choice.
        controller.select("claude-code", Some("default".into()));
        assert_eq!(current(&controller), ["claude-code/Default"]);
    }

    #[test]
    fn stars_come_first_for_the_ais_that_are_ready_and_numbers_count_each_row() {
        let mut controller = both();
        controller.toggle_favorite("anthropic", Some("claude-sonnet-5-5"), "Sonnet 5.5");
        controller.toggle_favorite("claude-code", Some("opus"), "Opus");
        // A star of an AI that is not ready is not listed.
        controller.toggle_favorite("codex", None, "Default");
        let rows = list(&controller, "", &Pill::All);
        let names = names(&rows);
        assert_eq!(
            &names[..4],
            [
                "# Favourites",
                "anthropic/Sonnet 5.5",
                "claude-code/Opus",
                "# Claude Code"
            ]
        );
        let numbers: Vec<u8> = rows
            .iter()
            .filter_map(|row| match row {
                Row::Model(model) => model.number,
                _ => None,
            })
            .collect();
        assert_eq!(numbers, (1..=9).collect::<Vec<u8>>());
        // The starred row and its normal row both have a number.
        let sonnet: Vec<_> = rows
            .iter()
            .filter_map(|row| match row {
                Row::Model(model) if model.name == "Sonnet 5.5" => {
                    Some((model.favourite, model.number))
                }
                _ => None,
            })
            .collect();
        assert_eq!(sonnet, [(true, Some(1)), (true, Some(8))]);
    }

    #[test]
    fn a_group_shows_five_rows_with_the_model_in_use_among_them() {
        let many: Vec<ModelInfo> = (0..12)
            .map(|n| ModelInfo::new(format!("m{n}"), format!("Model {n}")))
            .collect();
        let mut controller = controller(
            &["openai"],
            vec![ScriptedProvider::new("openai", Vec::new()).with_models(many)],
        );
        let rows = list(&controller, "", &Pill::All);
        let names = names(&rows);
        // Default and four models, then "Show 8 more".
        assert_eq!(names[0], "# OpenAI");
        assert_eq!(names[5], "openai/Model 3");
        assert_eq!(names[6], "more 8");
        // The one in use is shown even when it is further down.
        controller.select("openai", Some("m10".into()));
        let rows = list(&controller, "", &Pill::All);
        assert!(rows.iter().any(
            |row| matches!(row, Row::Model(model) if model.current && model.name == "Model 10")
        ));
        // Opened, all of them are listed.
        let lookup = |id: &str| controller.models(id);
        let catalog = Catalog {
            statuses: controller.statuses(),
            selected: Some("openai"),
            settings: controller.settings(),
            models: &lookup,
        };
        let expanded: BTreeSet<String> = ["openai".to_owned()].into();
        let rows = rows_for(&catalog, "", &Pill::All, &expanded);
        assert_eq!(
            rows.iter()
                .filter(|row| matches!(row, Row::Model(_)))
                .count(),
            13
        );
        assert!(!rows.iter().any(|row| matches!(row, Row::ShowMore { .. })));
    }

    fn rows_for(
        catalog: &Catalog<'_>,
        search: &str,
        pill: &Pill,
        expanded: &BTreeSet<String>,
    ) -> Vec<Row> {
        rows(
            catalog,
            Query {
                search,
                pill,
                expanded,
            },
        )
    }

    #[test]
    fn a_search_filters_across_the_ais_and_numbers_what_is_left() {
        let controller = both();
        let rows = list(&controller, "son", &Pill::All);
        assert_eq!(
            names(&rows),
            [
                "# Claude Code",
                "claude-code/Sonnet",
                "# Anthropic",
                "anthropic/Sonnet 5.5"
            ]
        );
        let numbers: Vec<Option<u8>> = rows
            .iter()
            .filter_map(|row| match row {
                Row::Model(model) => Some(model.number),
                _ => None,
            })
            .collect();
        assert_eq!(numbers, [Some(1), Some(2)]);
        // The name of an AI finds all its models.
        let rows = list(&controller, "anthropic", &Pill::All);
        assert_eq!(
            rows.iter()
                .filter(|row| matches!(row, Row::Model(_)))
                .count(),
            4
        );
        // Nothing found.
        let rows = list(&controller, "zzz", &Pill::All);
        assert_eq!(names(&rows), ["NoMatch"]);
        assert_eq!(rows[0], Row::NoMatch("zzz".into()));
    }

    #[test]
    fn a_search_lists_fifty_models_at_most() {
        let many: Vec<ModelInfo> = (0..80)
            .map(|n| ModelInfo::new(format!("m{n}"), format!("Model {n}")))
            .collect();
        let controller = controller(
            &["openrouter"],
            vec![ScriptedProvider::new("openrouter", Vec::new()).with_models(many)],
        );
        let rows = list(&controller, "model", &Pill::All);
        assert_eq!(
            rows.iter()
                .filter(|row| matches!(row, Row::Model(_)))
                .count(),
            SEARCH_ROWS
        );
        assert_eq!(rows.last(), Some(&Row::KeepTyping));
    }

    #[test]
    fn pills_choose_one_ai_or_the_stars() {
        let mut controller = both();
        assert_eq!(
            pills_of(&controller),
            [
                Pill::All,
                Pill::Provider("claude-code".into()),
                Pill::Provider("anthropic".into())
            ]
        );
        controller.toggle_favorite("claude-code", Some("opus"), "Opus");
        assert_eq!(pills_of(&controller)[0], Pill::Favourites);
        let only_api = list(&controller, "", &Pill::Provider("anthropic".into()));
        assert!(only_api.iter().all(|row| match row {
            Row::Group { key, .. } => key == "anthropic",
            Row::Model(model) => model.provider == "anthropic",
            Row::NotReady(_) | Row::NotReadyGroup | Row::AddAnother => false,
            _ => true,
        }));
        let stars = list(&controller, "", &Pill::Favourites);
        assert_eq!(names(&stars), ["# Favourites", "claude-code/Opus"]);
    }

    fn pills_of(controller: &Controller) -> Vec<Pill> {
        let lookup = |id: &str| controller.models(id);
        pills(&Catalog {
            statuses: controller.statuses(),
            selected: controller.selected().map(|status| status.info.id.as_str()),
            settings: controller.settings(),
            models: &lookup,
        })
    }

    #[test]
    fn with_one_ai_and_no_stars_there_is_nothing_to_filter_by() {
        let controller = controller(
            &["claude-code"],
            vec![ScriptedProvider::new("claude-code", Vec::new()).with_models(claude_models())],
        );
        assert!(pills_of(&controller).is_empty());
    }

    #[test]
    fn a_list_on_its_way_or_failed_is_drawn_honestly() {
        let loading = ScriptedProvider::new("claude-code", Vec::new());
        loading.hold_models();
        let broken = ScriptedProvider::new("anthropic", Vec::new());
        broken.fail_models("no answer");
        let source = ScriptedSource::new(statuses(&["claude-code", "anthropic"]))
            .with_provider(loading.clone())
            .with_provider(broken);
        let registry =
            ProviderRegistry::new(AiSettings::default(), Arc::new(MemoryKeyStore::new()));
        let mut controller = Controller::new(registry, Arc::new(source), None);
        controller.ensure_checked();
        while controller.statuses().is_none() {
            controller.poll();
            std::thread::sleep(Duration::from_millis(2));
        }
        controller.ensure_models("anthropic");
        let rows = list(&controller, "", &Pill::All);
        let names = names(&rows);
        assert_eq!(&names[..2], ["# Claude Code", "Loading"]);
        loading.release_models();
        assert!(controller.settle(Duration::from_secs(10)));
        controller.ensure_models("anthropic");
        assert!(controller.settle(Duration::from_secs(10)));
        let rows = list(&controller, "", &Pill::All);
        let at = rows
            .iter()
            .position(|row| matches!(row, Row::Failed { .. }))
            .expect("the failure is listed");
        assert_eq!(rows[at + 1], Row::DefaultStillWorks);
        // The default row of a failed list can still be picked.
        let Row::Model(default) = &rows[at + 2] else {
            panic!("{:?}", rows[at + 2]);
        };
        assert_eq!(
            (default.name.as_str(), default.model.clone()),
            ("Default", None)
        );
    }

    #[test]
    fn a_search_never_says_nothing_matches_while_a_list_is_loading_or_failed() {
        let loading = ScriptedProvider::new("claude-code", Vec::new());
        loading.hold_models();
        let broken = ScriptedProvider::new("anthropic", Vec::new());
        broken.fail_models("no answer");
        let source = ScriptedSource::new(statuses(&["claude-code", "anthropic"]))
            .with_provider(loading.clone())
            .with_provider(broken.clone());
        let registry =
            ProviderRegistry::new(AiSettings::default(), Arc::new(MemoryKeyStore::new()));
        let mut controller = Controller::new(registry, Arc::new(source), None);
        controller.ensure_checked();
        while controller.statuses().is_none() {
            controller.poll();
            std::thread::sleep(Duration::from_millis(2));
        }
        controller.ensure_models("anthropic");
        // One list is on its way, the other could not be had.
        let mut waiting = 0;
        while waiting < 1000
            && !matches!(controller.models("anthropic"), Some(ModelList::Failed(_)))
        {
            controller.poll();
            std::thread::sleep(Duration::from_millis(2));
            waiting += 1;
        }
        assert!(matches!(
            controller.models("claude-code"),
            Some(ModelList::Loading)
        ));
        assert!(matches!(
            controller.models("anthropic"),
            Some(ModelList::Failed(_))
        ));
        let rows = list(&controller, "zzz", &Pill::All);
        assert!(
            !rows.iter().any(|row| matches!(row, Row::NoMatch(_))),
            "{:?}",
            names(&rows)
        );
        // Both are drawn, with the way to try the failed one again, and
        // neither offers its default row for the search to find.
        assert!(rows.iter().any(|row| matches!(row, Row::Loading)));
        assert!(rows.iter().any(|row| matches!(row, Row::Failed { .. })));
        assert!(!rows.iter().any(|row| matches!(row, Row::DefaultStillWorks)));
        assert!(!rows.iter().any(|row| matches!(row, Row::Model(_))));

        // Once every list is known, a search with no match says so.
        loading.release_models();
        broken.heal_models();
        controller.retry_models("anthropic");
        assert!(controller.settle(Duration::from_secs(10)));
        let rows = list(&controller, "zzz", &Pill::All);
        assert_eq!(names(&rows), ["NoMatch"]);
    }

    #[test]
    fn each_ai_that_is_not_ready_says_why_and_leads_to_its_settings() {
        let mut checked = statuses(&["claude-code"]);
        for status in &mut checked {
            match status.info.id.as_str() {
                "codex" => {
                    status.readiness =
                        moshionly_ai::Readiness::not_ready(ReadyState::NotSignedIn, "x");
                }
                "gemini-cli" => {
                    status.readiness = moshionly_ai::Readiness::not_ready(ReadyState::Unknown, "x");
                }
                "cursor-agent" => {
                    status.readiness = moshionly_ai::Readiness::ready("x");
                    status.enabled = false;
                }
                _ => {}
            }
        }
        let lookup = |_: &str| None;
        let settings = AiSettings::default();
        let rows = not_ready_rows(&Catalog {
            statuses: Some(&checked),
            selected: Some("claude-code"),
            settings: &settings,
            models: &lookup,
        });
        let reasons: Vec<(String, &str, Option<&str>)> = rows
            .iter()
            .filter_map(|row| match row {
                Row::NotReady(row) => Some((row.name.clone(), row.reason, row.button)),
                _ => None,
            })
            .collect();
        assert_eq!(
            reasons,
            [
                ("Cursor Agent".to_owned(), "Turned off", Some("Turn on")),
                (
                    "Codex".to_owned(),
                    "Installed. Sign-in needed",
                    Some("Sign in")
                ),
                (
                    "Gemini CLI".to_owned(),
                    "Not working",
                    Some("Open settings")
                ),
                (
                    "Grok Build".to_owned(),
                    "Not installed",
                    Some("How to install")
                ),
                ("Anthropic".to_owned(), "No key yet", Some("Add a key")),
            ]
        );
        assert_eq!(rows[0], Row::NotReadyGroup);
        assert_eq!(rows.last(), Some(&Row::AddAnother));
        // Not installed.
        let fresh = statuses(&[]);
        let rows = not_ready_rows(&Catalog {
            statuses: Some(&fresh),
            selected: None,
            settings: &settings,
            models: &lookup,
        });
        assert!(rows.iter().any(|row| matches!(
            row,
            Row::NotReady(row) if row.name == "Claude Code" && row.reason == "Not installed" && row.button == Some("How to install")
        )));
        // Not asked yet.
        let rows = not_ready_rows(&Catalog {
            statuses: None,
            selected: None,
            settings: &settings,
            models: &lookup,
        });
        assert_eq!(rows, [Row::Checking]);
    }

    #[test]
    fn a_computer_with_nothing_set_up_lists_every_ai_and_still_the_way_to_add_a_key() {
        let fresh = statuses(&[]);
        let lookup = |_: &str| None;
        let settings = AiSettings::default();
        let rows = not_ready_rows(&Catalog {
            statuses: Some(&fresh),
            selected: None,
            settings: &settings,
            models: &lookup,
        });
        let names: Vec<&str> = rows
            .iter()
            .filter_map(|row| match row {
                Row::NotReady(row) => Some(row.name.as_str()),
                _ => None,
            })
            .collect();
        assert_eq!(
            names,
            [
                "Claude Code",
                "Cursor Agent",
                "Codex",
                "Gemini CLI",
                "Grok Build",
                "Anthropic"
            ]
        );
    }

    #[test]
    fn names_are_short() {
        assert_eq!(short_name("Claude Sonnet 5.5"), "Sonnet 5.5");
        assert_eq!(short_name("Default (as set in Claude Code)"), "Default");
        assert_eq!(short_name("gpt-6.2-sol"), "gpt-6.2-sol");
        assert_eq!(
            default_tag("Default (as set in Codex)").as_deref(),
            Some("as set in Codex")
        );
        assert_eq!(default_tag("Default"), None);
    }
}
