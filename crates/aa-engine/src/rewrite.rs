//! Selection rewrite (design § Selection rewrite).
//!
//! One model call with the default saved provider and no tools. The text
//! comes from the open editor buffer; nothing is read from or written to the
//! replica, and neither `run_mu` nor `write_mu` is taken. The editor shows
//! the result as a preview; the writer's Apply edits the buffer, and the
//! normal save path writes it.

use aa_engine_macros::command;
use std::sync::Mutex;

use crate::host::Engine;
use aa_ipc::{RewriteRequest, RewriteResult};

use crate::error::InvokeError;
use crate::llm;

/// Cancel token for the running rewrite.
#[derive(Default)]
pub struct RewriteRun {
    pub cancel: Mutex<Option<aa_agent::CancellationToken>>,
}

fn err(code: &str, message: impl Into<String>) -> InvokeError {
    InvokeError {
        code: code.into(),
        message: message.into(),
    }
}

/// A rewrite runs only on a manuscript document: `books/<slug>/content/<handle>.nwd`.
pub fn is_manuscript_path(path: &str) -> bool {
    if path.contains("..") || path.contains('\\') {
        return false;
    }
    match path.split('/').collect::<Vec<_>>().as_slice() {
        ["books", slug, "content", file] => {
            !slug.is_empty() && !slug.starts_with('.') && file.ends_with(".nwd")
        }
        _ => false,
    }
}

fn input_of(request: &RewriteRequest) -> aa_agent::RewriteInput {
    aa_agent::RewriteInput {
        selection: request.selection.clone(),
        before: request.before.clone(),
        after: request.after.clone(),
        preset: request.preset,
        instruction: request.instruction.clone(),
    }
}

#[command]
pub async fn rewrite_selection(
    app: Engine,
    request: RewriteRequest,
) -> Result<RewriteResult, InvokeError> {
    if !is_manuscript_path(&request.path) {
        return Err(err(
            "rewrite",
            "Rewrite works on manuscript documents, not Compendium sheets.",
        ));
    }
    let selection_words = aa_agent::rewrite_words(&request.selection);
    if selection_words > aa_agent::REWRITE_MAX_WORDS {
        return Err(err(
            "rewrite",
            format!(
                "Rewrite takes at most {} words at a time. This selection has {selection_words}.",
                aa_agent::REWRITE_MAX_WORDS
            ),
        ));
    }
    let dir = app.path().app_config_dir().map_err(InvokeError::from)?;
    let prefs = llm::load_prefs(&dir);
    if !llm::ready_for_jobs(&dir, &prefs).map_err(|e| err("settings", e))? {
        return Err(err(
            "no-api-key",
            "Add a key or a local model in Settings → LLM to rewrite a selection.",
        ));
    }
    let runtime = llm::runtime(&dir, &prefs).map_err(|e| err("settings", e))?;
    let cancel = aa_agent::CancellationToken::new();
    {
        let run = app.state::<RewriteRun>();
        let mut slot = run.cancel.lock().map_err(|e| err("lock", e.to_string()))?;
        if let Some(old) = slot.replace(cancel.clone()) {
            old.cancel();
        }
    }
    let input = input_of(&request);
    let token = cancel.clone();
    let outcome = app
        .spawn_blocking(move || aa_agent::run_rewrite_blocking(&runtime, &input, &token))
        .await
        .map_err(|e| err("rewrite", e.to_string()))?;
    let text = match outcome {
        Ok(t) => t,
        Err(_) if cancel.is_cancelled() => return Err(err("cancelled", "Rewrite stopped.")),
        Err(e) => return Err(err("rewrite", e.to_string())),
    };
    let result_words = aa_agent::rewrite_words(&text);
    Ok(RewriteResult {
        length_warning: aa_agent::rewrite_length_warning(selection_words, result_words),
        text,
        selection_words,
        result_words,
        provider: prefs.provider,
        model: prefs.model_id,
    })
}

#[command]
pub fn rewrite_abort(app: Engine) -> Result<(), InvokeError> {
    let run = app.state::<RewriteRun>();
    if let Ok(mut slot) = run.cancel.lock() {
        if let Some(c) = slot.take() {
            c.cancel();
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_manuscript_documents_are_rewritten() {
        assert!(is_manuscript_path("books/harbor/content/0123456789abc.nwd"));
        for bad in [
            "compendium/character/mara-sen.nwd",
            "books/harbor/nwProject.nwx",
            "books/harbor/content/../../x.nwd",
            "books/../content/a.nwd",
            "books/harbor/content/sub/a.nwd",
            "books/.git/content/a.nwd",
            "chats/story/a.nwd",
            "",
        ] {
            assert!(!is_manuscript_path(bad), "{bad}");
        }
    }
}
