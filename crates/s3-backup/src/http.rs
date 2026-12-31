//! Path-style S3-compatible PUT/GET/LIST with SigV4.

use std::collections::{BTreeMap, HashSet};
use std::io::Read;
use std::time::{SystemTime, UNIX_EPOCH};

use hmac::{Hmac, KeyInit, Mac};
use sha2::{Digest, Sha256};

use crate::error::{Error, Result};
use crate::store::{etag_for, Object, ObjectStore, PutCond};

type HmacSha256 = Hmac<Sha256>;

const MAX_LIST_PAGES: usize = 100;

#[derive(Clone)]
pub struct S3Config {
    pub endpoint: String,
    pub bucket: String,
    pub region: String,
    pub access_key: String,
    pub secret_key: String,
}

impl std::fmt::Debug for S3Config {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("S3Config")
            .field("endpoint", &self.endpoint)
            .field("bucket", &self.bucket)
            .field("region", &self.region)
            .field("access_key", &"[redacted]")
            .field("secret_key", &"[redacted]")
            .finish()
    }
}

pub struct S3Http {
    pub config: S3Config,
}

impl ObjectStore for S3Http {
    fn get(&self, key: &str) -> Result<Option<Object>> {
        let url = self.object_url(key)?;
        let headers = self.sign("GET", &url, b"", &[])?;
        let mut req = ureq::get(&url);
        for (k, v) in &headers {
            req = req.set(k, v);
        }
        match req.call() {
            Ok(resp) => {
                let etag = resp.header("etag").unwrap_or("").trim().to_string();
                let mut body = Vec::new();
                resp.into_reader()
                    .read_to_end(&mut body)
                    .map_err(|e| Error::S3(e.to_string()))?;
                let etag = if etag.is_empty() {
                    etag_for(&body)
                } else {
                    etag
                };
                Ok(Some(Object { etag, body }))
            }
            Err(ureq::Error::Status(404, _)) => Ok(None),
            Err(e) => Err(Error::S3(e.to_string())),
        }
    }

    fn put(&self, key: &str, body: &[u8], cond: PutCond) -> Result<String> {
        let url = self.object_url(key)?;
        let mut extra = Vec::new();
        match &cond {
            PutCond::Unconditional => {}
            PutCond::IfNoneMatch => extra.push(("If-None-Match", "*".to_string())),
            PutCond::IfMatch(tag) => extra.push(("If-Match", tag.clone())),
        }
        let extra_ref: Vec<(&str, String)> = extra;
        let headers = self.sign("PUT", &url, body, &extra_ref)?;
        let mut req = ureq::put(&url);
        for (k, v) in &headers {
            req = req.set(k, v);
        }
        match req.send_bytes(body) {
            Ok(resp) => {
                let etag = resp
                    .header("etag")
                    .map(|s| s.to_string())
                    .unwrap_or_else(|| etag_for(body));
                Ok(etag)
            }
            Err(ureq::Error::Status(412, _)) => Err(Error::Precondition),
            Err(e) => Err(Error::S3(e.to_string())),
        }
    }

    fn list_prefix(&self, prefix: &str) -> Result<Vec<String>> {
        let mut keys = Vec::new();
        let mut token: Option<String> = None;
        let mut seen = HashSet::new();
        for _ in 0..MAX_LIST_PAGES {
            let url = self.list_url(prefix, token.as_deref())?;
            let headers = self.sign("GET", &url, b"", &[])?;
            let mut req = ureq::get(&url);
            for (k, v) in &headers {
                req = req.set(k, v);
            }
            let resp = req.call().map_err(|e| Error::S3(e.to_string()))?;
            let text = resp.into_string().map_err(|e| Error::S3(e.to_string()))?;
            keys.extend(parse_list_keys(&text));
            let Some(next) = parse_next_token(&text) else {
                return Ok(keys);
            };
            if !seen.insert(next.clone()) {
                return Err(Error::S3("the list repeated a continuation token".into()));
            }
            token = Some(next);
        }
        Err(Error::S3(format!(
            "the list did not end after {MAX_LIST_PAGES} pages"
        )))
    }
}

impl S3Http {
    fn object_url(&self, key: &str) -> Result<String> {
        let base = self.config.endpoint.trim_end_matches('/');
        if !(base.starts_with("https://") || base.starts_with("http://")) {
            return Err(Error::NeedConfig);
        }
        let bucket = self.config.bucket.trim();
        if bucket.is_empty() {
            return Err(Error::NeedConfig);
        }
        let key = key.trim_start_matches('/');
        Ok(format!("{base}/{bucket}/{key}"))
    }

    /// The signature covers the query as written, so the keys stay in order.
    fn list_url(&self, prefix: &str, token: Option<&str>) -> Result<String> {
        let base = self.config.endpoint.trim_end_matches('/');
        let bucket = self.config.bucket.trim();
        if bucket.is_empty() {
            return Err(Error::NeedConfig);
        }
        let token = token.map_or(String::new(), |t| {
            format!("continuation-token={}&", urlencode_query(t))
        });
        Ok(format!(
            "{base}/{bucket}?{token}list-type=2&prefix={}",
            urlencode_query(prefix)
        ))
    }

    fn sign(
        &self,
        method: &str,
        url: &str,
        body: &[u8],
        extra: &[(&str, String)],
    ) -> Result<BTreeMap<String, String>> {
        let (host, path, query) = split_url(url)?;
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        let (date, amz) = amz_datetime(now);
        let payload_hash = hex_sha256(body);
        let mut headers = BTreeMap::new();
        headers.insert("host".into(), host);
        headers.insert("x-amz-content-sha256".into(), payload_hash.clone());
        headers.insert("x-amz-date".into(), amz.clone());
        for (k, v) in extra {
            headers.insert(k.to_ascii_lowercase(), v.clone());
        }
        let canonical_headers = headers
            .iter()
            .map(|(k, v)| format!("{k}:{}\n", v.trim()))
            .collect::<String>();
        let signed = headers.keys().cloned().collect::<Vec<_>>().join(";");
        let canonical =
            format!("{method}\n{path}\n{query}\n{canonical_headers}\n{signed}\n{payload_hash}");
        let scope = format!("{date}/{}/s3/aws4_request", self.config.region);
        let string_to_sign = format!(
            "AWS4-HMAC-SHA256\n{amz}\n{scope}\n{}",
            hex_sha256(canonical.as_bytes())
        );
        let signing_key = signing_key(&self.config.secret_key, &date, &self.config.region);
        let sig = hex_hmac(&signing_key, string_to_sign.as_bytes());
        let auth = format!(
            "AWS4-HMAC-SHA256 Credential={}/{scope}, SignedHeaders={signed}, Signature={sig}",
            self.config.access_key
        );
        let mut out = BTreeMap::new();
        out.insert("Authorization".into(), auth);
        out.insert("x-amz-content-sha256".into(), payload_hash);
        out.insert("x-amz-date".into(), amz);
        for (k, v) in extra {
            out.insert((*k).into(), v.clone());
        }
        Ok(out)
    }
}

fn signing_key(secret: &str, date: &str, region: &str) -> Vec<u8> {
    let k_date = hmac(format!("AWS4{secret}").as_bytes(), date.as_bytes());
    let k_region = hmac(&k_date, region.as_bytes());
    let k_service = hmac(&k_region, b"s3");
    hmac(&k_service, b"aws4_request")
}

fn hmac(key: &[u8], data: &[u8]) -> Vec<u8> {
    let Ok(mut mac) = HmacSha256::new_from_slice(key) else {
        return Vec::new();
    };
    mac.update(data);
    mac.finalize().into_bytes().to_vec()
}

fn hex_hmac(key: &[u8], data: &[u8]) -> String {
    hex(hmac(key, data))
}

fn hex_sha256(data: &[u8]) -> String {
    hex(Sha256::digest(data))
}

fn hex(bytes: impl AsRef<[u8]>) -> String {
    bytes.as_ref().iter().map(|b| format!("{b:02x}")).collect()
}

fn amz_datetime(unix: u64) -> (String, String) {
    let stamp = {
        let (y, mo, d, hh, mm, ss) = civil_utc(unix as i64);
        (y, mo, d, hh, mm, ss)
    };
    let date = format!("{:04}{:02}{:02}", stamp.0, stamp.1, stamp.2);
    let amz = format!("{date}T{:02}{:02}{:02}Z", stamp.3, stamp.4, stamp.5);
    (date, amz)
}

fn civil_utc(unix: i64) -> (i32, u32, u32, u32, u32, u32) {
    let z = unix.div_euclid(86_400);
    let rem = unix.rem_euclid(86_400) as u32;
    let hh = rem / 3600;
    let mm = (rem % 3600) / 60;
    let ss = rem % 60;
    let z = z + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 }.div_euclid(146_097);
    let doe = (z - era * 146_097) as u32;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe as i32 + era as i32 * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if m <= 2 { y + 1 } else { y };
    (y, m, d, hh, mm, ss)
}

fn split_url(url: &str) -> Result<(String, String, String)> {
    let rest = url
        .strip_prefix("https://")
        .or_else(|| url.strip_prefix("http://"))
        .ok_or(Error::NeedConfig)?;
    let (hostpath, query) = rest.split_once('?').unwrap_or((rest, ""));
    let (host, path) = hostpath.split_once('/').unwrap_or((hostpath, ""));
    if host.is_empty() {
        return Err(Error::NeedConfig);
    }
    let path = format!("/{path}");
    Ok((host.to_string(), path, query.to_string()))
}

fn urlencode_query(s: &str) -> String {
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

fn parse_list_keys(xml: &str) -> Vec<String> {
    let mut keys = Vec::new();
    let mut rest = xml;
    while let Some(start) = rest.find("<Key>") {
        rest = &rest[start + 5..];
        if let Some(end) = rest.find("</Key>") {
            keys.push(xml_unescape(&rest[..end]));
            rest = &rest[end + 6..];
        } else {
            break;
        }
    }
    keys
}

/// The token for the next page. `None` on the last page, and also when a
/// server says the list is truncated but sends no token.
fn parse_next_token(xml: &str) -> Option<String> {
    if element(xml, "IsTruncated")?.trim() != "true" {
        return None;
    }
    let token = xml_unescape(element(xml, "NextContinuationToken")?);
    (!token.is_empty()).then_some(token)
}

fn element<'a>(xml: &'a str, name: &str) -> Option<&'a str> {
    let (_, rest) = xml.split_once(&format!("<{name}>"))?;
    let (text, _) = rest.split_once(&format!("</{name}>"))?;
    Some(text)
}

/// Decodes the predefined XML entities and character references. Anything
/// else is left as it was.
fn xml_unescape(text: &str) -> String {
    let mut parts = text.split('&');
    let mut out = parts.next().unwrap_or_default().to_string();
    for part in parts {
        let decoded = part.split_once(';').and_then(|(name, tail)| {
            let c = match name {
                "amp" => '&',
                "lt" => '<',
                "gt" => '>',
                "quot" => '"',
                "apos" => '\'',
                _ => {
                    let number = name.strip_prefix('#')?;
                    let code = match number.strip_prefix('x') {
                        Some(hex) => u32::from_str_radix(hex, 16).ok()?,
                        None => number.parse().ok()?,
                    };
                    char::from_u32(code)?
                }
            };
            Some((c, tail))
        });
        match decoded {
            Some((c, tail)) => {
                out.push(c);
                out.push_str(tail);
            }
            None => {
                out.push('&');
                out.push_str(part);
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use std::io::Write;
    use std::net::TcpListener;
    use std::thread;
    use std::time::{Duration, Instant};

    use super::*;

    fn store(endpoint: &str) -> S3Http {
        S3Http {
            config: S3Config {
                endpoint: endpoint.into(),
                bucket: "b".into(),
                region: "us-east-1".into(),
                access_key: "AKI".into(),
                secret_key: "secret".into(),
            },
        }
    }

    fn list_xml(key: &str, truncated: bool, token: Option<&str>) -> String {
        let token = token.map_or(String::new(), |t| {
            format!("<NextContinuationToken>{t}</NextContinuationToken>")
        });
        format!(
            "<ListBucketResult><IsTruncated>{truncated}</IsTruncated>\
             <Contents><Key>{key}</Key></Contents>{token}</ListBucketResult>"
        )
    }

    /// Answers one connection per page and returns each request's head.
    fn serve(pages: Vec<String>) -> (String, thread::JoinHandle<Vec<String>>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let endpoint = format!("http://{}", listener.local_addr().unwrap());
        let server = thread::spawn(move || {
            pages
                .into_iter()
                .map(|page| {
                    let until = Instant::now() + Duration::from_secs(10);
                    let mut stream = loop {
                        match listener.accept() {
                            Ok((stream, _)) => break stream,
                            Err(_) if Instant::now() < until => {
                                thread::sleep(Duration::from_millis(5));
                            }
                            Err(e) => panic!("no connection: {e}"),
                        }
                    };
                    stream.set_nonblocking(false).unwrap();
                    stream
                        .set_read_timeout(Some(Duration::from_secs(10)))
                        .unwrap();
                    let mut head = Vec::new();
                    let mut byte = [0u8; 1];
                    while !head.ends_with(b"\r\n\r\n") {
                        stream.read_exact(&mut byte).unwrap();
                        head.push(byte[0]);
                    }
                    write!(
                        stream,
                        "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{page}",
                        page.len()
                    )
                    .unwrap();
                    String::from_utf8(head).unwrap()
                })
                .collect()
        });
        (endpoint, server)
    }

    /// Recomputes the signature from what arrived, as the server would.
    fn assert_signed(store: &S3Http, head: &str) {
        let header = |name: &str| {
            head.lines()
                .find_map(|l| {
                    let (k, v) = l.split_once(": ")?;
                    k.eq_ignore_ascii_case(name).then_some(v)
                })
                .unwrap()
        };
        let target = head.split(' ').nth(1).unwrap();
        let (path, query) = target.split_once('?').unwrap();
        let (hash, amz) = (header("x-amz-content-sha256"), header("x-amz-date"));
        let signed = "host;x-amz-content-sha256;x-amz-date";
        let canonical = format!(
            "GET\n{path}\n{query}\nhost:{}\nx-amz-content-sha256:{hash}\n\
             x-amz-date:{amz}\n\n{signed}\n{hash}",
            header("host")
        );
        let date = &amz[..8];
        let to_sign = format!(
            "AWS4-HMAC-SHA256\n{amz}\n{date}/us-east-1/s3/aws4_request\n{}",
            hex_sha256(canonical.as_bytes())
        );
        let key = signing_key(&store.config.secret_key, date, "us-east-1");
        let signature = hex_hmac(&key, to_sign.as_bytes());
        assert!(header("authorization").ends_with(&format!("Signature={signature}")));
    }

    #[test]
    fn debug_output_holds_neither_key() {
        let config = S3Config {
            endpoint: "https://s3.example".into(),
            bucket: "books".into(),
            region: "us-east-1".into(),
            access_key: "AKIDEXAMPLE".into(),
            secret_key: "wJalrXUtnFEMI".into(),
        };
        let shown = format!("{config:?} {config:#?}");
        assert!(!shown.contains("AKIDEXAMPLE"), "{shown}");
        assert!(!shown.contains("wJalrXUtnFEMI"), "{shown}");
        assert!(shown.contains("books"));
    }

    #[test]
    fn list_follows_the_token_and_signs_what_it_sends() {
        let (endpoint, server) = serve(vec![
            list_xml("p/a&amp;b", true, Some("t+1/x=&amp;y")),
            list_xml("p/c", false, None),
        ]);
        let store = store(&endpoint);
        assert_eq!(store.list_prefix("p/").unwrap(), ["p/a&b", "p/c"]);
        let heads = server.join().unwrap();
        assert!(heads[0].starts_with("GET /b?list-type=2&prefix=p%2F HTTP/1.1"));
        assert!(heads[1].starts_with(
            "GET /b?continuation-token=t%2B1%2Fx%3D%26y&list-type=2&prefix=p%2F HTTP/1.1"
        ));
        for head in &heads {
            assert_signed(&store, head);
        }
    }

    #[test]
    fn list_refuses_a_repeated_token() {
        let page = list_xml("p/a", true, Some("same"));
        let (endpoint, server) = serve(vec![page.clone(), page]);
        let error = store(&endpoint).list_prefix("p/").unwrap_err();
        assert!(error.to_string().contains("repeated"));
        server.join().unwrap();
    }

    #[test]
    fn list_stops_after_the_page_limit() {
        let pages = (0..MAX_LIST_PAGES)
            .map(|i| list_xml("p/a", true, Some(&format!("t{i}"))))
            .collect();
        let (endpoint, server) = serve(pages);
        let error = store(&endpoint).list_prefix("p/").unwrap_err();
        assert!(error.to_string().contains("did not end"));
        assert_eq!(server.join().unwrap().len(), MAX_LIST_PAGES);
    }

    #[test]
    fn next_token_from_list_xml() {
        assert_eq!(
            parse_next_token(&list_xml("k", true, Some("a+b/c="))).as_deref(),
            Some("a+b/c=")
        );
        assert_eq!(parse_next_token(&list_xml("k", false, None)), None);
        assert_eq!(parse_next_token(&list_xml("k", false, Some("t"))), None);
        assert_eq!(parse_next_token(&list_xml("k", true, None)), None);
    }

    #[test]
    fn entities_decode_once() {
        assert_eq!(
            xml_unescape("a&amp;lt;&lt;&gt;&quot;&apos;&#43;&#x2F;"),
            "a&lt;<>\"'+/"
        );
        assert_eq!(
            xml_unescape("a&b &nope; &#x110000; &"),
            "a&b &nope; &#x110000; &"
        );
    }

    #[test]
    fn parse_keys_from_list_xml() {
        let xml = r#"<ListBucketResult><Contents><Key>a/b.zip</Key></Contents><Contents><Key>a/c.zip</Key></Contents></ListBucketResult>"#;
        assert_eq!(parse_list_keys(xml), vec!["a/b.zip", "a/c.zip"]);
    }
}
