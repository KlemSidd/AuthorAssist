//! Default new-book `nwProject.nwx`: title, chapter, nested scene (format 1.5 rev 6).

use std::collections::HashSet;

use crate::count::{count_text, first_heading, heading_prefix, TextCounts};
use crate::error::Result;
use crate::handle::{generate_handle, generate_project_id};
use crate::nwd::NwdDocument;
use crate::nwx::{app_version, HEX_VERSION};
use crate::stamp::now_timestamp;
use crate::xml_store::xml_escape;

pub struct NewBook {
    pub name: String,
    pub author: Option<String>,
    pub timestamp: Option<String>,
    pub scene_name: Option<String>,
    /// Which outline the new project starts with. Every layout is a
    /// FileFormatSpec 1.5 rev 6 project.
    pub seed: SeedLayout,
}

/// The outline a new work starts with (design § Forms, Presets).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SeedLayout {
    /// Today's seed: title page, Chapter (H2), nested Scene (H3).
    #[default]
    Novel,
    /// Title page and one Scene (H3) at the root: short story, flash, novelette.
    ScenesOnly,
    /// Title page, a Season folder, an Episode (H2) with a Scene (H3) child.
    Serial,
    /// Title page and a Story folder with a Scene (H3): a collection written as one.
    StoryFolders,
    /// Title page and an Introduction (front matter). No prose.
    CompiledCollection,
}

/// What a seeded item is for, so the caller can set roles in `work.json`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SeedRole {
    Title,
    Group,
    Unit,
    Scene,
    FrontMatter,
}

pub struct NewBookDoc {
    pub handle: String,
    pub nwd: String,
}

pub struct NewBookFiles {
    pub xml: String,
    pub documents: Vec<NewBookDoc>,
    pub project_id: String,
    pub root_handle: String,
    pub title_handle: String,
    pub chapter_handle: Option<String>,
    pub scene_handle: Option<String>,
    /// Every seeded item below the root, in outline order.
    pub seeded: Vec<(SeedRole, String)>,
}

fn seed_doc(
    handle: &str,
    parent: &str,
    name: &str,
    heading: &str,
) -> (String, TextCounts, &'static str) {
    let body = format!("{} {name}\n\n", heading_prefix(Some(heading)));
    let counts = count_text(&body);
    let heading = first_heading(&body);
    let doc = NwdDocument {
        handle: Some(handle.to_string()),
        recovery: crate::nwd::RecoveryHeader::default(),
        body,
        raw: String::new(),
    };
    let nwd = doc.render(
        name,
        Some(parent),
        crate::nwx::ItemClass::Novel,
        Some(crate::nwx::ItemLayout::Document),
    );
    (nwd, counts, heading)
}

pub struct NewHoldingsFiles {
    pub xml: String,
    pub project_id: String,
    pub root_handle: String,
}

/// A FileFormatSpec 1.5 project whose Novel root is named Holdings.
/// No title page, chapter, or scene.
pub fn new_holdings(timestamp: Option<String>) -> Result<NewHoldingsFiles> {
    let root_handle = generate_handle(&HashSet::new())?;
    let project_id = generate_project_id()?;
    let timestamp = timestamp.unwrap_or_else(now_timestamp);
    let app = app_version();
    let xml = format!(
        "\
<?xml version='1.0' encoding='utf-8'?>
<novelWriterXML appVersion=\"{app}\" hexVersion=\"{HEX_VERSION}\" fileVersion=\"1.5\" fileRevision=\"6\" timeStamp=\"{timestamp}\">
  <project id=\"{project_id}\" saveCount=\"1\" autoCount=\"0\" editTime=\"0\">
    <name>Holdings</name>
  </project>
  <settings>
    <status>
      <entry key=\"s000001\" count=\"1\" color=\"#777777\" shape=\"SQUARE\">None</entry>
      <entry key=\"s000002\" count=\"0\" color=\"#71aacc\" shape=\"SQUARE\">Outline</entry>
      <entry key=\"s000003\" count=\"0\" color=\"#f8d377\" shape=\"SQUARE\">Draft</entry>
      <entry key=\"s000004\" count=\"0\" color=\"#e0974c\" shape=\"SQUARE\">1st Edit</entry>
      <entry key=\"s000005\" count=\"0\" color=\"#d65745\" shape=\"SQUARE\">2nd Edit</entry>
      <entry key=\"s000006\" count=\"0\" color=\"#6ba368\" shape=\"SQUARE\">Done</entry>
    </status>
    <importance>
      <entry key=\"i000001\" count=\"1\" color=\"#777777\" shape=\"SQUARE\">None</entry>
      <entry key=\"i000002\" count=\"0\" color=\"#71aacc\" shape=\"SQUARE\">Minor</entry>
      <entry key=\"i000003\" count=\"0\" color=\"#d65745\" shape=\"SQUARE\">Major</entry>
    </importance>
  </settings>
  <content items=\"1\" novelWords=\"0\" notesWords=\"0\" novelChars=\"0\" notesChars=\"0\">
    <item handle=\"{root_handle}\" parent=\"None\" root=\"{root_handle}\" order=\"0\" type=\"ROOT\" class=\"NOVEL\">
      <meta expanded=\"yes\"/>
      <name status=\"s000001\" import=\"i000001\">Holdings</name>
    </item>
  </content>
</novelWriterXML>
"
    );
    Ok(NewHoldingsFiles {
        xml,
        project_id,
        root_handle,
    })
}

pub fn new_book(spec: &NewBook) -> Result<NewBookFiles> {
    match spec.seed {
        SeedLayout::Novel => novel_book(spec),
        layout => seeded_book(spec, layout),
    }
}

fn novel_book(spec: &NewBook) -> Result<NewBookFiles> {
    let mut used = HashSet::new();
    let root_handle = generate_handle(&used)?;
    used.insert(root_handle.clone());
    let title_handle = generate_handle(&used)?;
    used.insert(title_handle.clone());
    let chapter_handle = generate_handle(&used)?;
    used.insert(chapter_handle.clone());
    let scene_handle = generate_handle(&used)?;
    let project_id = generate_project_id()?;
    let timestamp = spec.timestamp.clone().unwrap_or_else(now_timestamp);
    let title_name = spec.name.trim();
    let title_name = if title_name.is_empty() {
        "Title Page"
    } else {
        title_name
    };
    let scene_name = spec
        .scene_name
        .as_deref()
        .filter(|s| !s.is_empty())
        .unwrap_or("Scene");
    let app = app_version();

    let (title_nwd, title_c, title_h) = seed_doc(&title_handle, &root_handle, title_name, "H1");
    let (chapter_nwd, chapter_c, chapter_h) =
        seed_doc(&chapter_handle, &root_handle, "Chapter", "H2");
    let (scene_nwd, scene_c, scene_h) = seed_doc(&scene_handle, &chapter_handle, scene_name, "H3");

    let words = title_c.words + chapter_c.words + scene_c.words;
    let chars = title_c.chars + chapter_c.chars + scene_c.chars;

    let author_xml = spec
        .author
        .as_ref()
        .map(|a| format!("    <author>{}</author>\n", xml_escape(a)))
        .unwrap_or_default();

    let xml = format!(
        "\
<?xml version='1.0' encoding='utf-8'?>
<novelWriterXML appVersion=\"{app}\" hexVersion=\"{HEX_VERSION}\" fileVersion=\"1.5\" fileRevision=\"6\" timeStamp=\"{timestamp}\">
  <project id=\"{project_id}\" saveCount=\"1\" autoCount=\"0\" editTime=\"0\">
    <name>{name}</name>
{author_xml}  </project>
  <settings>
    <status>
      <entry key=\"s000001\" count=\"4\" color=\"#777777\" shape=\"SQUARE\">None</entry>
      <entry key=\"s000002\" count=\"0\" color=\"#71aacc\" shape=\"SQUARE\">Outline</entry>
      <entry key=\"s000003\" count=\"0\" color=\"#f8d377\" shape=\"SQUARE\">Draft</entry>
      <entry key=\"s000004\" count=\"0\" color=\"#e0974c\" shape=\"SQUARE\">1st Edit</entry>
      <entry key=\"s000005\" count=\"0\" color=\"#d65745\" shape=\"SQUARE\">2nd Edit</entry>
      <entry key=\"s000006\" count=\"0\" color=\"#6ba368\" shape=\"SQUARE\">Done</entry>
    </status>
    <importance>
      <entry key=\"i000001\" count=\"4\" color=\"#777777\" shape=\"SQUARE\">None</entry>
      <entry key=\"i000002\" count=\"0\" color=\"#71aacc\" shape=\"SQUARE\">Minor</entry>
      <entry key=\"i000003\" count=\"0\" color=\"#d65745\" shape=\"SQUARE\">Major</entry>
    </importance>
  </settings>
  <content items=\"4\" novelWords=\"{words}\" notesWords=\"0\" novelChars=\"{chars}\" notesChars=\"0\">
    <item handle=\"{root_handle}\" parent=\"None\" root=\"{root_handle}\" order=\"0\" type=\"ROOT\" class=\"NOVEL\">
      <meta expanded=\"yes\"/>
      <name status=\"s000001\" import=\"i000001\">Novel</name>
    </item>
    <item handle=\"{title_handle}\" parent=\"{root_handle}\" root=\"{root_handle}\" order=\"0\" type=\"FILE\" class=\"NOVEL\" layout=\"DOCUMENT\">
      <meta expanded=\"no\" heading=\"{title_h}\" charCount=\"{title_chars}\" wordCount=\"{title_words}\" paraCount=\"{title_paras}\" cursorPos=\"0\"/>
      <name status=\"s000001\" import=\"i000001\" active=\"yes\">{title}</name>
    </item>
    <item handle=\"{chapter_handle}\" parent=\"{root_handle}\" root=\"{root_handle}\" order=\"1\" type=\"FILE\" class=\"NOVEL\" layout=\"DOCUMENT\">
      <meta expanded=\"yes\" heading=\"{chapter_h}\" charCount=\"{chapter_chars}\" wordCount=\"{chapter_words}\" paraCount=\"{chapter_paras}\" cursorPos=\"0\"/>
      <name status=\"s000001\" import=\"i000001\" active=\"yes\">Chapter</name>
    </item>
    <item handle=\"{scene_handle}\" parent=\"{chapter_handle}\" root=\"{root_handle}\" order=\"0\" type=\"FILE\" class=\"NOVEL\" layout=\"DOCUMENT\">
      <meta expanded=\"no\" heading=\"{scene_h}\" charCount=\"{scene_chars}\" wordCount=\"{scene_words}\" paraCount=\"{scene_paras}\" cursorPos=\"0\"/>
      <name status=\"s000001\" import=\"i000001\" active=\"yes\">{scene}</name>
    </item>
  </content>
</novelWriterXML>
",
        name = xml_escape(&spec.name),
        title = xml_escape(title_name),
        title_chars = title_c.chars,
        title_words = title_c.words,
        title_paras = title_c.paras,
        chapter_chars = chapter_c.chars,
        chapter_words = chapter_c.words,
        chapter_paras = chapter_c.paras,
        scene_chars = scene_c.chars,
        scene_words = scene_c.words,
        scene_paras = scene_c.paras,
        scene = xml_escape(scene_name),
    );

    Ok(NewBookFiles {
        xml,
        documents: vec![
            NewBookDoc {
                handle: title_handle.clone(),
                nwd: title_nwd,
            },
            NewBookDoc {
                handle: chapter_handle.clone(),
                nwd: chapter_nwd,
            },
            NewBookDoc {
                handle: scene_handle.clone(),
                nwd: scene_nwd,
            },
        ],
        project_id,
        root_handle,
        seeded: vec![
            (SeedRole::Title, title_handle.clone()),
            (SeedRole::Unit, chapter_handle.clone()),
            (SeedRole::Scene, scene_handle.clone()),
        ],
        title_handle,
        chapter_handle: Some(chapter_handle),
        scene_handle: Some(scene_handle),
    })
}

struct Seed {
    role: SeedRole,
    /// Index into the seed list of the parent; `None` is the Novel root.
    parent: Option<usize>,
    name: String,
    /// `None` for a FOLDER.
    heading: Option<&'static str>,
    body: Option<String>,
}

fn seeds_for(layout: SeedLayout, title: &str, scene: &str) -> Vec<Seed> {
    let doc = |role, parent, name: &str, heading| Seed {
        role,
        parent,
        name: name.to_string(),
        heading: Some(heading),
        body: None,
    };
    let folder = |role, parent, name: &str| Seed {
        role,
        parent,
        name: name.to_string(),
        heading: None,
        body: None,
    };
    let mut seeds = vec![doc(SeedRole::Title, None, title, "H1")];
    match layout {
        SeedLayout::Novel => {
            seeds.push(doc(SeedRole::Unit, None, "Chapter", "H2"));
            seeds.push(doc(SeedRole::Scene, Some(1), scene, "H3"));
        }
        SeedLayout::ScenesOnly => {
            seeds.push(doc(SeedRole::Scene, None, scene, "H3"));
        }
        SeedLayout::Serial => {
            seeds.push(folder(SeedRole::Group, None, "Season One"));
            seeds.push(doc(SeedRole::Unit, Some(1), "Episode", "H2"));
            seeds.push(doc(SeedRole::Scene, Some(2), scene, "H3"));
        }
        SeedLayout::StoryFolders => {
            seeds.push(folder(SeedRole::Group, None, "Story"));
            seeds.push(doc(SeedRole::Scene, Some(1), scene, "H3"));
        }
        SeedLayout::CompiledCollection => {
            let mut intro = doc(SeedRole::FrontMatter, None, "Introduction", "H1");
            intro.body = Some("#! Introduction\n\n".to_string());
            seeds.push(intro);
        }
    }
    seeds
}

/// Every layout other than [`SeedLayout::Novel`]. The novel seed keeps its
/// own template so its bytes never change.
fn seeded_book(spec: &NewBook, layout: SeedLayout) -> Result<NewBookFiles> {
    let title_name = spec.name.trim();
    let title_name = if title_name.is_empty() {
        "Title Page"
    } else {
        title_name
    };
    let scene_name = spec
        .scene_name
        .as_deref()
        .filter(|s| !s.is_empty())
        .unwrap_or("Scene");
    let seeds = seeds_for(layout, title_name, scene_name);

    let mut used = HashSet::new();
    let root_handle = generate_handle(&used)?;
    used.insert(root_handle.clone());
    let mut handles = Vec::with_capacity(seeds.len());
    for _ in &seeds {
        let h = generate_handle(&used)?;
        used.insert(h.clone());
        handles.push(h);
    }
    let project_id = generate_project_id()?;
    let timestamp = spec.timestamp.clone().unwrap_or_else(now_timestamp);
    let app = app_version();

    let mut items_xml = Vec::new();
    let mut documents = Vec::new();
    let mut words = 0u64;
    let mut chars = 0u64;
    let mut next_order: std::collections::HashMap<Option<usize>, i32> =
        std::collections::HashMap::new();
    for (i, seed) in seeds.iter().enumerate() {
        let handle = handles.get(i).cloned().unwrap_or_default();
        let parent = match seed.parent {
            Some(p) => handles
                .get(p)
                .cloned()
                .unwrap_or_else(|| root_handle.clone()),
            None => root_handle.clone(),
        };
        let order_slot = next_order.entry(seed.parent).or_insert(0);
        let order = *order_slot;
        *order_slot += 1;
        let item_spec = crate::nwx::ItemSpec {
            parent: Some(parent.clone()),
            item_type: if seed.heading.is_some() {
                crate::nwx::ItemType::File
            } else {
                crate::nwx::ItemType::Folder
            },
            class: crate::nwx::ItemClass::Novel,
            layout: seed.heading.map(|_| crate::nwx::ItemLayout::Document),
            name: seed.name.clone(),
            heading: seed.heading.map(str::to_string),
        };
        let counts = match seed.heading {
            Some(heading) => {
                let body = seed.body.clone().unwrap_or_else(|| {
                    format!("{} {}\n\n", heading_prefix(Some(heading)), seed.name)
                });
                let c = count_text(&body);
                let h = first_heading(&body);
                words += c.words;
                chars += c.chars;
                let doc = NwdDocument {
                    handle: Some(handle.clone()),
                    recovery: crate::nwd::RecoveryHeader::default(),
                    body,
                    raw: String::new(),
                };
                documents.push(NewBookDoc {
                    handle: handle.clone(),
                    nwd: doc.render(
                        &seed.name,
                        Some(&parent),
                        crate::nwx::ItemClass::Novel,
                        Some(crate::nwx::ItemLayout::Document),
                    ),
                });
                Some((c, h))
            }
            None => None,
        };
        items_xml.push(crate::nwx::format_item_xml(
            &handle,
            &root_handle,
            order,
            &item_spec,
            counts,
        ));
    }
    let count = seeds.len() + 1;
    let author_xml = spec
        .author
        .as_ref()
        .map(|a| format!("    <author>{}</author>\n", xml_escape(a)))
        .unwrap_or_default();
    let xml = format!(
        "\
<?xml version='1.0' encoding='utf-8'?>
<novelWriterXML appVersion=\"{app}\" hexVersion=\"{HEX_VERSION}\" fileVersion=\"1.5\" fileRevision=\"6\" timeStamp=\"{timestamp}\">
  <project id=\"{project_id}\" saveCount=\"1\" autoCount=\"0\" editTime=\"0\">
    <name>{name}</name>
{author_xml}  </project>
  <settings>
    <status>
      <entry key=\"s000001\" count=\"{count}\" color=\"#777777\" shape=\"SQUARE\">None</entry>
      <entry key=\"s000002\" count=\"0\" color=\"#71aacc\" shape=\"SQUARE\">Outline</entry>
      <entry key=\"s000003\" count=\"0\" color=\"#f8d377\" shape=\"SQUARE\">Draft</entry>
      <entry key=\"s000004\" count=\"0\" color=\"#e0974c\" shape=\"SQUARE\">1st Edit</entry>
      <entry key=\"s000005\" count=\"0\" color=\"#d65745\" shape=\"SQUARE\">2nd Edit</entry>
      <entry key=\"s000006\" count=\"0\" color=\"#6ba368\" shape=\"SQUARE\">Done</entry>
    </status>
    <importance>
      <entry key=\"i000001\" count=\"{count}\" color=\"#777777\" shape=\"SQUARE\">None</entry>
      <entry key=\"i000002\" count=\"0\" color=\"#71aacc\" shape=\"SQUARE\">Minor</entry>
      <entry key=\"i000003\" count=\"0\" color=\"#d65745\" shape=\"SQUARE\">Major</entry>
    </importance>
  </settings>
  <content items=\"{count}\" novelWords=\"{words}\" notesWords=\"0\" novelChars=\"{chars}\" notesChars=\"0\">
    <item handle=\"{root_handle}\" parent=\"None\" root=\"{root_handle}\" order=\"0\" type=\"ROOT\" class=\"NOVEL\">
      <meta expanded=\"yes\"/>
      <name status=\"s000001\" import=\"i000001\">Novel</name>
    </item>
{items}
  </content>
</novelWriterXML>
",
        name = xml_escape(&spec.name),
        items = items_xml.join("\n"),
    );
    let seeded: Vec<(SeedRole, String)> = seeds
        .iter()
        .zip(handles.iter())
        .map(|(s, h)| (s.role, h.clone()))
        .collect();
    let find = |role: SeedRole| {
        seeded
            .iter()
            .find(|(r, _)| *r == role)
            .map(|(_, h)| h.clone())
    };
    Ok(NewBookFiles {
        xml,
        documents,
        project_id,
        title_handle: find(SeedRole::Title).unwrap_or_default(),
        chapter_handle: find(SeedRole::Unit),
        scene_handle: find(SeedRole::Scene),
        root_handle,
        seeded,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::nwx::NwxTree;
    use crate::{ItemType, FILE_VERSION};

    #[test]
    fn create_xml_is_1_5_rev6() {
        let files = new_book(&NewBook {
            name: "Ember Sea".into(),
            author: Some("Mara".into()),
            timestamp: Some("2026-09-02 12:00:00".into()),
            scene_name: None,
            seed: SeedLayout::Novel,
        })
        .unwrap();
        let tree = NwxTree::parse(&files.xml).unwrap();
        assert_eq!(tree.file_version, FILE_VERSION);
        assert_eq!(tree.file_revision, Some(6));
        assert_eq!(tree.hex_version.as_deref(), Some("0x0"));
        assert!(tree
            .app_version
            .as_deref()
            .unwrap()
            .starts_with("AuthorAssist "));
        assert_eq!(tree.project.id.as_deref(), Some(files.project_id.as_str()));
        assert_eq!(tree.project.name.as_deref(), Some("Ember Sea"));
        assert_eq!(tree.project.authors, ["Mara"]);
        assert!(!files.xml.contains("<title>"));
        let root = tree.item(&files.root_handle).unwrap();
        assert_eq!(root.item_type, ItemType::Root);
        assert!(root.layout.is_none());
        let title = tree.item(&files.title_handle).unwrap();
        assert_eq!(title.meta.heading.as_deref(), Some("H1"));
        assert_eq!(title.parent.as_deref(), Some(files.root_handle.as_str()));
        assert_eq!(title.order, 0);
        let chapter_handle = files.chapter_handle.clone().unwrap();
        let scene_handle = files.scene_handle.clone().unwrap();
        let chapter = tree.item(&chapter_handle).unwrap();
        assert_eq!(chapter.meta.heading.as_deref(), Some("H2"));
        assert_eq!(chapter.parent.as_deref(), Some(files.root_handle.as_str()));
        let scene = tree.item(&scene_handle).unwrap();
        assert_eq!(scene.item_type, ItemType::File);
        assert_eq!(scene.layout, Some(crate::nwx::ItemLayout::Document));
        assert_eq!(scene.meta.heading.as_deref(), Some("H3"));
        assert_eq!(scene.parent.as_deref(), Some(chapter_handle.as_str()));
        let scene_nwd = &files.documents[2].nwd;
        assert!(scene_nwd.starts_with("%%~name: Scene\n"));
        assert!(scene_nwd.contains("%%~kind: NOVEL/DOCUMENT\n"));
        assert!(scene_nwd.contains("### Scene\n"));
        assert!(!scene_nwd.contains('\r'));
        assert!(files.documents[0].nwd.contains("# Ember Sea\n"));
        assert!(files.documents[1].nwd.contains("## Chapter\n"));
    }

    #[test]
    fn holdings_project_has_only_the_novel_root() {
        let files = new_holdings(Some("2026-10-02 12:00:00".into())).unwrap();
        let tree = NwxTree::parse(&files.xml).unwrap();
        assert_eq!(tree.file_version, FILE_VERSION);
        assert_eq!(tree.project.name.as_deref(), Some("Holdings"));
        assert_eq!(tree.items.len(), 1);
        let root = tree.item(&files.root_handle).unwrap();
        assert_eq!(root.item_type, ItemType::Root);
        assert_eq!(root.name, "Holdings");
        assert!(root.parent.is_none());
        assert!(tree.items.iter().all(|item| item.meta.heading.is_none()));
    }
}
