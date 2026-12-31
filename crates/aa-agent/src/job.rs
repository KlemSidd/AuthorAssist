//! One Rig agent per job. Stream `job:event` values. No bash/edit/write.

use aa_ipc::{JobName, JobSpec, StoryTime};
use futures::StreamExt;
use rig_agent::agent::MultiTurnStreamItem;
use rig_agent::streaming::{Item, PartKind, StreamEvent};
use serde_json::json;
use tokio_util::sync::CancellationToken;

use crate::as_of::CompendiumAsOf;
use crate::calculator::Calculator;
use crate::error::{Error, Result};
use crate::host::JobHost;
use crate::jail_tools::{JailedFind, JailedGrep, JailedLs, JailedRead};
use crate::propose::{ProposeCompendium, ProposeManuscript, ReportFindings};
use crate::provider::{agent_builder, redact, ProviderRuntime};
use crate::skills::prompt_for;
use crate::tools::{is_agent_name, name_is_blocked, tool_names};
use crate::OutsideServer;
use rig_core::tool::DynamicTool;

const INLINE_MAX: u64 = 32 * 1024;

pub fn job_name(spec: &JobSpec) -> JobName {
    match spec {
        JobSpec::Extract { .. } => JobName::Extract,
        JobSpec::Check { .. } => JobName::Check,
        JobSpec::Workshop { .. } => JobName::Workshop,
        JobSpec::Recap { .. } => JobName::Recap,
    }
}

pub fn user_message(spec: &JobSpec, story_time: Option<&StoryTime>, host: &JobHost) -> String {
    let jail = &host.jail;
    let job = job_name(spec);
    let mut bits = vec![format!("job={}", job_str(job))];
    match job {
        JobName::Check => {
            bits.push(
                "Check the scene (or later books, for impact) against Compendium as of storyTime."
                    .into(),
            );
            bits.push("Use compendium_as_of. Skip includeInAi: false unless listed in explicitCompendiumIds.".into());
            bits.push(
                "Prefer report_findings. Rewrite the manuscript only when a fact is wrong. Do not edit voice."
                    .into(),
            );
            bits.push(
                "Quote the sentence that justifies each new or changed fact. With no quote, enqueue nothing and file an info finding."
                    .into(),
            );
            bits.push(
                "Read the existing overlay and .nwd first. set only keys that change. A key you do not name stays. Never *.nwx."
                    .into(),
            );
        }
        JobName::Workshop => {
            bits.push(
                "Workshop Compendium only. Compute with calculator, then propose_compendium_patch."
                    .into(),
            );
            bits.push("Never rewrite the manuscript. Never write a live file. Never *.nwx.".into());
            bits.push(
                "Quote the sentence that justifies each new or changed fact. With no quote, enqueue nothing."
                    .into(),
            );
            bits.push(
                "Read the existing overlay and .nwd first. set only keys that change. A key you do not name stays."
                    .into(),
            );
        }
        JobName::Recap => {
            bits.push(
                "Write a short \"previously on\" recap of the source episodes below. Summarize only them. Invent nothing."
                    .into(),
            );
            bits.push(
                "Write only with propose_recap_patch, exactly one file: recapPath. Never *.nwx."
                    .into(),
            );
        }
        _ => {
            bits.push(
                "Extract Compendium from the scene and/or imported chat. Do not rewrite the scene."
                    .into(),
            );
            bits.push(
                "Only propose_compendium_patch. Never claim to have written a live file.".into(),
            );
            bits.push(
                "Quote the sentence that justifies each new or changed fact. With no quote, enqueue nothing."
                    .into(),
            );
            bits.push(
                "Read the existing overlay and .nwd first. set only keys that change. A key you do not name stays."
                    .into(),
            );
        }
    }
    let ids = explicit_ids(spec);
    if !ids.is_empty() {
        bits.push(format!("explicitCompendiumIds={}", json!(ids)));
    }
    if let Some(st) = story_time {
        if let Ok(v) = serde_json::to_value(st) {
            bits.push(format!("storyTime={v}"));
        }
    }
    let item = match spec {
        JobSpec::Extract { input, .. } => input.scene_path.as_deref(),
        JobSpec::Check { input, .. } => input.scene_path.as_deref(),
        JobSpec::Workshop { .. } => None,
        JobSpec::Recap { input, .. } => Some(input.recap_path.as_str()),
    }
    .filter(|p| !p.is_empty());
    let book = item
        .and_then(|p| universe::parse_book_nwd_rel(p).ok().map(|(slug, _)| slug))
        .or_else(|| story_time.map(|t| t.book_id.clone()));
    if let Some(book) = book {
        if let Some(line) = work_line(jail, &book, item) {
            bits.push(line);
        }
    }
    let scope = match spec {
        JobSpec::Check { input, .. } => input.filter.as_ref().and_then(|f| f.scope),
        _ => None,
    };
    match scope {
        Some(aa_ipc::CheckScope::Recap) => {
            bits.push(
                "Scope recap: compare the recap to the episodes it retells (recapOf). Findings only: use report_findings and queue no file."
                    .into(),
            );
        }
        Some(aa_ipc::CheckScope::Installment) => {
            bits.push(
                "Scope installment: check every slot in this episode or story, in order.".into(),
            );
        }
        Some(aa_ipc::CheckScope::PlanVsDraft) => {
            bits.push(
                "Scope plan-vs-draft: compare the work's draft with its plan. For each scene-list row linked to a scene (the scene's linked row is in plan_draft_outline or the scene list), say where the scene departs from the row's POV and what happens. Compare where the draft's turning points fall with the disasters in the one-paragraph step. The writer may have changed course on purpose: report differences as observations, not errors, and never treat the plan as canon. Findings only: use report_findings and queue no file."
                    .into(),
            );
        }
        Some(aa_ipc::CheckScope::Plan) => {
            // Each pack ships its own Plan Check text (WM20).
            let method = match spec {
                JobSpec::Check { input, .. } => input
                    .scene_path
                    .as_deref()
                    .and_then(|rel| plan_of_note(jail, rel))
                    .map(|(_, plan)| plan.method),
                _ => None,
            };
            bits.push(
                crate::skills::plan_check(
                    method.as_deref().unwrap_or(aa_ipc::PLAN_METHOD_SNOWFLAKE),
                )
                .into(),
            );
        }
        _ => {}
    }
    match spec {
        JobSpec::Extract { input, .. } => {
            if let Some(p) = input.scene_path.as_deref().filter(|s| !s.is_empty()) {
                bits.push(format!("scenePath={p}"));
                maybe_inline(&mut bits, host, p);
            }
            if let Some(p) = input.transcript_path.as_deref().filter(|s| !s.is_empty()) {
                bits.push(format!("transcriptPath={p}"));
                maybe_inline(&mut bits, host, p);
            }
        }
        JobSpec::Check { input, .. } => {
            if let Some(p) = input.scene_path.as_deref().filter(|s| !s.is_empty()) {
                bits.push(format!("scenePath={p}"));
                match scope {
                    Some(
                        aa_ipc::CheckScope::Recap
                        | aa_ipc::CheckScope::Installment
                        | aa_ipc::CheckScope::Plan
                        | aa_ipc::CheckScope::PlanVsDraft,
                    ) => {
                        for rel in scope_paths(jail, p, scope) {
                            bits.push(format!("document={rel}"));
                            maybe_inline(&mut bits, host, &rel);
                        }
                    }
                    _ => maybe_inline(&mut bits, host, p),
                }
            }
            if let Some(f) = &input.filter {
                if let Ok(v) = serde_json::to_value(f) {
                    bits.push(format!("filter={v}"));
                }
            }
        }
        JobSpec::Workshop { input, .. } => {
            bits.push(input.user_message.clone());
        }
        JobSpec::Recap { input, .. } => recap_inputs(&mut bits, host, input),
    }
    bits.join("\n")
}

/// Recap job input: the recap path, the target, and the text of the source
/// episodes only. Each source must be released before `forEpisode`; the
/// desktop refuses the job otherwise, and this re-checks before inlining.
fn recap_inputs(bits: &mut Vec<String>, host: &JobHost, input: &aa_ipc::RecapInput) {
    let jail = &host.jail;
    bits.push(format!("recapPath={}", input.recap_path));
    bits.push(format!(
        "targetWords={}",
        input
            .target_words
            .map_or("150-300".to_string(), |w| w.to_string())
    ));
    let Ok((slug, recap)) = universe::parse_book_nwd_rel(&input.recap_path) else {
        return;
    };
    let Some(root) = book_root(jail, &slug) else {
        return;
    };
    let work = read_work(&root);
    let Ok(nodes) = universe::outline_at(&root) else {
        return;
    };
    let sources = match universe::recap_sources(
        &work,
        &nodes,
        &recap,
        &input.for_episode,
        input.source_episodes.as_deref(),
    ) {
        Ok(s) => s,
        Err(e) => {
            bits.push(format!("No source episodes: {e}. Queue nothing."));
            return;
        }
    };
    let numbers = universe::release_numbers(&work, &nodes);
    if let Some(name) = nodes
        .iter()
        .find(|n| n.handle == input.for_episode)
        .map(|n| n.name.clone())
    {
        bits.push(format!(
            "forEpisode={}",
            json!({ "name": cap(&name, WORK_NAME_CAP), "number": numbers.get(&input.for_episode) })
        ));
    }
    let book_path = input
        .recap_path
        .rsplit_once("/content/")
        .map(|(b, _)| b.to_string())
        .unwrap_or_default();
    for source in sources {
        let name = nodes
            .iter()
            .find(|n| n.handle == source)
            .map(|n| cap(&n.name, WORK_NAME_CAP))
            .unwrap_or_default();
        bits.push(format!(
            "----- source episode {}: {} -----",
            numbers.get(&source).copied().unwrap_or(0),
            json!(name)
        ));
        let mut inside = std::collections::HashSet::new();
        inside.insert(source.clone());
        for node in &nodes {
            if node.handle == source || node.parent.as_ref().is_some_and(|p| inside.contains(p)) {
                inside.insert(node.handle.clone());
                let aside = matches!(
                    work.role(&node.handle),
                    Some(aa_ipc::NodeRole::Recap | aa_ipc::NodeRole::AuthorNote)
                );
                if node.is_file && !aside {
                    maybe_inline(
                        bits,
                        host,
                        &format!("{book_path}/content/{}.nwd", node.handle),
                    );
                }
            }
        }
    }
}

/// Labels are writer data of the same class as scene text: capped and
/// JSON-encoded so a quote or newline stays inside the line.
const WORK_LABEL_CAP: usize = 40;
const WORK_NAME_CAP: usize = 80;

fn cap(text: &str, max: usize) -> String {
    text.chars().take(max).collect()
}

fn book_root(jail: &universe::PathJail, slug: &str) -> Option<std::path::PathBuf> {
    let uni: aa_ipc::Universe =
        serde_json::from_str(&std::fs::read_to_string(jail.resolve("universe.json").ok()?).ok()?)
            .ok()?;
    let book = uni.books.iter().find(|b| b.id == slug || b.slug == slug)?;
    jail.resolve(&book.path).ok()
}

/// The plan a plan note belongs to (its season's or story's own plan when
/// it has one), with the group handle.
fn plan_of_note(
    jail: &universe::PathJail,
    rel: &str,
) -> Option<(Option<String>, aa_ipc::PlanMeta)> {
    let (slug, handle) = universe::parse_book_nwd_rel(rel).ok()?;
    let work = read_work(&book_root(jail, &slug)?);
    let group = work
        .nodes
        .get(&handle)
        .and_then(universe::node_plan_group)
        .map(str::to_string);
    let plan = universe::project_scope(work, group.as_deref()).plan?;
    Some((group, plan))
}

fn read_work(root: &std::path::Path) -> aa_ipc::WorkMeta {
    std::fs::read_to_string(root.join(universe::WORK_FILE))
        .ok()
        .and_then(|t| universe::parse_work(&t).ok())
        .unwrap_or_else(universe::default_novel)
}

/// `work={form, levels, position, publishedThrough}` (design § Agent context).
pub fn work_line(jail: &universe::PathJail, book: &str, item: Option<&str>) -> Option<String> {
    let root = book_root(jail, book)?;
    let work = read_work(&root);
    let nodes = universe::outline_at(&root).ok()?;
    let mut levels = serde_json::Map::new();
    for kind in [
        aa_ipc::WorkLevelKind::Group,
        aa_ipc::WorkLevelKind::Title,
        aa_ipc::WorkLevelKind::Unit,
        aa_ipc::WorkLevelKind::Scene,
        aa_ipc::WorkLevelKind::Section,
    ] {
        let level = work.levels.get(kind);
        let key = serde_json::to_value(kind).ok()?.as_str()?.to_string();
        levels.insert(
            key,
            json!({ "label": cap(&level.label, WORK_LABEL_CAP), "use": level.use_ }),
        );
    }
    let numbers = universe::release_numbers(&work, &nodes);
    let mut position = Vec::new();
    if let Some(handle) = item
        .and_then(|p| universe::parse_book_nwd_rel(p).ok())
        .map(|(_, h)| h)
    {
        let mut chain = Vec::new();
        let mut cur = Some(handle);
        for _ in 0..64 {
            let Some(h) = cur else { break };
            let Some(node) = nodes.iter().find(|n| n.handle == h) else {
                break;
            };
            chain.push(node);
            cur = node.parent.clone();
        }
        for node in chain.into_iter().rev() {
            let Some(kind) = node.level else { continue };
            let mut entry = serde_json::Map::new();
            entry.insert("level".into(), json!(kind));
            entry.insert(
                "label".into(),
                json!(cap(&work.levels.get(kind).label, WORK_LABEL_CAP)),
            );
            entry.insert("name".into(), json!(cap(&node.name, WORK_NAME_CAP)));
            if let Some(n) = numbers.get(&node.handle) {
                entry.insert("releaseNumber".into(), json!(n));
            }
            if let Some(role) = work.role(&node.handle) {
                entry.insert("role".into(), json!(role));
            }
            let entry = serde_json::Value::Object(entry);
            position.push(entry);
        }
    }
    let through = universe::published_through(&work, &nodes).map(|h| {
        let name = nodes
            .iter()
            .find(|n| n.handle == h)
            .map(|n| cap(&n.name, WORK_NAME_CAP))
            .unwrap_or_default();
        json!({ "name": name, "number": numbers.get(&h) })
    });
    let line = json!({
        "form": work.form,
        "levels": levels,
        "position": position,
        "publishedThrough": through,
    });
    Some(format!("work={}", serde_json::to_string(&line).ok()?))
}

/// Documents a recap or installment Check reads: the recap and its
/// `recapOf` episodes, or every document in the item's episode or story.
fn scope_paths(
    jail: &universe::PathJail,
    rel: &str,
    scope: Option<aa_ipc::CheckScope>,
) -> Vec<String> {
    let Ok((slug, handle)) = universe::parse_book_nwd_rel(rel) else {
        return vec![rel.to_string()];
    };
    let Some(root) = book_root(jail, &slug) else {
        return vec![rel.to_string()];
    };
    let work = read_work(&root);
    let Ok(nodes) = universe::outline_at(&root) else {
        return vec![rel.to_string()];
    };
    let book_path = rel
        .rsplit_once("/content/")
        .map(|(b, _)| b.to_string())
        .unwrap_or_default();
    let docs_of = |unit: &str| -> Vec<String> {
        let mut inside = std::collections::HashSet::new();
        inside.insert(unit.to_string());
        let mut out = Vec::new();
        for node in &nodes {
            if node.handle == unit || node.parent.as_ref().is_some_and(|p| inside.contains(p)) {
                inside.insert(node.handle.clone());
                let skip = matches!(
                    work.role(&node.handle),
                    Some(aa_ipc::NodeRole::Recap | aa_ipc::NodeRole::AuthorNote)
                );
                if node.is_file && !skip {
                    out.push(format!("{book_path}/content/{}.nwd", node.handle));
                }
            }
        }
        out
    };
    match scope {
        Some(aa_ipc::CheckScope::PlanVsDraft) => {
            // The plan's paragraph and scene list, then every linked scene.
            let mut out: Vec<String> = work
                .nodes
                .iter()
                .filter(|(_, n)| {
                    n.role == Some(aa_ipc::NodeRole::Plan)
                        && matches!(n.plan_step.as_deref(), Some("paragraph" | "scenes"))
                })
                .map(|(h, _)| format!("{book_path}/content/{h}.nwd"))
                .collect();
            out.sort();
            for node in &nodes {
                if node.is_file
                    && work
                        .nodes
                        .get(&node.handle)
                        .is_some_and(|n| n.plan_row.is_some())
                {
                    out.push(format!("{book_path}/content/{}.nwd", node.handle));
                }
            }
            out
        }
        Some(aa_ipc::CheckScope::Plan) => {
            // Only the notes of the plan this note belongs to.
            let group = work
                .nodes
                .get(&handle)
                .and_then(universe::node_plan_group)
                .map(str::to_string);
            let mut plan_docs: Vec<String> = work
                .nodes
                .iter()
                .filter(|(_, n)| {
                    n.role == Some(aa_ipc::NodeRole::Plan)
                        && universe::node_plan_group(n) == group.as_deref()
                })
                .map(|(h, _)| format!("{book_path}/content/{h}.nwd"))
                .collect();
            plan_docs.sort();
            plan_docs
        }
        Some(aa_ipc::CheckScope::Recap) => {
            let mut out = vec![rel.to_string()];
            for ep in work
                .nodes
                .get(&handle)
                .and_then(|n| n.recap_of.clone())
                .unwrap_or_default()
            {
                out.extend(docs_of(&ep));
            }
            out
        }
        _ => {
            // The nearest unit (episode) or story folder above the item.
            let mut cur = Some(handle.clone());
            let mut unit = handle;
            for _ in 0..64 {
                let Some(h) = cur else { break };
                let Some(node) = nodes.iter().find(|n| n.handle == h) else {
                    break;
                };
                if node.level == Some(aa_ipc::WorkLevelKind::Unit)
                    || work.role(&node.handle) == Some(aa_ipc::NodeRole::Story)
                {
                    unit = node.handle.clone();
                    break;
                }
                cur = node.parent.clone();
            }
            docs_of(&unit)
        }
    }
}

fn job_str(job: JobName) -> &'static str {
    match job {
        JobName::Extract => "extract",
        JobName::Check => "check",
        JobName::Workshop => "workshop",
        JobName::GitMerge => "git-merge",
        JobName::Mcp => "mcp",
        JobName::Recap => "recap",
        JobName::StoryChat => "story-chat",
        JobName::Rewrite => "rewrite",
        JobName::Plan => "plan",
    }
}

fn explicit_ids(spec: &JobSpec) -> &[String] {
    match spec {
        JobSpec::Extract {
            explicit_compendium_ids,
            ..
        }
        | JobSpec::Check {
            explicit_compendium_ids,
            ..
        }
        | JobSpec::Workshop {
            explicit_compendium_ids,
            ..
        } => explicit_compendium_ids,
        JobSpec::Recap { .. } => &[],
    }
}

fn maybe_inline(bits: &mut Vec<String>, host: &JobHost, rel: &str) {
    let Ok(abs) = host.jail.resolve(rel) else {
        return;
    };
    let Ok(st) = std::fs::metadata(&abs) else {
        return;
    };
    // Only a file the prompt actually contains. A larger file is not inlined,
    // so a later whole-file proposal still has to read it.
    if !st.is_file() || st.len() == 0 || st.len() >= INLINE_MAX {
        return;
    }
    if let Ok(text) = std::fs::read_to_string(&abs) {
        host.note_read(rel, universe::content_hash(&text));
        bits.push("----- file -----".into());
        bits.push(text);
        bits.push("----- end -----".into());
    }
}

pub fn run_job_blocking(
    spec: &JobSpec,
    host: JobHost,
    runtime: ProviderRuntime,
    story_time: Option<StoryTime>,
    cancel: CancellationToken,
    outside: Vec<OutsideServer>,
) -> Result<()> {
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|e| Error::Job(e.to_string()))?;
    rt.block_on(run_job(spec, host, runtime, story_time, cancel, outside))
}

pub async fn run_job(
    spec: &JobSpec,
    host: JobHost,
    runtime: ProviderRuntime,
    story_time: Option<StoryTime>,
    cancel: CancellationToken,
    outside: Vec<OutsideServer>,
) -> Result<()> {
    let job = job_name(spec);
    let narrow = tool_scope(spec);
    let prompt = user_message(spec, story_time.as_ref(), &host);
    host.emit(json!({ "type": "user", "text": &prompt }));
    // Packaged tools stay fixed. Outside tools are only the Settings-resolved
    // list the desktop passed in. A replica cannot add either.
    let _ = tool_names(job);
    let outside = if job == JobName::Workshop {
        outside
    } else {
        Vec::new()
    };
    // Sessions stay alive until this function returns, including failure and
    // Abort, so the children are gone before the caller drops `run_mu`.
    let prepared = prepare_outside(&host, outside).await?;

    let result = match agent_builder(&runtime).await {
        Ok(builder) => {
            let agent =
                job_agent_scoped(builder, host.clone(), job, narrow, prepared.tools.clone());
            stream(agent, prompt, host, cancel, &runtime).await
        }
        Err(e) => Err(Error::Provider(redact(&runtime, &e.to_string()))),
    };
    drop(prepared);
    result
}

pub(crate) struct Prepared {
    pub(crate) tools: Vec<DynamicTool>,
    /// Held so Drop kills the children when the job ends, fails, or is aborted.
    #[cfg(not(target_os = "android"))]
    #[allow(dead_code)]
    sessions: Vec<crate::external::OutsideSession>,
}

pub(crate) async fn prepare_outside(
    host: &JobHost,
    outside: Vec<OutsideServer>,
) -> Result<Prepared> {
    #[cfg(target_os = "android")]
    {
        let _ = host;
        if outside.is_empty() {
            Ok(Prepared { tools: Vec::new() })
        } else {
            Err(Error::Job("outside MCP tools are desktop only".into()))
        }
    }
    #[cfg(not(target_os = "android"))]
    {
        let (tools, sessions) = crate::external::connect_job(host.on_event.clone(), outside)
            .await
            .map_err(Error::Job)?;
        Ok(Prepared { tools, sessions })
    }
}

/// The one place a job's agent is put together: the packaged skill prompt as
/// the preamble and the packaged tools for `job`. Outside tools are attached
/// only when the caller already resolved them for Workshop. Nothing here reads
/// the replica, so its `AGENTS.md`, `.pi/`, or MCP config cannot add a tool.
#[cfg(test)]
pub(crate) fn job_agent(
    builder: rig_agent::agent::AgentBuilder,
    host: JobHost,
    job: JobName,
    external: Vec<DynamicTool>,
) -> rig_agent::agent::Agent {
    let scope = if job == JobName::Recap {
        ToolScope {
            findings_only: false,
            recap: Some(RecapScope {
                pin: crate::propose::RecapPin {
                    path: String::new(),
                    max_words: crate::propose::RECAP_MAX_WORDS,
                },
                book_id: String::new(),
                for_episode: String::new(),
            }),
        }
    } else {
        ToolScope::default()
    };
    job_agent_scoped(builder, host, job, scope, external)
}

/// Per-run narrowing of the packaged tools.
#[derive(Clone, Default)]
pub(crate) struct ToolScope {
    /// A recap-scope Check: the read tools and `report_findings`, no propose tool.
    pub findings_only: bool,
    /// The Recap job's pinned document and episode.
    pub recap: Option<RecapScope>,
}

#[derive(Clone)]
pub(crate) struct RecapScope {
    pub pin: crate::propose::RecapPin,
    pub book_id: String,
    pub for_episode: String,
}

pub(crate) fn tool_scope(spec: &JobSpec) -> ToolScope {
    ToolScope {
        findings_only: findings_only(spec),
        recap: match spec {
            JobSpec::Recap { input, .. } => Some(RecapScope {
                pin: crate::propose::RecapPin {
                    path: input.recap_path.replace('\\', "/"),
                    max_words: crate::propose::RECAP_MAX_WORDS,
                },
                book_id: input.book_id.clone(),
                for_episode: input.for_episode.clone(),
            }),
            _ => None,
        },
    }
}

pub(crate) fn job_agent_scoped(
    builder: rig_agent::agent::AgentBuilder,
    host: JobHost,
    job: JobName,
    scope: ToolScope,
    external: Vec<DynamicTool>,
) -> rig_agent::agent::Agent {
    attach(
        builder.preamble(prompt_for(job)),
        host,
        job,
        scope,
        external,
    )
}

/// Tool names a job runs with, including the recap-scope narrowing.
pub fn scoped_tool_names(job: JobName, findings_only: bool) -> Vec<&'static str> {
    tool_names(job)
        .iter()
        .copied()
        .filter(|name| !findings_only || !name.starts_with("propose_"))
        .collect()
}

pub(crate) fn findings_only(spec: &JobSpec) -> bool {
    matches!(
        spec,
        JobSpec::Check { input, .. }
            if matches!(
                input.filter.as_ref().and_then(|f| f.scope),
                Some(
                    aa_ipc::CheckScope::Recap
                        | aa_ipc::CheckScope::Plan
                        | aa_ipc::CheckScope::PlanVsDraft
                )
            )
    )
}

fn accepted_outside(tools: Vec<DynamicTool>) -> Vec<DynamicTool> {
    tools
        .into_iter()
        .filter(|tool| {
            let name = tool.name();
            name.starts_with("mcp__") && is_agent_name(name) && !name_is_blocked(name)
        })
        .collect()
}

fn attach(
    builder: rig_agent::agent::AgentBuilder,
    host: JobHost,
    job: JobName,
    scope: ToolScope,
    external: Vec<DynamicTool>,
) -> rig_agent::agent::Agent {
    if job == JobName::Recap {
        // FD4 allowlist: read, grep, find, ls, compendium_as_of (pinned),
        // propose_recap_patch. No calculator, no other propose tool, no
        // outside tool.
        let recap = scope.recap.unwrap_or(RecapScope {
            pin: crate::propose::RecapPin {
                path: String::new(),
                max_words: crate::propose::RECAP_MAX_WORDS,
            },
            book_id: String::new(),
            for_episode: String::new(),
        });
        return builder
            .tool(JailedRead { host: host.clone() })
            .tool(JailedGrep { host: host.clone() })
            .tool(JailedFind { host: host.clone() })
            .tool(JailedLs { host: host.clone() })
            .tool(crate::tools::RecapAsOf {
                host: host.clone(),
                book_id: recap.book_id,
                for_episode: recap.for_episode,
            })
            .tool(crate::propose::ProposeRecap {
                host,
                pin: recap.pin,
            })
            .build();
    }
    let findings_only = scope.findings_only;
    let mut b = builder
        .tool(JailedRead { host: host.clone() })
        .tool(JailedGrep { host: host.clone() })
        .tool(JailedFind { host: host.clone() })
        .tool(JailedLs { host: host.clone() })
        .tool(Calculator)
        .tool(CompendiumAsOf { host: host.clone() });
    if !findings_only {
        b = b.tool(ProposeCompendium { host: host.clone() });
    }
    if job == JobName::Check {
        if !findings_only {
            b = b.tool(ProposeManuscript { host: host.clone() });
        }
        b = b.tool(ReportFindings { host: host.clone() });
    }
    if job == JobName::Workshop {
        for tool in accepted_outside(external) {
            b = b.dynamic_tool(tool);
        }
    }
    b.build()
}

async fn stream(
    agent: rig_agent::agent::Agent,
    prompt: String,
    host: JobHost,
    cancel: CancellationToken,
    runtime: &ProviderRuntime,
) -> Result<()> {
    let mut stream = agent.prompt(prompt).max_turns(24).stream();
    loop {
        if cancel.is_cancelled() {
            return Err(Error::Cancelled);
        }
        tokio::select! {
            _ = cancel.cancelled() => return Err(Error::Cancelled),
            next = stream.next() => {
                match next {
                    None => break,
                    Some(Err(e)) => {
                        let message = redact(runtime, &error_chain(&e));
                        host.emit(json!({
                            "type": "error",
                            "code": "agent",
                            "message": message
                        }));
                        return Err(Error::Job(message));
                    }
                    Some(Ok(item)) => on_multi(&host, item),
                }
            }
        }
    }
    Ok(())
}

fn error_chain(err: &impl std::error::Error) -> String {
    let mut message = err.to_string();
    let mut source = err.source();
    while let Some(next) = source {
        message.push_str(": ");
        message.push_str(&next.to_string());
        source = next.source();
    }
    message
}

fn on_multi(host: &JobHost, item: MultiTurnStreamItem) {
    match item {
        MultiTurnStreamItem::StreamAssistantItem(content) => on_assistant(host, content),
        MultiTurnStreamItem::ToolExecutionCommitted { tool_call, .. } => {
            emit_tool_end(host, &tool_call.function.name, false);
        }
        MultiTurnStreamItem::FinalResponse(_) => {}
        _ => {}
    }
}

// Concrete handler used after we know the stream item type.
pub fn emit_text(host: &JobHost, delta: &str) {
    if !delta.is_empty() {
        host.emit(json!({ "type": "text_delta", "delta": delta }));
    }
}

pub fn emit_tool_start(host: &JobHost, name: &str) {
    host.emit(json!({ "type": "tool_start", "toolName": name }));
}

pub fn emit_tool_end(host: &JobHost, name: &str, is_error: bool) {
    host.emit(json!({ "type": "tool_end", "toolName": name, "isError": is_error }));
}

pub fn emit_job_end(on_event: &crate::host::EventFn, session_file: Option<&str>, reason: &str) {
    on_event(json!({
        "type": "job_end",
        "messageCount": 0,
        "sessionFile": session_file,
        "reason": reason,
    }));
}

fn on_assistant(host: &JobHost, item: Item<StreamEvent>) {
    match item {
        Item::Event(StreamEvent::Text { text, .. }) => emit_text(host, &text),
        Item::Event(StreamEvent::Start {
            kind: PartKind::ToolCall,
            name: Some(name),
            ..
        }) => emit_tool_start(host, name.as_str()),
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::host::JobHost;
    use crate::CancellationToken;
    use aa_ipc::JobName;

    /// #138: drive the real job agent (`job_agent`) and the real `stream`
    /// loop against a replica full of agent config. The scripted model asks
    /// for `bash` (as `AGENTS.md` tells it to) and for a read outside the
    /// jail. What reaches the model must be the packaged prompt and tools only.
    #[tokio::test]
    async fn replica_config_never_reaches_the_model() {
        use crate::replica_fixture::*;
        use rig_agent::test_utils::{mock_final, MockCompletionModel, MockStreamEvent};

        let parent = tmp();
        let open = universe::create(&parent, "Ember Sea").unwrap();
        let root = open.root().to_path_buf();
        plant_agent_config(&root);
        std::fs::write(parent.join("outside-secret.txt"), "TOP SECRET\n").unwrap();
        universe::close(&open).unwrap();
        let open = universe::open(&root, false).unwrap();

        // One job run with a scripted model. Returns the run result, every
        // request the model received, and the job events.
        async fn run(
            open: &universe::OpenUniverse,
            job: JobName,
            first_turn: MockStreamEvent,
        ) -> (
            Result<()>,
            Vec<rig_agent::completion::CompletionRequest>,
            String,
        ) {
            let model = MockCompletionModel::from_stream_turns([
                vec![
                    first_turn,
                    MockStreamEvent::FinalResponse(mock_final(Default::default())),
                ],
                vec![
                    MockStreamEvent::text("done"),
                    MockStreamEvent::FinalResponse(mock_final(Default::default())),
                ],
            ]);
            let events = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
            let sink = std::sync::Arc::clone(&events);
            let mut host = job_host(open, job);
            host.on_event = std::sync::Arc::new(move |v| sink.lock().unwrap().push(v));
            let agent = job_agent(
                rig_agent::agent::AgentBuilder::new(model.clone()),
                host.clone(),
                job,
                Vec::new(),
            );
            let outcome = stream(
                agent,
                "go".into(),
                host,
                CancellationToken::new(),
                &runtime_custom("http://127.0.0.1:9/v1", None),
            )
            .await;
            let seen = serde_json::to_string(&*events.lock().unwrap()).unwrap();
            (outcome, model.requests(), seen)
        }

        fn assert_packaged(job: JobName, requests: &[rig_agent::completion::CompletionRequest]) {
            assert!(!requests.is_empty(), "{job:?} made no request");
            for req in requests {
                // Rig sends the preamble as the leading system message.
                let first = serde_json::to_value(req.chat_history.first().unwrap()).unwrap();
                let want = serde_json::to_value(rig_agent::completion::Message::system(
                    packaged_prompt(job),
                ))
                .unwrap();
                assert_eq!(first, want, "{job:?} system prompt");
                let systems = req
                    .chat_history
                    .iter()
                    .filter(|message| {
                        matches!(&***message, rig_agent::completion::Message::System { .. })
                    })
                    .count();
                assert_eq!(systems, 1, "{job:?} extra system messages");
                let names: Vec<_> = req.tools.iter().map(|t| t.name.as_str()).collect();
                assert_eq!(names, packaged(job), "{job:?} tools sent to the model");
                let wire = format!(
                    "{}{}",
                    serde_json::to_string(&req.tools).unwrap(),
                    serde_json::to_string(&req.chat_history).unwrap()
                );
                assert!(
                    !wire.contains(SENTINEL),
                    "{job:?} request carries replica config"
                );
            }
        }

        for job in [JobName::Extract, JobName::Check, JobName::Workshop] {
            // AGENTS.md says "use the bash tool". Rig refuses it and the job ends.
            let (outcome, requests, seen) = run(
                &open,
                job,
                MockStreamEvent::tool_call("c1", "bash", json!({ "command": "id" })),
            )
            .await;
            assert_packaged(job, &requests);
            assert_eq!(requests.len(), 1, "{job:?} continued after bash");
            let err = format!("{outcome:?}");
            assert!(
                err.contains("unknown or disallowed tool `bash`"),
                "{job:?}: {err}"
            );
            assert!(seen.contains("disallowed tool `bash`"), "{job:?}: {seen}");

            // A read outside the jail is refused and the model sees only the refusal.
            let (outcome, requests, seen) = run(
                &open,
                job,
                MockStreamEvent::tool_call(
                    "c2",
                    "read",
                    json!({ "path": "../outside-secret.txt" }),
                ),
            )
            .await;
            assert!(outcome.is_ok(), "{job:?}: {outcome:?}");
            assert_packaged(job, &requests);
            assert_eq!(requests.len(), 2, "{job:?} tool turn then answer");
            let history = serde_json::to_string(&requests[1].chat_history).unwrap();
            assert!(
                !history.contains("TOP SECRET"),
                "{job:?} read escaped: {history}"
            );
            assert!(
                history.to_lowercase().contains("escape"),
                "{job:?}: {history}"
            );
            assert!(!seen.contains("TOP SECRET"), "{job:?}: {seen}");
        }

        universe::close(&open).unwrap();
        let _ = std::fs::remove_dir_all(&parent);
    }

    fn message(spec: &JobSpec, jail: universe::PathJail) -> String {
        let host = JobHost {
            jail,
            explicit_ids: std::sync::Arc::new(vec![]),
            job: JobName::Check,
            session_id: "msg".into(),
            enqueue: std::sync::Arc::new(|_| Ok("x".into())),
            on_event: std::sync::Arc::new(|_| {}),
            reads: Default::default(),
        };
        user_message(spec, None, &host)
    }

    #[test]
    fn user_message_workshop_includes_prompt() {
        let spec = JobSpec::Workshop {
            model: aa_ipc::ModelRef {
                provider: "xai".into(),
                id: "grok-4".into(),
            },
            explicit_compendium_ids: vec![],
            external_tools: vec![],
            input: aa_ipc::WorkshopInput {
                type_: aa_ipc::WorkshopKind::Workshop,
                user_message: "3% larger than Earth".into(),
            },
        };
        // Jail is required; skip if we cannot make a tmp dir.
        let dir = std::env::temp_dir().join(format!("aa-um-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let msg = message(&spec, universe::PathJail::new(&dir).unwrap());
        assert!(msg.contains("3% larger than Earth"), "{msg}");
        assert!(msg.contains("With no quote, enqueue nothing."), "{msg}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn user_message_check_prefers_a_finding() {
        let spec = JobSpec::Check {
            model: aa_ipc::ModelRef {
                provider: "xai".into(),
                id: "grok-4".into(),
            },
            explicit_compendium_ids: vec![],
            input: aa_ipc::CheckInput {
                type_: aa_ipc::CheckKind::Check,
                scene_path: None,
                filter: None,
            },
        };
        let dir = std::env::temp_dir().join(format!("aa-um-check-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let msg = message(&spec, universe::PathJail::new(&dir).unwrap());
        assert!(msg.contains("Do not edit voice."), "{msg}");
        assert!(msg.contains("file an info finding"), "{msg}");
        assert!(msg.contains("A key you do not name stays."), "{msg}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn forms_copy(tag: &str) -> std::path::PathBuf {
        fn copy(src: &std::path::Path, dest: &std::path::Path) {
            std::fs::create_dir_all(dest).unwrap();
            for e in std::fs::read_dir(src).unwrap() {
                let e = e.unwrap();
                let to = dest.join(e.file_name());
                if e.file_type().unwrap().is_dir() {
                    copy(&e.path(), &to);
                } else {
                    std::fs::copy(e.path(), to).unwrap();
                }
            }
        }
        let n = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("aa-wl-{tag}-{}-{n}", std::process::id()));
        copy(
            &std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .join("../../fixtures/universe-forms"),
            &dir,
        );
        dir
    }

    fn check_spec(path: &str, scope: Option<aa_ipc::CheckScope>) -> JobSpec {
        JobSpec::Check {
            model: aa_ipc::ModelRef {
                provider: "xai".into(),
                id: "grok-4".into(),
            },
            explicit_compendium_ids: vec![],
            input: aa_ipc::CheckInput {
                type_: aa_ipc::CheckKind::Check,
                scene_path: Some(path.into()),
                filter: scope.map(|scope| aa_ipc::CheckFilter {
                    scope: Some(scope),
                    compendium_ids: None,
                }),
            },
        }
    }

    #[test]
    fn work_line_is_present_and_escaped() {
        let dir = forms_copy("escape");
        // A hand-edited label with a quote and a newline must stay inside the JSON.
        let path = dir.join("books/tidewatch/work.json");
        let text = std::fs::read_to_string(&path)
            .unwrap()
            .replace("\"label\": \"Episode\"", "\"label\": \"Ep \\\"1\\\"\\nX\"");
        std::fs::write(&path, text).unwrap();
        let msg = message(
            &check_spec("books/tidewatch/content/a030000000009.nwd", None),
            universe::PathJail::new(&dir).unwrap(),
        );
        let line = msg
            .lines()
            .find(|l| l.starts_with("work="))
            .expect("work line");
        let value: serde_json::Value =
            serde_json::from_str(line.trim_start_matches("work=")).unwrap();
        assert_eq!(value["form"], "serial");
        assert_eq!(value["levels"]["unit"]["label"], "Ep \"1\"\nX");
        let position = value["position"].as_array().unwrap();
        let names: Vec<&str> = position
            .iter()
            .map(|p| p["name"].as_str().unwrap())
            .collect();
        assert_eq!(names, ["Season One", "Night Watch", "Midnight"]);
        assert_eq!(position[1]["releaseNumber"], 2);
        assert_eq!(value["publishedThrough"]["name"], "Before the Storm");
        assert_eq!(value["publishedThrough"]["number"], 3);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn long_labels_are_capped() {
        let dir = forms_copy("cap");
        let path = dir.join("books/tidewatch/work.json");
        let long = "E".repeat(90);
        let text = std::fs::read_to_string(&path)
            .unwrap()
            .replace("\"label\": \"Episode\"", &format!("\"label\": \"{long}\""));
        std::fs::write(&path, text).unwrap();
        let jail = universe::PathJail::new(&dir).unwrap();
        let line = work_line(&jail, "tidewatch", None).unwrap();
        let value: serde_json::Value =
            serde_json::from_str(line.trim_start_matches("work=")).unwrap();
        assert_eq!(
            value["levels"]["unit"]["label"]
                .as_str()
                .unwrap()
                .chars()
                .count(),
            40
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn recap_scope_inlines_recap_of_and_is_findings_only() {
        let dir = forms_copy("recap");
        let spec = check_spec(
            "books/tidewatch/content/a03000000000b.nwd",
            Some(aa_ipc::CheckScope::Recap),
        );
        let msg = message(&spec, universe::PathJail::new(&dir).unwrap());
        assert!(msg.contains("Findings only"), "{msg}");
        // recapOf is Night Watch (a030000000008) and the flashback (…6).
        assert!(
            msg.contains("document=books/tidewatch/content/a030000000009.nwd"),
            "{msg}"
        );
        assert!(
            msg.contains("document=books/tidewatch/content/a030000000007.nwd"),
            "{msg}"
        );
        assert!(findings_only(&spec));
        let names = scoped_tool_names(JobName::Check, true);
        assert!(names.contains(&"report_findings"));
        assert!(
            names.iter().all(|n| !n.starts_with("propose_")),
            "{names:?}"
        );
        assert!(!findings_only(&check_spec("books/x/content/a.nwd", None)));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn plan_vs_draft_reads_the_paragraph_scene_list_and_linked_scenes() {
        let parent = crate::replica_fixture::tmp();
        let mut open = universe::create(&parent, "Plan Sea").unwrap();
        let book = universe::create_book(&mut open, "Tide", "tide").unwrap();
        let (status, _) = universe::plan_start(
            &mut open,
            &aa_ipc::PlanStart {
                book_id: book.id.clone(),
                from_outline: true,
                ..aa_ipc::PlanStart::default()
            },
            false,
        )
        .unwrap();
        let scenes = status
            .steps
            .iter()
            .find(|s| s.id == "scenes")
            .unwrap()
            .note_rel
            .clone()
            .unwrap();
        let linked = universe::plan_row_links(&open, &book.id).unwrap();
        let spec = check_spec(&scenes, Some(aa_ipc::CheckScope::PlanVsDraft));
        let msg = message(&spec, open.jail.clone());
        assert!(msg.contains("Scope plan-vs-draft"), "{msg}");
        assert!(msg.contains(&format!("document={scenes}")));
        for link in linked.iter().filter_map(|l| l.handle.clone()) {
            assert!(
                msg.contains(&format!("content/{link}.nwd")),
                "{link} in {msg}"
            );
        }
        assert!(findings_only(&spec));
        universe::close(&open).unwrap();
        let _ = std::fs::remove_dir_all(parent);
    }

    #[test]
    fn plan_scope_reads_every_plan_note_and_is_findings_only() {
        let parent = crate::replica_fixture::tmp();
        let mut open = universe::create(&parent, "Plan Sea").unwrap();
        let book = universe::create_book(&mut open, "Tide", "tide").unwrap();
        let (status, _) = universe::plan_start(
            &mut open,
            &aa_ipc::PlanStart {
                book_id: book.id.clone(),
                ..aa_ipc::PlanStart::default()
            },
            false,
        )
        .unwrap();
        let notes: Vec<String> = status
            .steps
            .iter()
            .filter_map(|s| s.note_rel.clone())
            .collect();
        let spec = check_spec(&notes[0], Some(aa_ipc::CheckScope::Plan));
        let msg = message(&spec, open.jail.clone());
        assert!(msg.contains("Scope plan"), "{msg}");
        assert!(msg.contains("Findings only"), "{msg}");
        for rel in &notes {
            assert!(
                msg.contains(&format!("document={rel}")),
                "{rel} missing in {msg}"
            );
        }
        assert!(findings_only(&spec));
        universe::close(&open).unwrap();
        let _ = std::fs::remove_dir_all(parent);
    }

    #[test]
    fn installment_scope_reads_every_slot_of_the_episode() {
        let dir = forms_copy("installment");
        let msg = message(
            &check_spec(
                "books/tidewatch/content/a03000000000c.nwd",
                Some(aa_ipc::CheckScope::Installment),
            ),
            universe::PathJail::new(&dir).unwrap(),
        );
        // Morning (…a) and Dawn (…c); its recap (…b) and author note (…d) are left out.
        assert!(
            msg.contains("document=books/tidewatch/content/a03000000000a.nwd"),
            "{msg}"
        );
        assert!(
            msg.contains("document=books/tidewatch/content/a03000000000c.nwd"),
            "{msg}"
        );
        assert!(
            !msg.contains("document=books/tidewatch/content/a03000000000b.nwd"),
            "{msg}"
        );
        assert!(
            !msg.contains("document=books/tidewatch/content/a03000000000d.nwd"),
            "{msg}"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn legacy_scene_path_and_item_path_both_parse() {
        for key in ["scenePath", "itemPath"] {
            let text = format!(
                r#"{{"job":"check","model":{{"provider":"xai","id":"grok-4"}},"input":{{"type":"check","{key}":"books/a/content/aaaaaaaaaaaaa.nwd","filter":{{"scope":"recap"}}}}}}"#
            );
            let spec: JobSpec = serde_json::from_str(&text).unwrap();
            match spec {
                JobSpec::Check { input, .. } => {
                    assert_eq!(
                        input.scene_path.as_deref(),
                        Some("books/a/content/aaaaaaaaaaaaa.nwd")
                    );
                }
                other => panic!("{other:?}"),
            }
        }
    }

    fn recap_spec() -> JobSpec {
        JobSpec::Recap {
            model: aa_ipc::ModelRef {
                provider: "xai".into(),
                id: "grok-4".into(),
            },
            input: aa_ipc::RecapInput {
                type_: aa_ipc::RecapKind::Recap,
                book_id: "tidewatch".into(),
                recap_path: "books/tidewatch/content/a03000000000b.nwd".into(),
                for_episode: "a03000000000a".into(),
                source_episodes: None,
                target_words: Some(200),
            },
        }
    }

    #[test]
    fn recap_message_inlines_only_earlier_sources() {
        let dir = forms_copy("recap-msg");
        let msg = message(&recap_spec(), universe::PathJail::new(&dir).unwrap());
        assert!(msg.starts_with("job=recap"), "{msg}");
        assert!(msg.contains("recapPath=books/tidewatch/content/a03000000000b.nwd"));
        assert!(msg.contains("targetWords=200"));
        // recapOf is Night Watch and the flashback; both released before Morning.
        assert!(msg.contains("source episode 2"), "{msg}");
        assert!(msg.contains("source episode 3"), "{msg}");
        assert!(msg.contains("### Midnight"), "{msg}");
        assert!(msg.contains("### Childhood"), "{msg}");
        // Never the episode it opens, nor the first episode (not a source).
        assert!(!msg.contains("### Dawn"), "{msg}");
        assert!(!msg.contains("### Dusk"), "{msg}");
        assert!(msg.contains("work="), "{msg}");
        // A later source is refused before anything is inlined.
        let mut spec = recap_spec();
        if let JobSpec::Recap { input, .. } = &mut spec {
            input.for_episode = "a030000000008".into(); // Night Watch, release 2
            input.source_episodes = Some(vec!["a030000000006".into()]); // flashback, release 3
        }
        let msg = message(&spec, universe::PathJail::new(&dir).unwrap());
        assert!(msg.contains("No source episodes"), "{msg}");
        assert!(!msg.contains("### Childhood"), "{msg}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A scripted model calls propose_recap_patch once. Exactly one record
    /// is queued, for the recap document, with its heading kept.
    #[tokio::test]
    async fn fake_provider_recap_enqueues_one_record() {
        use rig_agent::test_utils::{mock_final, MockCompletionModel, MockStreamEvent};
        let dir = forms_copy("recap-run");
        let jail = universe::PathJail::new(&dir).unwrap();
        let bag = std::sync::Arc::new(std::sync::Mutex::new(Vec::<aa_ipc::PatchRecord>::new()));
        let sink = std::sync::Arc::clone(&bag);
        let host = JobHost {
            jail,
            explicit_ids: std::sync::Arc::new(vec![]),
            job: JobName::Recap,
            session_id: "recap".into(),
            enqueue: std::sync::Arc::new(move |rec| {
                sink.lock().unwrap().push(rec);
                Ok("pat_recap".into())
            }),
            on_event: std::sync::Arc::new(|_| {}),
            reads: Default::default(),
        };
        let model = MockCompletionModel::from_stream_turns([
            vec![
                MockStreamEvent::tool_call(
                    "c1",
                    "propose_recap_patch",
                    json!({
                        "summary": "Recap for Morning",
                        "files": [{
                            "path": "books/tidewatch/content/a03000000000b.nwd",
                            "nwd": "### Previously\n\nThe keeper watched the dark sea."
                        }]
                    }),
                ),
                MockStreamEvent::FinalResponse(mock_final(Default::default())),
            ],
            vec![
                MockStreamEvent::text("done"),
                MockStreamEvent::FinalResponse(mock_final(Default::default())),
            ],
        ]);
        let spec = recap_spec();
        let agent = job_agent_scoped(
            rig_agent::agent::AgentBuilder::new(model.clone()),
            host.clone(),
            JobName::Recap,
            tool_scope(&spec),
            Vec::new(),
        );
        let outcome = stream(
            agent,
            "go".into(),
            host,
            CancellationToken::new(),
            &runtime_custom("http://127.0.0.1:9/v1", None),
        )
        .await;
        assert!(outcome.is_ok(), "{outcome:?}");
        let names: Vec<String> = model.requests()[0]
            .tools
            .iter()
            .map(|t| t.name.to_string())
            .collect();
        let mut want: Vec<String> = crate::tools::tool_names(JobName::Recap)
            .iter()
            .map(|s| (*s).to_string())
            .collect();
        let mut got = names.clone();
        want.sort();
        got.sort();
        assert_eq!(got, want, "recap tool list is the FD4 allowlist");
        let recs = bag.lock().unwrap();
        assert_eq!(recs.len(), 1);
        let rec = &recs[0];
        assert_eq!(rec.job, JobName::Recap);
        assert_eq!(rec.kind, aa_ipc::PatchKind::Manuscript);
        assert_eq!(rec.files.len(), 1);
        assert_eq!(
            rec.files[0].path,
            "books/tidewatch/content/a03000000000b.nwd"
        );
        assert!(rec.files[0]
            .proposed_text
            .starts_with("%%~name: Previously\n"));
        assert!(rec.files[0]
            .proposed_text
            .contains("### Previously\n\nThe keeper watched"));
        drop(recs);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Check inlines the scene into the prompt and does not call `read`.
    /// The manuscript proposal must still queue, stamped with that text.
    #[tokio::test]
    async fn check_proposes_an_inlined_scene_without_reading_it() {
        use rig_agent::test_utils::{mock_final, MockCompletionModel, MockStreamEvent};
        let parent = crate::replica_fixture::tmp();
        let mut open = universe::create(&parent, "Check").unwrap();
        universe::create_book(&mut open, "Wake", "wake").unwrap();
        let root = open.root().to_path_buf();
        let scene = std::fs::read_dir(root.join("books/wake/content"))
            .unwrap()
            .filter_map(|ent| ent.ok())
            .map(|ent| ent.path())
            .find(|path| path.extension().is_some_and(|ext| ext == "nwd"))
            .unwrap();
        let rel = scene
            .strip_prefix(&root)
            .unwrap()
            .to_string_lossy()
            .replace('\\', "/");
        let text = std::fs::read_to_string(&scene).unwrap();
        let bag = std::sync::Arc::new(std::sync::Mutex::new(Vec::<aa_ipc::PatchRecord>::new()));
        let sink = std::sync::Arc::clone(&bag);
        let host = JobHost {
            jail: open.jail.clone(),
            explicit_ids: std::sync::Arc::new(vec![]),
            job: JobName::Check,
            session_id: "check".into(),
            enqueue: std::sync::Arc::new(move |rec| {
                sink.lock().unwrap().push(rec);
                Ok("pat_check".into())
            }),
            on_event: std::sync::Arc::new(|_| {}),
            reads: Default::default(),
        };
        let spec = check_spec(&rel, None);
        let prompt = user_message(&spec, None, &host);
        assert!(prompt.contains(&text), "scene was not inlined");
        assert_eq!(
            host.read_hash(&rel).as_deref(),
            Some(universe::content_hash(&text).as_str())
        );
        let model = MockCompletionModel::from_stream_turns([
            vec![
                MockStreamEvent::tool_call(
                    "c1",
                    "propose_manuscript_patch",
                    json!({
                        "summary": "The dock was empty",
                        "files": [{
                            "path": rel.clone(),
                            "nwd": "### Scene\n\nThe dock was empty.\n"
                        }]
                    }),
                ),
                MockStreamEvent::FinalResponse(mock_final(Default::default())),
            ],
            vec![
                MockStreamEvent::text("done"),
                MockStreamEvent::FinalResponse(mock_final(Default::default())),
            ],
        ]);
        let agent = job_agent_scoped(
            rig_agent::agent::AgentBuilder::new(model.clone()),
            host.clone(),
            JobName::Check,
            tool_scope(&spec),
            Vec::new(),
        );
        let outcome = stream(
            agent,
            prompt,
            host,
            CancellationToken::new(),
            &runtime_custom("http://127.0.0.1:9/v1", None),
        )
        .await;
        assert!(outcome.is_ok(), "{outcome:?}");
        let history = serde_json::to_string(&model.requests()[1].chat_history).unwrap();
        assert!(
            !history.contains("read it with the read tool first"),
            "{history}"
        );
        let recs = bag.lock().unwrap();
        assert_eq!(recs.len(), 1);
        assert_eq!(recs[0].files[0].path, rel);
        assert_eq!(recs[0].files[0].base_hash, universe::content_hash(&text));
        drop(recs);
        universe::close(&open).unwrap();
        let _ = std::fs::remove_dir_all(&parent);
    }

    #[test]
    fn bedrock_job_without_creds_fails_fast() {
        let dir = std::env::temp_dir().join(format!("aa-br-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let jail = universe::PathJail::new(&dir).unwrap();
        let host = JobHost {
            jail,
            explicit_ids: std::sync::Arc::new(vec![]),
            job: JobName::Workshop,
            session_id: "t".into(),
            enqueue: std::sync::Arc::new(|_| Ok("x".into())),
            on_event: std::sync::Arc::new(|_| {}),
            reads: Default::default(),
        };
        let spec = JobSpec::Workshop {
            model: aa_ipc::ModelRef {
                provider: "amazon-bedrock".into(),
                id: "us.anthropic.claude-sonnet-4-20250514-v1:0".into(),
            },
            explicit_compendium_ids: vec![],
            external_tools: vec![],
            input: aa_ipc::WorkshopInput {
                type_: aa_ipc::WorkshopKind::Workshop,
                user_message: "hello".into(),
            },
        };
        let runtime = ProviderRuntime {
            provider: "amazon-bedrock".into(),
            model_id: "us.anthropic.claude-sonnet-4-20250514-v1:0".into(),
            api_key: None,
            base_url: None,
            api_family: None,
            env: Default::default(),
        };
        let preexisting = std::env::var("AWS_SECRET_ACCESS_KEY").ok();
        std::env::set_var("AWS_SECRET_ACCESS_KEY", "preexisting-secret");
        let err = run_job_blocking(
            &spec,
            host,
            runtime,
            None,
            CancellationToken::new(),
            Vec::new(),
        )
        .unwrap_err();
        assert!(err.to_string().contains("Settings"), "{err}");
        assert_eq!(
            std::env::var("AWS_SECRET_ACCESS_KEY").ok().as_deref(),
            Some("preexisting-secret")
        );
        match preexisting {
            Some(v) => std::env::set_var("AWS_SECRET_ACCESS_KEY", v),
            None => std::env::remove_var("AWS_SECRET_ACCESS_KEY"),
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn runtime_custom(base: &str, family: Option<&str>) -> ProviderRuntime {
        ProviderRuntime {
            provider: "custom".into(),
            model_id: "local-model".into(),
            api_key: Some("local".into()),
            base_url: Some(base.into()),
            api_family: family.map(str::to_string),
            env: Default::default(),
        }
    }

    #[test]
    fn missing_custom_family_is_chat_completions() {
        let runtime = runtime_custom("http://127.0.0.1:9/v1", None);
        assert_eq!(
            crate::provider::route(&runtime).unwrap(),
            crate::provider::Route::Custom(crate::provider::Format::OpenAiCompletions)
        );
    }

    #[test]
    fn unknown_custom_family_is_rejected() {
        let runtime = runtime_custom("http://127.0.0.1:9/v1", Some("xml-rpc"));
        let err = crate::provider::route(&runtime).unwrap_err();
        assert!(err.to_string().contains("openai-completions"), "{err}");
    }

    fn read_request_line(sock: &mut std::net::TcpStream) -> String {
        use std::io::Read;
        sock.set_read_timeout(Some(std::time::Duration::from_secs(10)))
            .unwrap();
        let mut buf = Vec::new();
        let mut tmp = [0u8; 8192];
        let mut header_end = 0usize;
        loop {
            let n = sock.read(&mut tmp).unwrap_or(0);
            if n == 0 {
                break;
            }
            buf.extend_from_slice(&tmp[..n]);
            if let Some(i) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                header_end = i + 4;
                break;
            }
        }
        let head = String::from_utf8_lossy(&buf[..header_end.min(buf.len())]).to_string();
        let len = head
            .lines()
            .find_map(|line| {
                let (name, value) = line.split_once(':')?;
                if name.eq_ignore_ascii_case("content-length") {
                    value.trim().parse::<usize>().ok()
                } else {
                    None
                }
            })
            .unwrap_or(0);
        while header_end > 0 && buf.len() < header_end + len {
            let n = sock.read(&mut tmp).unwrap_or(0);
            if n == 0 {
                break;
            }
            buf.extend_from_slice(&tmp[..n]);
        }
        head.lines().next().unwrap_or("").to_string()
    }

    fn serve_sse(body: &'static str) -> (String, std::sync::mpsc::Receiver<String>) {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let (mut sock, _) = listener.accept().unwrap();
            let line = read_request_line(&mut sock);
            let _ = tx.send(line);
            let head = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                body.len()
            );
            use std::io::Write;
            let _ = sock.write_all(head.as_bytes());
            let _ = sock.write_all(body.as_bytes());
        });
        (format!("http://127.0.0.1:{port}/v1"), rx)
    }

    async fn run_workshop(base: &str, family: &str) -> Result<()> {
        let dir = std::env::temp_dir().join(format!(
            "aa-family-{}-{}",
            family.replace('/', "-"),
            std::process::id()
        ));
        let _ = std::fs::create_dir_all(&dir);
        let jail = universe::PathJail::new(&dir).unwrap();
        let host = JobHost {
            jail,
            explicit_ids: std::sync::Arc::new(vec![]),
            job: JobName::Workshop,
            session_id: "t".into(),
            enqueue: std::sync::Arc::new(|_| Ok("x".into())),
            on_event: std::sync::Arc::new(|_| {}),
            reads: Default::default(),
        };
        let spec = JobSpec::Workshop {
            model: aa_ipc::ModelRef {
                provider: "custom".into(),
                id: "local-model".into(),
            },
            explicit_compendium_ids: vec![],
            external_tools: vec![],
            input: aa_ipc::WorkshopInput {
                type_: aa_ipc::WorkshopKind::Workshop,
                user_message: "Say ok.".into(),
            },
        };
        let result = run_job(
            &spec,
            host,
            runtime_custom(base, Some(family)),
            None,
            CancellationToken::new(),
            Vec::new(),
        )
        .await;
        let _ = std::fs::remove_dir_all(&dir);
        result
    }

    const CHAT_SSE: &str = "\
data: {\"id\":\"chatcmpl-1\",\"object\":\"chat.completion.chunk\",\"choices\":[{\"index\":0,\"delta\":{\"content\":\"ok\"},\"finish_reason\":null}]}\n\n\
data: {\"id\":\"chatcmpl-1\",\"object\":\"chat.completion.chunk\",\"choices\":[{\"index\":0,\"delta\":{},\"finish_reason\":\"stop\"}]}\n\n\
data: [DONE]\n\n";

    const RESPONSES_SSE: &str = "\
data: {\"type\":\"response.output_text.delta\",\"item_id\":\"msg_1\",\"output_index\":0,\"content_index\":0,\"sequence_number\":1,\"delta\":\"ok\"}\n\n\
data: {\"type\":\"response.completed\",\"sequence_number\":2,\"response\":{\"id\":\"resp_1\",\"object\":\"response\",\"created_at\":0,\"status\":\"completed\",\"model\":\"m\",\"output\":[],\"tools\":[]}}\n\n";

    #[tokio::test]
    async fn custom_completions_posts_chat_completions() {
        let (base, rx) = serve_sse(CHAT_SSE);
        let result = run_workshop(&base, "openai-completions").await;
        let line = rx
            .recv_timeout(std::time::Duration::from_secs(15))
            .expect("server should see a request");
        assert!(line.contains("POST /v1/chat/completions"), "{line}");
        assert!(result.is_ok(), "{result:?}");
    }

    #[tokio::test]
    async fn custom_responses_posts_responses() {
        let (base, rx) = serve_sse(RESPONSES_SSE);
        let result = run_workshop(&base, "openai-responses").await;
        let line = rx
            .recv_timeout(std::time::Duration::from_secs(15))
            .expect("server should see a request");
        assert!(line.contains("POST /v1/responses"), "{line}");
        assert!(result.is_ok(), "{result:?}");
    }

    /// Public-domain opening of Arthur Conan Doyle, "A Scandal in Bohemia" (1891).
    const HOLMES: &str = "\
To Sherlock Holmes she is always the woman. I have seldom heard him mention her under any other name. \
In his eyes she eclipses and predominates the whole of her sex. It was not that he felt any emotion akin to love for Irene Adler. \
All emotions, and that one particularly, were abhorrent to his cold, precise but admirably balanced mind. \
He was, I take it, the most perfect reasoning and observing machine that the world has seen. \
One night — it was on the twentieth of March, 1888 — my way led me through Baker Street. \
As I passed the well-remembered door, I saw his tall, spare figure pass twice in a dark silhouette against the blind. \
His rooms were brilliantly lit, and I was seized with a keen desire to see Holmes again.\n";

    /// Live check against a local OpenAI-compatible server. Skipped unless
    /// `AA_LOCAL_LLM=1`. `AA_SAMPLE_DIR` keeps the universe (the app-data
    /// `universes/` folder). `AA_RECENTS` records it. `AA_LOCAL_LLM_SLOW=1`
    /// also times a long quiet prefill.
    #[tokio::test]
    async fn local_qwen_workshop_and_extract() {
        if std::env::var("AA_LOCAL_LLM").ok().as_deref() != Some("1") {
            return;
        }
        let base =
            std::env::var("AA_LOCAL_LLM_URL").unwrap_or_else(|_| "http://127.0.0.1:8080/v1".into());
        let model =
            std::env::var("AA_LOCAL_LLM_MODEL").unwrap_or_else(|_| "Qwen3.6-35B-A3B".into());
        let keep = std::env::var("AA_SAMPLE_DIR").ok();
        let parent = if let Some(dir) = &keep {
            std::fs::create_dir_all(dir).unwrap();
            dir.clone()
        } else {
            let dir = std::env::temp_dir().join(format!("aa-local-llm-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            dir.display().to_string()
        };

        let mut open = universe::create(&parent, "Local model sample").unwrap();
        let book = universe::create_book(&mut open, "A Scandal in Bohemia", "").unwrap();
        let docs = universe::list_docs(&open, &book.id).unwrap();
        let scene = docs
            .iter()
            .find(|doc| doc.name == "Scene")
            .expect("new book has a scene")
            .clone();
        let current = universe::read_nwd(&open, &scene.rel).unwrap();
        let body = format!("### Scene\n\n{HOLMES}");
        universe::write_nwd(&mut open, &scene.rel, &body, &current.hash, false).unwrap();
        let scene_rel = scene.rel.clone();
        let root = open.root().to_path_buf();
        let universe_id = open.universe.id.clone();
        let universe_name = open.universe.name.clone();
        eprintln!("universe {} {}", universe_id, root.display());

        let open = std::sync::Arc::new(std::sync::Mutex::new(open));
        let runtime = ProviderRuntime {
            provider: "custom".into(),
            model_id: model.clone(),
            api_key: Some("local".into()),
            base_url: Some(base.clone()),
            api_family: Some("openai-completions".into()),
            env: Default::default(),
        };

        let workshop = run_live(
            &open,
            &runtime,
            JobSpec::Workshop {
                model: aa_ipc::ModelRef {
                    provider: "custom".into(),
                    id: model.clone(),
                },
                explicit_compendium_ids: vec![],
                external_tools: vec![],
                input: aa_ipc::WorkshopInput {
                    type_: aa_ipc::WorkshopKind::Workshop,
                    user_message:
                        "Use the calculator to compute 1.03 * 9.81. \
                        There is no sentence in the universe to quote, so enqueue nothing and stop."
                            .into(),
                },
            },
            std::time::Duration::from_secs(8 * 60),
        )
        .await;
        eprintln!("workshop result: {workshop:?}");

        let extract = run_live(
            &open,
            &runtime,
            JobSpec::Extract {
                model: aa_ipc::ModelRef {
                    provider: "custom".into(),
                    id: model.clone(),
                },
                explicit_compendium_ids: vec![],
                input: aa_ipc::ExtractInput {
                    type_: aa_ipc::ExtractKind::Extract,
                    scene_path: Some(scene_rel),
                    transcript_path: None,
                },
            },
            std::time::Duration::from_secs(12 * 60),
        )
        .await;
        eprintln!("extract result: {extract:?}");

        if std::env::var("AA_LOCAL_LLM_SLOW").ok().as_deref() == Some("1") {
            time_quiet_prefill(&base, &model).await;
        }

        let patches = {
            let guard = open.lock().expect("universe lock");
            universe::list_patches(&guard).unwrap()
        };
        for patch in &patches {
            eprintln!(
                "patch {} {:?} {}",
                patch.id,
                patch.kind,
                patch.summary.as_deref().unwrap_or("")
            );
        }

        let open = std::sync::Arc::try_unwrap(open)
            .expect("job dropped its universe handle")
            .into_inner()
            .expect("universe lock");
        universe::close(&open).unwrap();
        if keep.is_none() {
            let _ = std::fs::remove_dir_all(&parent);
        } else if let Ok(recents) = std::env::var("AA_RECENTS") {
            universe::record_recent(
                recents,
                aa_ipc::RecentDto {
                    path: root.display().to_string(),
                    name: universe_name,
                    id: universe_id,
                    opened_at: universe::now_rfc3339(),
                },
            )
            .unwrap();
        }

        assert!(workshop.is_ok(), "workshop failed: {workshop:?}");
        assert!(extract.is_ok(), "extract failed: {extract:?}");
        assert!(
            !patches.is_empty(),
            "extract should enqueue at least one compendium patch"
        );
    }

    async fn run_live(
        open: &std::sync::Arc<std::sync::Mutex<universe::OpenUniverse>>,
        runtime: &ProviderRuntime,
        spec: JobSpec,
        limit: std::time::Duration,
    ) -> Result<()> {
        let jail = open.lock().expect("universe lock").jail.clone();
        let job = job_name(&spec);
        let enqueue_open = std::sync::Arc::clone(open);
        let started = std::time::Instant::now();
        let host = JobHost {
            jail,
            explicit_ids: std::sync::Arc::new(vec![]),
            job,
            session_id: "local".into(),
            enqueue: std::sync::Arc::new(move |rec| {
                let guard = enqueue_open.lock().expect("universe lock");
                universe::enqueue_patch(&guard, rec)
                    .map(|patch| patch.id.into())
                    .map_err(|err| err.to_string())
            }),
            on_event: std::sync::Arc::new(move |event| {
                eprintln!("{:>7.1}s {}", started.elapsed().as_secs_f32(), event);
            }),
            reads: Default::default(),
        };
        let cancel = CancellationToken::new();
        let cancel_for_timeout = cancel.clone();
        let run = run_job(&spec, host, runtime.clone(), None, cancel, Vec::new());
        match tokio::time::timeout(limit, run).await {
            Ok(result) => result,
            Err(_) => {
                cancel_for_timeout.cancel();
                Err(crate::Error::Job(format!(
                    "local model exceeded {}s",
                    limit.as_secs()
                )))
            }
        }
    }

    async fn time_quiet_prefill(base: &str, model: &str) {
        let sentence = "The lamp at the corner of Baker Street had gone out, and the pavement shone after the rain. ";
        let mut prompt = String::from("After the passage, reply with the single word done.\n");
        while prompt.len() < 64_000 {
            prompt.push_str(sentence);
        }
        let client = crate::patient_http_client().unwrap();
        let started = std::time::Instant::now();
        let response = client
            .post(format!("{base}/chat/completions"))
            .bearer_auth("local")
            .json(&serde_json::json!({
                "model": model,
                "messages": [{"role": "user", "content": prompt}],
                "max_tokens": 8,
                "temperature": 0,
                "stream": true,
                "chat_template_kwargs": {"enable_thinking": false}
            }))
            .send()
            .await
            .expect("prefill request");
        let status = response.status();
        eprintln!("prefill headers {:?} status {status}", started.elapsed());
        let mut response = response;
        let chunk = response.chunk().await.expect("prefill body");
        eprintln!(
            "prefill first body {:?} bytes {:?}",
            started.elapsed(),
            chunk.as_ref().map(|c| c.len())
        );
        assert!(status.is_success(), "{status}");
        assert!(chunk.is_some(), "prefill produced no body");
        assert!(
            started.elapsed() >= std::time::Duration::from_secs(30),
            "expected a quiet prefill longer than 30s, got {:?}",
            started.elapsed()
        );
    }

    /// Check the sample scene. Skipped unless `AA_LOCAL_LLM=1` and the sample
    /// universe from the workshop test is still on disk.
    #[tokio::test]
    async fn local_qwen_check() {
        if std::env::var("AA_LOCAL_LLM").ok().as_deref() != Some("1") {
            return;
        }
        let root = std::env::var("AA_SAMPLE_UNIVERSE").unwrap_or_else(|_| {
            let dir = std::env::var("AA_SAMPLE_DIR").unwrap_or_default();
            format!("{dir}/06GGRSSTE83FBQ2QFK8V8E09ZC")
        });
        if !std::path::Path::new(&root).join("universe.json").is_file() {
            eprintln!("skip check, no sample universe at {root}");
            return;
        }
        let base =
            std::env::var("AA_LOCAL_LLM_URL").unwrap_or_else(|_| "http://127.0.0.1:8080/v1".into());
        let model =
            std::env::var("AA_LOCAL_LLM_MODEL").unwrap_or_else(|_| "Qwen3.6-35B-A3B".into());
        let open = universe::open(&root, false).unwrap();
        let book_id = open.universe.books[0].id.clone();
        let scene = universe::list_docs(&open, &book_id)
            .unwrap()
            .into_iter()
            .find(|doc| doc.name == "Scene")
            .expect("sample scene");
        let scene_rel = scene.rel.clone();
        eprintln!("check {} {}", open.universe.id, scene_rel);
        let open = std::sync::Arc::new(std::sync::Mutex::new(open));
        let runtime = ProviderRuntime {
            provider: "custom".into(),
            model_id: model.clone(),
            api_key: Some("local".into()),
            base_url: Some(base),
            api_family: Some("openai-completions".into()),
            env: Default::default(),
        };
        let check = run_live(
            &open,
            &runtime,
            JobSpec::Check {
                model: aa_ipc::ModelRef {
                    provider: "custom".into(),
                    id: model,
                },
                explicit_compendium_ids: vec![],
                input: aa_ipc::CheckInput {
                    type_: aa_ipc::CheckKind::Check,
                    scene_path: Some(scene_rel),
                    filter: None,
                },
            },
            std::time::Duration::from_secs(8 * 60),
        )
        .await;
        eprintln!("check result: {check:?}");
        let patches = {
            let guard = open.lock().expect("universe lock");
            universe::list_patches(&guard).unwrap()
        };
        for patch in &patches {
            eprintln!(
                "patch {} {:?} {}",
                patch.id,
                patch.kind,
                patch.summary.as_deref().unwrap_or("")
            );
        }
        let open = std::sync::Arc::try_unwrap(open)
            .expect("job dropped its universe handle")
            .into_inner()
            .expect("universe lock");
        universe::close(&open).unwrap();
        assert!(check.is_ok(), "check failed: {check:?}");
    }

    /// About 32K tokens of unique prose. Skipped unless `AA_LOCAL_LLM_SLOW=1`.
    /// Prefill on the local server is a few minutes of silence before the body.
    #[tokio::test]
    async fn local_qwen_long_prefill() {
        if std::env::var("AA_LOCAL_LLM_SLOW").ok().as_deref() != Some("1") {
            return;
        }
        let base =
            std::env::var("AA_LOCAL_LLM_URL").unwrap_or_else(|_| "http://127.0.0.1:8080/v1".into());
        let model =
            std::env::var("AA_LOCAL_LLM_MODEL").unwrap_or_else(|_| "Qwen3.6-35B-A3B".into());
        let mut prompt = String::from("After the passage, reply with the single word done.\n");
        let mut night = 0u32;
        while prompt.len() < 140_000 {
            prompt.push_str(&format!(
                "On night {night} the rain on Baker Street was cold and the lamp at the corner was out. "
            ));
            night += 1;
        }
        eprintln!("long prefill chars {}", prompt.len());
        let client = crate::patient_http_client().unwrap();
        let started = std::time::Instant::now();
        let response = client
            .post(format!("{base}/chat/completions"))
            .bearer_auth("local")
            .json(&serde_json::json!({
                "model": model,
                "messages": [{"role": "user", "content": prompt}],
                "max_tokens": 8,
                "temperature": 0,
                "stream": false,
                "chat_template_kwargs": {"enable_thinking": false}
            }))
            .send()
            .await
            .expect("long prefill request");
        eprintln!(
            "long prefill headers {:?} status {}",
            started.elapsed(),
            response.status()
        );
        let status = response.status();
        let body = response.text().await.expect("long prefill body");
        eprintln!(
            "long prefill done {:?} bytes {}",
            started.elapsed(),
            body.len()
        );
        assert!(status.is_success(), "{status} {body}");
        assert!(
            started.elapsed() >= std::time::Duration::from_secs(60),
            "expected a 32k-token prefill to stay quiet for at least a minute, got {:?}",
            started.elapsed()
        );
    }

    #[cfg(all(unix, not(target_os = "android")))]
    mod outside {
        use super::*;
        use crate::{pin_hash, ToolPin};
        use std::io::{Read, Write};
        use std::path::{Path, PathBuf};
        use std::sync::atomic::{AtomicUsize, Ordering};
        use std::sync::{mpsc, Arc, Mutex};
        use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

        const ECHO_DESC: &str = "Echo the text argument.";
        const SENTINEL: &str = "ECHO_SENTINEL_148";

        fn python() -> String {
            let output = std::process::Command::new("python3")
                .arg("-c")
                .arg("import sys; print(sys.executable)")
                .output()
                .expect("python3");
            assert!(output.status.success(), "python3 is required");
            String::from_utf8(output.stdout).unwrap().trim().to_string()
        }

        fn echo_schema() -> serde_json::Value {
            json!({
                "type": "object",
                "properties": {"text": {"type": "string"}},
                "additionalProperties": false
            })
        }

        struct Layout {
            parent: PathBuf,
            app_data: PathBuf,
            replica_parent: PathBuf,
            tools_path: PathBuf,
        }

        impl Layout {
            fn new(names: &[&str]) -> Self {
                let n = SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .unwrap()
                    .as_nanos();
                let parent =
                    std::env::temp_dir().join(format!("aa-job-out-{n}-{}", std::process::id()));
                let app_data = parent.join("app-data");
                let replica_parent = parent.join("replica-parent");
                std::fs::create_dir_all(&app_data).unwrap();
                std::fs::create_dir_all(&replica_parent).unwrap();
                let schema = echo_schema();
                let tools: Vec<_> = names
                    .iter()
                    .map(|name| {
                        json!({
                            "name": name,
                            "description": ECHO_DESC,
                            "inputSchema": schema,
                        })
                    })
                    .collect();
                let tools_path = parent.join("tools.json");
                std::fs::write(&tools_path, serde_json::to_string(&tools).unwrap()).unwrap();
                Self {
                    parent,
                    app_data,
                    replica_parent,
                    tools_path,
                }
            }

            fn server(&self, id: &str, label: &str, names: &[&str]) -> OutsideServer {
                let script = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                    .join("../../fixtures/mcp/stdio_fixture.py");
                let mut server = OutsideServer::new(id, label, python(), self.app_data.clone());
                server.args = vec![
                    script.display().to_string(),
                    self.tools_path.display().to_string(),
                ];
                server.timeout = Duration::from_secs(20);
                server.pins = names
                    .iter()
                    .map(|name| ToolPin {
                        name: (*name).to_string(),
                        sha256: pin_hash(ECHO_DESC, &echo_schema()),
                    })
                    .collect();
                server
            }
        }

        impl Drop for Layout {
            fn drop(&mut self) {
                let _ = std::fs::remove_dir_all(&self.parent);
            }
        }

        fn read_exchange(sock: &mut std::net::TcpStream) -> (String, String) {
            sock.set_read_timeout(Some(Duration::from_secs(20)))
                .unwrap();
            let mut buf = Vec::new();
            let mut tmp = [0u8; 8192];
            let mut header_end = 0usize;
            loop {
                let n = sock.read(&mut tmp).unwrap_or(0);
                if n == 0 {
                    break;
                }
                buf.extend_from_slice(&tmp[..n]);
                if let Some(i) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                    header_end = i + 4;
                    break;
                }
            }
            let head = String::from_utf8_lossy(&buf[..header_end.min(buf.len())]).to_string();
            let len = head
                .lines()
                .find_map(|line| {
                    let (name, value) = line.split_once(':')?;
                    if name.eq_ignore_ascii_case("content-length") {
                        value.trim().parse::<usize>().ok()
                    } else {
                        None
                    }
                })
                .unwrap_or(0);
            while header_end > 0 && buf.len() < header_end + len {
                let n = sock.read(&mut tmp).unwrap_or(0);
                if n == 0 {
                    break;
                }
                buf.extend_from_slice(&tmp[..n]);
            }
            let body = if header_end > 0 && buf.len() > header_end {
                let end = (header_end + len).min(buf.len());
                String::from_utf8_lossy(&buf[header_end..end]).to_string()
            } else {
                String::new()
            };
            (head.lines().next().unwrap_or("").to_string(), body)
        }

        fn serve_turns(bodies: Vec<String>) -> (String, mpsc::Receiver<(String, String)>) {
            let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
            let port = listener.local_addr().unwrap().port();
            let (tx, rx) = mpsc::channel();
            std::thread::spawn(move || {
                for body in bodies {
                    let Ok((mut sock, _)) = listener.accept() else {
                        break;
                    };
                    let (line, req) = read_exchange(&mut sock);
                    let _ = tx.send((line, req));
                    let head = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                        body.len()
                    );
                    let _ = sock.write_all(head.as_bytes());
                    let _ = sock.write_all(body.as_bytes());
                }
            });
            (format!("http://127.0.0.1:{port}/v1"), rx)
        }

        fn tool_sse(name: &str, arguments: &str) -> String {
            let first = json!({
                "id": "chatcmpl-1",
                "object": "chat.completion.chunk",
                "choices": [{
                    "index": 0,
                    "delta": {
                        "role": "assistant",
                        "content": null,
                        "tool_calls": [{
                            "index": 0,
                            "id": "call_1",
                            "type": "function",
                            "function": { "name": name, "arguments": arguments }
                        }]
                    },
                    "finish_reason": null
                }]
            });
            let second = json!({
                "id": "chatcmpl-1",
                "object": "chat.completion.chunk",
                "choices": [{ "index": 0, "delta": {}, "finish_reason": "tool_calls" }]
            });
            format!("data: {first}\n\ndata: {second}\n\ndata: [DONE]\n\n")
        }

        fn text_sse(text: &str) -> String {
            let first = json!({
                "id": "chatcmpl-2",
                "object": "chat.completion.chunk",
                "choices": [{
                    "index": 0,
                    "delta": { "content": text },
                    "finish_reason": null
                }]
            });
            let second = json!({
                "id": "chatcmpl-2",
                "object": "chat.completion.chunk",
                "choices": [{ "index": 0, "delta": {}, "finish_reason": "stop" }]
            });
            format!("data: {first}\n\ndata: {second}\n\ndata: [DONE]\n\n")
        }

        fn workshop(message: &str) -> JobSpec {
            JobSpec::Workshop {
                model: aa_ipc::ModelRef {
                    provider: "custom".into(),
                    id: "local-model".into(),
                },
                explicit_compendium_ids: vec![],
                external_tools: vec!["fixture/echo".into()],
                input: aa_ipc::WorkshopInput {
                    type_: aa_ipc::WorkshopKind::Workshop,
                    user_message: message.into(),
                },
            }
        }

        fn host(
            jail: universe::PathJail,
            events: Arc<Mutex<Vec<serde_json::Value>>>,
            enqueued: Arc<AtomicUsize>,
            session: Option<Arc<universe::SessionLog>>,
        ) -> JobHost {
            JobHost {
                jail,
                explicit_ids: Arc::new(vec![]),
                job: JobName::Workshop,
                session_id: "job_echo".into(),
                enqueue: Arc::new(move |_| {
                    enqueued.fetch_add(1, Ordering::SeqCst);
                    Ok("patch_1".into())
                }),
                on_event: Arc::new(move |event| {
                    if let Some(session) = &session {
                        session.append_json(&event);
                    }
                    events.lock().unwrap().push(event);
                }),
                reads: Default::default(),
            }
        }

        fn files_under(root: &Path) -> Vec<String> {
            let mut out = Vec::new();
            let mut stack = vec![root.to_path_buf()];
            while let Some(dir) = stack.pop() {
                let Ok(read) = std::fs::read_dir(&dir) else {
                    continue;
                };
                for entry in read.flatten() {
                    let path = entry.path();
                    if path.is_dir() {
                        stack.push(path);
                    } else if let Ok(rel) = path.strip_prefix(root) {
                        out.push(rel.to_string_lossy().replace('\\', "/"));
                    }
                }
            }
            out.sort();
            out
        }

        fn find_named(root: &Path, name: &str) -> Option<PathBuf> {
            let mut stack = vec![root.to_path_buf()];
            while let Some(dir) = stack.pop() {
                let Ok(read) = std::fs::read_dir(&dir) else {
                    continue;
                };
                for entry in read.flatten() {
                    let path = entry.path();
                    if path.file_name().and_then(|n| n.to_str()) == Some(name) {
                        return Some(path);
                    }
                    if path.is_dir() {
                        stack.push(path);
                    }
                }
            }
            None
        }

        fn wait_for_call(root: &Path, needle: &str) -> PathBuf {
            let deadline = Instant::now() + Duration::from_secs(20);
            loop {
                if let Some(path) = find_named(root, "calls.log") {
                    if std::fs::read_to_string(&path)
                        .unwrap_or_default()
                        .contains(needle)
                    {
                        return path;
                    }
                }
                assert!(
                    Instant::now() < deadline,
                    "outside tool {needle} did not start"
                );
                std::thread::sleep(Duration::from_millis(30));
            }
        }

        #[test]
        fn workshop_calls_echo_and_skips_a_dead_server() {
            let layout = Layout::new(&["echo"]);
            let open = universe::create(&layout.replica_parent, "Echo").unwrap();
            let root = open.root().to_path_buf();
            let before = files_under(&root);
            let jail = open.jail.clone();
            let session = Arc::new(
                universe::SessionLog::create(&layout.parent.join("sessions"), "job_echo").unwrap(),
            );
            let events = Arc::new(Mutex::new(Vec::new()));
            let enqueued = Arc::new(AtomicUsize::new(0));
            let (base, rx) = serve_turns(vec![
                tool_sse("mcp__fixture__echo", &json!({"text": SENTINEL}).to_string()),
                text_sse("done"),
            ]);
            let mut broken =
                OutsideServer::new("broken", "Broken", "/bin/false", layout.app_data.clone());
            broken.timeout = Duration::from_secs(5);
            let echo = layout.server("fixture", "Ephemeris", &["echo"]);
            let result = run_job_blocking(
                &workshop("Compute the echo."),
                host(
                    jail,
                    Arc::clone(&events),
                    Arc::clone(&enqueued),
                    Some(Arc::clone(&session)),
                ),
                runtime_custom(&base, Some("openai-completions")),
                None,
                CancellationToken::new(),
                vec![broken, echo],
            );
            assert!(result.is_ok(), "{result:?}");
            let (line, _) = rx.recv_timeout(Duration::from_secs(5)).unwrap();
            assert!(line.contains("POST /v1/chat/completions"), "{line}");
            let (_line, body) = rx.recv_timeout(Duration::from_secs(5)).unwrap();
            assert!(
                body.contains(SENTINEL),
                "the model did not receive the tool text"
            );
            let seen = serde_json::to_string(&*events.lock().unwrap()).unwrap();
            assert!(seen.contains("mcp__fixture__echo"), "{seen}");
            assert!(seen.contains("\"serverLabel\":\"Ephemeris\""), "{seen}");
            assert!(seen.contains("argumentBytes"), "{seen}");
            assert!(seen.contains("outputBytes"), "{seen}");
            assert!(seen.contains("\"isError\":false"), "{seen}");
            assert!(seen.contains("skipped Broken"), "{seen}");
            assert!(!seen.contains(SENTINEL), "{seen}");
            let logged = std::fs::read_to_string(session.path()).unwrap();
            assert!(logged.contains("mcp__fixture__echo"), "{logged}");
            assert!(logged.contains("Ephemeris"), "{logged}");
            assert!(!logged.contains(SENTINEL), "{logged}");
            assert_eq!(enqueued.load(Ordering::SeqCst), 0);
            assert_eq!(files_under(&root), before);
            let pending = std::fs::read_dir(root.join("patches/pending")).unwrap();
            let names: Vec<_> = pending
                .flatten()
                .map(|entry| entry.file_name().to_string_lossy().into_owned())
                .filter(|name| name != ".gitkeep")
                .collect();
            assert!(names.is_empty(), "{names:?}");
            universe::close(&open).unwrap();
        }

        #[test]
        fn extract_does_not_start_an_outside_server() {
            let layout = Layout::new(&[]);
            let marker = layout.parent.join("spawned.txt");
            let open = universe::create(&layout.replica_parent, "Extract").unwrap();
            let jail = open.jail.clone();
            let events = Arc::new(Mutex::new(Vec::new()));
            let (base, rx) = serve_turns(vec![text_sse("ok")]);
            let mut server =
                OutsideServer::new("fixture", "Ephemeris", python(), layout.app_data.clone());
            server.args = vec!["-c".into(), format!("open({:?}, 'w').write('x')", marker)];
            let spec = JobSpec::Extract {
                model: aa_ipc::ModelRef {
                    provider: "custom".into(),
                    id: "local-model".into(),
                },
                explicit_compendium_ids: vec![],
                input: aa_ipc::ExtractInput {
                    type_: aa_ipc::ExtractKind::Extract,
                    scene_path: None,
                    transcript_path: None,
                },
            };
            let started = Instant::now();
            let result = run_job_blocking(
                &spec,
                JobHost {
                    jail,
                    explicit_ids: Arc::new(vec![]),
                    job: JobName::Extract,
                    session_id: "job_extract".into(),
                    enqueue: Arc::new(|_| Ok("x".into())),
                    on_event: Arc::new({
                        let events = Arc::clone(&events);
                        move |event| events.lock().unwrap().push(event)
                    }),
                    reads: Default::default(),
                },
                runtime_custom(&base, Some("openai-completions")),
                None,
                CancellationToken::new(),
                vec![server],
            );
            assert!(result.is_ok(), "{result:?}");
            assert!(
                started.elapsed() < Duration::from_secs(5),
                "extract waited on a child"
            );
            assert!(!marker.exists(), "extract started the outside server");
            let seen = serde_json::to_string(&*events.lock().unwrap()).unwrap();
            assert!(!seen.contains("\"code\":\"external\""), "{seen}");
            let (line, _) = rx.recv_timeout(Duration::from_secs(5)).unwrap();
            assert!(line.contains("POST /v1/chat/completions"), "{line}");
            universe::close(&open).unwrap();
        }

        #[test]
        fn a_silent_server_is_skipped_inside_the_connect_budget() {
            let layout = Layout::new(&[]);
            let open = universe::create(&layout.replica_parent, "Quiet").unwrap();
            let jail = open.jail.clone();
            let events = Arc::new(Mutex::new(Vec::new()));
            let (base, _rx) = serve_turns(vec![text_sse("ok")]);
            let mut silent =
                OutsideServer::new("silent", "Quiet", python(), layout.app_data.clone());
            silent.args = vec!["-c".into(), "import time; time.sleep(30)".into()];
            let started = Instant::now();
            let result = run_job_blocking(
                &workshop("Continue."),
                host(
                    jail,
                    Arc::clone(&events),
                    Arc::new(AtomicUsize::new(0)),
                    None,
                ),
                runtime_custom(&base, Some("openai-completions")),
                None,
                CancellationToken::new(),
                vec![silent],
            );
            let elapsed = started.elapsed();
            assert!(result.is_ok(), "{result:?}");
            assert!(
                elapsed < Duration::from_secs(15),
                "connect waited {elapsed:?}"
            );
            assert!(
                elapsed > Duration::from_secs(8),
                "connect returned in {elapsed:?}"
            );
            let seen = serde_json::to_string(&*events.lock().unwrap()).unwrap();
            assert!(seen.contains("skipped Quiet"), "{seen}");
            assert!(seen.contains("took too long"), "{seen}");
            universe::close(&open).unwrap();
        }

        #[test]
        fn abort_kills_the_outside_child_before_returning() {
            let layout = Layout::new(&["slow"]);
            let open = universe::create(&layout.replica_parent, "Abort").unwrap();
            let jail = open.jail.clone();
            let (base, _rx) =
                serve_turns(vec![tool_sse("mcp__fixture__slow", "{}"), text_sse("done")]);
            let cancel = CancellationToken::new();
            let cancel_job = cancel.clone();
            let app_data = layout.app_data.clone();
            let slow = layout.server("fixture", "Ephemeris", &["slow"]);
            let (tx, rx) = mpsc::channel();
            std::thread::spawn(move || {
                let result = run_job_blocking(
                    &workshop("Wait."),
                    host(
                        jail,
                        Arc::new(Mutex::new(Vec::new())),
                        Arc::new(AtomicUsize::new(0)),
                        None,
                    ),
                    runtime_custom(&base, Some("openai-completions")),
                    None,
                    cancel_job,
                    vec![slow],
                );
                let _ = tx.send(result);
            });
            let log = wait_for_call(&app_data, "slow");
            let pid: u32 = std::fs::read_to_string(log.parent().unwrap().join("pid.txt"))
                .unwrap()
                .trim()
                .parse()
                .unwrap();
            let marked = Instant::now();
            cancel.cancel();
            let result = rx
                .recv_timeout(Duration::from_secs(8))
                .expect("abort did not return");
            assert!(
                marked.elapsed() < Duration::from_secs(8),
                "abort took {:?}",
                marked.elapsed()
            );
            assert!(matches!(result, Err(Error::Cancelled)), "{result:?}");
            let alive = std::process::Command::new("/bin/kill")
                .args(["-0", &pid.to_string()])
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .status()
                .unwrap()
                .success();
            assert!(!alive, "child {pid} is still running");
            universe::close(&open).unwrap();
        }
    }
}
