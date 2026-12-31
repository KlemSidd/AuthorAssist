//! Story chat commands (design § Story chat).
//!
//! Sessions live under `chats/story/`, written by Rust under `write_mu`, held
//! only for each write. A turn holds `run_mu` like a job, so Sync waits and a
//! running Sync refuses the send; between turns Sync may run. The model is the
//! writer's own (Rig, API key or local endpoint). The webview never receives a
//! path it can write and never sees an API key.

use aa_engine_macros::command;
use std::sync::mpsc;
use std::sync::{Arc, Mutex};

use crate::host::{Engine, State};
use aa_ipc::{
    DirtyFile, JobName, ModelWindow, PackReport, ReserveSize, StoryAnchor, StoryAttachment,
    StoryAttachmentKind, StoryCatalog, StoryEvent, StoryModel, StoryPlan, StoryRole, StorySession,
    StorySessionKind, StorySessionMeta, StoryTurn,
};
use serde_json::Value;

use crate::error::InvokeError;
use crate::llm;
use crate::state::{AppState, RunKind};
use universe::OpenUniverse;

/// Cancel token for the running story chat turn.
#[derive(Default)]
pub struct StoryRun {
    pub cancel: Mutex<Option<aa_agent::CancellationToken>>,
}

fn err(code: &str, message: impl Into<String>) -> InvokeError {
    InvokeError {
        code: code.into(),
        message: message.into(),
    }
}

fn lock_err(e: impl std::fmt::Display) -> InvokeError {
    err("lock", e.to_string())
}

fn enabled(app: &Engine) -> Result<(), InvokeError> {
    let dir = app.path().app_config_dir().map_err(InvokeError::from)?;
    if !crate::flags::load(&dir).story_chat_enabled {
        return Err(err(
            "story-chat-disabled",
            "Story chat is off in Settings → This install.",
        ));
    }
    Ok(())
}

/// A Workshop session needs Workshop on in Settings → This install.
fn workshop_enabled(app: &Engine) -> Result<(), InvokeError> {
    let dir = app.path().app_config_dir().map_err(InvokeError::from)?;
    if !crate::flags::load(&dir).workshop_enabled {
        return Err(err(
            "workshop-disabled",
            "Workshop is off in Settings → This install.",
        ));
    }
    Ok(())
}

/// The outside-tool job name for a session kind (Settings → Outside tools).
fn tool_job(kind: StorySessionKind) -> &'static str {
    match kind {
        StorySessionKind::Chat => aa_ipc::STORY_CHAT_JOB,
        StorySessionKind::Workshop => "workshop",
        StorySessionKind::Planning => "planning",
    }
}

/// The patch job a session's proposals carry.
fn patch_job(kind: StorySessionKind) -> JobName {
    match kind {
        StorySessionKind::Chat => JobName::StoryChat,
        StorySessionKind::Workshop => JobName::Workshop,
        StorySessionKind::Planning => JobName::Plan,
    }
}

/// The system prompt for a session of `kind` following `plan`. A planning
/// session's skill follows the plan's method (WM2).
fn preamble(
    open: &universe::OpenUniverse,
    kind: StorySessionKind,
    plan: Option<&StoryPlan>,
) -> String {
    match kind {
        StorySessionKind::Chat => aa_agent::story_preamble(false),
        StorySessionKind::Workshop => aa_agent::story_preamble(true),
        StorySessionKind::Planning => {
            let method = plan
                .and_then(|p| universe::load_work(open, &p.book_id).ok())
                .and_then(|w| w.plan)
                .map(|p| p.method)
                .unwrap_or_else(|| aa_ipc::PLAN_METHOD_SNOWFLAKE.to_string());
            aa_agent::planning_preamble(&method, plan.map(|p| p.step.as_str()))
        }
    }
}

/// One line telling a Snowflake coach where it is: the work, the step, the
/// sizing in effect, the step's targets, and the checks the writer ignores.
fn plan_line(open: &OpenUniverse, plan: &StoryPlan) -> Option<String> {
    let status = universe::plan_status(open, &plan.book_id).ok()?;
    let meta = status.plan.as_ref()?;
    let prefix = format!("{}.", plan.step);
    let targets: std::collections::BTreeMap<&String, &u64> = status
        .targets
        .iter()
        .filter(|(k, _)| k.starts_with(&prefix))
        .collect();
    // The writer's aim is their words, quoted as content under the
    // packaged skill (docs/writing-methods.md WM10).
    let aim = status
        .steps
        .iter()
        .find(|s| s.id == plan.step)
        .and_then(|s| s.aim.clone());
    let line = serde_json::json!({
        "bookId": status.book_id,
        "method": meta.method,
        "shape": meta.shape,
        "step": plan.step,
        "aim": aim,
        "sizing": status.sizing,
        "targets": targets,
        "ignoredChecks": meta.ignored_checks,
        "versionOf": status.version_of,
    });
    Some(format!("plan={line}"))
}

/// Read-only planning tools for a turn: each call locks the open universe
/// briefly and returns JSON. Nothing is written.
pub fn planning_reader(open: Arc<Mutex<Option<OpenUniverse>>>) -> aa_agent::PlanningRead {
    Arc::new(move |name: &str, args: &Value| {
        let Ok(guard) = open.lock() else {
            return "refused: universe busy".into();
        };
        let Some(open) = guard.as_ref() else {
            return "refused: no universe is open".into();
        };
        let book = args.get("bookId").and_then(Value::as_str).unwrap_or("");
        let step = args.get("step").and_then(Value::as_str).unwrap_or("");
        let out = match name {
            "plan_get" => universe::plan_status(open, book).map(|v| serde_json::to_string(&v)),
            "plan_tests" => {
                universe::plan_tests(open, book, step).map(|v| serde_json::to_string(&v))
            }
            "plan_scene_list" => {
                universe::plan_scene_list(open, book).map(|v| serde_json::to_string(&v))
            }
            "plan_method" => {
                universe::plan_method(open, book, step).map(|v| serde_json::to_string(&v))
            }
            "plan_draft_outline" => {
                universe::plan_draft_outline(open, book).map(|v| serde_json::to_string(&v))
            }
            _ => return format!("refused: unknown planning tool {name}"),
        };
        match out {
            Ok(Ok(text)) => text,
            Ok(Err(e)) => format!("error: {e}"),
            Err(e) => format!("error: {e}"),
        }
    })
}

fn with_open<T>(
    state: &AppState,
    f: impl FnOnce(&OpenUniverse) -> universe::Result<T>,
) -> Result<T, InvokeError> {
    let guard = state.open.lock().map_err(lock_err)?;
    let open = guard.as_ref().ok_or(universe::Error::NoUniverseOpen)?;
    Ok(f(open)?)
}

/// Run `f` under `write_mu`, noting the session file as our own write.
fn write_session<T>(
    state: &AppState,
    id: Option<&str>,
    f: impl FnOnce(&OpenUniverse) -> universe::Result<T>,
) -> Result<T, InvokeError> {
    let _w = state.lock_window_write()?;
    let out = with_open(state, f)?;
    if let Some(id) = id {
        state
            .own_writes
            .note(&format!("{}/{id}.jsonl", universe::STORY_DIR));
    }
    state.own_writes.note("chats/index.json");
    Ok(out)
}

fn check_attachments(attachments: &[StoryAttachment]) -> Result<(), InvokeError> {
    if attachments.len() > 64 {
        return Err(err("story", "attach at most 64 items"));
    }
    for a in attachments {
        let ok = match a.kind {
            StoryAttachmentKind::Book => a.book_id.is_some(),
            StoryAttachmentKind::Item => a.book_id.is_some() && a.handle.is_some(),
            StoryAttachmentKind::Compendium => a.compendium_id.is_some(),
        };
        if !ok {
            return Err(err("story", "an attachment is missing its id"));
        }
    }
    Ok(())
}

#[command]
pub fn story_sessions_list(state: State<AppState>) -> Result<Vec<StorySessionMeta>, InvokeError> {
    with_open(&state, universe::story_list_sessions)
}

#[command]
pub fn story_session_create(
    app: Engine,
    state: State<AppState>,
    title: String,
    attachments: Vec<StoryAttachment>,
    kind: Option<StorySessionKind>,
    plan: Option<StoryPlan>,
) -> Result<StorySession, InvokeError> {
    enabled(&app)?;
    let kind = kind.unwrap_or_default();
    if kind == StorySessionKind::Workshop {
        workshop_enabled(&app)?;
    }
    check_attachments(&attachments)?;
    let session = write_session(&state, None, |open| {
        let created = universe::story_create_session_kind(open, &title, attachments, kind)?;
        match plan {
            Some(p) if kind == StorySessionKind::Planning => {
                universe::set_story_plan(open, &created.id, Some(p))
            }
            _ => Ok(created),
        }
    })?;
    state
        .own_writes
        .note(&format!("{}/{}.jsonl", universe::STORY_DIR, session.id));
    Ok(session)
}

/// Point a Snowflake session at another plan step (the ladder moved).
#[command]
pub fn story_session_set_plan(
    app: Engine,
    state: State<AppState>,
    id: String,
    plan: Option<StoryPlan>,
) -> Result<StorySession, InvokeError> {
    enabled(&app)?;
    write_session(&state, Some(&id), |open| {
        universe::set_story_plan(open, &id, plan)
    })
}

#[command]
pub fn story_session_load(state: State<AppState>, id: String) -> Result<StorySession, InvokeError> {
    with_open(&state, |open| universe::story_load_session(open, &id))
}

#[command]
pub fn story_session_set_context(
    app: Engine,
    state: State<AppState>,
    id: String,
    attachments: Vec<StoryAttachment>,
    anchor: Option<StoryAnchor>,
    outside_tools: Option<Vec<String>>,
) -> Result<StorySession, InvokeError> {
    enabled(&app)?;
    check_attachments(&attachments)?;
    let tools = outside_tools.unwrap_or_default();
    if tools.len() > 16 {
        return Err(err("story", "pick at most 16 outside tools"));
    }
    write_session(&state, Some(&id), |open| {
        universe::story_set_context(open, &id, attachments, anchor, tools)
    })
}

/// Set a session's provider and model (`None` follows the default saved
/// provider) and its answer reserve (design § In-panel configuration).
#[command]
pub fn story_session_set_model(
    app: Engine,
    state: State<AppState>,
    id: String,
    model: Option<StoryModel>,
    reserve: Option<ReserveSize>,
) -> Result<StorySession, InvokeError> {
    enabled(&app)?;
    let dir = app.path().app_config_dir().map_err(InvokeError::from)?;
    if let Some(m) = &model {
        if !m.model_id.trim().is_empty() {
            llm::prefs_for_session(&dir, Some(m)).map_err(|e| err("settings", e))?;
        }
    }
    let reserve = reserve.unwrap_or_default();
    write_session(&state, Some(&id), |open| {
        universe::story_set_model(open, &id, model, reserve)
    })
}

/// Set or clear the context window override for one saved provider and model.
/// Clearing an override asks the provider when the cached report is stale, so
/// the pane can show the reported size. Setting an override returns at once.
#[command]
pub async fn story_set_window(
    app: Engine,
    provider: String,
    model: String,
    window: Option<u64>,
) -> Result<ModelWindow, InvokeError> {
    let dir = app.path().app_config_dir().map_err(InvokeError::from)?;
    let prefs = llm::set_window(&dir, &provider, &model, window).map_err(|e| err("settings", e))?;
    let override_tokens = llm::window_override(&prefs, &model);
    if override_tokens.is_none() {
        let mut ask = prefs.clone();
        ask.model_id = model.clone();
        ask.context_window = None;
        crate::limits_cache::ensure(&dir, &ask).await;
    }
    Ok(aa_agent::resolve_context_window(
        &prefs.provider,
        &model,
        override_tokens,
        crate::limits_cache::published(&dir, &prefs.provider, &model),
    ))
}

#[command]
pub fn story_session_rename(
    state: State<AppState>,
    id: String,
    title: String,
) -> Result<StorySession, InvokeError> {
    write_session(&state, Some(&id), |open| {
        universe::story_rename_session(open, &id, &title)
    })
}

#[command]
pub fn story_session_delete(state: State<AppState>, id: String) -> Result<(), InvokeError> {
    write_session(&state, Some(&id), |open| {
        universe::story_delete_session(open, &id)
    })
}

/// Catalog for one attachment (the pane's sizes before a send).
#[command]
pub fn story_sources(
    state: State<AppState>,
    attachment: StoryAttachment,
) -> Result<StoryCatalog, InvokeError> {
    check_attachments(std::slice::from_ref(&attachment))?;
    with_open(&state, |open| {
        universe::story_sources(open, &attachment, false)
    })
}

fn window_of(dir: &std::path::Path, prefs: &llm::Prefs) -> ModelWindow {
    aa_agent::resolve_context_window(
        &prefs.provider,
        &prefs.model_id,
        prefs.context_window,
        crate::limits_cache::published(dir, &prefs.provider, &prefs.model_id),
    )
}

/// The window for a session's model, or the default provider's. Reads the
/// cache only. Call [`crate::limits_cache::ensure`] first when a stale report
/// should be refreshed.
fn model_window(
    dir: &std::path::Path,
    model: Option<&StoryModel>,
) -> Result<ModelWindow, InvokeError> {
    let prefs = llm::prefs_for_session(dir, model).map_err(|e| err("settings", e))?;
    Ok(window_of(dir, &prefs))
}

#[command]
pub async fn story_model_window(
    app: Engine,
    session_id: Option<String>,
) -> Result<ModelWindow, InvokeError> {
    let state = app.state::<AppState>();
    let dir = app.path().app_config_dir().map_err(InvokeError::from)?;
    let model = match session_id {
        Some(id) => with_open(&state, |open| universe::story_load_session(open, &id))?.model,
        None => None,
    };
    let prefs = llm::prefs_for_session(&dir, model.as_ref()).map_err(|e| err("settings", e))?;
    // The universe lock is not held across this fetch.
    crate::limits_cache::ensure(&dir, &prefs).await;
    Ok(window_of(&dir, &prefs))
}

/// Everything a pack needs, read under the open lock.
struct Prepared {
    packed: aa_agent::Packed,
    prompt: String,
    /// The system prompt the packer counted. The agent uses this same text.
    preamble: String,
    session: StorySession,
    anchor: aa_agent::AnchorArgs,
    explicit: Vec<String>,
}

fn prepare(
    open: &OpenUniverse,
    session_id: &str,
    text: &str,
    window: &ModelWindow,
    summarize: Option<aa_agent::SummarizeKind>,
) -> universe::Result<Prepared> {
    let session = universe::story_load_session(open, session_id)?;
    let anchor = &session.anchor;
    let anchor_pos = universe::story_anchor_position(open, anchor);
    let mut explicit = Vec::new();
    // Pinned attachments claim their sources first, so a pinned scene inside
    // an attached book is counted once, under the pin. A source two
    // attachments cover (a collection and its member work) is sent once.
    let mut order: Vec<usize> = (0..session.attachments.len()).collect();
    order.sort_by_key(|i| !session.attachments.get(*i).is_some_and(|a| a.pinned));
    let mut seen = std::collections::HashSet::new();
    let mut packed: Vec<(usize, aa_agent::PackAttachment)> = Vec::new();
    for i in order {
        let Some(att) = session.attachments.get(i) else {
            continue;
        };
        if let Some(id) = &att.compendium_id {
            explicit.push(id.clone());
        }
        let resolved = match universe::story_resolve_attachment(open, att, Some(anchor)) {
            Ok(r) => r,
            Err(e) => {
                packed.push((
                    i,
                    aa_agent::PackAttachment {
                        key: att.key(),
                        label: format!("{} (missing: {e})", att.key()),
                        pinned: att.pinned,
                        sources: Vec::new(),
                    },
                ));
                continue;
            }
        };
        let sources = resolved
            .catalog
            .sources
            .iter()
            .zip(resolved.texts)
            .filter(|(src, _)| seen.insert(src.path.clone()))
            .map(|(src, text)| {
                let pos = universe::story_source_position(open, src);
                // The default anchor (earliest attachment) limits facts and
                // reads only. A writer-chosen anchor also leaves out attached
                // prose after it.
                let after_anchor = match (pos, anchor_pos) {
                    (Some(p), Some(a)) => {
                        anchor.chosen && src.kind == aa_ipc::StorySourceKind::Document && p > a
                    }
                    _ => false,
                };
                aa_agent::PackSource {
                    name: src.name.clone(),
                    text,
                    after_anchor,
                    unreleased: anchor.published && !src.released,
                }
            })
            .collect();
        packed.push((
            i,
            aa_agent::PackAttachment {
                key: resolved.catalog.key,
                label: resolved.catalog.label,
                pinned: att.pinned,
                sources,
            },
        ));
    }
    packed.sort_by_key(|(i, _)| *i);
    let mut attachments: Vec<aa_agent::PackAttachment> =
        packed.into_iter().map(|(_, a)| a).collect();
    let mut message = text.to_string();
    // Summarize already asked. Pack the draft here so the model does not
    // spend the turn walking scenes, and do not follow the open plan note.
    if summarize.is_some() {
        if let Some(plan) = session.plan.clone() {
            let ctx = universe::plan_summarize_context(open, &plan.book_id, &plan.step)?;
            let label = format!(
                "Draft outline ({} scenes, {} with a synopsis, {} excerpted)",
                ctx.scenes, ctx.with_synopsis, ctx.excerpted
            );
            attachments.insert(
                0,
                aa_agent::PackAttachment {
                    key: "draft-outline".into(),
                    label,
                    pinned: true,
                    sources: vec![aa_agent::PackSource {
                        name: "Draft outline".into(),
                        text: ctx.text,
                        after_anchor: false,
                        unreleased: false,
                    }],
                },
            );
            message.push_str("\n\n");
            match (summarize, ctx.note_rel.as_deref(), ctx.word_cap) {
                (Some(aa_agent::SummarizeKind::Rows), _, _) => {
                    message.push_str(
                        "Fill only the empty POV and What happens cells. The outline above is the only source.",
                    );
                }
                (_, Some(rel), Some(cap)) => {
                    message.push_str(&format!(
                        "Queue propose_plan_patch for {rel}. Word limit: {cap}. The draft above is the only source."
                    ));
                }
                (_, Some(rel), None) => {
                    message.push_str(&format!(
                        "Queue propose_plan_patch for {rel}. The draft above is the only source."
                    ));
                }
                _ => {
                    message
                        .push_str("This step has no plan note to fill. Say so and call no tool.");
                }
            }
        }
    }
    let history: Vec<(StoryRole, String)> = session
        .turns
        .iter()
        .filter(|t| t.error.is_none())
        .map(|t| (t.role, t.text.clone()))
        .collect();
    let mut system = preamble(open, session.kind, session.plan.as_ref());
    if let Some(kind) = summarize {
        system.push_str("\n\n");
        system.push_str(aa_agent::summarize_rules(kind));
    }
    let packed = aa_agent::story_pack(&aa_agent::PackInput {
        system: &system,
        attachments: &attachments,
        history: &history,
        message: &message,
        window,
        reserve: session.reserve.tokens(),
    });
    let work_line = anchor.book_id.as_deref().and_then(|book| {
        let item = anchor.handle.as_deref().and_then(|h| {
            open.universe
                .books
                .iter()
                .find(|b| b.id == book)
                .map(|b| format!("{}/content/{h}.nwd", b.path.trim_end_matches('/')))
        });
        aa_agent::work_line(&open.jail, book, item.as_deref())
    });
    let work_line = match (session.kind, session.plan.as_ref()) {
        (StorySessionKind::Planning, Some(plan)) => match (work_line, plan_line(open, plan)) {
            (Some(w), Some(p)) => Some(format!("{w}\n{p}")),
            (w, p) => p.or(w),
        },
        _ => work_line,
    };
    let prompt = aa_agent::story_user_prompt(&packed, work_line.as_deref(), &message);
    Ok(Prepared {
        packed,
        prompt,
        preamble: system,
        anchor: aa_agent::AnchorArgs {
            book_id: anchor.book_id.clone(),
            handle: anchor.handle.clone(),
            published: anchor.published,
        },
        session,
        explicit,
    })
}

/// The pack report for `text` without sending it.
#[command]
pub fn story_preview(
    app: Engine,
    state: State<AppState>,
    session_id: String,
    text: String,
) -> Result<PackReport, InvokeError> {
    let dir = app.path().app_config_dir().map_err(InvokeError::from)?;
    let model = with_open(&state, |open| {
        universe::story_load_session(open, &session_id)
    })?
    .model;
    let window = model_window(&dir, model.as_ref())?;
    with_open(&state, |open| {
        Ok(prepare(open, &session_id, &text, &window, None)?
            .packed
            .report)
    })
}

fn emit(app: &Engine, event: &StoryEvent) {
    let _ = app.emit("story:event", event);
}

fn turn(role: StoryRole, text: String) -> Result<StoryTurn, InvokeError> {
    Ok(StoryTurn {
        id: format!(
            "turn_{}",
            universe::new_ulid().map_err(|e| err("rng", e.to_string()))?
        ),
        role,
        text,
        at: universe::now_rfc3339(),
        report: None,
        proposals: Vec::new(),
        applied: Vec::new(),
        error: None,
    })
}

fn outside_for(
    app: &Engine,
    state: &AppState,
    ids: &[String],
    job: &str,
) -> Result<Vec<aa_agent::OutsideServer>, InvokeError> {
    if ids.is_empty() {
        return Ok(Vec::new());
    }
    let config = app.path().app_config_dir().map_err(InvokeError::from)?;
    if !crate::flags::load(&config).mcp_client {
        // Outside tools stay off with the flag; the turn says so in its report.
        return Ok(Vec::new());
    }
    #[cfg(target_os = "android")]
    {
        let _ = (state, job);
        Ok(Vec::new())
    }
    #[cfg(not(target_os = "android"))]
    {
        let data = app.path().app_data_dir().map_err(InvokeError::from)?;
        let mut servers =
            crate::mcp_client::resolve_tools(&data, ids, job).map_err(|m| err("mcp-client", m))?;
        for server in &mut servers {
            if server.confirm_each_call {
                server.call_gate = Some(crate::tool_approval::gate(Arc::clone(
                    &state.tool_approvals,
                )));
            }
        }
        Ok(servers)
    }
}

/// Send one message. Packs the turn, refuses a turn whose pin does not fit,
/// appends the writer's message, and runs the model on a worker that holds
/// `run_mu`. Events arrive on `story:event`; the answer is appended at the end.
#[command]
pub async fn story_send(
    app: Engine,
    session_id: String,
    text: String,
    levels: Option<aa_ipc::AgentAreas>,
    dirty: Option<Vec<DirtyFile>>,
    intent: Option<String>,
) -> Result<PackReport, InvokeError> {
    let state = app.state::<AppState>();
    enabled(&app)?;
    let levels = levels.unwrap_or_default();
    crate::agent::check_message_areas(&levels).map_err(|e| err("story", e))?;
    let text = text.trim().to_string();
    if text.is_empty() {
        return Err(err("story", "type a message first"));
    }
    if text.len() > 32 * 1024 {
        return Err(err("story", "that message is too long"));
    }
    let dir = app.path().app_config_dir().map_err(InvokeError::from)?;
    let stored = with_open(&state, |open| {
        universe::story_load_session(open, &session_id)
    })?;
    let summarize = match intent.as_deref() {
        Some("summarize") => Some(aa_agent::SummarizeKind::Note),
        Some("summarize-rows") => Some(aa_agent::SummarizeKind::Rows),
        Some(_) => return Err(err("story", "unknown summarize request")),
        None => None,
    };
    if summarize.is_some() && stored.kind != StorySessionKind::Planning {
        return Err(err("story", "Summarize runs in a planning session"));
    }
    let workshop = stored.kind == StorySessionKind::Workshop;
    if workshop {
        workshop_enabled(&app)?;
    }
    let prefs =
        llm::prefs_for_session(&dir, stored.model.as_ref()).map_err(|e| err("settings", e))?;
    if !llm::ready_for_jobs(&dir, &prefs).map_err(|e| err("settings", e))? {
        return Err(err(
            "no-api-key",
            "Add a key or a local model in Settings → LLM. A Claude, ChatGPT, or other subscription works from that vendor's own app through Settings → Connections.",
        ));
    }
    crate::jobs::flush_dirty(&state, dirty.as_deref().unwrap_or(&[]))?;
    crate::limits_cache::ensure(&dir, &prefs).await;
    let window = window_of(&dir, &prefs);
    let prepared = with_open(&state, |open| {
        prepare(open, &session_id, &text, &window, summarize)
    })?;
    if prepared.packed.report.blocked.is_some() {
        return Ok(prepared.packed.report);
    }
    let mut outside = outside_for(
        &app,
        &state,
        &prepared.session.outside_tools,
        tool_job(prepared.session.kind),
    )?;
    if summarize.is_some() {
        outside.clear();
    }

    let runtime = llm::runtime(&dir, &prefs).map_err(|e| err("settings", e))?;
    if let Some(m) = &stored.model {
        let _ = llm::note_model(&dir, &m.provider, &m.model_id);
    }

    let cancel = aa_agent::CancellationToken::new();
    let run = app.state::<StoryRun>();
    *run.cancel.lock().map_err(lock_err)? = Some(cancel.clone());

    let jail = with_open(&state, |open| Ok(open.jail.clone()))?;
    // Each area's level for this message (SD12, AG5): the writer's setting
    // for the session's work, lowered (never raised) by the message's switch.
    let work = stored
        .plan
        .as_ref()
        .map(|p| p.book_id.clone())
        .or_else(|| prepared.anchor.book_id.clone());
    let universe_id = with_open(&state, |open| Ok(open.universe.id.clone()))?;
    crate::grants_store::load(&dir).warn(aa_ipc::Surface::Panel, &state.diag);
    let setting = |area| crate::agent::panel_level(&dir, &universe_id, work.as_deref(), area);
    let level = crate::agent::lowered(
        setting(crate::agent::PLANNING),
        levels.get(crate::agent::PLANNING).copied(),
    );
    // A message that does not name the Compendium only talks about it.
    let compendium = crate::agent::lowered(
        setting(crate::agent::COMPENDIUM),
        levels
            .get(crate::agent::COMPENDIUM)
            .copied()
            .or(Some(aa_ipc::AgentLevel::Read)),
    );
    if summarize.is_some() && level < aa_ipc::AgentLevel::Propose {
        let mut report = prepared.packed.report.clone();
        report.blocked = Some(if level == aa_ipc::AgentLevel::Off {
            "Planning is off for this work, so Summarize cannot queue this step. Set it in Settings → Agent permissions.".into()
        } else {
            "Planning is set to Talk only, so Summarize cannot queue this step. Set Planning to Queue plan changes or Apply plan changes.".into()
        });
        return Ok(report);
    }
    let open = Arc::clone(&state.open);
    let write_mu = Arc::clone(&state.write_mu);
    let enqueue_cancel = cancel.clone();
    let read_root = jail.root().to_path_buf();
    let reply_root = read_root.clone();
    let act_app = app.clone();
    let act_dir = dir.clone();
    let act_own = state.own_writes.clone();
    let actor = crate::agent::Actor {
        surface: "panel",
        who: if stored.title.trim().is_empty() {
            "Assistant panel".to_string()
        } else {
            stored.title.clone()
        },
    };
    let enqueue: aa_agent::EnqueueFn = Arc::new(move |rec| {
        if enqueue_cancel.is_cancelled() {
            return Err("story chat turn stopped".into());
        }
        let _w = write_mu.lock().map_err(|e| e.to_string())?;
        let mut guard = open.lock().map_err(|e| e.to_string())?;
        let ou = guard
            .as_mut()
            .ok_or_else(|| "no universe open".to_string())?;
        // Only into the universe this turn read; MCP may have switched it.
        if ou.jail.root() != read_root {
            return Err(crate::jobs::UNIVERSE_CHANGED.into());
        }
        let mut rec = rec;
        crate::pack_versions::fill_record(&act_dir, &mut rec);
        let stored = universe::enqueue_patch(ou, rec).map_err(|e| e.to_string())?;
        // At Act a record in an area with Undo applies on enqueue with
        // Accept's code; every other record still waits in the Inbox.
        let act = |area| {
            let at = if area == crate::agent::PLANNING {
                level
            } else {
                compendium
            };
            at == aa_ipc::AgentLevel::Act
        };
        let state = match crate::agent::act_area(ou, &stored) {
            Some((area, _)) if act(area) => match crate::agent::act_on_record(
                Some(&act_app),
                &act_dir,
                &act_own,
                ou,
                &stored.id,
                &actor,
            ) {
                Ok(()) => aa_agent::QueuedState::Applied,
                Err(why) => aa_agent::QueuedState::Held(why),
            },
            None if stored.kind == aa_ipc::PatchKind::Compendium
                && act(crate::agent::COMPENDIUM) =>
            {
                aa_agent::QueuedState::Held(crate::agent::ALWAYS_WAITS.into())
            }
            _ => aa_agent::QueuedState::Waiting,
        };
        Ok(aa_agent::Queued {
            id: stored.id,
            state,
        })
    });
    let handle = app.clone();
    let sid = session_id.clone();
    let on_event: aa_agent::EventFn = Arc::new(move |v: Value| {
        let ty = v.get("type").and_then(Value::as_str).unwrap_or("");
        match ty {
            "text_delta" => emit(
                &handle,
                &StoryEvent::Delta {
                    session_id: sid.clone(),
                    delta: v.get("delta").and_then(Value::as_str).unwrap_or("").into(),
                },
            ),
            "story_tool" => {
                let status = if v.get("status").and_then(Value::as_str) == Some("included") {
                    aa_ipc::PackStatus::Included
                } else {
                    aa_ipc::PackStatus::Omitted
                };
                emit(
                    &handle,
                    &StoryEvent::Tool {
                        session_id: sid.clone(),
                        name: v.get("name").and_then(Value::as_str).unwrap_or("").into(),
                        status,
                        reason: v.get("reason").and_then(Value::as_str).map(str::to_string),
                    },
                );
            }
            "tool_approval_needed" => {
                let _ = handle.emit("job:event", &v);
            }
            _ => {}
        }
    });
    let host = aa_agent::JobHost {
        jail,
        explicit_ids: Arc::new(prepared.explicit.clone()),
        job: patch_job(stored.kind),
        session_id: session_id.clone(),
        enqueue,
        on_event: on_event.clone(),
        reads: Default::default(),
    };
    #[cfg(not(target_os = "android"))]
    let outside = {
        let mut outside = outside;
        for server in &mut outside {
            server.on_event = Some(on_event.clone());
        }
        outside
    };

    // The writer's message goes in the log before the model runs.
    let writer = turn(StoryRole::Writer, text.clone())?;
    write_session(&state, Some(&session_id), |open| {
        universe::story_append_turn(open, &session_id, writer)
    })?;
    let report = prepared.packed.report.clone();
    emit(
        &app,
        &StoryEvent::Pack {
            session_id: session_id.clone(),
            report: report.clone(),
        },
    );

    let wants_planning = stored.kind == StorySessionKind::Planning
        || with_open(&state, |open| {
            Ok(prepared
                .anchor
                .book_id
                .as_deref()
                .and_then(|b| universe::load_work(open, b).ok())
                .is_some_and(|w| w.plan.is_some()))
        })
        .unwrap_or(false);
    let tools = aa_agent::StoryTools {
        anchor: prepared.anchor.clone(),
        allow_propose: summarize.is_none() && compendium >= aa_ipc::AgentLevel::Propose,
        outside: Vec::new(),
        workshop,
        planning: (wants_planning && level > aa_ipc::AgentLevel::Off)
            .then(|| planning_reader(Arc::clone(&state.open))),
        plan_pin: match (stored.kind, stored.plan.as_ref()) {
            (StorySessionKind::Planning, Some(p)) => Some(aa_agent::propose_plan::PlanPin {
                book_id: p.book_id.clone(),
                step: p.step.clone(),
            }),
            _ => None,
        },
        allow_plan: level >= aa_ipc::AgentLevel::Propose,
        summarize,
    };
    let run_mu = Arc::clone(&state.run_mu);
    let run_kind = Arc::clone(&state.run_kind);
    let open_w = Arc::clone(&state.open);
    let write_w = Arc::clone(&state.write_mu);
    let own = state.own_writes.clone();
    let app_w = app.clone();
    let packed = prepared.packed;
    let prompt = prepared.prompt;
    let preamble = prepared.preamble;
    // One tool call and the reply. A normal chat still stops at 12.
    let max_turns: usize = if summarize.is_some() { 3 } else { 12 };
    let (locked_tx, locked_rx) = mpsc::sync_channel(1);
    std::thread::spawn(move || {
        let hold = match run_mu.try_lock() {
            Ok(g) => g,
            Err(std::sync::TryLockError::WouldBlock) => {
                let _ = locked_tx.send(false);
                return;
            }
            Err(std::sync::TryLockError::Poisoned(p)) => p.into_inner(),
        };
        {
            let Ok(mut kind) = run_kind.lock() else {
                let _ = locked_tx.send(false);
                return;
            };
            if *kind != RunKind::Idle {
                let _ = locked_tx.send(false);
                return;
            }
            *kind = RunKind::Job;
        }
        let _ = locked_tx.send(true);
        crate::jobs::emit_run_kind(&app_w, RunKind::Job);
        let result = aa_agent::run_story_turn_blocking(
            host,
            runtime,
            &packed,
            prompt,
            tools,
            outside,
            cancel.clone(),
            &preamble,
            max_turns,
        );
        let mut editor = match turn(StoryRole::Editor, String::new()) {
            Ok(t) => t,
            Err(_) => return,
        };
        let mut report = packed.report.clone();
        let mut error = None;
        match result {
            Ok(outcome) => {
                editor.text = outcome.text;
                report.used += outcome.tool_entries.iter().map(|e| e.tokens).sum::<u64>();
                report.entries.extend(outcome.tool_entries);
                editor.proposals = outcome.proposals;
                editor.applied = outcome.applied;
            }
            Err(e) => {
                let message = if cancel.is_cancelled() {
                    "Stopped.".to_string()
                } else {
                    e.to_string()
                };
                editor.error = Some(message.clone());
                error = Some(message);
            }
        }
        editor.report = Some(report);
        if let (Ok(_w), Ok(guard)) = (write_w.lock(), open_w.lock()) {
            // The reply belongs to the universe the turn read; never append
            // it to one an MCP client opened in the meantime.
            if let Some(ou) = guard.as_ref().filter(|ou| ou.jail.root() == reply_root) {
                let _ = universe::story_append_turn(ou, &session_id, editor.clone());
                own.note(&format!("{}/{session_id}.jsonl", universe::STORY_DIR));
            }
        }
        if let Ok(mut kind) = run_kind.lock() {
            *kind = RunKind::Idle;
        }
        drop(hold);
        crate::jobs::emit_run_kind(&app_w, RunKind::Idle);
        emit(
            &app_w,
            &StoryEvent::End {
                session_id,
                turn: Some(editor),
                error,
            },
        );
    });
    if !locked_rx.recv().unwrap_or(false) {
        // Nothing ran: the writer's message stays in the log, marked unanswered.
        let mut stopped = turn(StoryRole::Editor, String::new())?;
        let busy = crate::jobs::run_busy_error(&state);
        stopped.error = Some(busy.message.clone());
        let _ = write_session(&state, Some(&prepared.session.id), |open| {
            universe::story_append_turn(open, &prepared.session.id, stopped)
        });
        return Err(busy);
    }
    Ok(report)
}

#[command]
pub fn story_abort(app: Engine, state: State<AppState>) -> Result<(), InvokeError> {
    state.tool_approvals.deny_all();
    let run = app.state::<StoryRun>();
    if let Ok(mut g) = run.cancel.lock() {
        if let Some(c) = g.take() {
            c.cancel();
        }
    }
    Ok(())
}

/// Approved outside tools a story chat may be given (Settings → Outside tools,
/// the "Story chat" switch). Empty while outside tools are off.
#[command]
pub fn story_outside_tools(
    app: Engine,
    kind: Option<StorySessionKind>,
) -> Result<Vec<aa_ipc::OutsideToolChoice>, InvokeError> {
    let config = app.path().app_config_dir().map_err(InvokeError::from)?;
    if !crate::flags::load(&config).mcp_client {
        return Ok(Vec::new());
    }
    #[cfg(target_os = "android")]
    {
        let _ = kind;
        Ok(Vec::new())
    }
    #[cfg(not(target_os = "android"))]
    {
        let data = app.path().app_data_dir().map_err(InvokeError::from)?;
        crate::mcp_client::tool_choices(&data, tool_job(kind.unwrap_or_default()))
            .map_err(|m| err("mcp-client", m))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn tmp() -> std::path::PathBuf {
        let n = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("aa-story-cmd-{}-{n}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn window() -> ModelWindow {
        aa_agent::context_window("custom", "local", Some(64_000))
    }

    #[test]
    fn the_default_anchor_keeps_the_whole_book_and_a_chosen_one_cuts_later_scenes() {
        let parent = tmp();
        let mut open = universe::create(&parent, "Story cmd").unwrap();
        let book = universe::create_book(&mut open, "Harbor", "harbor").unwrap();
        let nodes = universe::book_outline(&open, &book.id).unwrap();
        let docs: Vec<_> = nodes
            .iter()
            .filter(|n| n.is_file && n.active && !n.note)
            .collect();
        assert!(
            docs.len() >= 2,
            "the novel preset seeds more than one document"
        );
        let att = StoryAttachment {
            kind: StoryAttachmentKind::Book,
            book_id: Some(book.id.clone()),
            handle: None,
            compendium_id: None,
            pinned: false,
        };
        let s = universe::story_create_session(&open, "t", vec![att.clone()]).unwrap();
        let p = prepare(&open, &s.id, "How is the pacing?", &window(), None).unwrap();
        let entry = &p.packed.report.entries[0];
        assert_eq!(entry.status, aa_ipc::PackStatus::Included, "{entry:?}");
        assert_eq!(p.explicit, Vec::<String>::new());
        assert!(p.prompt.ends_with("How is the pacing?"));
        assert_eq!(p.anchor.book_id.as_deref(), Some(book.id.as_str()));

        // A writer-chosen anchor at the first document leaves out the rest.
        let first = docs[0].handle.clone();
        let chosen = StoryAnchor {
            book_id: Some(book.id.clone()),
            handle: Some(first),
            published: false,
            chosen: true,
        };
        universe::story_set_context(&open, &s.id, vec![att], Some(chosen), vec![]).unwrap();
        let p = prepare(&open, &s.id, "?", &window(), None).unwrap();
        let entry = &p.packed.report.entries[0];
        assert_eq!(entry.status, aa_ipc::PackStatus::Partial, "{entry:?}");
        assert_eq!(entry.included_sources, 1);
        universe::close(&open).unwrap();
        let _ = std::fs::remove_dir_all(&parent);
    }

    #[test]
    fn attached_compendium_entries_are_the_explicit_ids() {
        let parent = tmp();
        let mut open = universe::create(&parent, "Story cmd").unwrap();
        let entry = universe::create_compendium(&mut open, "character", "Mara Sen").unwrap();
        let att = StoryAttachment {
            kind: StoryAttachmentKind::Compendium,
            book_id: None,
            handle: None,
            compendium_id: Some(entry.entry.id.clone()),
            pinned: true,
        };
        let s = universe::story_create_session(&open, "t", vec![att]).unwrap();
        let p = prepare(&open, &s.id, "Who is she?", &window(), None).unwrap();
        assert_eq!(p.explicit, vec![entry.entry.id.clone()]);
        assert!(p.packed.context.contains("Mara Sen"));
        universe::close(&open).unwrap();
        let _ = std::fs::remove_dir_all(&parent);
    }

    #[test]
    fn a_scene_inside_an_attached_book_is_sent_once_under_its_pin() {
        let parent = tmp();
        let mut open = universe::create(&parent, "Story cmd").unwrap();
        let book = universe::create_book(&mut open, "Harbor", "harbor").unwrap();
        let nodes = universe::book_outline(&open, &book.id).unwrap();
        let scene = nodes
            .iter()
            .find(|n| n.is_file && n.active && !n.note)
            .unwrap()
            .handle
            .clone();
        let whole = StoryAttachment {
            kind: StoryAttachmentKind::Book,
            book_id: Some(book.id.clone()),
            handle: None,
            compendium_id: None,
            pinned: false,
        };
        let pinned = StoryAttachment {
            kind: StoryAttachmentKind::Item,
            book_id: Some(book.id.clone()),
            handle: Some(scene),
            compendium_id: None,
            pinned: true,
        };
        let s = universe::story_create_session(&open, "t", vec![whole, pinned]).unwrap();
        let p = prepare(&open, &s.id, "?", &window(), None).unwrap();
        let book_entry = &p.packed.report.entries[0];
        let scene_entry = &p.packed.report.entries[1];
        assert!(scene_entry.included_sources >= 1);
        let docs = nodes
            .iter()
            .filter(|n| n.is_file && n.active && !n.note)
            .count() as u32;
        assert_eq!(
            book_entry.total_sources,
            docs - 1,
            "the pinned scene is not sent again inside the book: {book_entry:?}"
        );
        universe::close(&open).unwrap();
        let _ = std::fs::remove_dir_all(&parent);
    }

    #[test]
    fn a_workshop_session_packs_its_preamble_and_a_fixed_reserve() {
        let parent = tmp();
        let open = universe::create(&parent, "Story cmd").unwrap();
        let s = universe::story_create_session_kind(&open, "", vec![], StorySessionKind::Workshop)
            .unwrap();
        let chat = universe::story_create_session(&open, "c", vec![]).unwrap();
        let w = prepare(
            &open,
            &s.id,
            "Gravity on a planet 3% larger?",
            &window(),
            None,
        )
        .unwrap();
        let c = prepare(
            &open,
            &chat.id,
            "Gravity on a planet 3% larger?",
            &window(),
            None,
        )
        .unwrap();
        assert!(w.packed.report.system_tokens > c.packed.report.system_tokens);
        universe::story_set_model(&open, &s.id, None, ReserveSize::Short).unwrap();
        let w = prepare(&open, &s.id, "?", &window(), None).unwrap();
        assert_eq!(w.packed.report.reserve, 1_024);
        assert_eq!(tool_job(StorySessionKind::Workshop), "workshop");
        assert_eq!(tool_job(StorySessionKind::Chat), "story-chat");
        universe::close(&open).unwrap();
        let _ = std::fs::remove_dir_all(&parent);
    }

    #[test]
    fn summarize_packs_the_draft_outline_and_the_one_patch_rules() {
        let parent = tmp();
        let mut open = universe::create(&parent, "Story cmd").unwrap();
        let book = universe::create_book(&mut open, "Harbor", "harbor").unwrap();
        let nodes = universe::book_outline(&open, &book.id).unwrap();
        let scene = nodes
            .iter()
            .find(|n| n.is_file && n.active && !n.note)
            .unwrap();
        let rel = format!(
            "{}/content/{}.nwd",
            book.path.trim_end_matches('/'),
            scene.handle
        );
        let doc = universe::read_nwd(&open, &rel).unwrap();
        universe::write_nwd(
            &mut open,
            &rel,
            "### Harbor night\n\n@pov: Mara\n%Synopsis: The last run.\n\nThe lane stayed lit.\n",
            &doc.hash,
            false,
        )
        .unwrap();
        universe::plan_start(
            &mut open,
            &aa_ipc::PlanStart {
                book_id: book.id.clone(),
                ..aa_ipc::PlanStart::default()
            },
            false,
        )
        .unwrap();
        let made = universe::story_create_session_kind(
            &open,
            "Snowflake: One sentence",
            vec![],
            StorySessionKind::Planning,
        )
        .unwrap();
        universe::set_story_plan(
            &open,
            &made.id,
            Some(StoryPlan {
                book_id: book.id.clone(),
                step: "sentence".into(),
            }),
        )
        .unwrap();
        let p = prepare(
            &open,
            &made.id,
            "Summarize my draft into the One sentence step.",
            &window(),
            Some(aa_agent::SummarizeKind::Note),
        )
        .unwrap();
        assert!(p.prompt.contains("The last run."), "{}", p.prompt);
        assert!(
            !p.prompt.contains("The lane stayed lit."),
            "a synopsis stands in for the scene: {}",
            p.prompt
        );
        assert!(p.prompt.contains("propose_plan_patch"), "{}", p.prompt);
        assert!(p.prompt.contains("Word limit: 15"), "{}", p.prompt);
        assert!(p.preamble.contains("already asked"), "{}", p.preamble);
        assert!(
            p.preamble.contains("Snowflake coach session"),
            "{}",
            p.preamble
        );
        let entry = p
            .packed
            .report
            .entries
            .iter()
            .find(|e| e.key == "draft-outline")
            .unwrap();
        assert_eq!(entry.status, aa_ipc::PackStatus::Included, "{entry:?}");
        assert!(entry.pinned);
        universe::close(&open).unwrap();
        let _ = std::fs::remove_dir_all(&parent);
    }

    #[test]
    fn story_chat_is_on_when_the_flags_file_is_missing() {
        let dir = tmp();
        assert!(crate::flags::load(&dir).story_chat_enabled);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
