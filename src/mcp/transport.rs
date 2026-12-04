//! Loopback socket in the GUI client and the stdio bridge that talks to it.

use std::{
    fs,
    io::{self, BufRead, BufReader, Read, Write as _},
    net::{TcpListener, TcpStream},
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
    time::{Duration, Instant},
};

use anyhow::{Context as _, Result};

use super::protocol::{self, Envelope};
use crate::config::Mcp;

/// Bounds on what a local peer can hold open before and after it proves it knows the token.
#[derive(Clone, Copy)]
struct Limits {
    connections: usize,
    greeting: Duration,
    frame: u64,
}

const LIMITS: Limits = Limits {
    connections: 16,
    greeting: Duration::from_secs(5),
    frame: 1 << 20,
};

/// Who serves the graphs on this machine: every app process holds it shared, so app windows coexist
/// as before, and the dev server holds it exclusively, so neither starts beside the other.
///
/// The operating system releases the lock with the process, so a crash leaves nothing to clean up.
/// `Ok(None)` means the other side holds it.
pub fn claim(exclusive: bool) -> Result<Option<fs::File>> {
    let path = crate::paths::dirs()
        .context("No app config directory")?
        .config_dir()
        .join("mcp.lock");
    claim_at(&path, exclusive)
}

fn claim_at(path: &std::path::Path, exclusive: bool) -> Result<Option<fs::File>> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let file = fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        // Some file systems (NFSv4) grant a shared lock only to a readable handle.
        .read(true)
        .write(true)
        .open(path)
        .with_context(|| format!("Cannot open {}", path.display()))?;
    let locked = if exclusive {
        file.try_lock()
    } else {
        file.try_lock_shared()
    };
    match locked {
        Ok(()) => Ok(Some(file)),
        Err(fs::TryLockError::WouldBlock) => Ok(None),
        Err(fs::TryLockError::Error(error)) => {
            Err(error).with_context(|| format!("Cannot lock {}", path.display()))
        }
    }
}

/// Where the client writes the loopback endpoint (address + one-time token).
pub fn endpoint_path() -> Option<PathBuf> {
    Some(crate::paths::dirs()?.config_dir().join("mcp-endpoint"))
}

/// A running listener, with what is needed to take it down again.
///
/// Dropping the handle without stopping would leave the port held until the process ends, which is
/// why the settings restart through [`Server::stop`] rather than by starting a second one.
pub struct Server {
    address: std::net::SocketAddr,
    /// The file a bridge follows, kept so a live server can republish after another process clobbers
    /// it. A dev server that starts before the app writes its own address here, then exits; without
    /// a re-publish the app would keep listening on a different port while bridges follow the dead
    /// one and silently become a second writer (ADR-0014's single-writer rule broken).
    endpoint: PathBuf,
    salt: String,
    credential: String,
    stop: Arc<AtomicBool>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl Server {
    /// The address actually bound, which is not the chosen port when that one was taken.
    pub fn address(&self) -> std::net::SocketAddr {
        self.address
    }

    /// Rewrite the endpoint file with this server's live address and proof.
    ///
    /// Idempotent: a bridge that read the endpoint before the rewrite still holds a credential that
    /// this server accepts, because the salt and the derived proof do not change. Callers use this
    /// to repair an endpoint left behind by a process that no longer listens.
    pub fn republish(&self) -> Result<()> {
        write_endpoint(&self.endpoint, self.address, &self.salt, &self.credential)
    }

    /// Close the socket and wait for the accept loop to end, so its port is free.
    pub fn stop(mut self) {
        self.stop.store(true, Ordering::Release);
        // The accept thread sits in a blocking accept; a connection to ourselves is what returns
        // from it, and the loop notices the flag before serving anything.
        let _ = TcpStream::connect(self.address);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// Start the loopback socket. Each connection is relayed into `queue` and waits for one reply.
///
/// A server that is switched off in the settings does not listen, and leaves no endpoint file
/// behind for a bridge to follow into a closed port. Starting again is how a changed port or token
/// takes effect: the caller stops the old [`Server`] first.
pub fn start(queue: async_channel::Sender<Envelope>, settings: &Mcp) -> Result<Option<Server>> {
    let path = endpoint_path().context("No app config directory")?;
    start_at(&path, queue, settings)
}

fn start_at(
    path: &std::path::Path,
    queue: async_channel::Sender<Envelope>,
    settings: &Mcp,
) -> Result<Option<Server>> {
    if !settings.enabled {
        // A stale endpoint would send bridges to a port nothing listens on.
        let _ = fs::remove_file(path);
        return Ok(None);
    }
    let listener = bind(settings)?;
    let address = listener.local_addr()?;
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    // The secret never reaches the file: what a client is given is a proof bound to this launch,
    // so a credential captured from a stale endpoint is useless once the app restarts.
    let secret = settings
        .token()
        .map_or_else(|| uuid::Uuid::new_v4().to_string(), str::to_owned);
    let salt = uuid::Uuid::new_v4().to_string();
    let credential = proof(&secret, &salt);
    write_endpoint(path, address, &salt, &credential)?;
    let stop = Arc::new(AtomicBool::new(false));
    let serving = stop.clone();
    let server_credential = credential.clone();
    let thread = std::thread::spawn(move || serve(listener, credential, queue, LIMITS, serving));
    Ok(Some(Server {
        address,
        endpoint: path.to_owned(),
        salt,
        credential: server_credential,
        stop,
        thread: Some(thread),
    }))
}

/// The port the user chose, or a free one.
///
/// A chosen port can be taken by something else; a client listening somewhere unexpected is better
/// than one not listening at all, so a failure falls back rather than closing the server.
fn bind(settings: &Mcp) -> Result<TcpListener> {
    let ephemeral = || TcpListener::bind("127.0.0.1:0").context("Cannot bind the MCP socket");
    match settings.port() {
        None => ephemeral(),
        Some(port) => TcpListener::bind(("127.0.0.1", port)).or_else(|error| {
            eprintln!("MCP port {port} is unavailable ({error}); listening on a free port instead");
            ephemeral()
        }),
    }
}

fn write_endpoint(
    path: &std::path::Path,
    address: std::net::SocketAddr,
    salt: &str,
    credential: &str,
) -> Result<()> {
    let mut file = fs::File::create(path)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        fs::set_permissions(path, fs::Permissions::from_mode(0o600))?;
    }
    writeln!(file, "{}:{}", address.ip(), address.port())?;
    writeln!(file, "{salt}")?;
    writeln!(file, "{credential}")?;
    Ok(())
}

/// HMAC-SHA256 of `salt` under `secret`, so a captured credential cannot be turned into the token.
///
/// Derived per launch rather than stored: a bridge that finds a stale endpoint file learns a
/// credential that names a server which is no longer running, and the next launch answers to a
/// different one even when the configured token never changes.
fn proof(secret: &str, salt: &str) -> String {
    use sha2::{Digest as _, Sha256};

    let mut key = [0u8; 64];
    if secret.len() > 64 {
        key[..32].copy_from_slice(&Sha256::digest(secret.as_bytes()));
    } else {
        key[..secret.len()].copy_from_slice(secret.as_bytes());
    }
    let mut inner = Sha256::new();
    inner.update(key.map(|byte| byte ^ 0x36));
    inner.update(salt.as_bytes());
    let inner = inner.finalize();
    let mut outer = Sha256::new();
    outer.update(key.map(|byte| byte ^ 0x5c));
    outer.update(inner);
    hex::encode(outer.finalize())
}

fn serve(
    listener: TcpListener,
    credential: String,
    queue: async_channel::Sender<Envelope>,
    limits: Limits,
    stop: Arc<AtomicBool>,
) {
    let active = Arc::new(AtomicUsize::new(0));
    loop {
        if stop.load(Ordering::Acquire) {
            return;
        }
        let Ok((stream, _)) = listener.accept() else {
            return;
        };
        let Some(slot) = Slot::take(&active, limits.connections) else {
            continue;
        };
        let credential = credential.clone();
        let queue = queue.clone();
        let stop = stop.clone();
        let _ = std::thread::Builder::new().spawn(move || {
            serve_one(&stream, &credential, queue, limits, &stop);
            drop(slot);
        });
    }
}

/// One admitted connection; dropping it frees the slot.
struct Slot(Arc<AtomicUsize>);

impl Slot {
    fn take(active: &Arc<AtomicUsize>, limit: usize) -> Option<Self> {
        active
            .try_update(Ordering::AcqRel, Ordering::Acquire, |n| {
                (n < limit).then_some(n + 1)
            })
            .ok()?;
        Some(Self(active.clone()))
    }
}

impl Drop for Slot {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::AcqRel);
    }
}

/// Socket reads that fail once `deadline` passes, however slowly the peer trickles bytes.
struct Timed<'a> {
    stream: &'a TcpStream,
    deadline: Option<Instant>,
}

impl Read for Timed<'_> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if let Some(deadline) = self.deadline {
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return Err(io::ErrorKind::TimedOut.into());
            }
            self.stream.set_read_timeout(Some(left))?;
        }
        self.stream.read(buf)
    }
}

/// One newline-terminated frame of at most `limit` bytes; `None` on EOF, error or an oversized frame.
fn read_frame(reader: &mut impl BufRead, limit: u64) -> Option<String> {
    let mut line = String::new();
    reader.take(limit).read_line(&mut line).ok()?;
    line.ends_with('\n').then_some(line)
}

fn serve_one(
    mut stream: &TcpStream,
    credential: &str,
    queue: async_channel::Sender<Envelope>,
    limits: Limits,
    stop: &AtomicBool,
) {
    let mut reader = BufReader::new(Timed {
        stream,
        deadline: Some(Instant::now() + limits.greeting),
    });
    let greeting = read_frame(&mut reader, credential.len() as u64 + 2);
    if greeting.as_deref().map(str::trim) != Some(credential) {
        return;
    }
    reader.get_mut().deadline = None;
    if stream.set_read_timeout(None).is_err() {
        return;
    }
    while let Some(line) = read_frame(&mut reader, limits.frame) {
        // A connection admitted before the server was switched off keeps its socket, so the check
        // has to happen per request or the change would not take effect until the client left.
        if stop.load(Ordering::Acquire) {
            return;
        }
        let value = match serde_json::from_str::<serde_json::Value>(line.trim()) {
            Ok(value) => value,
            Err(_) => return,
        };
        let request = match protocol::parse(&value) {
            Ok(request) => request,
            Err(error) => {
                let response = protocol::failure(
                    &value.get("id").cloned().unwrap_or(serde_json::Value::Null),
                    -32600,
                    &error.to_string(),
                );
                let _ = writeln!(stream, "{}", response);
                continue;
            }
        };
        let (reply, answers) = async_channel::bounded(1);
        if queue.send_blocking(Envelope { request, reply }).is_err() {
            return;
        }
        match answers.recv_blocking() {
            Ok(response) => {
                if writeln!(stream, "{response}").is_err() {
                    return;
                }
            }
            Err(_) => return,
        }
    }
}

/// Stdio front end for the MCP server running inside the GUI client.
pub fn bridge() {
    let Some(path) = endpoint_path() else {
        eprintln!("No app config directory for MCP");
        return;
    };
    let Ok(endpoint) = fs::read_to_string(path) else {
        eprintln!("Logseq Todo is not running with MCP enabled");
        return;
    };
    let mut lines = endpoint.lines();
    let (Some(address), Some(_salt), Some(credential)) = (lines.next(), lines.next(), lines.next())
    else {
        eprintln!("MCP endpoint is incomplete");
        return;
    };
    let Ok(mut stream) = TcpStream::connect(address) else {
        eprintln!("Cannot reach the Logseq Todo MCP server");
        return;
    };
    let mut reader = BufReader::new(match stream.try_clone() {
        Ok(stream) => stream,
        Err(error) => {
            eprintln!("MCP bridge: {error}");
            return;
        }
    });
    if writeln!(stream, "{credential}").is_err() {
        return;
    }
    let mut response = String::new();
    for line in std::io::stdin().lock().lines() {
        let Ok(line) = line else { return };
        if writeln!(stream, "{line}").is_err() {
            return;
        }
        response.clear();
        match reader.read_line(&mut response) {
            Ok(0) | Err(_) => return,
            Ok(_) => {
                print!("{response}");
                let _ = std::io::stdout().flush();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::{
        io::{BufRead as _, BufReader, Read as _, Write as _},
        net::{Shutdown, SocketAddr, TcpListener, TcpStream},
        sync::{
            Arc,
            atomic::{AtomicBool, Ordering},
        },
        time::Duration,
    };

    use super::{Limits, Mcp, claim_at, protocol, serve, start_at};

    const LIMITS: Limits = Limits {
        connections: 1,
        greeting: Duration::from_millis(100),
        frame: 256,
    };
    const DISCOVER: &str = r#"{"jsonrpc":"2.0","id":1,"method":"server/discover"}"#;

    fn server() -> (SocketAddr, String) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let token = uuid::Uuid::new_v4().to_string();
        let (queue, incoming) = async_channel::unbounded::<super::Envelope>();
        std::thread::spawn(move || {
            while let Ok(envelope) = incoming.recv_blocking() {
                let _ = envelope
                    .reply
                    .send_blocking(protocol::direct_response(&envelope.request));
            }
        });
        let served = token.clone();
        let stop = Arc::new(AtomicBool::new(false));
        std::thread::spawn(move || serve(listener, served, queue, LIMITS, stop));
        (address, token)
    }

    fn connect(address: SocketAddr) -> TcpStream {
        let stream = TcpStream::connect(address).unwrap();
        stream
            .set_read_timeout(Some(Duration::from_secs(5)))
            .unwrap();
        stream
    }

    fn authenticated(address: SocketAddr, token: &str) -> (TcpStream, BufReader<TcpStream>) {
        let mut stream = connect(address);
        writeln!(stream, "{token}").unwrap();
        let reader = BufReader::new(stream.try_clone().unwrap());
        (stream, reader)
    }

    fn ask(stream: &mut TcpStream, reader: &mut BufReader<TcpStream>) -> String {
        writeln!(stream, "{DISCOVER}").unwrap();
        let mut response = String::new();
        reader.read_line(&mut response).unwrap();
        response
    }

    /// The server closed the connection rather than leaving the read to time out.
    fn closed(mut stream: &TcpStream) -> bool {
        let mut byte = [0];
        match stream.read(&mut byte) {
            Ok(0) => true,
            Ok(_) => false,
            Err(error) => matches!(
                error.kind(),
                std::io::ErrorKind::ConnectionReset | std::io::ErrorKind::ConnectionAborted
            ),
        }
    }

    #[test]
    fn admitted_client_keeps_answering_after_idling_past_the_greeting_window() {
        let (address, token) = server();
        let (mut stream, mut reader) = authenticated(address, &token);
        assert!(ask(&mut stream, &mut reader).contains("supportedVersions"));
        std::thread::sleep(LIMITS.greeting * 3);
        assert!(ask(&mut stream, &mut reader).contains("supportedVersions"));
    }

    #[test]
    fn full_server_refuses_until_the_admitted_client_leaves() {
        let (address, token) = server();
        let (mut stream, mut reader) = authenticated(address, &token);
        assert!(ask(&mut stream, &mut reader).contains("supportedVersions"));

        assert!(closed(&connect(address)));
        assert!(ask(&mut stream, &mut reader).contains("supportedVersions"));

        stream.shutdown(Shutdown::Write).unwrap();
        assert!(closed(&stream));
        let (mut next, mut next_reader) = authenticated(address, &token);
        assert!(ask(&mut next, &mut next_reader).contains("supportedVersions"));
    }

    #[test]
    fn silent_greeting_is_dropped_and_frees_its_slot() {
        let (address, token) = server();
        assert!(closed(&connect(address)));
        let (mut stream, mut reader) = authenticated(address, &token);
        assert!(ask(&mut stream, &mut reader).contains("supportedVersions"));
    }

    #[test]
    fn trickled_greeting_is_dropped_at_the_deadline() {
        let (address, token) = server();
        let stream = connect(address);
        let mut writer = stream.try_clone().unwrap();
        let sent_all = Arc::new(AtomicBool::new(false));
        let flag = sent_all.clone();
        std::thread::spawn(move || {
            for byte in format!("{token}\n").bytes() {
                std::thread::sleep(LIMITS.greeting / 5);
                if writer.write_all(&[byte]).is_err() {
                    return;
                }
            }
            flag.store(true, Ordering::Release);
        });
        assert!(closed(&stream));
        assert!(!sent_all.load(Ordering::Acquire));
    }

    #[test]
    fn a_chosen_port_and_token_are_the_ones_clients_are_given() {
        let probe = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = probe.local_addr().unwrap().port();
        drop(probe);

        let tmp = tempfile::tempdir().unwrap();
        let file = tmp.path().join("mcp-endpoint");
        let (queue, _incoming) = async_channel::unbounded::<super::Envelope>();
        let settings = Mcp {
            enabled: true,
            port: Some(port),
            token: Some("chosen-token".to_owned()),
        };

        let server = start_at(&file, queue, &settings).unwrap().unwrap();

        assert_eq!(server.address().port(), port);
        let text = std::fs::read_to_string(&file).unwrap();
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(lines[0], format!("127.0.0.1:{port}"));
        assert_ne!(
            lines[2], "chosen-token",
            "the token itself must not be stored"
        );
        assert_eq!(super::proof("chosen-token", lines[1]), lines[2]);
    }

    #[test]
    fn republish_repairs_an_endpoint_another_process_left_behind() {
        let probe = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = probe.local_addr().unwrap().port();
        drop(probe);

        let tmp = tempfile::tempdir().unwrap();
        let file = tmp.path().join("mcp-endpoint");
        let (queue, _incoming) = async_channel::unbounded::<super::Envelope>();
        let settings = Mcp {
            enabled: true,
            port: Some(port),
            token: Some("chosen-token".to_owned()),
        };

        let server = start_at(&file, queue, &settings).unwrap().unwrap();
        let original = std::fs::read_to_string(&file).unwrap();
        let dead = "127.0.0.1:9\nstale-salt\nstale-proof\n".to_string();
        std::fs::write(&file, &dead).unwrap();
        assert_eq!(std::fs::read_to_string(&file).unwrap(), dead);

        server.republish().unwrap();

        assert_eq!(
            std::fs::read_to_string(&file).unwrap(),
            original,
            "a bridge must again be sent to the port this server holds"
        );
        server.stop();
    }

    #[test]
    fn a_captured_credential_does_not_survive_a_restart() {
        let tmp = tempfile::tempdir().unwrap();
        let (queue, _incoming) = async_channel::unbounded::<super::Envelope>();
        let settings = Mcp {
            enabled: true,
            port: None,
            token: Some("chosen-token".to_owned()),
        };

        let first = tmp.path().join("first");
        let second = tmp.path().join("second");
        start_at(&first, queue.clone(), &settings).unwrap();
        start_at(&second, queue, &settings).unwrap();

        let credential = |path: &std::path::Path| {
            let text = std::fs::read_to_string(path).unwrap();
            text.lines().nth(2).unwrap().to_owned()
        };
        assert_ne!(
            credential(&first),
            credential(&second),
            "a credential captured from one launch must not open the next"
        );
    }

    #[test]
    fn stopping_a_server_frees_its_port_for_the_next_one() {
        let probe = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = probe.local_addr().unwrap().port();
        drop(probe);

        let tmp = tempfile::tempdir().unwrap();
        let file = tmp.path().join("mcp-endpoint");
        let (queue, incoming) = async_channel::unbounded::<super::Envelope>();
        std::thread::spawn(move || {
            while let Ok(envelope) = incoming.recv_blocking() {
                let _ = envelope
                    .reply
                    .send_blocking(protocol::direct_response(&envelope.request));
            }
        });
        let settings = Mcp {
            enabled: true,
            port: Some(port),
            token: Some("chosen-token".to_owned()),
        };

        let first = start_at(&file, queue.clone(), &settings).unwrap().unwrap();
        assert_eq!(first.address().port(), port);
        first.stop();
        assert!(
            TcpStream::connect(("127.0.0.1", port)).is_err(),
            "the port is free once the server stops"
        );

        // The same fixed port has to be usable again: this is what a changed port does at runtime.
        let second = start_at(&file, queue, &settings).unwrap().unwrap();
        assert_eq!(second.address().port(), port);
        second.stop();
    }

    #[test]
    fn a_switched_off_server_leaves_no_endpoint_to_follow() {
        let tmp = tempfile::tempdir().unwrap();
        let file = tmp.path().join("mcp-endpoint");
        std::fs::write(&file, "127.0.0.1:1\nstale\n").unwrap();
        let (queue, _incoming) = async_channel::unbounded::<super::Envelope>();

        let started = start_at(
            &file,
            queue,
            &Mcp {
                enabled: false,
                ..Mcp::default()
            },
        )
        .unwrap();

        assert!(started.is_none());
        assert!(
            !file.exists(),
            "a stale endpoint would point at a dead port"
        );
    }

    #[test]
    fn oversized_greeting_and_frames_close_the_connection() {
        let (address, token) = server();
        let mut stream = connect(address);
        stream.write_all(&[b'x'; 1024]).unwrap();
        assert!(closed(&stream));

        let (mut stream, _reader) = authenticated(address, &token);
        stream.write_all(&[b' '; 1024]).unwrap();
        assert!(closed(&stream));
    }

    #[test]
    fn the_app_and_the_dev_server_never_hold_the_claim_together() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("config/mcp.lock");

        let app = claim_at(&path, false).unwrap().expect("first app");
        let second_app = claim_at(&path, false).unwrap();
        assert!(second_app.is_some(), "app windows coexist");
        assert!(
            claim_at(&path, true).unwrap().is_none(),
            "dev server beside the app"
        );

        drop((app, second_app));
        let dev = claim_at(&path, true)
            .unwrap()
            .expect("dev server once the app is gone");
        assert!(
            claim_at(&path, false).unwrap().is_none(),
            "app beside the dev server"
        );
        assert!(claim_at(&path, true).unwrap().is_none(), "two dev servers");

        drop(dev);
        assert!(claim_at(&path, false).unwrap().is_some());
    }
}
