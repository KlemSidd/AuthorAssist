//! Loopback Streamable HTTP for the desktop MCP host.
//!
//! The listener binds `127.0.0.1` only. Config cannot name another address.
//! Every request is checked for `Host`, `Origin`, and `Authorization: Bearer`
//! before it reaches `rmcp`.

use std::collections::HashMap;
use std::convert::Infallible;
use std::io;
use std::net::{Ipv4Addr, SocketAddr, TcpListener as StdTcpListener};
use std::sync::{Arc, Mutex};

use aa_mcp_server::McpServer;
use bytes::Bytes;
use http::header::{AUTHORIZATION, CONTENT_TYPE, HOST, ORIGIN, WWW_AUTHENTICATE};
use http::{HeaderValue, Request, Response, StatusCode};
use http_body_util::combinators::BoxBody;
use http_body_util::{BodyExt, Full};
use hyper::body::Incoming;
use hyper::service::service_fn;
use hyper_util::rt::TokioIo;
use rmcp::transport::streamable_http_server::session::local::LocalSessionManager;
use rmcp::transport::streamable_http_server::tower::{
    StreamableHttpServerConfig, StreamableHttpService,
};
use tokio_util::sync::CancellationToken;
use tower_service::Service as TowerService;

use super::{
    authenticate, build_server, connection_by_id, PermRegistration, Shared, StoredConnection,
};

type HttpBody = BoxBody<Bytes, Infallible>;
type HttpResponse = Response<HttpBody>;
type ConnHttp = StreamableHttpService<McpServer, LocalSessionManager>;

/// Lowest port `settings.flags.json` may store. Privileged ports stay closed.
pub fn configured_port(port: u16) -> Option<u16> {
    if port < 1024 {
        None
    } else {
        Some(port)
    }
}

/// The only address this listener can use.
pub fn bind_addr(port: u16) -> SocketAddr {
    SocketAddr::from((Ipv4Addr::LOCALHOST, port))
}

/// Bind `127.0.0.1`. `port` 0 is for tests; saved flags reject it.
pub fn bind_loopback(port: u16) -> Result<(tokio::net::TcpListener, u16), String> {
    let listener = StdTcpListener::bind(bind_addr(port)).map_err(|err| err.to_string())?;
    listener
        .set_nonblocking(true)
        .map_err(|err| err.to_string())?;
    let local = listener.local_addr().map_err(|err| err.to_string())?;
    if local.ip() != Ipv4Addr::LOCALHOST {
        return Err("MCP HTTP refused a non-loopback bind".into());
    }
    let bound = local.port();
    let listener = tokio::net::TcpListener::from_std(listener).map_err(|err| err.to_string())?;
    Ok((listener, bound))
}

struct ConnService {
    cancel: CancellationToken,
    service: ConnHttp,
    /// Keeps permission slots alive for `publish_tools` on this connection.
    _regs: Arc<Mutex<Vec<PermRegistration>>>,
}

impl Drop for ConnService {
    fn drop(&mut self) {
        self.cancel.cancel();
    }
}

pub struct Hub {
    port: u16,
    services: Mutex<HashMap<String, ConnService>>,
}

impl Hub {
    fn service_for(&self, shared: &Arc<Shared>, conn: &StoredConnection) -> ConnHttp {
        let mut services = self.services.lock().unwrap_or_else(|err| err.into_inner());
        if let Some(existing) = services.get(&conn.id) {
            return existing.service.clone();
        }
        let cancel = CancellationToken::new();
        let regs = Arc::new(Mutex::new(Vec::new()));
        let service = connection_service(shared, &conn.id, &regs, cancel.clone(), self.port);
        services.insert(
            conn.id.clone(),
            ConnService {
                cancel,
                service: service.clone(),
                _regs: regs,
            },
        );
        service
    }
}

fn connection_service(
    shared: &Arc<Shared>,
    id: &str,
    regs: &Arc<Mutex<Vec<PermRegistration>>>,
    cancel: CancellationToken,
    port: u16,
) -> ConnHttp {
    let shared = Arc::clone(shared);
    let id = id.to_string();
    let regs = Arc::clone(regs);
    let config = StreamableHttpServerConfig::default()
        .with_allowed_hosts([format!("127.0.0.1:{port}"), format!("localhost:{port}")])
        .with_allowed_origins([
            format!("http://127.0.0.1:{port}"),
            format!("http://localhost:{port}"),
        ])
        .with_cancellation_token(cancel.child_token());
    StreamableHttpService::new(
        move || {
            if shared
                .revoked
                .lock()
                .unwrap_or_else(|err| err.into_inner())
                .contains(&id)
            {
                return Err(io::Error::new(
                    io::ErrorKind::NotFound,
                    "connection is revoked",
                ));
            }
            let conn = connection_by_id(&shared, &id)
                .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "connection is gone"))?;
            let server = build_server(&shared, &conn);
            let slot = server.permissions_handle();
            if let Ok(mut guard) = regs.lock() {
                guard.push(PermRegistration::new(&shared, &id, slot));
            }
            Ok(server)
        },
        Arc::new(LocalSessionManager::default()),
        config,
    )
}

pub async fn serve(
    listener: tokio::net::TcpListener,
    port: u16,
    shared: Arc<Shared>,
    mut stop: tokio::sync::watch::Receiver<bool>,
) {
    let hub = Arc::new(Hub {
        port,
        services: Mutex::new(HashMap::new()),
    });
    if let Ok(mut slot) = shared.http_hub.lock() {
        *slot = Some(Arc::clone(&hub));
    }
    loop {
        if *stop.borrow() {
            break;
        }
        tokio::select! {
            changed = stop.changed() => {
                if changed.is_err() || *stop.borrow() {
                    break;
                }
            }
            accepted = listener.accept() => {
                let Ok((stream, _)) = accepted else {
                    break;
                };
                let hub = Arc::clone(&hub);
                let shared = Arc::clone(&shared);
                tokio::spawn(async move {
                    let gate_hub = Arc::clone(&hub);
                    let gate_shared = Arc::clone(&shared);
                    let service = service_fn(move |req: Request<Incoming>| {
                        let hub = Arc::clone(&gate_hub);
                        let shared = Arc::clone(&gate_shared);
                        async move { gate(req, &hub, &shared).await }
                    });
                    let io = TokioIo::new(stream);
                    if let Err(err) = hyper::server::conn::http1::Builder::new()
                        .serve_connection(io, service)
                        .await
                    {
                        shared
                            .diag
                            .warn("mcp", &format!("mcp http connection: {err}"));
                    }
                });
            }
        }
    }
    if let Ok(mut slot) = shared.http_hub.lock() {
        if slot
            .as_ref()
            .is_some_and(|current| Arc::ptr_eq(current, &hub))
        {
            *slot = None;
        }
    }
}

pub fn forget(shared: &Shared, id: &str) {
    let hub = {
        let Ok(slot) = shared.http_hub.lock() else {
            return;
        };
        let Some(hub) = slot.as_ref() else {
            return;
        };
        Arc::clone(hub)
    };
    let Ok(mut services) = hub.services.lock() else {
        return;
    };
    services.remove(id);
}

async fn gate(
    req: Request<Incoming>,
    hub: &Hub,
    shared: &Arc<Shared>,
) -> Result<HttpResponse, Infallible> {
    if req.uri().path() != "/mcp" {
        return Ok(plain(StatusCode::NOT_FOUND, "Not found"));
    }
    let Some(host) = header_str(req.headers(), &HOST) else {
        return Ok(plain(StatusCode::BAD_REQUEST, "Host is required"));
    };
    if !host_allowed(host, hub.port) {
        return Ok(plain(StatusCode::FORBIDDEN, "Host is not allowed"));
    }
    if let Some(origin) = header_str(req.headers(), &ORIGIN) {
        if !origin_allowed(origin, hub.port) {
            return Ok(plain(StatusCode::FORBIDDEN, "Origin is not allowed"));
        }
    }
    let Some(token) = header_str(req.headers(), &AUTHORIZATION).and_then(bearer_token) else {
        return Ok(unauthorized());
    };
    let Some(conn) = authenticate(shared, token) else {
        return Ok(unauthorized());
    };
    if shared
        .revoked
        .lock()
        .unwrap_or_else(|err| err.into_inner())
        .contains(&conn.id)
    {
        return Ok(unauthorized());
    }
    let mut service = hub.service_for(shared, &conn);
    match TowerService::call(&mut service, req).await {
        Ok(response) => Ok(response),
        Err(err) => match err {},
    }
}

fn header_str<'a>(headers: &'a http::HeaderMap, name: &http::HeaderName) -> Option<&'a str> {
    headers.get(name)?.to_str().ok()
}

fn host_allowed(value: &str, port: u16) -> bool {
    let value = value.trim();
    value.eq_ignore_ascii_case(&format!("127.0.0.1:{port}"))
        || value.eq_ignore_ascii_case(&format!("localhost:{port}"))
}

fn origin_allowed(value: &str, port: u16) -> bool {
    let value = value.trim();
    value.eq_ignore_ascii_case(&format!("http://127.0.0.1:{port}"))
        || value.eq_ignore_ascii_case(&format!("http://localhost:{port}"))
}

/// `Authorization: Bearer <token>` with one space and no extra token text.
fn bearer_token(value: &str) -> Option<&str> {
    let (scheme, token) = value.split_once(' ')?;
    if !scheme.eq_ignore_ascii_case("bearer")
        || token.is_empty()
        || token.contains(char::is_whitespace)
    {
        return None;
    }
    Some(token)
}

fn plain(status: StatusCode, message: &'static str) -> HttpResponse {
    let body = Full::new(Bytes::from_static(message.as_bytes()))
        .map_err(|err: Infallible| match err {})
        .boxed();
    let mut response = Response::new(body);
    *response.status_mut() = status;
    response.headers_mut().insert(
        CONTENT_TYPE,
        HeaderValue::from_static("text/plain; charset=utf-8"),
    );
    response
}

fn unauthorized() -> HttpResponse {
    let mut response = plain(StatusCode::UNAUTHORIZED, "Bearer token required");
    response
        .headers_mut()
        .insert(WWW_AUTHENTICATE, HeaderValue::from_static("Bearer"));
    response
}

#[cfg(test)]
mod tests {
    use std::net::{Ipv4Addr, SocketAddr};

    use super::*;
    use aa_ipc::FeatureFlags;
    use serde::Deserialize;

    /// Parsed listen config. An unknown field, including a bind address, is an error.
    #[derive(Debug, Deserialize)]
    #[serde(deny_unknown_fields)]
    struct HttpListenConfig {
        port: u16,
    }

    impl HttpListenConfig {
        fn bind_addr(&self) -> SocketAddr {
            super::bind_addr(self.port)
        }
    }

    #[tokio::test]
    async fn loopback_bind_is_localhost_and_not_unspecified() {
        let (listener, port) = bind_loopback(0).unwrap();
        let addr = listener.local_addr().unwrap();
        assert_ne!(port, 0);
        assert_eq!(addr.port(), port);
        assert_eq!(addr.ip(), Ipv4Addr::LOCALHOST);
        assert!(addr.ip().is_loopback());
        assert!(!addr.ip().is_unspecified());
    }

    #[test]
    fn config_cannot_name_a_bind_address() {
        let err = serde_json::from_str::<HttpListenConfig>(r#"{"port":8756,"bind":"0.0.0.0"}"#)
            .unwrap_err();
        let text = err.to_string();
        assert!(text.contains("bind") || text.contains("unknown"), "{text}");

        let flags: FeatureFlags =
            serde_json::from_str(r#"{"mcpServerHttp":true,"mcpHttpPort":8756,"bind":"0.0.0.0"}"#)
                .unwrap();
        assert!(flags.mcp_server_http);
        assert_eq!(flags.mcp_http_port, 8756);
        assert_eq!(bind_addr(flags.mcp_http_port).ip(), Ipv4Addr::LOCALHOST);
        assert_ne!(bind_addr(flags.mcp_http_port).ip(), Ipv4Addr::UNSPECIFIED);

        let parsed: HttpListenConfig = serde_json::from_str(r#"{"port":8756}"#).unwrap();
        assert_eq!(parsed.bind_addr(), bind_addr(8756));
        assert!(configured_port(0).is_none());
        assert!(configured_port(1023).is_none());
        assert_eq!(configured_port(1024), Some(1024));
        assert_eq!(configured_port(8756), Some(8756));
    }
}
