//! Loopback socket in the GUI client and the stdio bridge that talks to it.

use std::{
    fs,
    io::{BufRead as _, BufReader, Write as _},
    net::{TcpListener, TcpStream},
    path::PathBuf,
};

use anyhow::{Context as _, Result};

use super::protocol::{self, Envelope};

/// Where the client writes the loopback endpoint (address + one-time token).
pub fn endpoint_path() -> Option<PathBuf> {
    Some(crate::paths::dirs()?.config_dir().join("mcp-endpoint"))
}

/// Start the loopback socket. Each connection is relayed into `queue` and waits for one reply.
pub fn start_server(queue: async_channel::Sender<Envelope>) -> Result<()> {
    let listener = TcpListener::bind("127.0.0.1:0").context("Cannot bind the MCP socket")?;
    let address = listener.local_addr()?;
    let path = endpoint_path().context("No app config directory")?;
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let token = uuid::Uuid::new_v4().to_string();
    let mut file = fs::File::create(&path)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        fs::set_permissions(&path, fs::Permissions::from_mode(0o600))?;
    }
    writeln!(file, "{}:{}", address.ip(), address.port())?;
    writeln!(file, "{token}")?;

    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let expected = token.clone();
            let queue = queue.clone();
            std::thread::spawn(move || serve_one(stream, &expected, queue));
        }
    });
    Ok(())
}

fn serve_one(mut stream: TcpStream, token: &str, queue: async_channel::Sender<Envelope>) {
    let mut reader = BufReader::new(match stream.try_clone() {
        Ok(stream) => stream,
        Err(_) => return,
    });
    let mut greeting = String::new();
    if reader.read_line(&mut greeting).is_err() || greeting.trim() != token {
        return;
    }
    loop {
        let mut line = String::new();
        if reader.read_line(&mut line).is_err() || line.is_empty() {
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
    let (Some(address), Some(token)) = (lines.next(), lines.next()) else {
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
    if writeln!(stream, "{token}").is_err() {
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
