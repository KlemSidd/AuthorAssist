#![cfg_attr(
    test,
    allow(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::panic,
        clippy::todo,
        clippy::unimplemented,
        clippy::unreachable,
        clippy::indexing_slicing,
        clippy::get_unwrap,
    )
)]

//! Universe folder: `universe.json`, layout, path jail, recents, instance lock.

mod agent_undo;
mod board;
mod book;
mod book_flow;
mod chats;
mod compendium;
mod compendium_undo;
mod docx_notes;
mod epub;
mod error;
mod export;
mod folder_export;
#[cfg(test)]
mod footnote_tests;
mod form_book;
mod gitignore;
mod holdings;
mod id;
mod image_source;
mod index;
mod installment;
mod interchange;
mod items;
mod ix_import;
mod ix_office;
mod jail;
mod json;
mod layout;
mod lease;
mod lock;
mod manuscript;
mod nwd;
mod open;
mod orphans;
mod patch;
mod plan;
mod plan_apply;
mod plan_build;
mod plan_copy;
mod plan_discovery;
mod plan_draft;
mod plan_export;
mod plan_method;
mod plan_misbelief;
mod plan_pack;
mod plan_revision;
#[cfg(test)]
mod plan_scope_tests;
mod plan_shape;
mod plan_sizing;
mod plan_text;
mod plan_version;
mod prose;
mod recents;
mod release;
mod replica;
mod series;
mod spell;
mod story;
mod typeset_docx;
mod typeset_idml;
mod typeset_pandoc;
mod typesetting_cleanup;
#[cfg(test)]
mod unknown_book_keys;
mod work;

pub use agent_undo::{
    changed as plan_snapshot_changed, snapshot as plan_snapshot,
    snapshot_after as plan_snapshot_after, undo as plan_undo, PlanSnapshot,
};
pub use board::book_board;
pub use book::{create_book, create_work, delete_book, import_nw};
pub use book_flow::{
    book_flow, run_style, Flow as BookFlow, Para as BookPara, Role as BookRole, Work as BookWork,
    BOLD_ITALIC_STYLE, BOLD_STYLE, ITALIC_STYLE, SCENE_BREAK_TEXT, STRIKE_STYLE,
};
pub use chats::{
    adopt_staging as adopt_chat_staging, list_imported as list_imported_chats,
    record_session as record_chat_session, sweep_staging as sweep_chat_staging, SessionLog,
};
pub use compendium::{
    create as create_compendium, create_with_stubs as create_compendium_with_stubs,
    delete as delete_compendium, facts_for as compendium_facts_for,
    facts_for_clock as compendium_facts_for_clock, image_abs as compendium_image_abs,
    list as list_compendium, read as read_compendium,
    require_patch_file as require_compendium_patch,
    require_patch_file_at as require_compendium_patch_at, resolve as resolve_compendium,
    resolve_fields as resolve_compendium_fields,
    restore_with_stubs as restore_compendium_with_stubs, set_image as set_compendium_image,
    spell_lexicon, story_slice as compendium_story_slice,
    story_slice_as_of as compendium_story_slice_as_of, write_fields as write_compendium_fields,
    write_fields_with_stubs as write_compendium_fields_with_stubs,
    write_text as write_compendium_text, write_text_with_stubs as write_compendium_text_with_stubs,
};
pub use compendium_undo::{
    created_notes as compendium_created_notes, snapshot as compendium_snapshot,
    undo as compendium_undo, CompendiumSnapshot, CreatedNote,
};
pub use epub::{export_epub, snapshot_epub, EpubSnapshot, EpubWritten};
pub use error::{Error, PartialApply, Result};
pub use export::{export_universe, restore_replica_files};
pub use folder_export::{stage_closed_export, stage_export, StagedExport};
pub use gitignore::GITIGNORE;
pub use holdings::{
    book_from_collection as holdings_book_from_collection,
    create_collection as holdings_create_collection, create_snippet as holdings_create_snippet,
    delete_item as holdings_delete, departure as holdings_departure,
    empty_trash as holdings_empty_trash, move_to_book as holdings_move_to_book,
    set_aside as holdings_set_aside, tree as holdings_tree, HOLDINGS_ID, HOLDINGS_REL,
};
pub use id::{new_ulid, replica_folder_name, slugify};
pub use image_source::IMAGE_SOURCE_MAX_BYTES;
pub use index::{
    cmp_story_time, cmp_story_time_with, get_book_index, rebuild_all_indexes, rebuild_book_index,
    scene_order_for, sibling_drafts, story_root, PublishedSet, SlotMap, StoryClock,
};
pub use installment::{export_installments, release_prefix};
pub use interchange::{
    export_hiding_hidden as interchange_export_hiding_hidden,
    export_text as interchange_export_text, export_warnings as interchange_export_warnings,
    export_with as interchange_export_with, ExportOptions, InterchangeFormat,
};
pub use items::{
    create_item, delete_item, empty_trash, list_tags, move_item, rename_book, rename_item,
    split_item, tree as book_tree,
};
pub use ix_import::{import_text as interchange_import, preview as interchange_preview};
pub use jail::PathJail;
pub use json::{
    chats_to_canonical_json, compendium_to_canonical_json, lease_to_canonical_json,
    patch_to_canonical_json, universe_to_canonical_json, work_to_canonical_json,
};
pub use layout::upgrade_gitignore;
pub use lease::{
    check_acquire as lease_check_acquire, empty as empty_lease, held_by_us as lease_held_by_us,
    holder as lease_holder, load as load_lease, load_optional as load_lease_optional,
    load_or_create_device, parse as parse_lease, save as save_lease,
    save_empty as save_empty_lease, status_for as lease_status_for, unix_now as lease_unix_now,
    LEASE_FILE,
};
pub use lock::UniverseLock;
pub use manuscript::{
    export_manuscript, load_contact_profile, rounded_words, save_contact_profile,
    CONTACT_PROFILE_FILE,
};
pub use nwd::{clear_book_lock, content_hash, list_docs, parse_book_nwd_rel, read_nwd, write_nwd};
pub use open::{
    adopt, close, commit_chats, create, effective_settings, list_library, list_replicas, load_doc,
    now_rfc3339, open, open_id, replica_path, save_doc, set_settings, touch_recents, universe_path,
    OpenUniverse, UNIVERSE_FILE,
};
pub use orphans::{delete as delete_orphan, list as list_orphans, restore as restore_orphan};
pub use patch::{
    apply as apply_patch, apply_detailed as apply_patch_detailed,
    apply_remaining as apply_remaining_patches,
    apply_remaining_detailed as apply_remaining_patches_detailed, enqueue as enqueue_patch,
    list as list_patches, preview as preview_patch, reject as reject_patch, ApplyOutcome,
    ManuscriptDelta, EMPTY_HASH,
};
pub use plan::{
    add_step as plan_add_step, display_order as plan_display_order, edit_step as plan_edit_step,
    ignore_check as plan_ignore_check, is_plan_note, method as plan_method,
    preview as plan_preview, remove as plan_remove, rename_step as plan_rename_step,
    reorder_steps as plan_reorder_steps, scene_list as plan_scene_list, scopes as plan_scopes,
    set_cast as plan_set_cast, set_scene_rows as plan_set_scene_rows, set_shape as plan_set_shape,
    set_step as plan_set_step, set_targets as plan_set_targets, start as plan_start,
    status as plan_status, step_def as plan_step_def, still_fine as plan_still_fine,
    tests as plan_tests, under_novel_root, upstream as plan_upstream,
    what_changed as plan_what_changed, PLAN_FOLDER, STEPS as PLAN_STEPS,
};
pub use plan_apply::{
    add_step as plan_apply_add_step, build as plan_apply_build, flash_synopsis as plan_apply_flash,
    import_outline as plan_apply_import, new_version as plan_apply_new_version,
    start as plan_apply_start, PlanApplied,
};
pub use plan_build::{
    build as plan_build_outline, flash_synopsis as plan_flash_synopsis,
    preview as plan_build_preview, unbuild as plan_unbuild,
};
pub use plan_draft::{
    draft_outline as plan_draft_outline, draft_summary as plan_draft_summary,
    import_outline as plan_import_outline, link_row as plan_link_row, row_links as plan_row_links,
    summarize_context as plan_summarize_context, SummarizeContext,
};
pub use plan_pack::{
    info as plan_pack_info, migrate as plan_pack_migrate, overlay_of as plan_pack_overlay_of,
    pack as plan_pack, pack_of as plan_pack_of, PlanPack, CUSTOM as PLAN_PACK_CUSTOM,
    PACKS as PLAN_PACKS, SNOWFLAKE as PLAN_PACK_SNOWFLAKE,
};
pub use plan_shape::{preset as plan_shape_preset, PRESETS as PLAN_SHAPE_PRESETS};
pub use plan_sizing::{
    default_steps as plan_default_steps, effective_targets as plan_effective_targets,
    sizing_for as plan_sizing_for,
};
pub use plan_text::{
    paragraphs as plan_paragraphs, prose_of as plan_prose_of,
    render_scene_list as plan_render_scene_list, render_scene_rows as plan_render_scene_rows,
    scene_list_preamble as plan_scene_list_preamble, scene_rows as plan_scene_rows,
    sentences as plan_sentences, stamp_row_ids as plan_stamp_row_ids,
    word_count as plan_word_count,
};
pub use plan_version::{
    carried_text as plan_carried_text, left_behind as plan_left_behind,
    new_version as plan_new_version, place_work,
};
pub use recents::{
    existing_only, forget as forget_recent, load as load_recents, record as record_recent,
};
pub use release::{
    create_recap, published_set, published_set_from, reading_order, recap_sources,
    reorder as release_reorder, rows as release_rows, set_publication as publication_set,
    set_release as release_set, story_points,
};
pub use replica::{delete_universe, rename_open_universe, rename_universe};
pub use series::{series_create, series_list, series_place_book, series_remove, series_rename};
pub use spell::{add_spell_word, remove_spell_word};
pub use story::{
    anchor_position as story_anchor_position, append_turn as story_append_turn,
    create_session as story_create_session, create_session_kind as story_create_session_kind,
    default_anchor as story_default_anchor, delete_session as story_delete_session,
    list_sessions as story_list_sessions, load_session as story_load_session,
    rename_session as story_rename_session, resolve_attachment as story_resolve_attachment,
    set_context as story_set_context, set_model as story_set_model, set_plan as set_story_plan,
    source_position as story_source_position, story_sources, visible_prose,
    Resolved as StoryResolved, STORY_DIR,
};
pub use typeset_idml::{
    character_style_id as idml_character_style_id, paragraph_style_id as idml_paragraph_style_id,
    PageSize, PAGE_SIDE_MAX_IN, PAGE_SIDE_MIN_IN,
};
pub use work::{
    book_outline, counted_words, default_novel, doc_role, group_plans as plan_groups,
    info as work_info, is_recap_document, job_book, length_category, level_of, levels_in_use,
    load as load_work, load_all as load_all_works, load_raw as load_raw_work,
    load_stored as load_stored_work, node_plan_group, outline_at, outline_nodes,
    parse as parse_work, preset as work_preset, project_scope, published_through, release_numbers,
    release_order_units, release_order_works, save as save_work, split_scope,
    status as work_status, validate as validate_work, work_form, work_rel, OutlineNode, SCOPE_SEP,
    WORK_FILE,
};
