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

//! In-process Rig harness. Jailed tools; packaged skills only.
//!
//! The agent never writes live `.nwd` / Compendium files. `propose_*` calls
//! `universe::enqueue_patch` through [`JobHost`].

mod as_of;
mod calculator;
mod error;
mod glob;
mod host;
mod jail_tools;
mod job;
mod model_limits;
mod pin;
mod probe;
mod propose;
pub mod propose_plan;
mod provider;
#[cfg(test)]
mod replica_fixture;
mod rewrite;
mod skills;
mod story;
mod tools;

#[cfg(not(target_os = "android"))]
mod external;

pub use as_of::{execute as execute_compendium_as_of, AsOfArgs};
pub use calculator::{eval_decimal, execute as execute_calculator, CalculatorArgs};
pub use error::{Error, Result};
pub use host::{EnqueueFn, EventFn, JobHost, Queued, QueuedState, ReadLog};
pub use jail_tools::{
    execute_find, execute_find_filtered, execute_grep, execute_grep_filtered, execute_ls,
    execute_read, grep_hits, FindArgs, GrepArgs, GrepHit, LsArgs, ReadArgs, GREP_LIMIT,
};
pub use job::{
    emit_job_end, job_name, run_job, run_job_blocking, scoped_tool_names, user_message, work_line,
};
pub use model_limits::{
    asks_for_window, cached_window, context_length_from_gemini, context_length_from_list,
    context_length_from_ollama, fetch_context_window, store_window_query, CachedWindow, ListKind,
    WindowQuery,
};
pub use pin::{canonical_json, pin_hash};
pub use probe::{probe_tools, probe_tools_blocking, ProbeOutcome, PROBE_TOOL};
pub use propose::{
    assert_compendium_paths, assert_manuscript_paths, execute_compendium, execute_findings,
    execute_manuscript, FileInput, FindingInput, FindingsArgs, ProposeArgs,
};
pub use provider::{
    agent_builder, patient_http_client, redact, route, subscription_token_refusal, Format,
    ProviderRuntime, Route, MODEL_SILENCE, NAMED_PROVIDERS, REQUEST_FORMATS,
};
pub use rewrite::{
    clean_output as rewrite_clean_output, length_warning as rewrite_length_warning, run_rewrite,
    run_rewrite_blocking, words as rewrite_words, RewriteInput, MAX_WORDS as REWRITE_MAX_WORDS,
};
pub use skills::prompt_for;
pub use story::{
    answer_reserve, context_window, estimate_tokens, pack as story_pack, planning_preamble,
    reserve_for, resolve_context_window, run_story_turn, run_story_turn_blocking,
    snowflake_preamble, story_preamble, story_tool_names, summarize_rules,
    user_prompt as story_user_prompt, workshop_session_tool_names, AnchorArgs, PackAttachment,
    PackInput, PackSource, Packed, PlanningRead, StoryTools, SummarizeKind, TurnOutcome,
    DEFAULT_WINDOW, FILL_ORDER, PLANNING_READ_TOOLS,
};
pub use tokio_util::sync::CancellationToken;
pub use tools::{deny_names, effective_tools, tool_names};

#[cfg(not(target_os = "android"))]
pub use external::{connect, CallGate, OutsideServer, OutsideSession, ToolPin};

#[cfg(target_os = "android")]
#[derive(Debug)]
pub struct OutsideServer {
    _private: (),
}

#[cfg(test)]
mod cfg_tests {
    #[test]
    fn android_compiles_outside_tools_out() {
        let src = include_str!("lib.rs");
        assert!(
            src.contains("#[cfg(not(target_os = \"android\"))]\nmod external;"),
            "outside MCP tools must not compile on Android"
        );
    }
}
