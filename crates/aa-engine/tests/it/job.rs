//! A Rig job's lifecycle through the registry: a Workshop turn against a local
//! OpenAI-compatible endpoint that answers with text.

use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::{json, Value};

use crate::Harness;

/// Answers every chat request with one streamed text reply. Returns the base URL and a count
/// of requests served.
fn fake_model() -> (String, Arc<AtomicUsize>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let served = Arc::new(AtomicUsize::new(0));
    let count = Arc::clone(&served);
    std::thread::spawn(move || {
        for sock in listener.incoming() {
            let Ok(mut sock) = sock else { continue };
            let _ = sock.set_read_timeout(Some(Duration::from_secs(20)));
            let mut buf = Vec::new();
            let mut tmp = [0u8; 8192];
            // Read the head, then the body by Content-Length.
            let body_len = loop {
                let n = sock.read(&mut tmp).unwrap_or(0);
                if n == 0 {
                    break None;
                }
                buf.extend_from_slice(&tmp[..n]);
                if let Some(end) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                    let head = String::from_utf8_lossy(&buf[..end]).to_lowercase();
                    let len = head
                        .lines()
                        .find_map(|l| l.strip_prefix("content-length:"))
                        .and_then(|v| v.trim().parse::<usize>().ok())
                        .unwrap_or(0);
                    break Some((end + 4, len));
                }
            };
            let Some((start, len)) = body_len else {
                continue;
            };
            while buf.len() < start + len {
                let n = sock.read(&mut tmp).unwrap_or(0);
                if n == 0 {
                    break;
                }
                buf.extend_from_slice(&tmp[..n]);
            }
            count.fetch_add(1, Ordering::SeqCst);
            let chunk = |delta: Value, finish: Value| {
                json!({
                    "id": "chatcmpl-1",
                    "object": "chat.completion.chunk",
                    "created": 0,
                    "model": "local-model",
                    "choices": [{"index": 0, "delta": delta, "finish_reason": finish}]
                })
            };
            let body = format!(
                "data: {}\n\ndata: {}\n\ndata: [DONE]\n\n",
                chunk(
                    json!({"role": "assistant", "content": "Mara fits the harbor."}),
                    Value::Null
                ),
                chunk(json!({}), json!("stop")),
            );
            let head = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                body.len()
            );
            let _ = sock.write_all(head.as_bytes());
            let _ = sock.write_all(body.as_bytes());
        }
    });
    (format!("http://127.0.0.1:{port}/v1"), served)
}

#[test]
fn a_workshop_job_runs_to_its_end_and_releases_the_run_lock() {
    let h = Harness::new("job");
    h.call("universe_create", json!({"name": "Ember Sea"}));
    let (base, served) = fake_model();
    h.call(
        "settings_provider_set",
        json!({"config": {
            "provider": "custom",
            "modelId": "local-model",
            "baseUrl": base,
            "apiFamily": "openai-completions"
        }}),
    );
    h.engine.events().drain();

    let started = h.call(
        "job_start",
        json!({"spec": {
            "job": "workshop",
            "model": {"provider": "custom", "id": "local-model"},
            "input": {"type": "workshop", "userMessage": "Does Mara fit the harbor?"}
        }}),
    );
    let job_id = started["id"].as_str().unwrap().to_owned();
    assert!(!job_id.is_empty());

    // A second job waits for this one.
    let busy = h.fails(
        "job_start",
        json!({"spec": {
            "job": "workshop",
            "model": {"provider": "custom", "id": "local-model"},
            "input": {"type": "workshop", "userMessage": "Again?"}
        }}),
    );
    assert_eq!(busy, "job-running");
    let staged = || {
        std::fs::read_dir(h.scratch.path().join("config/sessions-staging"))
            .unwrap()
            .count()
    };
    assert_eq!(staged(), 1, "the refused job left no transcript");

    let deadline = Instant::now() + Duration::from_secs(60);
    let mut events = Vec::new();
    loop {
        events.extend(h.engine.events().drain());
        if events.iter().any(|e| e.name == "job:ended") {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "the job did not end: {:?}",
            events.iter().map(|e| &e.name).collect::<Vec<_>>()
        );
        h.engine.events().wait(Duration::from_millis(200));
    }
    assert!(served.load(Ordering::SeqCst) >= 1, "the model was asked");

    let job_events: Vec<&Value> = events
        .iter()
        .filter(|e| e.name == "job:event")
        .map(|e| &e.payload)
        .collect();
    assert!(
        job_events.iter().all(|e| e["jobId"] == job_id),
        "every job event names the job"
    );
    let end = job_events
        .iter()
        .find(|e| e["type"] == "job_end")
        .expect("a job_end event");
    assert_ne!(end["reason"], "failed", "{end}");
    let ended = events.iter().find(|e| e.name == "job:ended").unwrap();
    assert_eq!(ended.payload["id"], job_id);

    // The transcript is in the universe, and only there.
    assert_eq!(staged(), 0);
    let root = h.call("universe_current", Value::Null);
    let root = std::path::Path::new(root["path"].as_str().unwrap());
    let kept = std::fs::read_to_string(root.join(format!("chats/{job_id}.jsonl"))).unwrap();
    assert!(kept.contains("job_end"), "{kept}");

    let status = h.call("job_status", Value::Null);
    assert_eq!(status["running"], false, "{status}");
    let kinds: Vec<&Value> = events
        .iter()
        .filter(|e| e.name == "run:kind")
        .map(|e| &e.payload)
        .collect();
    assert_eq!(kinds.first(), Some(&&json!("job")), "{kinds:?}");
    assert_eq!(kinds.last(), Some(&&json!("idle")), "{kinds:?}");
}
