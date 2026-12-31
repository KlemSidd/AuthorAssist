use std::io::{Read, Write};
use std::net::TcpListener;
use std::time::{Duration, Instant};

use serde::Deserialize;

use crate::error::{Error, Result};
use crate::pkce::{auth_url, challenge_s256, code_from_request_line, random_verifier};
use crate::token::DriveToken;

const TOKEN_URL: &str = "https://oauth2.googleapis.com/token";
const USERINFO_URL: &str = "https://www.googleapis.com/oauth2/v2/userinfo";
const OK_HTML: &str = "<!doctype html><html><body><p>AuthorAssist is connected to Google Drive. You can close this window. This is a snapshot backup, not Google Docs.</p></body></html>";

pub fn client_id() -> Option<String> {
    std::env::var("AUTHORASSIST_GOOGLE_CLIENT_ID")
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

fn client_secret() -> Option<String> {
    std::env::var("AUTHORASSIST_GOOGLE_CLIENT_SECRET")
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

pub fn bind_loopback() -> Result<(TcpListener, String)> {
    let listener = TcpListener::bind("127.0.0.1:0")?;
    let port = listener.local_addr()?.port();
    Ok((listener, format!("http://127.0.0.1:{port}/")))
}

pub fn wait_for_code(listener: &TcpListener, timeout: Duration) -> Result<String> {
    listener.set_nonblocking(true)?;
    let start = Instant::now();
    loop {
        if start.elapsed() > timeout {
            return Err(Error::AuthTimeout);
        }
        match listener.accept() {
            Ok((mut stream, _)) => {
                let mut buf = [0u8; 2048];
                stream.set_nonblocking(false)?;
                let n = stream.read(&mut buf).unwrap_or(0);
                let req = String::from_utf8_lossy(buf.get(..n).unwrap_or(&buf));
                let line = req.lines().next().unwrap_or("");
                let code = code_from_request_line(line);
                let _ = stream.write_all(
                    format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                        OK_HTML.len(),
                        OK_HTML
                    )
                    .as_bytes(),
                );
                return code;
            }
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                std::thread::sleep(Duration::from_millis(50));
            }
            Err(e) => return Err(e.into()),
        }
    }
}

/// listener, auth URL, PKCE verifier, redirect URI
pub fn start_auth() -> Result<(TcpListener, String, String, String)> {
    let id = client_id().ok_or(Error::NeedClientId)?;
    let (listener, redirect) = bind_loopback()?;
    let verifier = random_verifier()?;
    let url = auth_url(&id, &redirect, &challenge_s256(&verifier));
    Ok((listener, url, verifier, redirect))
}

#[derive(Deserialize)]
struct TokenJson {
    access_token: String,
    #[serde(default)]
    refresh_token: Option<String>,
}

pub fn exchange_code(code: &str, redirect_uri: &str, verifier: &str) -> Result<DriveToken> {
    let id = client_id().ok_or(Error::NeedClientId)?;
    let mut form = format!(
        "grant_type=authorization_code&code={}&redirect_uri={}&client_id={}&code_verifier={}",
        urlenc(code),
        urlenc(redirect_uri),
        urlenc(&id),
        urlenc(verifier),
    );
    if let Some(secret) = client_secret() {
        form.push_str("&client_secret=");
        form.push_str(&urlenc(&secret));
    }
    let tok = post_token(&form)?;
    let email = user_email(&tok.access_token).ok();
    Ok(DriveToken {
        access_token: tok.access_token,
        refresh_token: tok.refresh_token,
        email,
    })
}

pub fn refresh(token: &DriveToken) -> Result<DriveToken> {
    let id = client_id().ok_or(Error::NeedClientId)?;
    let refresh = token.refresh_token.as_deref().ok_or(Error::NeedAuth)?;
    let mut form = format!(
        "grant_type=refresh_token&refresh_token={}&client_id={}",
        urlenc(refresh),
        urlenc(&id),
    );
    if let Some(secret) = client_secret() {
        form.push_str("&client_secret=");
        form.push_str(&urlenc(&secret));
    }
    let tok = post_token(&form)?;
    Ok(DriveToken {
        access_token: tok.access_token,
        refresh_token: tok.refresh_token.or_else(|| token.refresh_token.clone()),
        email: token.email.clone(),
    })
}

fn post_token(form: &str) -> Result<TokenJson> {
    let resp = ureq::post(TOKEN_URL)
        .set("Content-Type", "application/x-www-form-urlencoded")
        .send_string(form)
        .map_err(|e| Error::Drive(e.to_string()))?;
    let text = resp
        .into_string()
        .map_err(|e| Error::Drive(e.to_string()))?;
    serde_json::from_str(&text).map_err(|e| Error::Json(e.to_string()))
}

fn user_email(access: &str) -> Result<String> {
    let resp = ureq::get(USERINFO_URL)
        .set("Authorization", &format!("Bearer {access}"))
        .call()
        .map_err(|e| Error::Drive(e.to_string()))?;
    let v: serde_json::Value = resp.into_json().map_err(|e| Error::Json(e.to_string()))?;
    v.get("email")
        .and_then(|e| e.as_str())
        .map(|s| s.to_string())
        .ok_or_else(|| Error::Drive("no email".into()))
}

fn urlenc(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(b as char)
            }
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn loopback_binds_localhost() {
        let (listener, uri) = bind_loopback().unwrap();
        assert!(uri.starts_with("http://127.0.0.1:"));
        assert!(uri.ends_with('/'));
        drop(listener);
    }
}
