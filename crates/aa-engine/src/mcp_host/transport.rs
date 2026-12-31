//! Listeners: the Unix socket (0600), the Windows named pipe, and loopback HTTP. Each one
//! reads the connection token, then hands the stream to [`super::session`]. No grant is
//! decided here.

use super::*;

impl Control {
    pub(super) fn start(
        state: &AppState,
        config_dir: &Path,
        app: Option<&Engine>,
        http_port: Option<u16>,
    ) -> Result<Self, String> {
        fs::create_dir_all(config_dir).map_err(|err| err.to_string())?;
        let shared = Arc::new(Shared {
            open: Arc::clone(&state.open),
            write_mu: Arc::clone(&state.write_mu),
            run_kind: Arc::clone(&state.run_kind),
            diag: Arc::clone(&state.diag),
            own_writes: state.own_writes.clone(),
            config_dir: config_dir.to_path_buf(),
            app: app.cloned(),
            sessions: Mutex::new(SessionTable {
                by_id: HashMap::new(),
                all: Vec::new(),
            }),
            revoked: Mutex::new(HashSet::new()),
            perm_slots: Mutex::new(HashMap::new()),
            audit_mu: Mutex::new(()),
            #[cfg(not(target_os = "android"))]
            http_hub: Mutex::new(None),
        });
        let (stop_tx, stop_rx) = tokio::sync::watch::channel(false);
        let (ready_tx, ready_rx) = std::sync::mpsc::sync_channel(1);
        let thread_shared = Arc::clone(&shared);
        let thread = std::thread::Builder::new()
            .name("aa-mcp".into())
            .spawn(move || {
                let rt = match tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                {
                    Ok(rt) => rt,
                    Err(err) => {
                        let _ = ready_tx.send(Err(err.to_string()));
                        return;
                    }
                };
                rt.block_on(listen(thread_shared, stop_rx, ready_tx, http_port));
            })
            .map_err(|err| err.to_string())?;
        match ready_rx.recv_timeout(Duration::from_secs(5)) {
            Ok(Ok(())) => Ok(Self {
                stop: stop_tx,
                thread: Some(thread),
                shared,
                http_port,
            }),
            Ok(Err(err)) => {
                let _ = thread.join();
                Err(err)
            }
            Err(_) => {
                let _ = stop_tx.send(true);
                let _ = thread.join();
                Err("mcp listener did not start".into())
            }
        }
    }
}

pub(super) async fn listen(
    shared: Arc<Shared>,
    stop: tokio::sync::watch::Receiver<bool>,
    ready: std::sync::mpsc::SyncSender<Result<(), String>>,
    http_port: Option<u16>,
) {
    #[cfg(not(target_os = "android"))]
    let prepared = match prepare_http(http_port) {
        Ok(prepared) => prepared,
        Err(err) => {
            let _ = ready.send(Err(err));
            return;
        }
    };
    #[cfg(target_os = "android")]
    {
        let _ = http_port;
    }

    match bind_listener(&shared).await {
        Ok(listener) => {
            let _ = ready.send(Ok(()));
            #[cfg(not(target_os = "android"))]
            let http_task = prepared.map(|(tcp, port)| {
                let shared = Arc::clone(&shared);
                let stop = stop.clone();
                tokio::spawn(async move {
                    http::serve(tcp, port, shared, stop).await;
                })
            });
            let _ = accept_loop(listener, shared, stop).await;
            #[cfg(not(target_os = "android"))]
            if let Some(task) = http_task {
                task.abort();
            }
        }
        Err(err) => {
            let _ = ready.send(Err(err));
        }
    }
}

#[cfg(not(target_os = "android"))]
pub(super) fn prepare_http(
    port: Option<u16>,
) -> Result<Option<(tokio::net::TcpListener, u16)>, String> {
    let Some(port) = port else {
        return Ok(None);
    };
    let (listener, bound) = http::bind_loopback(port)?;
    if bound != port {
        return Err(format!("MCP HTTP bound port {bound} instead of {port}"));
    }
    Ok(Some((listener, port)))
}

#[cfg(unix)]
pub(super) fn set_mode_0600(path: &Path) -> Result<(), String> {
    use std::os::unix::fs::PermissionsExt;
    let mut perms = fs::metadata(path)
        .map_err(|err| err.to_string())?
        .permissions();
    perms.set_mode(0o600);
    fs::set_permissions(path, perms).map_err(|err| err.to_string())
}

pub(super) fn write_endpoint(dir: &Path, endpoint: &str) -> Result<(), String> {
    let path = dir.join("mcp-endpoint.txt");
    fs::write(&path, format!("{endpoint}\n")).map_err(|err| err.to_string())?;
    #[cfg(unix)]
    set_mode_0600(&path)?;
    Ok(())
}

pub(super) fn clear_endpoint_files(dir: &Path) {
    let _ = fs::remove_file(dir.join("mcp.sock"));
    let _ = fs::remove_file(dir.join("mcp-endpoint.txt"));
}

#[cfg(all(unix, not(target_os = "android")))]
pub(super) struct BoundListener {
    listener: tokio::net::UnixListener,
}

#[cfg(windows)]
pub(super) struct BoundListener {
    name: String,
    /// The first instance, created exclusively before the name is published.
    first: tokio::net::windows::named_pipe::NamedPipeServer,
}

/// Binds inside a fresh 0700 folder, sets 0600, then renames the socket to
/// `{config}/mcp.sock`. Another local user never sees it with umask modes.
/// The private path `{config}/.<5 hex>/s` is exactly as long as
/// `{config}/mcp.sock`, so it fits macOS's 104-byte socket path wherever the
/// public socket does.
#[cfg(all(unix, not(target_os = "android")))]
pub(super) async fn bind_listener(shared: &Shared) -> Result<BoundListener, String> {
    use std::os::unix::fs::DirBuilderExt;
    let path = shared.config_dir.join("mcp.sock");
    let mut attempt = 0;
    let private = loop {
        let name = format!(".{}", &random_hex(3)?[..5]);
        let dir = shared.config_dir.join(name);
        match fs::DirBuilder::new().mode(0o700).create(&dir) {
            Ok(()) => break dir,
            Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists && attempt < 8 => {
                attempt += 1;
            }
            Err(err) => return Err(err.to_string()),
        }
    };
    let bound = (|| -> Result<tokio::net::UnixListener, String> {
        let inner = private.join("s");
        let listener = tokio::net::UnixListener::bind(&inner).map_err(|err| err.to_string())?;
        set_mode_0600(&inner)?;
        // rename replaces an old socket in one step.
        fs::rename(&inner, &path).map_err(|err| err.to_string())?;
        Ok(listener)
    })();
    let _ = fs::remove_dir_all(&private);
    let listener = bound?;
    write_endpoint(&shared.config_dir, &path.display().to_string())?;
    Ok(BoundListener { listener })
}

/// A random pipe name, claimed as the first instance before it is written
/// to `mcp-endpoint.txt`. If another process already holds the name, this
/// fails instead of joining its pipe.
#[cfg(windows)]
pub(super) async fn bind_listener(shared: &Shared) -> Result<BoundListener, String> {
    let name = format!(
        r"\\.\pipe\authorassist-mcp-{}-{}",
        std::process::id(),
        random_hex(16)?
    );
    let first = tokio::net::windows::named_pipe::ServerOptions::new()
        .first_pipe_instance(true)
        .reject_remote_clients(true)
        .create(&name)
        .map_err(|err| err.to_string())?;
    write_endpoint(&shared.config_dir, &name)?;
    Ok(BoundListener { name, first })
}

#[cfg(not(any(windows, all(unix, not(target_os = "android")))))]
pub(super) async fn bind_listener(_shared: &Shared) -> Result<(), String> {
    Err("MCP server is desktop only".into())
}

#[cfg(all(unix, not(target_os = "android")))]
pub(super) async fn accept_loop(
    listener: BoundListener,
    shared: Arc<Shared>,
    mut stop: tokio::sync::watch::Receiver<bool>,
) -> Result<(), String> {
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
            accepted = listener.listener.accept() => {
                match accepted {
                    Ok((stream, _)) => spawn_unix(stream, &shared),
                    Err(err) => {
                        shared.diag.warn("mcp", &format!("mcp accept: {err}"));
                        break;
                    }
                }
            }
        }
    }
    Ok(())
}

#[cfg(windows)]
pub(super) async fn accept_loop(
    listener: BoundListener,
    shared: Arc<Shared>,
    mut stop: tokio::sync::watch::Receiver<bool>,
) -> Result<(), String> {
    // The name is random and its first instance was created exclusively. The
    // next instance is created before a connected one is handed off, so the
    // name is never free. Remote clients are rejected. The DACL is the Windows
    // default (read for Everyone); a reader cannot send the token. A
    // user-only DACL needs `unsafe` and is an open decision (v1-design DD1).
    // Windows is not a CI target; the Unix socket is the tested path.
    let name = listener.name;
    let mut server = listener.first;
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
            accepted = server.connect() => {
                if let Err(err) = accepted {
                    shared.diag.warn("mcp", &format!("mcp accept: {err}"));
                    break;
                }
                let next = match tokio::net::windows::named_pipe::ServerOptions::new()
                    .reject_remote_clients(true)
                    .create(&name)
                {
                    Ok(next) => next,
                    Err(err) => {
                        shared.diag.warn("mcp", &format!("mcp pipe: {err}"));
                        break;
                    }
                };
                let connected = std::mem::replace(&mut server, next);
                spawn_pipe(connected, &shared);
            }
        }
    }
    Ok(())
}

#[cfg(not(any(windows, all(unix, not(target_os = "android")))))]
pub(super) async fn accept_loop(
    listener: (),
    shared: Arc<Shared>,
    stop: tokio::sync::watch::Receiver<bool>,
) -> Result<(), String> {
    let _ = (listener, shared, stop);
    Ok(())
}

#[cfg(all(unix, not(target_os = "android")))]
pub(super) fn spawn_unix(stream: tokio::net::UnixStream, shared: &Arc<Shared>) {
    let (id_tx, id_rx) = tokio::sync::oneshot::channel();
    let shared_task = Arc::clone(shared);
    let task = tokio::spawn(async move {
        let (read, write) = stream.into_split();
        serve_io(tokio::io::BufReader::new(read), write, shared_task, id_tx).await;
    });
    track(shared, task.abort_handle(), id_rx);
}

#[cfg(windows)]
pub(super) fn spawn_pipe(
    stream: tokio::net::windows::named_pipe::NamedPipeServer,
    shared: &Arc<Shared>,
) {
    let (id_tx, id_rx) = tokio::sync::oneshot::channel();
    let shared_task = Arc::clone(shared);
    let task = tokio::spawn(async move {
        let (read, write) = tokio::io::split(stream);
        serve_io(tokio::io::BufReader::new(read), write, shared_task, id_tx).await;
    });
    track(shared, task.abort_handle(), id_rx);
}

#[cfg(not(target_os = "android"))]
pub(super) fn track(
    shared: &Arc<Shared>,
    abort: tokio::task::AbortHandle,
    id_rx: tokio::sync::oneshot::Receiver<String>,
) {
    if let Ok(mut sessions) = shared.sessions.lock() {
        sessions.all.push(abort.clone());
    }
    let shared = Arc::clone(shared);
    tokio::spawn(async move {
        let Ok(id) = id_rx.await else {
            return;
        };
        let abort_now = shared
            .revoked
            .lock()
            .unwrap_or_else(|err| err.into_inner())
            .contains(&id);
        if let Ok(mut sessions) = shared.sessions.lock() {
            sessions.by_id.entry(id).or_default().push(abort.clone());
        }
        if abort_now {
            abort.abort();
        }
    });
}

#[cfg(not(target_os = "android"))]
pub(super) async fn serve_io<R, W>(
    mut reader: tokio::io::BufReader<R>,
    write: W,
    shared: Arc<Shared>,
    id_tx: tokio::sync::oneshot::Sender<String>,
) where
    R: tokio::io::AsyncRead + Unpin + Send + 'static,
    W: tokio::io::AsyncWrite + Unpin + Send + 'static,
{
    let Some(token) = read_token(&mut reader).await else {
        return;
    };
    let Some(conn) = authenticate(&shared, &token) else {
        shared.diag.warn("mcp", "rejected mcp connection");
        return;
    };
    if shared
        .revoked
        .lock()
        .unwrap_or_else(|err| err.into_inner())
        .contains(&conn.id)
    {
        return;
    }
    let server = build_server(&shared, &conn);
    let slot = server.permissions_handle();
    let _perms = PermRegistration::new(&shared, &conn.id, Arc::clone(&slot));
    let _ = id_tx.send(conn.id.clone());
    if let Err(err) = server.run_connection((reader, write)).await {
        shared
            .diag
            .warn("mcp", &format!("mcp session ended: {err}"));
    }
}

#[cfg(not(target_os = "android"))]
pub(super) async fn read_token<R>(reader: &mut R) -> Option<String>
where
    R: tokio::io::AsyncRead + Unpin,
{
    use tokio::io::AsyncReadExt;
    let mut buf = Vec::new();
    let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
    loop {
        let left = deadline.saturating_duration_since(tokio::time::Instant::now());
        if left.is_zero() {
            return None;
        }
        let mut byte = [0u8; 1];
        match tokio::time::timeout(left, reader.read(&mut byte)).await {
            Ok(Ok(1)) => {
                if byte[0] == b'\n' {
                    break;
                }
                if byte[0] != b'\r' {
                    buf.push(byte[0]);
                }
                if buf.len() > TOKEN_LINE_MAX {
                    return None;
                }
            }
            _ => return None,
        }
    }
    let token = String::from_utf8(buf).ok()?;
    if token.is_empty() {
        None
    } else {
        Some(token)
    }
}
