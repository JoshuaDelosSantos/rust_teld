use std::{
    error::Error,
    fs,
    io::{self, BufRead, BufReader, ErrorKind, Read, Write},
    os::unix::{
        fs::{FileTypeExt, PermissionsExt},
        net::{UnixListener, UnixStream},
    },
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, AtomicUsize, Ordering},
        Arc,
    },
    thread::{self, JoinHandle},
    time::Duration,
};

use serde::{Deserialize, Serialize};

use super::{
    config::Config,
    metrics::{read_snapshot, Snapshot},
    validation::validate_memory_metrics,
};

// Bounds idle wakeups (10 per second) and the worst-case shutdown delay.
const ACCEPT_POLL_INTERVAL: Duration = Duration::from_millis(100);
const CLIENT_IO_TIMEOUT: Duration = Duration::from_secs(5);
const SNAPSHOT_QUERY: &str = "snapshot";

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct ClientRequest {
    query: String,
}

#[derive(Serialize)]
struct ErrorResponse {
    error: &'static str,
}

pub fn serve(config: &Config, shutdown: &AtomicBool) -> io::Result<()> {
    if config.max_connections == 0 || config.read_buffer_size == 0 || config.max_response_size == 0
    {
        return Err(io::Error::new(
            ErrorKind::InvalidInput,
            "Socket limits must be greater than zero",
        ));
    }

    remove_stale_socket(&config.socket_path)?;
    let listener = UnixListener::bind(&config.socket_path)?;
    let _socket_cleanup = SocketCleanup::new(config.socket_path.clone());
    fs::set_permissions(
        &config.socket_path,
        fs::Permissions::from_mode(config.socket_perms),
    )?;
    listener.set_nonblocking(true)?;

    log::info!(
        "Telemetry daemon listening on {}",
        config.socket_path.display()
    );
    log::info!("Socket permissions set to {:#o}", config.socket_perms);

    let active_connections = Arc::new(AtomicUsize::new(0));
    let mut workers = Vec::new();
    let result = accept_connections(
        &listener,
        config,
        shutdown,
        &active_connections,
        &mut workers,
    );

    join_workers(workers);
    result
}

fn accept_connections(
    listener: &UnixListener,
    config: &Config,
    shutdown: &AtomicBool,
    active_connections: &Arc<AtomicUsize>,
    workers: &mut Vec<JoinHandle<()>>,
) -> io::Result<()> {
    loop {
        if shutdown.load(Ordering::Acquire) {
            return Ok(());
        }

        reap_finished_workers(workers);

        if active_connections.load(Ordering::Relaxed) >= config.max_connections {
            thread::sleep(ACCEPT_POLL_INTERVAL);
            continue;
        }

        match listener.accept() {
            Ok((stream, _)) => {
                active_connections.fetch_add(1, Ordering::AcqRel);
                let connection_count = Arc::clone(active_connections);
                let client_config = config.clone();
                let worker = thread::Builder::new()
                    .name("telemetry-client".to_owned())
                    .spawn(move || {
                        let _connection_guard = ActiveConnectionGuard(connection_count);
                        if let Err(error) = handle_connection(stream, &client_config) {
                            log::warn!("Failed to handle telemetry client: {error}");
                        }
                    });

                match worker {
                    Ok(worker) => workers.push(worker),
                    Err(error) => {
                        active_connections.fetch_sub(1, Ordering::AcqRel);
                        return Err(error);
                    }
                }
            }
            Err(error) if error.kind() == ErrorKind::WouldBlock => {
                thread::sleep(ACCEPT_POLL_INTERVAL);
            }
            Err(error) => return Err(error),
        }
    }
}

fn handle_connection(mut stream: UnixStream, config: &Config) -> io::Result<()> {
    stream.set_read_timeout(Some(CLIENT_IO_TIMEOUT))?;
    stream.set_write_timeout(Some(CLIENT_IO_TIMEOUT))?;

    if let Err(error) = read_query(&mut stream, config.read_buffer_size) {
        log::warn!("Rejected telemetry socket request: {error}");
        return write_response(
            &mut stream,
            &ErrorResponse {
                error: "invalid request",
            },
            config.max_response_size,
        );
    }

    match collect_snapshot(config) {
        Ok(response) => write_response(&mut stream, &response, config.max_response_size),
        Err(error) => {
            log::error!("Failed to collect snapshot: {error}");
            write_response(
                &mut stream,
                &ErrorResponse {
                    error: "failed to collect metrics",
                },
                config.max_response_size,
            )
        }
    }
}

fn read_query(stream: &mut UnixStream, max_size: usize) -> io::Result<()> {
    let mut request = Vec::with_capacity(max_size.min(256));
    let max_read = u64::try_from(max_size)
        .unwrap_or(u64::MAX)
        .saturating_add(1);
    let reader = BufReader::new(stream);
    let bytes_read = reader.take(max_read).read_until(b'\n', &mut request)?;

    if bytes_read == 0 {
        return Err(io::Error::new(
            ErrorKind::UnexpectedEof,
            "Socket request was empty",
        ));
    }
    if request.len() > max_size {
        return Err(io::Error::new(
            ErrorKind::InvalidData,
            "Socket request exceeds the configured limit",
        ));
    }

    let request: ClientRequest = serde_json::from_slice(&request)
        .map_err(|error| io::Error::new(ErrorKind::InvalidData, error))?;

    if request.query == SNAPSHOT_QUERY {
        Ok(())
    } else {
        Err(io::Error::new(
            ErrorKind::InvalidInput,
            "Unsupported telemetry query",
        ))
    }
}

fn collect_snapshot(config: &Config) -> Result<Snapshot, Box<dyn Error + Send + Sync>> {
    let snapshot = read_snapshot(config)?;
    validate_memory_metrics(&snapshot.memory, config)?;
    Ok(snapshot)
}

fn write_response<T: Serialize>(
    stream: &mut UnixStream,
    response: &T,
    max_size: usize,
) -> io::Result<()> {
    let mut response = serde_json::to_vec(response)
        .map_err(|error| io::Error::new(ErrorKind::InvalidData, error))?;
    response.push(b'\n');

    if response.len() > max_size {
        return Err(io::Error::new(
            ErrorKind::InvalidData,
            "Socket response exceeds the configured limit",
        ));
    }

    stream.write_all(&response)
}

fn remove_stale_socket(path: &Path) -> io::Result<()> {
    let metadata = match fs::symlink_metadata(path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(error),
    };

    if !metadata.file_type().is_socket() {
        return Err(io::Error::new(
            ErrorKind::AlreadyExists,
            "Socket path exists and is not a Unix socket",
        ));
    }

    match UnixStream::connect(path) {
        Ok(_) => Err(io::Error::new(
            ErrorKind::AddrInUse,
            "A telemetry daemon is already listening on the socket",
        )),
        Err(error)
            if matches!(
                error.kind(),
                ErrorKind::ConnectionRefused | ErrorKind::NotFound
            ) =>
        {
            fs::remove_file(path)
        }
        Err(error) => Err(error),
    }
}

struct SocketCleanup {
    path: PathBuf,
}

impl SocketCleanup {
    fn new(path: PathBuf) -> Self {
        Self { path }
    }
}

impl Drop for SocketCleanup {
    fn drop(&mut self) {
        if let Err(error) = fs::remove_file(&self.path) {
            if error.kind() != ErrorKind::NotFound {
                log::warn!(
                    "Failed to remove telemetry socket {}: {error}",
                    self.path.display()
                );
            }
        }
    }
}

struct ActiveConnectionGuard(Arc<AtomicUsize>);

impl Drop for ActiveConnectionGuard {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::AcqRel);
    }
}

fn reap_finished_workers(workers: &mut Vec<JoinHandle<()>>) {
    let mut index = 0;
    while index < workers.len() {
        if workers[index].is_finished() {
            let worker = workers.swap_remove(index);
            if worker.join().is_err() {
                log::error!("Telemetry client worker panicked");
            }
        } else {
            index += 1;
        }
    }
}

fn join_workers(workers: Vec<JoinHandle<()>>) {
    for worker in workers {
        if worker.join().is_err() {
            log::error!("Telemetry client worker panicked");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        os::unix::fs::PermissionsExt,
        time::{SystemTime, UNIX_EPOCH},
    };

    fn temporary_path(name: &str) -> PathBuf {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        std::env::temp_dir().join(format!(
            "__rust_teld_{name}_{}_{}",
            std::process::id(),
            nonce
        ))
    }

    #[test]
    fn accepts_only_the_snapshot_query() {
        let (mut client, mut server) = UnixStream::pair().unwrap();
        client.write_all(b"{\"query\":\"snapshot\"}\n").unwrap();

        assert!(read_query(&mut server, 128).is_ok());
    }

    #[test]
    fn rejects_legacy_and_unknown_queries() {
        for query in ["cpu", "memory", "other"] {
            let (mut client, mut server) = UnixStream::pair().unwrap();
            client
                .write_all(format!("{{\"query\":\"{query}\"}}\n").as_bytes())
                .unwrap();

            assert_eq!(
                read_query(&mut server, 128).unwrap_err().kind(),
                ErrorKind::InvalidInput
            );
        }
    }

    #[test]
    fn rejects_oversized_requests() {
        let (mut client, mut server) = UnixStream::pair().unwrap();
        client.write_all(b"{\"query\":\"snapshot\"}\n").unwrap();

        assert_eq!(
            read_query(&mut server, 8).unwrap_err().kind(),
            ErrorKind::InvalidData
        );
    }

    #[test]
    fn serves_validated_snapshot_as_json() {
        let stat_path = temporary_path("stat");
        let meminfo_path = temporary_path("meminfo");
        fs::write(&stat_path, "cpu  10 2 3 40 5 0 1 0 0 0\ncpu0 1 1 1 1\n").unwrap();
        fs::write(
            &meminfo_path,
            "MemTotal: 1024000 kB\nMemAvailable: 512000 kB\n",
        )
        .unwrap();
        let config = Config {
            proc_stat_path: stat_path.clone(),
            proc_meminfo_path: meminfo_path.clone(),
            ..Config::default()
        };
        let (mut client, server) = UnixStream::pair().unwrap();
        client.write_all(b"{\"query\":\"snapshot\"}\n").unwrap();

        handle_connection(server, &config).unwrap();

        let mut response = String::new();
        client.read_to_string(&mut response).unwrap();
        assert!(response.ends_with('\n'));
        assert!(response.len() <= config.max_response_size);
        let value: serde_json::Value = serde_json::from_str(&response).unwrap();
        assert_eq!(value["cpu"]["user_ticks"], 12);
        assert_eq!(value["cpu"]["system_ticks"], 4);
        assert_eq!(value["cpu"]["idle_ticks"], 45);
        assert_eq!(value["memory"]["memory_used_mb"], 500);
        assert_eq!(value["memory"]["memory_available_mb"], 500);
        assert_eq!(value["memory"]["memory_percent"], 50.0);
        fs::remove_file(stat_path).unwrap();
        fs::remove_file(meminfo_path).unwrap();
    }

    #[test]
    fn reports_a_generic_error_when_metrics_cannot_be_read() {
        let config = Config {
            proc_stat_path: temporary_path("missing_stat"),
            ..Config::default()
        };
        let (mut client, server) = UnixStream::pair().unwrap();
        client.write_all(b"{\"query\":\"snapshot\"}\n").unwrap();

        handle_connection(server, &config).unwrap();

        let mut response = String::new();
        client.read_to_string(&mut response).unwrap();
        assert_eq!(response, "{\"error\":\"failed to collect metrics\"}\n");
    }

    #[test]
    fn refuses_to_remove_a_non_socket_path() {
        let path = temporary_path("not_socket");
        fs::write(&path, "keep").unwrap();

        assert_eq!(
            remove_stale_socket(&path).unwrap_err().kind(),
            ErrorKind::AlreadyExists
        );
        assert!(path.exists());
        fs::remove_file(path).unwrap();
    }

    #[test]
    fn applies_socket_permissions_and_removes_socket_on_shutdown() {
        let socket_path = temporary_path("socket");
        let config = Config {
            socket_path: socket_path.clone(),
            socket_perms: 0o600,
            ..Config::default()
        };
        let shutdown = Arc::new(AtomicBool::new(false));
        let server_shutdown = Arc::clone(&shutdown);
        let server_config = config.clone();
        let server = thread::spawn(move || serve(&server_config, &server_shutdown));

        let mut client = None;
        for _ in 0..100 {
            match UnixStream::connect(&socket_path) {
                Ok(stream) => {
                    client = Some(stream);
                    break;
                }
                Err(_) => thread::sleep(ACCEPT_POLL_INTERVAL),
            }
        }
        let client = client.expect("socket server did not start");
        assert_eq!(
            fs::metadata(&socket_path).unwrap().permissions().mode() & 0o777,
            0o600
        );
        drop(client);

        shutdown.store(true, Ordering::Release);
        server.join().unwrap().unwrap();
        assert!(!socket_path.exists());
    }
}
