//! Selection rewrite (design § Selection rewrite).
//!
//! One model call with no tools. The selection and its neighbours come from
//! the writer's open editor buffer; nothing is read from or written to the
//! replica. The result goes back to the editor, where the writer previews it
//! and chooses Apply, Try again, or Discard.

use aa_ipc::{JobName, RewritePreset};
use futures::StreamExt;
use rig_agent::agent::MultiTurnStreamItem;
use rig_agent::streaming::{Item, StreamEvent};
use tokio_util::sync::CancellationToken;

use crate::error::{Error, Result};
use crate::provider::{agent_builder, redact, ProviderRuntime};

/// The longest selection a rewrite takes, in words.
pub const MAX_WORDS: u64 = 2_000;
/// Neighbouring text sent for consistency, per side, in characters.
pub const CONTEXT_CHARS: usize = 2_000;
/// The longest free instruction, in characters.
pub const MAX_INSTRUCTION_CHARS: usize = 1_000;

/// What one rewrite asks for.
#[derive(Debug, Clone)]
pub struct RewriteInput {
    pub selection: String,
    pub before: String,
    pub after: String,
    pub preset: RewritePreset,
    pub instruction: Option<String>,
}

/// Words as the attribution report counts them: runs of non-space characters.
pub fn words(text: &str) -> u64 {
    text.split_whitespace().count() as u64
}

/// The instruction line for a preset. `free` needs the writer's text.
pub fn instruction_for(
    preset: RewritePreset,
    extra: Option<&str>,
) -> std::result::Result<String, String> {
    let extra = extra.map(str::trim).filter(|s| !s.is_empty());
    if let Some(e) = extra {
        if e.chars().count() > MAX_INSTRUCTION_CHARS {
            return Err(format!(
                "Keep the instruction under {MAX_INSTRUCTION_CHARS} characters."
            ));
        }
    }
    let base = match preset {
        RewritePreset::FirstPerson => {
            "Change the point of view to first person. Keep the same viewpoint character and tense."
        }
        RewritePreset::ThirdPerson => {
            "Change the point of view to third person. Keep the same viewpoint character and tense."
        }
        RewritePreset::PresentTense => "Change the narration to present tense. Keep dialogue as spoken.",
        RewritePreset::PastTense => "Change the narration to past tense. Keep dialogue as spoken.",
        RewritePreset::DialogTags => {
            "Correct the dialogue tags and their punctuation. Prefer simple tags such as said and asked. Do not change what anyone says."
        }
        RewritePreset::Punctuation => {
            "Fix punctuation, including quotation marks, commas, dashes, and ellipses. Do not change the wording."
        }
        RewritePreset::Free => {
            return extra
                .map(|e| e.to_string())
                .ok_or_else(|| "Type an instruction for the rewrite.".to_string());
        }
    };
    Ok(match extra {
        Some(e) => format!("{base} Also: {e}"),
        None => base.to_string(),
    })
}

fn tail(text: &str, max: usize) -> &str {
    let count = text.chars().count();
    if count <= max {
        return text;
    }
    let skip = text
        .char_indices()
        .nth(count - max)
        .map(|(i, _)| i)
        .unwrap_or(0);
    &text[skip..]
}

fn head(text: &str, max: usize) -> &str {
    match text.char_indices().nth(max) {
        Some((i, _)) => &text[..i],
        None => text,
    }
}

/// Check the selection and build the user prompt. Errors are writer-facing.
pub fn rewrite_prompt(input: &RewriteInput) -> std::result::Result<String, String> {
    if input.selection.trim().is_empty() {
        return Err("Select some text to rewrite.".into());
    }
    let n = words(&input.selection);
    if n > MAX_WORDS {
        return Err(format!(
            "Rewrite takes at most {MAX_WORDS} words at a time. This selection has {n}."
        ));
    }
    let instruction = instruction_for(input.preset, input.instruction.as_deref())?;
    Ok(format!(
        "<before>\n{}\n</before>\n<selection>\n{}\n</selection>\n<after>\n{}\n</after>\n\nInstruction: {instruction}",
        tail(&input.before, CONTEXT_CHARS),
        input.selection,
        head(&input.after, CONTEXT_CHARS),
    ))
}

/// Strip a wrapper the model may add despite the skill: a Markdown fence or
/// the `<selection>` tags. Inner text is kept exactly.
pub fn clean_output(text: &str) -> String {
    let mut t = text.trim();
    if let Some(rest) = t.strip_prefix("```") {
        let rest = rest.split_once('\n').map(|(_, r)| r).unwrap_or("");
        t = rest.trim_end().strip_suffix("```").unwrap_or(rest).trim();
    }
    if let Some(rest) = t.strip_prefix("<selection>") {
        t = rest
            .trim_end()
            .strip_suffix("</selection>")
            .unwrap_or(rest)
            .trim();
    }
    t.to_string()
}

/// Put back the selection's leading and trailing whitespace when the model
/// dropped it. An unchanged rewrite then leaves the document byte-identical.
pub fn keep_selection_edges(selection: &str, result: &str) -> String {
    let lead: String = selection
        .chars()
        .take_while(|c| c.is_whitespace())
        .collect();
    let trail: String = selection
        .chars()
        .rev()
        .take_while(|c| c.is_whitespace())
        .collect::<String>()
        .chars()
        .rev()
        .collect();
    let mut out = result.to_string();
    if !lead.is_empty() && !out.starts_with(&lead) {
        out = format!("{lead}{out}");
    }
    if !trail.is_empty() && !out.ends_with(&trail) {
        out.push_str(&trail);
    }
    out
}

/// A warning when the result is more than twice or under a third of the
/// selection's words. The writer decides; nothing is refused.
pub fn length_warning(selection_words: u64, result_words: u64) -> Option<String> {
    if selection_words == 0 {
        return None;
    }
    if result_words > selection_words * 2 {
        Some(format!(
            "The rewrite has {result_words} words for {selection_words} selected, more than twice as many."
        ))
    } else if result_words * 3 < selection_words {
        Some(format!(
            "The rewrite has {result_words} words for {selection_words} selected, under a third as many."
        ))
    } else {
        None
    }
}

/// `max_tokens` for the answer: room for about twice the selection.
pub fn answer_tokens(selection: &str) -> u64 {
    (crate::story::estimate_tokens(selection) * 2 + 256).clamp(512, 8_192)
}

/// Stream one rewrite from an agent builder. No tools are registered.
pub async fn stream_rewrite(
    builder: rig_agent::agent::AgentBuilder,
    input: &RewriteInput,
    cancel: &CancellationToken,
) -> Result<String> {
    let prompt = rewrite_prompt(input).map_err(Error::Job)?;
    // An abort before the request means no request.
    if cancel.is_cancelled() {
        return Err(Error::Cancelled);
    }
    let agent = builder
        .preamble(crate::skills::prompt_for(JobName::Rewrite))
        .max_tokens(answer_tokens(&input.selection))
        .build();
    let mut stream = agent.prompt(prompt).max_turns(1).stream();
    let mut text = String::new();
    loop {
        // `biased`: when the abort and the next chunk are both ready, the
        // abort wins, so an aborted rewrite never returns text.
        tokio::select! {
            biased;
            _ = cancel.cancelled() => return Err(Error::Cancelled),
            next = stream.next() => match next {
                None => break,
                Some(Err(e)) => return Err(Error::Job(e.to_string())),
                Some(Ok(MultiTurnStreamItem::StreamAssistantItem(Item::Event(StreamEvent::Text { text: delta, .. })))) => {
                    text.push_str(&delta);
                }
                Some(Ok(_)) => {}
            }
        }
    }
    let out = keep_selection_edges(&input.selection, &clean_output(&text));
    if out.trim().is_empty() {
        return Err(Error::Job("The model returned no text.".into()));
    }
    Ok(out)
}

/// Run one rewrite on the writer's model.
pub async fn run_rewrite(
    runtime: &ProviderRuntime,
    input: &RewriteInput,
    cancel: &CancellationToken,
) -> Result<String> {
    let builder = agent_builder(runtime)
        .await
        .map_err(|e| Error::Provider(redact(runtime, &e.to_string())))?;
    stream_rewrite(builder, input, cancel)
        .await
        .map_err(|e| match e {
            Error::Job(m) => Error::Job(redact(runtime, &m)),
            other => other,
        })
}

/// Blocking wrapper for the desktop worker thread.
pub fn run_rewrite_blocking(
    runtime: &ProviderRuntime,
    input: &RewriteInput,
    cancel: &CancellationToken,
) -> Result<String> {
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|e| Error::Job(e.to_string()))?;
    rt.block_on(run_rewrite(runtime, input, cancel))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn input(selection: &str, preset: RewritePreset, instruction: Option<&str>) -> RewriteInput {
        RewriteInput {
            selection: selection.into(),
            before: "She had waited all night.".into(),
            after: "The door opened.".into(),
            preset,
            instruction: instruction.map(str::to_string),
        }
    }

    #[test]
    fn the_prompt_fences_the_writers_text_and_names_the_instruction() {
        let p = rewrite_prompt(&input(
            "I walk to the harbor.",
            RewritePreset::PastTense,
            None,
        ))
        .unwrap();
        assert!(p.contains("<selection>\nI walk to the harbor.\n</selection>"));
        assert!(p.contains("<before>\nShe had waited all night.\n</before>"));
        assert!(p.ends_with(
            "Instruction: Change the narration to past tense. Keep dialogue as spoken."
        ));
    }

    #[test]
    fn free_needs_an_instruction_and_presets_take_extra_words() {
        assert!(instruction_for(RewritePreset::Free, None).is_err());
        assert!(instruction_for(RewritePreset::Free, Some("  ")).is_err());
        assert_eq!(
            instruction_for(RewritePreset::Free, Some("Make it terser.")).unwrap(),
            "Make it terser."
        );
        assert!(
            instruction_for(RewritePreset::Punctuation, Some("Use em dashes."))
                .unwrap()
                .ends_with("Also: Use em dashes.")
        );
        let long = "x".repeat(MAX_INSTRUCTION_CHARS + 1);
        assert!(instruction_for(RewritePreset::Free, Some(&long)).is_err());
    }

    #[test]
    fn a_selection_over_the_limit_is_refused_with_the_limit() {
        let big = "word ".repeat(MAX_WORDS as usize + 1);
        let e = rewrite_prompt(&input(&big, RewritePreset::Punctuation, None)).unwrap_err();
        assert!(e.contains("2000") || e.contains("2,000"), "{e}");
        assert!(rewrite_prompt(&input("   ", RewritePreset::Punctuation, None)).is_err());
    }

    #[test]
    fn neighbours_are_trimmed_to_the_nearest_text() {
        let mut i = input("Middle.", RewritePreset::Punctuation, None);
        i.before = format!("{}END", "a".repeat(CONTEXT_CHARS * 2));
        i.after = format!("START{}", "b".repeat(CONTEXT_CHARS * 2));
        let p = rewrite_prompt(&i).unwrap();
        assert!(p.contains("END\n</before>"));
        assert!(p.contains("<after>\nSTART"));
        assert!(p.len() < CONTEXT_CHARS * 3);
    }

    #[test]
    fn length_warnings_flag_but_do_not_refuse() {
        assert!(length_warning(10, 21).unwrap().contains("more than twice"));
        assert!(length_warning(30, 9).unwrap().contains("under a third"));
        assert!(length_warning(10, 20).is_none());
        assert!(length_warning(30, 10).is_none());
        assert!(length_warning(0, 5).is_none());
    }

    #[test]
    fn wrappers_are_stripped_and_inner_text_kept() {
        assert_eq!(clean_output("```\nShe walked.\n```"), "She walked.");
        assert_eq!(clean_output("```text\nShe walked.\n```"), "She walked.");
        assert_eq!(
            clean_output("<selection>\nShe walked.\n</selection>"),
            "She walked."
        );
        assert_eq!(
            clean_output("  _She_ walked.\n\nThen ran.  "),
            "_She_ walked.\n\nThen ran."
        );
    }

    #[test]
    fn an_unchanged_rewrite_keeps_the_selection_whitespace() {
        let selection = "Mara cut the rope.\n";
        assert_eq!(
            keep_selection_edges(selection, &clean_output("Mara cut the rope.")),
            selection
        );
        assert_eq!(
            keep_selection_edges(selection, &clean_output(selection)),
            selection
        );
    }

    #[test]
    fn the_rewrite_skill_has_no_tools() {
        assert!(crate::tools::tool_names(JobName::Rewrite).is_empty());
        let skill = crate::skills::prompt_for(JobName::Rewrite);
        assert!(skill.contains("Rewrite only the text inside `<selection>`"));
        assert!(skill.contains("Never answer as a character"));
    }

    #[tokio::test]
    async fn a_scripted_model_returns_the_cleaned_text_and_sees_no_tools() {
        use rig_agent::test_utils::{mock_final, MockCompletionModel, MockStreamEvent};
        let model = MockCompletionModel::from_stream_turns([vec![
            MockStreamEvent::text("```\nI walked to the harbor.\n```"),
            MockStreamEvent::FinalResponse(mock_final(Default::default())),
        ]]);
        let cancel = CancellationToken::new();
        let out = stream_rewrite(
            rig_agent::agent::AgentBuilder::new(model.clone()),
            &input("I walk to the harbor.", RewritePreset::PastTense, None),
            &cancel,
        )
        .await
        .unwrap();
        assert_eq!(out, "I walked to the harbor.");
        let requests = model.requests();
        assert_eq!(requests.len(), 1);
        assert!(requests[0].tools.is_empty(), "a rewrite registers no tools");
    }

    #[tokio::test]
    async fn an_unchanged_rewrite_of_a_paragraph_keeps_its_line_break() {
        use rig_agent::test_utils::{mock_final, MockCompletionModel, MockStreamEvent};
        let selection = "Mara cut the rope.\n";
        let model = MockCompletionModel::from_stream_turns([vec![
            MockStreamEvent::text("Mara cut the rope."),
            MockStreamEvent::FinalResponse(mock_final(Default::default())),
        ]]);
        let out = stream_rewrite(
            rig_agent::agent::AgentBuilder::new(model),
            &input(selection, RewritePreset::Punctuation, None),
            &CancellationToken::new(),
        )
        .await
        .unwrap();
        assert_eq!(out, selection);
    }

    #[tokio::test]
    async fn abort_stops_the_rewrite() {
        use rig_agent::test_utils::{mock_final, MockCompletionModel, MockStreamEvent};
        let model = MockCompletionModel::from_stream_turns([vec![
            MockStreamEvent::text("x"),
            MockStreamEvent::FinalResponse(mock_final(Default::default())),
        ]]);
        let cancel = CancellationToken::new();
        cancel.cancel();
        let out = stream_rewrite(
            rig_agent::agent::AgentBuilder::new(model),
            &input("I walk.", RewritePreset::PastTense, None),
            &cancel,
        )
        .await;
        assert!(matches!(out, Err(Error::Cancelled)), "{out:?}");
    }
}
