//! Canonical JSON: 2-space indent, trailing newline, schema key order then
//! sorted `additionalProperties`.

use aa_ipc::{ChatIndex, CompendiumEntry, Lease, PatchRecord, Universe, WorkMeta};
use serde_json::{Map, Value};

use crate::error::{Error, Result};

const UNIVERSE_KEYS: &[&str] = &[
    "schemaVersion",
    "id",
    "name",
    "createdAt",
    "updatedAt",
    "books",
    "series",
    "compendiumTypes",
    "compendiumFolders",
    "settings",
];
const BOOK_KEYS: &[&str] = &["id", "slug", "title", "order", "path"];
const SERIES_KEYS: &[&str] = &["id", "name", "bookIds"];
const SETTINGS_KEYS: &[&str] = &[
    "generateStubNotes",
    "commitChats",
    "defaultModel",
    "spellEnabled",
    "spellDialect",
    "spellWords",
];
const MODEL_KEYS: &[&str] = &["provider", "id"];
const FOLDER_KEYS: &[&str] = &["character", "location", "object", "lore"];
const COMPENDIUM_KEYS: &[&str] = &[
    "schemaVersion",
    "id",
    "type",
    "name",
    "slug",
    "aliases",
    "tags",
    "includeInAi",
    "nwd",
    "image",
    "fields",
    "relations",
    "progressions",
    "createdAt",
    "updatedAt",
];
const IMAGE_KEYS: &[&str] = &["rel", "description"];
const RELATION_KEYS: &[&str] = &["id", "kind", "targetType", "targetId", "note"];
const PROGRESSION_KEYS: &[&str] = &[
    "id",
    "field",
    "value",
    "appliesFrom",
    "appliesUntil",
    "note",
    "updatedAt",
];
const STORY_TIME_KEYS: &[&str] = &[
    "bookId",
    "bookOrder",
    "sceneHandle",
    "sceneOrder",
    "headingPath",
];
const PATCH_KEYS: &[&str] = &[
    "schemaVersion",
    "id",
    "createdAt",
    "job",
    "sessionId",
    "status",
    "kind",
    "structure",
    "groupId",
    "summary",
    "findings",
    "author",
    "origin",
    "files",
];
const PATCH_ORIGIN_KEYS: &[&str] = &[
    "kind",
    "connectionId",
    "connectionLabel",
    "clientName",
    "clientVersion",
];
const PATCH_FILE_KEYS: &[&str] = &[
    "path",
    "baseHash",
    "proposedText",
    "diff",
    "newFile",
    "deleteFile",
];
const FINDING_KEYS: &[&str] = &[
    "id",
    "severity",
    "code",
    "message",
    "at",
    "compendiumId",
    "span",
];
const CHATS_INDEX_KEYS: &[&str] = &["schemaVersion", "sessions"];
const LEASE_KEYS: &[&str] = &["schemaVersion", "deviceId", "name", "until"];
const WORK_KEYS: &[&str] = &[
    "schemaVersion",
    "form",
    "levels",
    "lengthScheme",
    "targetWords",
    "publication",
    "collectionKind",
    "omnibusOrder",
    "nodes",
    "members",
    "plan",
];
const WORK_LEVELS_KEYS: &[&str] = &["group", "title", "unit", "scene", "section"];
const WORK_LEVEL_KEYS: &[&str] = &["label", "use", "numbered"];
const WORK_NODE_KEYS: &[&str] = &[
    "role",
    "targetWords",
    "release",
    "recapOf",
    "planStep",
    "planRow",
];
const WORK_PLAN_KEYS: &[&str] = &[
    "method",
    "startedAt",
    "sizing",
    "targets",
    "ignoredChecks",
    "order",
    "steps",
];
const WORK_PLAN_STEP_KEYS: &[&str] = &[
    "state",
    "label",
    "custom",
    "doneAt",
    "hash",
    "basedOn",
    "compendiumIds",
];
const WORK_RELEASE_KEYS: &[&str] = &[
    "index",
    "state",
    "scheduledAt",
    "publishedAt",
    "publishedHash",
    "links",
];
const WORK_LINK_KEYS: &[&str] = &["label", "url"];
const WORK_PUBLICATION_KEYS: &[&str] = &["releaseIndex", "publishedAt"];
const WORK_MEMBER_KEYS: &[&str] = &["bookId", "titleOverride"];
const CHAT_SESSION_KEYS: &[&str] = &["file", "job", "tag", "producedAcceptedCanon"];

pub fn universe_to_canonical_json(universe: &Universe) -> Result<String> {
    let mut value = serde_json::to_value(universe).map_err(|e| Error::Json(e.to_string()))?;
    if let Some(obj) = value.as_object_mut() {
        *obj = order_map(std::mem::take(obj), UNIVERSE_KEYS);
        if let Some(books) = obj.get_mut("books").and_then(|v| v.as_array_mut()) {
            for book in books {
                if let Some(m) = book.as_object_mut() {
                    *m = order_map(std::mem::take(m), BOOK_KEYS);
                }
            }
        }
        if let Some(series) = obj.get_mut("series").and_then(|v| v.as_array_mut()) {
            for shelf in series {
                if let Some(m) = shelf.as_object_mut() {
                    *m = order_map(std::mem::take(m), SERIES_KEYS);
                }
            }
        }
        if let Some(folders) = obj
            .get_mut("compendiumFolders")
            .and_then(|v| v.as_object_mut())
        {
            *folders = order_map(std::mem::take(folders), FOLDER_KEYS);
        }
        if let Some(settings) = obj.get_mut("settings").and_then(|v| v.as_object_mut()) {
            *settings = order_map(std::mem::take(settings), SETTINGS_KEYS);
            if let Some(model) = settings
                .get_mut("defaultModel")
                .and_then(|v| v.as_object_mut())
            {
                *model = order_map(std::mem::take(model), MODEL_KEYS);
            }
        }
    }
    pretty_json(&value)
}

pub fn compendium_to_canonical_json(entry: &CompendiumEntry) -> Result<String> {
    let mut value = serde_json::to_value(entry).map_err(|e| Error::Json(e.to_string()))?;
    if let Some(obj) = value.as_object_mut() {
        *obj = order_map(std::mem::take(obj), COMPENDIUM_KEYS);
        if let Some(img) = obj.get_mut("image").and_then(|v| v.as_object_mut()) {
            *img = order_map(std::mem::take(img), IMAGE_KEYS);
        }
        if let Some(fields) = obj.get_mut("fields").and_then(|v| v.as_object_mut()) {
            *fields = sort_keys(std::mem::take(fields));
        }
        if let Some(rels) = obj.get_mut("relations").and_then(|v| v.as_array_mut()) {
            for rel in rels {
                if let Some(m) = rel.as_object_mut() {
                    *m = order_map(std::mem::take(m), RELATION_KEYS);
                }
            }
        }
        if let Some(prgs) = obj.get_mut("progressions").and_then(|v| v.as_array_mut()) {
            for p in prgs {
                if let Some(m) = p.as_object_mut() {
                    order_story_times(m);
                    *m = order_map(std::mem::take(m), PROGRESSION_KEYS);
                }
            }
        }
    }
    pretty_json(&value)
}

pub fn chats_to_canonical_json(index: &ChatIndex) -> Result<String> {
    let mut value = serde_json::to_value(index).map_err(|e| Error::Json(e.to_string()))?;
    if let Some(obj) = value.as_object_mut() {
        if let Some(sessions) = obj.get_mut("sessions").and_then(|v| v.as_array_mut()) {
            for s in sessions {
                if let Some(m) = s.as_object_mut() {
                    *m = order_map(std::mem::take(m), CHAT_SESSION_KEYS);
                }
            }
        }
        *obj = order_map(std::mem::take(obj), CHATS_INDEX_KEYS);
    }
    pretty_json(&value)
}

pub fn lease_to_canonical_json(lease: &Lease) -> Result<String> {
    let mut value = serde_json::to_value(lease).map_err(|e| Error::Json(e.to_string()))?;
    if let Some(obj) = value.as_object_mut() {
        *obj = order_map(std::mem::take(obj), LEASE_KEYS);
    }
    pretty_json(&value)
}

pub fn patch_to_canonical_json(record: &PatchRecord) -> Result<String> {
    let mut value = serde_json::to_value(record).map_err(|e| Error::Json(e.to_string()))?;
    if let Some(obj) = value.as_object_mut() {
        if let Some(findings) = obj.get_mut("findings").and_then(|v| v.as_array_mut()) {
            for f in findings {
                if let Some(m) = f.as_object_mut() {
                    order_story_times(m);
                    if let Some(at) = m.get_mut("at").and_then(|v| v.as_object_mut()) {
                        *at = order_map(std::mem::take(at), STORY_TIME_KEYS);
                    }
                    *m = order_map(std::mem::take(m), FINDING_KEYS);
                }
            }
        }
        if let Some(origin) = obj.get_mut("origin").and_then(|v| v.as_object_mut()) {
            *origin = order_map(std::mem::take(origin), PATCH_ORIGIN_KEYS);
        }
        if let Some(files) = obj.get_mut("files").and_then(|v| v.as_array_mut()) {
            for f in files {
                if let Some(m) = f.as_object_mut() {
                    *m = order_map(std::mem::take(m), PATCH_FILE_KEYS);
                }
            }
        }
        *obj = order_map(std::mem::take(obj), PATCH_KEYS);
    }
    pretty_json(&value)
}

/// `books/<slug>/work.json`: schema key order, unknown keys sorted after,
/// node handles sorted.
pub fn work_to_canonical_json(work: &WorkMeta) -> Result<String> {
    let mut value = serde_json::to_value(work).map_err(|e| Error::Json(e.to_string()))?;
    if let Some(obj) = value.as_object_mut() {
        if let Some(levels) = obj.get_mut("levels").and_then(|v| v.as_object_mut()) {
            for (_, level) in levels.iter_mut() {
                if let Some(m) = level.as_object_mut() {
                    *m = order_map(std::mem::take(m), WORK_LEVEL_KEYS);
                }
            }
            *levels = order_map(std::mem::take(levels), WORK_LEVELS_KEYS);
        }
        if let Some(p) = obj.get_mut("publication").and_then(|v| v.as_object_mut()) {
            *p = order_map(std::mem::take(p), WORK_PUBLICATION_KEYS);
        }
        if let Some(nodes) = obj.get_mut("nodes").and_then(|v| v.as_object_mut()) {
            for (_, node) in nodes.iter_mut() {
                let Some(m) = node.as_object_mut() else {
                    continue;
                };
                if let Some(r) = m.get_mut("release").and_then(|v| v.as_object_mut()) {
                    if let Some(links) = r.get_mut("links").and_then(|v| v.as_array_mut()) {
                        for link in links {
                            if let Some(l) = link.as_object_mut() {
                                *l = order_map(std::mem::take(l), WORK_LINK_KEYS);
                            }
                        }
                    }
                    *r = order_map(std::mem::take(r), WORK_RELEASE_KEYS);
                }
                *m = order_map(std::mem::take(m), WORK_NODE_KEYS);
            }
            *nodes = sort_keys(std::mem::take(nodes));
        }
        if let Some(plan) = obj.get_mut("plan").and_then(|v| v.as_object_mut()) {
            if let Some(steps) = plan.get_mut("steps").and_then(|v| v.as_object_mut()) {
                for (_, step) in steps.iter_mut() {
                    if let Some(m) = step.as_object_mut() {
                        *m = order_map(std::mem::take(m), WORK_PLAN_STEP_KEYS);
                    }
                }
            }
            *plan = order_map(std::mem::take(plan), WORK_PLAN_KEYS);
        }
        if let Some(members) = obj.get_mut("members").and_then(|v| v.as_array_mut()) {
            for member in members {
                if let Some(m) = member.as_object_mut() {
                    *m = order_map(std::mem::take(m), WORK_MEMBER_KEYS);
                }
            }
        }
        *obj = order_map(std::mem::take(obj), WORK_KEYS);
    }
    pretty_json(&value)
}

fn pretty_json(value: &Value) -> Result<String> {
    let mut text = serde_json::to_string_pretty(value).map_err(|e| Error::Json(e.to_string()))?;
    if !text.ends_with('\n') {
        text.push('\n');
    }
    Ok(text)
}

fn order_story_times(m: &mut Map<String, Value>) {
    for key in ["appliesFrom", "appliesUntil"] {
        if let Some(st) = m.get_mut(key).and_then(|v| v.as_object_mut()) {
            *st = order_map(std::mem::take(st), STORY_TIME_KEYS);
        }
    }
}

fn sort_keys(input: Map<String, Value>) -> Map<String, Value> {
    let mut keys: Vec<_> = input.keys().cloned().collect();
    keys.sort();
    let mut out = Map::new();
    for k in keys {
        if let Some(v) = input.get(&k) {
            out.insert(k, v.clone());
        }
    }
    out
}

fn order_map(input: Map<String, Value>, preferred: &[&str]) -> Map<String, Value> {
    let mut out = Map::new();
    for key in preferred {
        if let Some(v) = input.get(*key) {
            out.insert((*key).to_string(), v.clone());
        }
    }
    let mut extras: Vec<_> = input
        .into_iter()
        .filter(|(k, _)| !preferred.contains(&k.as_str()))
        .collect();
    extras.sort_by(|a, b| a.0.cmp(&b.0));
    for (k, v) in extras {
        out.insert(k, v);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use aa_ipc::{CommitChats, CompendiumEntry, ModelRef, Universe, UniverseSettings};

    #[test]
    fn key_order_matches_schema() {
        let u = Universe {
            schema_version: 1,
            id: "01TEST".into(),
            name: "Ember Sea".into(),
            created_at: Some("2026-09-02T12:00:00Z".into()),
            updated_at: Some("2026-09-02T12:00:00Z".into()),
            books: vec![],
            series: None,
            compendium_types: Some(vec!["character".into()]),
            compendium_folders: None,
            settings: Some(UniverseSettings {
                generate_stub_notes: Some(false),
                commit_chats: Some(CommitChats::Research),
                default_model: Some(ModelRef {
                    provider: "xai".into(),
                    id: "grok-4".into(),
                }),
                ..Default::default()
            }),
            extra: Default::default(),
        };
        let text = universe_to_canonical_json(&u).unwrap();
        let schema = text.find("\"schemaVersion\"").unwrap();
        let id = text.find("\"id\"").unwrap();
        let name = text.find("\"name\"").unwrap();
        let books = text.find("\"books\"").unwrap();
        let settings = text.find("\"settings\"").unwrap();
        assert!(schema < id && id < name && name < books && books < settings);
        assert!(text.ends_with('\n'));
        assert!(text.contains("  \"schemaVersion\": 1,\n"));
    }

    #[test]
    fn series_key_order_follows_books() {
        let u = Universe {
            schema_version: 1,
            id: "01TEST".into(),
            name: "Ember Sea".into(),
            created_at: None,
            updated_at: None,
            books: vec![],
            series: Some(vec![aa_ipc::SeriesRef {
                id: "harbor".into(),
                name: "Harbor".into(),
                book_ids: vec!["the-wake".into()],
                extra: Default::default(),
            }]),
            compendium_types: None,
            compendium_folders: None,
            settings: None,
            extra: Default::default(),
        };
        let text = universe_to_canonical_json(&u).unwrap();
        let books = text.find("\"books\"").unwrap();
        let series = text.find("\"series\"").unwrap();
        let book_ids = text.find("\"bookIds\"").unwrap();
        assert!(books < series && series < book_ids);
        assert!(text.contains("\"the-wake\""));
        let again: Universe = serde_json::from_str(&text).unwrap();
        assert_eq!(
            again.series.unwrap()[0].book_ids,
            vec!["the-wake".to_string()]
        );
    }

    #[test]
    fn unknown_book_keys_sort_after_schema_keys_golden() {
        let doc = r#"{"schemaVersion":1,"id":"01TEST","name":"Ember Sea","books":[{"zzList":[1,"two",{"b":2,"a":1}],"mNested":{"form":"novella","n":null},"title":"The Wake","aaScalar":7,"path":"books/the-wake","order":1,"slug":"the-wake","id":"the-wake"}]}"#;
        let u: Universe = serde_json::from_str(doc).unwrap();
        assert_eq!(u.books[0].extra.len(), 3);
        let text = universe_to_canonical_json(&u).unwrap();
        // Unknown book keys sort after the schema keys. Their values are
        // kept verbatim, nested key order included.
        let golden = r#"{
  "schemaVersion": 1,
  "id": "01TEST",
  "name": "Ember Sea",
  "books": [
    {
      "id": "the-wake",
      "slug": "the-wake",
      "title": "The Wake",
      "order": 1,
      "path": "books/the-wake",
      "aaScalar": 7,
      "mNested": {
        "form": "novella",
        "n": null
      },
      "zzList": [
        1,
        "two",
        {
          "b": 2,
          "a": 1
        }
      ]
    }
  ]
}
"#;
        assert_eq!(text, golden);
        let again: Universe = serde_json::from_str(&text).unwrap();
        assert_eq!(again, u);
        assert_eq!(universe_to_canonical_json(&again).unwrap(), golden);
    }

    #[test]
    fn compendium_key_order_matches_schema() {
        let e = CompendiumEntry {
            schema_version: 1,
            id: "mara".into(),
            type_: "character".into(),
            name: "Mara Sen".into(),
            slug: "mara".into(),
            nwd: "compendium/characters/mara.nwd".into(),
            aliases: vec!["Sen".into()],
            tags: vec!["Mara".into()],
            include_in_ai: Some(true),
            image: None,
            fields: None,
            relations: vec![],
            progressions: vec![],
            created_at: Some("2026-09-02T12:00:00Z".into()),
            updated_at: Some("2026-09-02T12:00:00Z".into()),
            extra: Default::default(),
        };
        let text = compendium_to_canonical_json(&e).unwrap();
        let schema = text.find("\"schemaVersion\"").unwrap();
        let id = text.find("\"id\"").unwrap();
        let ty = text.find("\"type\"").unwrap();
        let nwd = text.find("\"nwd\"").unwrap();
        assert!(schema < id && id < ty && ty < nwd);
        assert!(text.ends_with('\n'));
    }
}
