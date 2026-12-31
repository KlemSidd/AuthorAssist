//! `cargo xtask <task>`. Tasks:
//!
//! - `layers`: check the crate layering rules (`docs/v1-design.md` § Engine-first architecture).

use std::path::Path;
use std::process::{Command, ExitCode};

use xtask::layers::{check, Graph, Rules};

fn main() -> ExitCode {
    let task = std::env::args().nth(1);
    match task.as_deref() {
        Some("layers") => layers(),
        _ => {
            eprintln!("usage: cargo xtask layers");
            ExitCode::from(2)
        }
    }
}

fn layers() -> ExitCode {
    // The workspace root is this crate's parent folder.
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap_or(Path::new("."));
    let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".to_owned());
    let output = match Command::new(cargo)
        .args(["metadata", "--format-version", "1", "--locked"])
        .current_dir(root)
        .output()
    {
        Ok(output) => output,
        Err(err) => {
            eprintln!("layers: could not run cargo metadata: {err}");
            return ExitCode::from(2);
        }
    };
    if !output.status.success() {
        eprintln!(
            "layers: cargo metadata failed:\n{}",
            String::from_utf8_lossy(&output.stderr)
        );
        return ExitCode::from(2);
    }
    let graph = match serde_json::from_slice(&output.stdout)
        .map_err(|err| err.to_string())
        .and_then(|meta| Graph::from_metadata(&meta))
    {
        Ok(graph) => graph,
        Err(err) => {
            eprintln!("layers: could not read cargo metadata: {err}");
            return ExitCode::from(2);
        }
    };
    let violations = check(&graph, &Rules::default());
    if violations.is_empty() {
        println!(
            "layers: ok ({} workspace crates checked)",
            graph.members().len()
        );
        return ExitCode::SUCCESS;
    }
    for violation in &violations {
        eprintln!("layers: {violation}");
    }
    eprintln!("layers: {} violation(s)", violations.len());
    ExitCode::FAILURE
}
