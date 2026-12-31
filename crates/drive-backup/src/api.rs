//! Drive API using `drive.file` only. Uploads application/zip, never Docs.

use std::fs;
use std::io::{self, Read};
use std::path::Path;

use serde::Deserialize;
use serde_json::{json, Value};

use crate::error::{Error, Result};
use crate::oauth::refresh;
use crate::token::DriveToken;

const FOLDER_NAME: &str = "AuthorAssist";
const FOLDER_MIME: &str = "application/vnd.google-apps.folder";
const FILES: &str = "https://www.googleapis.com/drive/v3/files";
const UPLOAD: &str = "https://www.googleapis.com/upload/drive/v3/files";
const MAX_LIST_PAGES: usize = 100;
/// Drive documents no limit for `description`; a universe name fits well
/// inside this.
const MAX_DESCRIPTION_CHARS: usize = 200;

#[derive(Debug, Clone, PartialEq)]
pub struct DriveFile {
    pub id: String,
    pub name: String,
    /// RFC 3339, as Drive reports it.
    pub created_time: String,
    /// The universe's name. Uploads by older versions have none.
    pub description: Option<String>,
}

#[derive(Deserialize)]
struct FileJson {
    id: String,
    #[serde(default)]
    name: String,
    #[serde(default, rename = "createdTime")]
    created_time: String,
    #[serde(default)]
    description: Option<String>,
}

impl From<FileJson> for DriveFile {
    fn from(f: FileJson) -> Self {
        Self {
            id: f.id,
            name: f.name,
            created_time: f.created_time,
            description: f.description,
        }
    }
}

#[derive(Deserialize)]
struct ListJson {
    #[serde(default)]
    files: Vec<FileJson>,
    #[serde(default, rename = "nextPageToken")]
    next_page_token: Option<String>,
}

pub fn snapshot_name(universe_id: &str, snapshot_id: &str) -> String {
    format!("aa-{universe_id}-{snapshot_id}.zip")
}

pub fn parse_snapshot_id(name: &str, universe_id: &str) -> Option<String> {
    let prefix = format!("aa-{universe_id}-");
    name.strip_prefix(&prefix)?
        .strip_suffix(".zip")
        .map(|s| s.to_string())
}

/// `aa-{universe id}-{snapshot id}.zip`. Universe ids may hold `-`; snapshot
/// ids are letters and digits, so the last `-` divides them.
fn split_snapshot_name(name: &str) -> Option<(&str, &str)> {
    let stem = name.strip_prefix("aa-")?.strip_suffix(".zip")?;
    let (universe_id, snapshot_id) = stem.rsplit_once('-')?;
    let ok = !universe_id.is_empty()
        && !snapshot_id.is_empty()
        && snapshot_id.bytes().all(|b| b.is_ascii_alphanumeric());
    ok.then_some((universe_id, snapshot_id))
}

/// One universe that has a snapshot in Drive.
#[derive(Debug, Clone, PartialEq)]
pub struct DriveUniverse {
    /// Drive's id of the newest snapshot file.
    pub file_id: String,
    pub universe_id: String,
    pub name: Option<String>,
    pub latest_id: String,
    pub latest_at: String,
}

/// Group snapshot files by universe. `files` are newest first. The name is the
/// newest one stored, so an upload by an older version does not remove it.
pub fn group_universes(files: &[DriveFile]) -> Vec<DriveUniverse> {
    let mut found: Vec<DriveUniverse> = Vec::new();
    for file in files {
        let Some((universe_id, snapshot_id)) = split_snapshot_name(&file.name) else {
            continue;
        };
        let name = file
            .description
            .as_deref()
            .map(str::trim)
            .filter(|name| !name.is_empty())
            .map(String::from);
        match found.iter_mut().find(|u| u.universe_id == universe_id) {
            Some(known) => {
                if known.name.is_none() {
                    known.name = name;
                }
            }
            None => found.push(DriveUniverse {
                file_id: file.id.clone(),
                universe_id: universe_id.to_string(),
                name,
                latest_id: snapshot_id.to_string(),
                latest_at: file.created_time.clone(),
            }),
        }
    }
    found
}

pub fn ensure_access(token: &mut DriveToken) -> Result<String> {
    let probe = ureq::get("https://www.googleapis.com/oauth2/v2/userinfo")
        .set("Authorization", &format!("Bearer {}", token.access_token))
        .call();
    match probe {
        Ok(_) => Ok(token.access_token.clone()),
        Err(ureq::Error::Status(401, _)) | Err(ureq::Error::Status(403, _)) => {
            *token = refresh(token)?;
            Ok(token.access_token.clone())
        }
        Err(e) => Err(Error::Drive(e.to_string())),
    }
}

pub fn ensure_folder(access: &str) -> Result<String> {
    let q = format!("name='{FOLDER_NAME}' and mimeType='{FOLDER_MIME}' and trashed=false");
    let url = format!("{FILES}?q={}&fields=files(id,name)&pageSize=1", urlenc(&q));
    let list = get_json::<ListJson>(access, &url)?;
    if let Some(f) = list.files.into_iter().next() {
        return Ok(f.id);
    }
    let body = json!({
        "name": FOLDER_NAME,
        "mimeType": FOLDER_MIME,
    });
    let created: FileJson = ureq::post(FILES)
        .set("Authorization", &format!("Bearer {access}"))
        .set("Content-Type", "application/json")
        .send_json(body)
        .map_err(|e| Error::Drive(e.to_string()))?
        .into_json()
        .map_err(|e| Error::Json(e.to_string()))?;
    Ok(created.id)
}

fn upload_meta(folder_id: &str, name: &str, universe_name: &str) -> Value {
    let description: String = universe_name
        .trim()
        .chars()
        .take(MAX_DESCRIPTION_CHARS)
        .collect();
    json!({
        "name": name,
        "description": description,
        "parents": [folder_id],
        "mimeType": "application/zip",
    })
}

pub fn upload_zip(
    access: &str,
    folder_id: &str,
    name: &str,
    universe_name: &str,
    zip_path: &Path,
) -> Result<DriveFile> {
    let zip = fs::File::open(zip_path)?;
    let len = zip.metadata()?.len();
    let meta = upload_meta(folder_id, name, universe_name);
    upload_resumable(UPLOAD, access, &meta, zip, len, is_google_session)
}

/// Resumable upload in one `PUT`, for every size.
///
/// The session address that Google returns works as a credential: it must not
/// reach an error, a log, or `Debug` output. `ureq::Error` prints the address,
/// so these requests report only a status code or an error kind.
///
/// Neither request follows redirects, so the token and the zip go nowhere that
/// `allowed` has not seen. The agent keeps ureq's default timeouts: a limit on
/// connecting and none on the whole request, so a slow upload is not cut off.
fn upload_resumable(
    upload_url: &str,
    access: &str,
    meta: &Value,
    zip: impl Read,
    len: u64,
    allowed: impl Fn(&str) -> bool,
) -> Result<DriveFile> {
    let agent = ureq::AgentBuilder::new().redirects(0).build();
    let bearer = format!("Bearer {access}");
    let start = agent
        .post(&format!("{upload_url}?uploadType=resumable"))
        .set("Authorization", &bearer)
        .set("Content-Type", "application/json; charset=UTF-8")
        .set("X-Upload-Content-Type", "application/zip")
        .set("X-Upload-Content-Length", &len.to_string())
        .send_string(&meta.to_string())
        .map_err(|e| upload_error("starting the upload", e))?;
    if start.status() != 200 {
        return Err(Error::Drive(format!(
            "starting the upload: status code {}",
            start.status()
        )));
    }
    let session = start
        .header("Location")
        .ok_or_else(|| Error::Drive("Google returned no upload address".into()))?;
    if !allowed(session) {
        return Err(Error::Drive(
            "Google returned an upload address outside googleapis.com".into(),
        ));
    }
    // A `Content-Length` header keeps ureq from using chunked encoding.
    let done = agent
        .put(session)
        .set("Authorization", &bearer)
        .set("Content-Type", "application/zip")
        .set("Content-Length", &len.to_string())
        .send(Exact(zip.take(len)))
        .map_err(|e| upload_error("uploading the zip", e))?;
    // 308 means Google holds only part of the file.
    if !matches!(done.status(), 200 | 201) {
        return Err(Error::Drive(format!(
            "uploading the zip: status code {}",
            done.status()
        )));
    }
    let created: FileJson = done.into_json().map_err(|e| Error::Json(e.to_string()))?;
    Ok(created.into())
}

/// `https` on `googleapis.com` or a subdomain, default port, no user name.
/// Parsed by ureq itself, so the host checked is the host it connects to.
fn is_google_session(address: &str) -> bool {
    let Ok(parsed) = ureq::put(address).request_url() else {
        return false;
    };
    let url = parsed.as_url();
    let host = parsed.host();
    parsed.scheme() == "https"
        && parsed.port().is_none()
        && url.username().is_empty()
        && url.password().is_none()
        && (host == "googleapis.com" || host.ends_with(".googleapis.com"))
}

/// Describes a failed upload request without the address it went to.
fn upload_error(step: &str, error: ureq::Error) -> Error {
    Error::Drive(match error {
        ureq::Error::Status(code, _) => format!("{step}: status code {code}"),
        ureq::Error::Transport(t) => format!("{step}: {}", t.kind()),
    })
}

/// Fails when the file ends before the announced length, so that the request
/// is dropped instead of waiting for an answer that cannot come.
struct Exact<R>(io::Take<R>);

impl<R: Read> Read for Exact<R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let n = self.0.read(buf)?;
        if n == 0 && !buf.is_empty() && self.0.limit() > 0 {
            return Err(io::ErrorKind::UnexpectedEof.into());
        }
        Ok(n)
    }
}

pub fn list_zips(access: &str, folder_id: &str, universe_id: &str) -> Result<Vec<DriveFile>> {
    list_named(access, folder_id, &format!("aa-{universe_id}-"))
}

/// Every universe's snapshot zips, newest first.
pub fn list_all_zips(access: &str, folder_id: &str) -> Result<Vec<DriveFile>> {
    list_named(access, folder_id, "aa-")
}

fn list_named(access: &str, folder_id: &str, name_prefix: &str) -> Result<Vec<DriveFile>> {
    let q = format!("'{folder_id}' in parents and trashed=false and mimeType='application/zip'");
    let url = format!(
        "{FILES}?q={}&fields=nextPageToken,files(id,name,createdTime,description)&pageSize=1000&orderBy=createdTime desc",
        urlenc(&q)
    );
    collect_zips(name_prefix, |token| match token {
        Some(token) => get_json(access, &format!("{url}&pageToken={}", urlenc(token))),
        None => get_json(access, &url),
    })
}

/// Reads every page. The folder holds all universes, so one universe's
/// snapshots can be on any of them. Keeps Drive's order, newest first.
fn collect_zips(
    name_prefix: &str,
    mut fetch: impl FnMut(Option<&str>) -> Result<ListJson>,
) -> Result<Vec<DriveFile>> {
    let mut found = Vec::new();
    let mut token: Option<String> = None;
    for _ in 0..MAX_LIST_PAGES {
        let page = fetch(token.as_deref())?;
        found.extend(
            page.files
                .into_iter()
                .filter(|f| f.name.starts_with(name_prefix) && f.name.ends_with(".zip"))
                .map(DriveFile::from),
        );
        token = page.next_page_token.filter(|t| !t.is_empty());
        if token.is_none() {
            return Ok(found);
        }
    }
    Err(Error::Drive(format!(
        "the snapshot list did not end after {MAX_LIST_PAGES} pages"
    )))
}

pub fn download_zip(access: &str, file_id: &str, dest: &Path) -> Result<()> {
    let url = format!("{FILES}/{file_id}?alt=media");
    let resp = ureq::get(&url)
        .set("Authorization", &format!("Bearer {access}"))
        .call()
        .map_err(|e| Error::Drive(e.to_string()))?;
    let mut body = Vec::new();
    resp.into_reader()
        .read_to_end(&mut body)
        .map_err(|e| Error::Drive(e.to_string()))?;
    if let Some(parent) = dest.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::write(dest, body)?;
    Ok(())
}

fn get_json<T: serde::de::DeserializeOwned>(access: &str, url: &str) -> Result<T> {
    ureq::get(url)
        .set("Authorization", &format!("Bearer {access}"))
        .call()
        .map_err(|e| Error::Drive(e.to_string()))?
        .into_json()
        .map_err(|e| Error::Json(e.to_string()))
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
    use std::io::Write;
    use std::net::{TcpListener, TcpStream};
    use std::thread;
    use std::time::{Duration, Instant};

    use super::*;

    const SECRET: &str = "upload_id=SESSION-SECRET";

    struct Request {
        head: String,
        body: Vec<u8>,
    }

    fn listen() -> (TcpListener, String) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        (listener, base)
    }

    fn accept(listener: &TcpListener) -> TcpStream {
        let until = Instant::now() + Duration::from_secs(10);
        loop {
            match listener.accept() {
                Ok((stream, _)) => {
                    stream.set_nonblocking(false).unwrap();
                    stream
                        .set_read_timeout(Some(Duration::from_secs(10)))
                        .unwrap();
                    return stream;
                }
                Err(_) if Instant::now() < until => thread::sleep(Duration::from_millis(5)),
                Err(e) => panic!("no connection: {e}"),
            }
        }
    }

    fn read_request(stream: &mut TcpStream) -> Request {
        let mut data = Vec::new();
        let mut buf = [0u8; 8192];
        loop {
            if let Some(end) = data.windows(4).position(|w| w == b"\r\n\r\n") {
                let head = String::from_utf8(data[..end].to_vec())
                    .unwrap()
                    .to_ascii_lowercase();
                let len: usize = head
                    .lines()
                    .find_map(|l| l.strip_prefix("content-length: "))
                    .map_or(0, |v| v.parse().unwrap());
                let body = data[end + 4..].to_vec();
                if body.len() >= len {
                    return Request { head, body };
                }
            }
            let n = stream.read(&mut buf).unwrap();
            assert!(n > 0, "connection closed mid-request");
            data.extend_from_slice(&buf[..n]);
        }
    }

    /// Answers one connection per response, then returns what it was sent.
    fn serve(listener: TcpListener, responses: Vec<String>) -> thread::JoinHandle<Vec<Request>> {
        thread::spawn(move || {
            responses
                .into_iter()
                .map(|response| {
                    let mut stream = accept(&listener);
                    let request = read_request(&mut stream);
                    stream.write_all(response.as_bytes()).unwrap();
                    request
                })
                .collect()
        })
    }

    fn reply(status: &str, location: Option<&str>, body: &str) -> String {
        let location = location.map_or(String::new(), |l| format!("Location: {l}\r\n"));
        format!(
            "HTTP/1.1 {status}\r\n{location}Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        )
    }

    fn upload(base: &str, zip: &[u8], len: u64) -> Result<DriveFile> {
        let own = format!("{base}/");
        upload_resumable(
            &format!("{base}/upload"),
            "TOKEN",
            &json!({"name": "a.zip"}),
            zip,
            len,
            |address| address.starts_with(&own),
        )
    }

    fn assert_nothing_arrived(listener: &TcpListener) {
        assert_eq!(
            listener.accept().unwrap_err().kind(),
            io::ErrorKind::WouldBlock
        );
    }

    fn assert_no_secret(error: &Error) {
        let shown = format!("{error} {error:?}");
        assert!(!shown.contains("SESSION-SECRET"), "{shown}");
        assert!(!shown.contains("TOKEN"), "{shown}");
    }

    #[test]
    fn resumable_upload_sends_the_whole_zip() {
        let zip: Vec<u8> = (0..6 * 1024 * 1024u32).map(|i| (i % 251) as u8).collect();
        let (listener, base) = listen();
        let session = format!("{base}/session?{SECRET}");
        let server = serve(
            listener,
            vec![
                reply("200 OK", Some(&session), ""),
                reply("201 Created", None, r#"{"id":"f1","name":"a.zip"}"#),
            ],
        );
        let file = upload(&base, &zip, zip.len() as u64).unwrap();
        assert_eq!(file.id, "f1");
        let requests = server.join().unwrap();

        let start = &requests[0].head;
        assert!(start.starts_with("post /upload?uploadtype=resumable http/1.1"));
        assert!(start.contains("authorization: bearer token"));
        assert!(start.contains("content-type: application/json; charset=utf-8"));
        assert!(start.contains("x-upload-content-type: application/zip"));
        assert!(start.contains(&format!("x-upload-content-length: {}", zip.len())));
        assert_eq!(requests[0].body, br#"{"name":"a.zip"}"#);

        let put = &requests[1].head;
        assert!(put.starts_with("put /session?upload_id=session-secret http/1.1"));
        assert!(put.contains("authorization: bearer token"));
        assert!(put.contains(&format!("content-length: {}", zip.len())));
        assert!(!put.contains("transfer-encoding"));
        assert!(requests[1].body == zip);
    }

    #[test]
    fn missing_location_is_an_error() {
        let (listener, base) = listen();
        let server = serve(listener, vec![reply("200 OK", None, "")]);
        let error = upload(&base, b"zip", 3).unwrap_err();
        assert!(error.to_string().contains("no upload address"));
        server.join().unwrap();
    }

    #[test]
    fn location_on_another_host_gets_nothing() {
        let (listener, base) = listen();
        let (other, other_base) = listen();
        let session = format!("{other_base}/session?{SECRET}");
        let server = serve(listener, vec![reply("200 OK", Some(&session), "")]);
        let error = upload(&base, b"zip", 3).unwrap_err();
        assert_no_secret(&error);
        server.join().unwrap();
        assert_nothing_arrived(&other);
    }

    #[test]
    fn redirects_are_not_followed() {
        for status in [
            "301 Moved Permanently",
            "302 Found",
            "303 See Other",
            "307 Temporary Redirect",
            "308 Permanent Redirect",
        ] {
            for at_put in [false, true] {
                let (listener, base) = listen();
                let (other, other_base) = listen();
                let elsewhere = format!("{other_base}/?{SECRET}");
                let mut responses = vec![reply(status, Some(&elsewhere), "")];
                if at_put {
                    let session = format!("{base}/session?{SECRET}");
                    responses.insert(0, reply("200 OK", Some(&session), ""));
                }
                let server = serve(listener, responses);
                let error = upload(&base, b"zip", 3).unwrap_err();
                assert_no_secret(&error);
                server.join().unwrap();
                assert_nothing_arrived(&other);
            }
        }
    }

    #[test]
    fn upload_errors_do_not_show_the_session_address() {
        // A refusal, a server that hangs up, and a session that cannot be reached.
        let dead = {
            let (_listener, base) = listen();
            base
        };
        for answer in [
            Some(reply("403 Forbidden", None, "")),
            Some(String::new()),
            None,
        ] {
            let (listener, base) = listen();
            let target = if answer.is_some() { &base } else { &dead };
            let session = format!("{target}/session?{SECRET}");
            let mut responses = vec![reply("200 OK", Some(&session), "")];
            responses.extend(answer);
            let server = serve(listener, responses);
            let error = upload_resumable(
                &format!("{base}/upload"),
                "TOKEN",
                &json!({}),
                &b"zip"[..],
                3,
                |_| true,
            )
            .unwrap_err();
            assert_no_secret(&error);
            server.join().unwrap();
        }
    }

    #[test]
    fn a_short_file_fails_instead_of_waiting() {
        let mut read = Vec::new();
        let error = Exact((&b"zip"[..]).take(4))
            .read_to_end(&mut read)
            .unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::UnexpectedEof);
    }

    #[test]
    fn session_address_must_be_https_on_googleapis() {
        for good in [
            "https://www.googleapis.com/upload/drive/v3/files?upload_id=x",
            "https://googleapis.com/x",
            "https://WWW.GoogleAPIs.com:443/x",
        ] {
            assert!(is_google_session(good), "{good}");
        }
        for bad in [
            "http://www.googleapis.com/x",
            "https://googleapis.com@evil.example/",
            "https://evil.example@www.googleapis.com/",
            "https://:pw@www.googleapis.com/",
            "https://evil.example/?x=.googleapis.com",
            "https://evil.example/#.googleapis.com",
            "https://evil.example\\@www.googleapis.com/",
            "https://evilgoogleapis.com/",
            "https://www.googleapis.com.evil.example/",
            "https://www.googleapis.com%2f@evil.example/",
            "https://www.googleapis.com:444/",
            "https://www.googleapis.com:80/",
            "https://www.googleapis.com:99999/",
            "//www.googleapis.com/x",
            "/upload/drive/v3/files",
            "",
        ] {
            assert!(!is_google_session(bad), "{bad}");
        }
    }

    fn page(names: &[&str], next: Option<&str>) -> ListJson {
        ListJson {
            files: names
                .iter()
                .map(|n| FileJson {
                    id: format!("id-{n}"),
                    name: (*n).to_string(),
                    created_time: String::new(),
                    description: None,
                })
                .collect(),
            next_page_token: next.map(String::from),
        }
    }

    fn file(id: &str, name: &str, description: Option<&str>) -> DriveFile {
        DriveFile {
            id: id.to_string(),
            name: name.to_string(),
            created_time: format!("time-{id}"),
            description: description.map(String::from),
        }
    }

    #[test]
    fn universes_are_grouped_at_the_last_dash() {
        let got = group_universes(&[
            // Newest, uploaded by an older version: no description.
            file("3", "aa-my-old-id-20260903T000000Z.zip", None),
            file("2", "aa-other-20260902T000000Z.zip", Some("  ")),
            file("1", "aa-my-old-id-20260901T000000Z.zip", Some("Ember Sea")),
            file("0", "notes.zip", None),
        ]);
        assert_eq!(
            got,
            vec![
                DriveUniverse {
                    file_id: "3".into(),
                    universe_id: "my-old-id".into(),
                    name: Some("Ember Sea".into()),
                    latest_id: "20260903T000000Z".into(),
                    latest_at: "time-3".into(),
                },
                DriveUniverse {
                    file_id: "2".into(),
                    universe_id: "other".into(),
                    name: None,
                    latest_id: "20260902T000000Z".into(),
                    latest_at: "time-2".into(),
                },
            ]
        );
    }

    #[test]
    fn the_universe_name_goes_up_as_a_bounded_description() {
        let meta = upload_meta("folder", "a.zip", &format!(" {} ", "é".repeat(300)));
        assert_eq!(meta["description"], "é".repeat(MAX_DESCRIPTION_CHARS));
        assert_eq!(meta["parents"][0], "folder");
    }

    #[test]
    fn list_reads_every_page_in_order() {
        let mut asked = Vec::new();
        let files = collect_zips("aa-mine-", |token| {
            asked.push(token.map(String::from));
            Ok(match token {
                None => page(&["aa-other-3.zip"], Some("p2")),
                Some(_) => page(&["aa-mine-2.zip", "aa-mine-1.zip"], None),
            })
        })
        .unwrap();
        assert_eq!(asked, [None, Some("p2".to_string())]);
        let names: Vec<_> = files.iter().map(|f| f.name.as_str()).collect();
        assert_eq!(names, ["aa-mine-2.zip", "aa-mine-1.zip"]);
    }

    #[test]
    fn list_stops_after_the_page_limit() {
        let mut calls = 0;
        let result = collect_zips("aa-mine-", |_| {
            calls += 1;
            Ok(page(&[], Some("again")))
        });
        assert!(result.is_err());
        assert_eq!(calls, MAX_LIST_PAGES);
    }

    #[test]
    fn next_page_token_is_read() {
        let list: ListJson = serde_json::from_str(r#"{"nextPageToken":"t","files":[]}"#).unwrap();
        assert_eq!(list.next_page_token.as_deref(), Some("t"));
    }

    #[test]
    fn snapshot_names_roundtrip() {
        let n = snapshot_name("uni1", "20260910T010000Z");
        assert_eq!(n, "aa-uni1-20260910T010000Z.zip");
        assert_eq!(
            parse_snapshot_id(&n, "uni1").as_deref(),
            Some("20260910T010000Z")
        );
        assert!(parse_snapshot_id(&n, "other").is_none());
        assert!(!n.contains("document"));
    }
}
