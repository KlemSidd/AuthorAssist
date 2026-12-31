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

//! Byte pump between an outside MCP client's stdin/stdout and the AuthorAssist app socket.
//!
//! The app writes `{config}/mcp-endpoint.txt`. This process reads that one file, sends
//! `AUTHORASSIST_MCP_TOKEN`, and then copies bytes. It does not open the replica or app-data.

use std::env;
use std::fs::File;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::thread;

/// The app's identifier (`aa_secrets::APP_ID`, kept here so the bridge links
/// nothing from the workspace). A debug bridge reaches the debug app, whose
/// app-data folder is separate from the installed app's.
const RELEASE_IDENTIFIER: &str = "io.authorassist.desktop";
const DEV_IDENTIFIER: &str = "io.authorassist.desktop.dev";
const IDENTIFIER: &str = if cfg!(debug_assertions) {
    DEV_IDENTIFIER
} else {
    RELEASE_IDENTIFIER
};
const ENDPOINT_FILE: &str = "mcp-endpoint.txt";
const TOKEN_ENV: &str = "AUTHORASSIST_MCP_TOKEN";
const TOKEN_PREFIX: &str = "aamcp_";
const TOKEN_HEX: usize = 64;
const ENDPOINT_MAX: usize = 4096;
const APP_NOT_RUNNING: &str = "Open AuthorAssist and the universe first";

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("{err}");
            ExitCode::from(1)
        }
    }
}

fn run() -> Result<(), String> {
    let token = env::var(TOKEN_ENV).map_err(|_| token_error())?;
    if !token_is_valid(&token) {
        return Err(token_error());
    }
    let endpoint = read_endpoint().map_err(|_| APP_NOT_RUNNING.to_string())?;
    match connect_and_pump(&endpoint, &token) {
        Ok(()) => Ok(()),
        Err(err)
            if err.kind() == io::ErrorKind::NotFound
                || err.kind() == io::ErrorKind::ConnectionRefused
                || err.kind() == io::ErrorKind::NotConnected =>
        {
            Err(APP_NOT_RUNNING.to_string())
        }
        Err(_) => Err("the AuthorAssist MCP connection closed".to_string()),
    }
}

fn token_error() -> String {
    format!("{TOKEN_ENV} is missing or not valid")
}

fn token_is_valid(token: &str) -> bool {
    let Some(hex) = token.strip_prefix(TOKEN_PREFIX) else {
        return false;
    };
    hex.len() == TOKEN_HEX
        && hex
            .bytes()
            .all(|byte| byte.is_ascii_hexdigit() && !byte.is_ascii_uppercase())
}

fn config_dir() -> Option<PathBuf> {
    dirs::config_dir().map(|dir| dir.join(IDENTIFIER))
}

fn read_endpoint() -> io::Result<String> {
    let path = config_dir()
        .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "config dir"))?
        .join(ENDPOINT_FILE);
    let mut file = File::open(path)?;
    let mut buf = vec![0u8; ENDPOINT_MAX + 1];
    let n = file.read(&mut buf)?;
    if n == 0 || n > ENDPOINT_MAX {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "endpoint"));
    }
    let text = String::from_utf8(buf.get(..n).unwrap_or(&[]).to_vec())
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "endpoint"))?;
    let line = text.lines().next().unwrap_or("").trim();
    if line.is_empty() || line.contains('\0') {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "endpoint"));
    }
    Ok(line.to_string())
}

fn connect_and_pump(endpoint: &str, token: &str) -> io::Result<()> {
    #[cfg(unix)]
    {
        let stream = std::os::unix::net::UnixStream::connect(Path::new(endpoint))?;
        write_token(&mut stream.try_clone()?, token)?;
        pump_unix(stream)
    }
    #[cfg(windows)]
    {
        let stream = File::options().read(true).write(true).open(endpoint)?;
        write_token(&mut stream.try_clone()?, token)?;
        pump_windows(stream)
    }
    #[cfg(not(any(unix, windows)))]
    {
        let _ = (endpoint, token);
        Err(io::Error::new(io::ErrorKind::Unsupported, "desktop only"))
    }
}

fn write_token(mut stream: impl Write, token: &str) -> io::Result<()> {
    stream.write_all(token.as_bytes())?;
    stream.write_all(b"\n")?;
    stream.flush()
}

#[cfg(unix)]
fn pump_unix(stream: std::os::unix::net::UnixStream) -> io::Result<()> {
    use std::net::Shutdown;
    let outbound = stream.try_clone()?;
    let mut inbound = stream;
    let writer = thread::spawn(move || -> io::Result<()> {
        let mut outbound = outbound;
        let mut stdin = io::stdin().lock();
        let copied = io::copy(&mut stdin, &mut outbound);
        let _ = outbound.shutdown(Shutdown::Write);
        copied.map(|_| ())
    });
    let mut stdout = io::stdout().lock();
    io::copy(&mut inbound, &mut stdout)?;
    stdout.flush()?;
    match writer.join() {
        Ok(result) => result,
        Err(_) => Err(io::Error::other("stdin pump stopped")),
    }
}

#[cfg(windows)]
fn pump_windows(stream: File) -> io::Result<()> {
    let mut outbound = stream.try_clone()?;
    let mut inbound = stream;
    let writer = thread::spawn(move || -> io::Result<()> {
        let mut stdin = io::stdin().lock();
        io::copy(&mut stdin, &mut outbound).map(|_| ())
    });
    let mut stdout = io::stdout().lock();
    io::copy(&mut inbound, &mut stdout)?;
    stdout.flush()?;
    match writer.join() {
        Ok(result) => result,
        Err(_) => Err(io::Error::other("stdin pump stopped")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn identifiers_match_the_app() {
        let conf = std::fs::read_to_string(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../apps/desktop/src-tauri/tauri.conf.json"
        ))
        .unwrap();
        assert!(conf.contains(&format!("\"identifier\": \"{RELEASE_IDENTIFIER}\"")));
        // Same values as aa_secrets::RELEASE_APP_ID and DEV_APP_ID.
        let secrets = std::fs::read_to_string(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../aa-secrets/src/lib.rs"
        ))
        .unwrap();
        assert!(secrets.contains(&format!("RELEASE_APP_ID: &str = \"{RELEASE_IDENTIFIER}\"")));
        assert!(secrets.contains(&format!("DEV_APP_ID: &str = \"{DEV_IDENTIFIER}\"")));
        assert_eq!(IDENTIFIER == DEV_IDENTIFIER, cfg!(debug_assertions));
    }
}
