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
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    let mut args = std::env::args();
    let _exe = args.next();
    match args.next().as_deref() {
        Some("git-askpass") => {
            let prompt = args.next().unwrap_or_default();
            print!("{}", aa_engine::git_askpass(&prompt));
        }
        Some("--shutdown-probe") => authorassist_lib::run_shutdown_probe(),
        _ => authorassist_lib::run(),
    }
}
