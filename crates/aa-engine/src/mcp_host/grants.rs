//! Grant checks, independent of transport: application, universe, and book groups
//! (Off / Read / Propose / Act) for one tool call, a queued record, or a pending proposal.

use super::*;

#[cfg(not(target_os = "android"))]
pub(super) fn some_id(id: &str) -> Option<String> {
    if id.is_empty() {
        None
    } else {
        Some(id.to_string())
    }
}

#[cfg(not(target_os = "android"))]
pub(super) fn book_in_json(args: &str) -> Option<String> {
    let value: serde_json::Value = serde_json::from_str(args).ok()?;
    let id = value.get("bookId").and_then(|item| item.as_str())?;
    some_id(id)
}

/// Books named by an export or preview: `bookId`, or each `keys` entry.
pub(super) fn books_in_export(args: &str) -> Vec<Option<String>> {
    let Ok(value) = serde_json::from_str::<serde_json::Value>(args) else {
        return vec![None];
    };
    if let Some(id) = value.get("bookId").and_then(|item| item.as_str()) {
        return vec![some_id(id)];
    }
    let mut books = Vec::new();
    if let Some(keys) = value.get("keys").and_then(|item| item.as_array()) {
        for key in keys {
            let Some(key) = key.as_str() else {
                continue;
            };
            let book = if let Some(id) = key.strip_prefix("book:") {
                Some(id.to_string())
            } else if let Some(rest) = key.strip_prefix("item:") {
                rest.split_once(':').map(|(id, _)| id.to_string())
            } else {
                key.strip_prefix("notes:")
                    .or_else(|| key.strip_prefix("plan:"))
                    .or_else(|| key.strip_prefix("proposal:"))
                    .map(|id| id.to_string())
            };
            if let Some(book) = book.and_then(|id| some_id(&id)) {
                if !books
                    .iter()
                    .any(|seen: &Option<String>| seen.as_deref() == Some(book.as_str()))
                {
                    books.push(Some(book));
                }
            }
        }
    }
    if books.is_empty() {
        books.push(None);
    }
    books
}

#[cfg(not(target_os = "android"))]
pub(super) fn load_page(shared: &Shared) -> GrantStore {
    let loaded = crate::grants_store::load(&shared.config_dir);
    loaded.warn(Surface::Mcp, &shared.diag);
    loaded.grants.mcp
}

#[cfg(not(target_os = "android"))]
pub(super) fn place_label(universe_id: Option<&str>, book_id: Option<&str>) -> String {
    match (universe_id, book_id) {
        (Some(universe_id), Some(book_id)) if !universe_id.is_empty() && !book_id.is_empty() => {
            format!("book {book_id}")
        }
        (Some(universe_id), _) if !universe_id.is_empty() => format!("universe {universe_id}"),
        _ => "this application".into(),
    }
}

#[cfg(not(target_os = "android"))]
pub(super) fn gate_ids(
    shared: &Shared,
    tool: &str,
    universe_id: Option<&str>,
    book_id: Option<&str>,
) -> Result<(), String> {
    let Some(category) = tool_category(tool) else {
        return Err(format!("{tool} is not an MCP tool"));
    };
    let grants = load_page(shared);
    let level = resolve(&grants, Surface::Mcp, universe_id, book_id, category);
    if scope_allows(level, tool) {
        Ok(())
    } else {
        Err(scope_error(level, tool, &place_label(universe_id, book_id)))
    }
}

/// Widest grant. Listing recents must work when any scope still allows Library.
#[cfg(not(target_os = "android"))]
pub(super) fn gate_widest(shared: &Shared, tool: &str) -> Result<(), String> {
    let Some(category) = tool_category(tool) else {
        return Err(format!("{tool} is not an MCP tool"));
    };
    let grants = load_page(shared);
    let level = widest(&grants, Surface::Mcp, category);
    if scope_allows(level, tool) {
        Ok(())
    } else {
        Err(scope_error(level, tool, "this application"))
    }
}

#[cfg(not(target_os = "android"))]
pub(super) fn canonical_book(open: &universe::OpenUniverse, book_id: &str) -> String {
    // A season's plan scope is granted as its work.
    let book_id = universe::split_scope(book_id).0;
    open.universe
        .books
        .iter()
        .find(|book| book.id == book_id || book.slug == book_id)
        .map(|book| book.id.clone())
        .unwrap_or_else(|| book_id.to_string())
}

#[cfg(not(target_os = "android"))]
pub(super) fn gate_one(
    shared: &Shared,
    open: &universe::OpenUniverse,
    tool: &str,
    book_id: Option<&str>,
) -> Result<(), String> {
    let book = book_id.map(|id| canonical_book(open, id));
    gate_ids(
        shared,
        tool,
        Some(open.universe.id.as_str()),
        book.as_deref(),
    )
}

#[cfg(not(target_os = "android"))]
pub(super) fn push_book(out: &mut Vec<Option<String>>, book: Option<String>) {
    if !out.contains(&book) {
        out.push(book);
    }
}

#[cfg(not(target_os = "android"))]
pub(super) fn manuscript_books(
    open: &universe::OpenUniverse,
    record: &PatchRecord,
) -> Vec<Option<String>> {
    let mut books = Vec::new();
    for file in &record.files {
        // Resolve through the jail so `..` or a symlink still names the real
        // book. Enqueue already refuses such paths; this does not rely on it.
        let rel = open
            .jail
            .resolve_relative(&file.path)
            .map(|p| p.to_string_lossy().replace('\\', "/"))
            .unwrap_or_else(|_| file.path.clone());
        push_book(&mut books, book_id_for_path(&open.universe, &rel));
    }
    if books.is_empty() {
        books.push(None);
    }
    books
}

/// The Planning tool a queued plan-state change stands for.
#[cfg(not(target_os = "android"))]
pub(super) fn plan_state_tool(change: &aa_ipc::PlanStateChange) -> &'static str {
    use aa_ipc::PlanStateChange as C;
    match change {
        C::SetStep { .. } => "plan_set_step",
        C::StillFine { .. } => "plan_still_fine",
        C::IgnoreCheck { .. } => "plan_ignore_check",
        C::RenameStep { .. } => "plan_rename_step",
        C::ReorderSteps { .. } => "plan_reorder_steps",
        C::SetTargets { .. } => "plan_set_targets",
        C::LinkRow { .. } => "plan_link_row",
        C::SetCast { .. } => "plan_set_cast",
        C::EditStep { .. } => "plan_edit_step",
        C::SetShape { .. } => "plan_set_shape",
    }
}

#[cfg(not(target_os = "android"))]
pub(super) fn structure_targets(op: &StructureOp) -> (&'static str, Vec<Option<String>>) {
    match op {
        StructureOp::BookCreate { .. } => ("book_create", vec![None]),
        StructureOp::BookDelete { book_id } => ("book_delete", vec![Some(book_id.clone())]),
        StructureOp::SeriesCreate { .. } => ("series_create", vec![None]),
        StructureOp::SeriesRename { .. } => ("series_rename", vec![None]),
        StructureOp::SeriesRemove { .. } => ("series_remove", vec![None]),
        StructureOp::SeriesPlaceBook { book_id, .. } => {
            ("series_place_book", vec![Some(book_id.clone())])
        }
        StructureOp::ItemCreate { book_id, .. } => ("item_create", vec![Some(book_id.clone())]),
        StructureOp::ItemSplit { spec } => ("item_split", vec![Some(spec.book_id.clone())]),
        StructureOp::ItemMove { book_id, .. } => ("item_move", vec![Some(book_id.clone())]),
        StructureOp::ItemRename { book_id, .. } => ("item_rename", vec![Some(book_id.clone())]),
        StructureOp::ItemDelete { book_id, .. } => ("item_delete", vec![Some(book_id.clone())]),
        StructureOp::ItemEmptyTrash { book_id } => {
            ("item_empty_trash", vec![Some(book_id.clone())])
        }
        StructureOp::HoldingsCreateCollection { .. } => ("holdings_create_collection", vec![None]),
        StructureOp::HoldingsCreateSnippet { .. } => ("holdings_create_snippet", vec![None]),
        StructureOp::HoldingsSetAside { book_id, .. } => {
            ("holdings_set_aside", vec![Some(book_id.clone())])
        }
        StructureOp::HoldingsMoveToBook {
            source_book_id,
            dest_book_id,
            ..
        } => (
            "holdings_move_to_book",
            vec![Some(source_book_id.clone()), Some(dest_book_id.clone())],
        ),
        StructureOp::HoldingsDelete { .. } => ("holdings_delete", vec![None]),
        StructureOp::HoldingsEmptyTrash => ("holdings_empty_trash", vec![None]),
        StructureOp::HoldingsBookFromCollection { .. } => {
            ("holdings_book_from_collection", vec![None])
        }
        StructureOp::OrphanDelete { .. } => ("orphan_delete", vec![None]),
        StructureOp::OrphanRestore { book_id, .. } => {
            ("orphan_restore", vec![Some(book_id.clone())])
        }
        StructureOp::CompendiumSetImage { .. } => ("compendium_set_image", vec![None]),
        StructureOp::PlanStart { spec } => ("plan_start", vec![Some(spec.book_id.clone())]),
        StructureOp::PlanAddStep { book_id, .. } => ("plan_add_step", vec![Some(book_id.clone())]),
        StructureOp::PlanImportOutline { book_id } => {
            ("plan_import_outline", vec![Some(book_id.clone())])
        }
        StructureOp::PlanBuildOutline { book_id, .. } => {
            ("plan_build_outline", vec![Some(book_id.clone())])
        }
        StructureOp::PlanUnbuild { book_id, .. } => ("plan_unbuild", vec![Some(book_id.clone())]),
        StructureOp::PlanFlashSynopsis { book_id } => {
            ("plan_flash_synopsis", vec![Some(book_id.clone())])
        }
        StructureOp::PlanNewVersion { spec } => {
            ("plan_new_version", vec![Some(spec.source_book_id.clone())])
        }
        StructureOp::PlanRemove { book_id } => ("plan_remove", vec![Some(book_id.clone())]),
        StructureOp::PlanState { book_id, change } => {
            (plan_state_tool(change), vec![Some(book_id.clone())])
        }
    }
}

#[cfg(not(target_os = "android"))]
pub(super) fn inbox_books(
    open: &universe::OpenUniverse,
    record: &PatchRecord,
) -> Vec<Option<String>> {
    match record.kind {
        PatchKind::Manuscript => manuscript_books(open, record),
        PatchKind::Structure => record
            .structure
            .as_ref()
            .map(|op| structure_targets(op).1)
            .unwrap_or_else(|| vec![None]),
        PatchKind::Compendium | PatchKind::Finding => vec![None],
    }
}

#[cfg(not(target_os = "android"))]
pub(super) fn gate_record(
    shared: &Shared,
    open: &universe::OpenUniverse,
    record: &PatchRecord,
) -> Result<(), String> {
    match record.kind {
        PatchKind::Compendium => gate_one(shared, open, "propose_compendium_patch", None),
        PatchKind::Finding => gate_one(shared, open, "report_findings", None),
        PatchKind::Manuscript => {
            // Plan-note text is Planning, whichever tool queued it.
            let plan = !record.files.is_empty()
                && record.files.iter().all(|f| {
                    !f.new_file && !f.delete_file && universe::is_plan_note(open, &f.path)
                });
            let tool = if plan {
                "propose_plan_patch"
            } else {
                "propose_manuscript_patch"
            };
            for book in manuscript_books(open, record) {
                gate_one(shared, open, tool, book.as_deref())?;
            }
            Ok(())
        }
        PatchKind::Structure => {
            let op = record
                .structure
                .as_ref()
                .ok_or_else(|| "structure patch has no operation".to_string())?;
            let (tool, books) = structure_targets(op);
            for book in books {
                gate_one(shared, open, tool, book.as_deref())?;
            }
            Ok(())
        }
    }
}

#[cfg(not(target_os = "android"))]
pub(super) fn gate_record_as(
    shared: &Shared,
    open: &universe::OpenUniverse,
    record: &PatchRecord,
    tool: &str,
) -> Result<(), String> {
    for book in inbox_books(open, record) {
        gate_one(shared, open, tool, book.as_deref())?;
    }
    Ok(())
}

#[cfg(not(target_os = "android"))]
pub(super) fn gate_pending(
    shared: &Shared,
    open: &universe::OpenUniverse,
    id: &str,
    tool: &str,
) -> Result<(), String> {
    match universe::preview_patch(open, id).ok() {
        Some(preview) => {
            check_record_paths(shared, &preview.record)?;
            gate_record_as(shared, open, &preview.record, tool)
        }
        None => gate_one(shared, open, tool, None),
    }
}

#[cfg(not(target_os = "android"))]
pub(super) fn syncing(shared: &Shared) -> bool {
    matches!(
        *shared
            .run_kind
            .lock()
            .unwrap_or_else(|err| err.into_inner()),
        RunKind::Sync
    )
}
