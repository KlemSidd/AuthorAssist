use sha2::{Digest, Sha256};

use crate::error::{Error, Result};

const SCOPE: &str =
    "https://www.googleapis.com/auth/drive.file https://www.googleapis.com/auth/userinfo.email";

pub fn random_verifier() -> Result<String> {
    let mut buf = [0u8; 32];
    getrandom::fill(&mut buf).map_err(|e| Error::Drive(e.to_string()))?;
    Ok(b64url(&buf))
}

pub fn challenge_s256(verifier: &str) -> String {
    b64url(&Sha256::digest(verifier.as_bytes()))
}

pub fn auth_url(client_id: &str, redirect_uri: &str, challenge: &str) -> String {
    format!(
        "https://accounts.google.com/o/oauth2/v2/auth?response_type=code&client_id={}&redirect_uri={}&scope={}&code_challenge={}&code_challenge_method=S256&access_type=offline&prompt=consent",
        urlenc(client_id),
        urlenc(redirect_uri),
        urlenc(SCOPE),
        urlenc(challenge),
    )
}

/// Parse `code` from a loopback query string (`code=...&scope=...`).
pub fn code_from_query(query: &str) -> Result<String> {
    let mut denied = false;
    for pair in query.split('&') {
        let mut it = pair.splitn(2, '=');
        let k = it.next().unwrap_or("");
        let v = it.next().unwrap_or("");
        if k == "error" {
            denied = true;
        }
        if k == "code" && !v.is_empty() {
            return Ok(percent_decode(v));
        }
    }
    if denied {
        return Err(Error::Denied);
    }
    Err(Error::Denied)
}

/// First line of an HTTP request: `GET /?code=... HTTP/1.1`
pub fn code_from_request_line(line: &str) -> Result<String> {
    let path = line.split_whitespace().nth(1).unwrap_or("");
    let query = path.split_once('?').map(|(_, q)| q).unwrap_or("");
    code_from_query(query)
}

pub fn b64url(data: &[u8]) -> String {
    const T: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let mut out = String::new();
    let mut i = 0;
    while let Some(&b0) = data.get(i) {
        let b1 = data.get(i + 1).copied().unwrap_or(0);
        let b2 = data.get(i + 2).copied().unwrap_or(0);
        let n = (u32::from(b0) << 16) | (u32::from(b1) << 8) | u32::from(b2);
        out.push(b64_digit(T, (n >> 18) & 63));
        out.push(b64_digit(T, (n >> 12) & 63));
        if i + 1 < data.len() {
            out.push(b64_digit(T, (n >> 6) & 63));
        }
        if i + 2 < data.len() {
            out.push(b64_digit(T, n & 63));
        }
        i += 3;
    }
    out
}

fn urlenc(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(b as char);
            }
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

fn percent_decode(s: &str) -> String {
    let mut out = Vec::new();
    let b = s.as_bytes();
    let mut i = 0;
    while i < b.len() {
        let Some(cur) = b.get(i).copied() else {
            break;
        };
        if cur == b'%' {
            if let (Some(h), Some(l)) = (
                b.get(i + 1).copied().and_then(hex_nibble),
                b.get(i + 2).copied().and_then(hex_nibble),
            ) {
                out.push((h << 4) | l);
                i += 3;
                continue;
            }
        }
        out.push(if cur == b'+' { b' ' } else { cur });
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn b64_digit(table: &[u8], n: u32) -> char {
    match table.get(n as usize).copied() {
        Some(byte) => char::from(byte),
        None => 'A',
    }
}

fn hex_nibble(c: u8) -> Option<u8> {
    match c {
        b'0'..=b'9' => Some(c - b'0'),
        b'a'..=b'f' => Some(c - b'a' + 10),
        b'A'..=b'F' => Some(c - b'A' + 10),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn s256_challenge_is_unpadded_base64url() {
        // RFC 7636 appendix B
        let v = "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk";
        assert_eq!(
            challenge_s256(v),
            "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM"
        );
    }

    #[test]
    fn extracts_code_from_request_line() {
        let line = "GET /?code=4%2F0Abc&scope=email HTTP/1.1";
        assert_eq!(code_from_request_line(line).unwrap(), "4/0Abc");
        assert!(code_from_query("error=access_denied").is_err());
    }

    #[test]
    fn auth_url_is_https_google() {
        let u = auth_url(
            "cid.apps.googleusercontent.com",
            "http://127.0.0.1:9/",
            "ch",
        );
        assert!(u.starts_with("https://accounts.google.com/"));
        assert!(u.contains("code_challenge_method=S256"));
        assert!(u.contains("drive.file"));
        assert!(!u.contains("docs"));
    }
}
