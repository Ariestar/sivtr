use std::io;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::task::{Context, Poll};

use anyhow::{Context as AnyhowContext, Result};
use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};
use tokio::net::{TcpListener, TcpStream};

#[cfg(windows)]
use tokio::net::windows::named_pipe::{NamedPipeServer, ServerOptions};
#[cfg(unix)]
use tokio::net::{UnixListener, UnixStream};
#[cfg(windows)]
use tokio::sync::mpsc;

#[cfg(windows)]
const PIPE_POOL: usize = 8;

pub enum LocalListener {
    Tcp(TcpListener),
    #[cfg(unix)]
    Unix(UnixListener),
    #[cfg(windows)]
    Pipe {
        pending: tokio::sync::Mutex<mpsc::Receiver<io::Result<NamedPipeServer>>>,
    },
}

impl LocalListener {
    pub async fn bind(_home: &Path) -> Result<(Self, u16, Option<PathBuf>)> {
        #[cfg(windows)]
        {
            let name = pipe_name(_home);
            match pipe_server(&name, true) {
                Ok(first) => {
                    let (sender, receiver) = mpsc::channel(PIPE_POOL);
                    tokio::spawn(pipe_accept_loop(name.clone(), first, sender));
                    return Ok((
                        Self::Pipe {
                            pending: tokio::sync::Mutex::new(receiver),
                        },
                        0,
                        Some(PathBuf::from(name)),
                    ));
                }
                Err(error) => {
                    crate::output::warning(format!(
                        "named pipe unavailable, falling back to localhost TCP: {error}"
                    ));
                }
            }
        }
        #[cfg(unix)]
        {
            let socket = _home.join("daemon.sock");
            let _ = std::fs::remove_file(&socket);
            match UnixListener::bind(&socket) {
                Ok(listener) => {
                    use std::os::unix::fs::PermissionsExt;
                    std::fs::set_permissions(&socket, std::fs::Permissions::from_mode(0o600))
                        .context("Failed to restrict daemon socket permissions")?;
                    return Ok((Self::Unix(listener), 0, Some(socket)));
                }
                Err(error) => {
                    crate::output::warning(format!(
                        "unix socket unavailable, falling back to localhost TCP: {error}"
                    ));
                }
            }
        }
        let listener = TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, 0))
            .await
            .context("Failed to bind daemon control listener")?;
        let port = listener.local_addr()?.port();
        Ok((Self::Tcp(listener), port, None))
    }

    pub async fn accept(&self) -> io::Result<LocalStream> {
        match self {
            Self::Tcp(listener) => listener
                .accept()
                .await
                .map(|(stream, _)| LocalStream::Tcp(stream)),
            #[cfg(unix)]
            Self::Unix(listener) => listener
                .accept()
                .await
                .map(|(stream, _)| LocalStream::Unix(stream)),
            #[cfg(windows)]
            Self::Pipe { pending } => {
                let mut pending = pending.lock().await;
                match pending.recv().await {
                    Some(Ok(server)) => Ok(LocalStream::Pipe(server)),
                    Some(Err(error)) => Err(error),
                    None => Err(io::Error::new(
                        io::ErrorKind::BrokenPipe,
                        "named pipe listener stopped",
                    )),
                }
            }
        }
    }
}

#[cfg(windows)]
async fn pipe_accept_loop(
    name: String,
    first: NamedPipeServer,
    sender: mpsc::Sender<io::Result<NamedPipeServer>>,
) {
    let mut tasks = tokio::task::JoinSet::new();
    let mut initial = Vec::with_capacity(PIPE_POOL);
    initial.push(first);
    for _ in 1..PIPE_POOL {
        match pipe_server(&name, false) {
            Ok(server) => initial.push(server),
            Err(error) => {
                let _ = sender.send(Err(error)).await;
                return;
            }
        }
    }
    for server in initial {
        spawn_pipe_connect(&mut tasks, server);
    }
    while let Some(joined) = tasks.join_next().await {
        match joined {
            Ok(Ok(server)) => {
                if sender.send(Ok(server)).await.is_err() {
                    return;
                }
                match pipe_server(&name, false) {
                    Ok(next) => spawn_pipe_connect(&mut tasks, next),
                    Err(error) => {
                        let _ = sender.send(Err(error)).await;
                        return;
                    }
                }
            }
            Ok(Err(error)) => {
                crate::output::warning(format!("named pipe instance failed: {error}"));
                match pipe_server(&name, false) {
                    Ok(next) => spawn_pipe_connect(&mut tasks, next),
                    Err(error) => {
                        let _ = sender.send(Err(error)).await;
                        return;
                    }
                }
            }
            Err(error) => {
                crate::output::warning(format!("named pipe accept task failed: {error}"));
                return;
            }
        }
    }
}

#[cfg(windows)]
fn spawn_pipe_connect(
    tasks: &mut tokio::task::JoinSet<io::Result<NamedPipeServer>>,
    server: NamedPipeServer,
) {
    tasks.spawn(async move {
        server.connect().await?;
        Ok(server)
    });
}

#[cfg(windows)]
fn pipe_name(home: &Path) -> String {
    use std::collections::hash_map::DefaultHasher;
    use std::hash::{Hash, Hasher};
    let mut hasher = DefaultHasher::new();
    home.hash(&mut hasher);
    format!(r"\\.\pipe\sivtr-{:016x}", hasher.finish())
}

#[cfg(windows)]
fn pipe_server(name: &str, first: bool) -> io::Result<NamedPipeServer> {
    ServerOptions::new().first_pipe_instance(first).create(name)
}

pub enum LocalStream {
    Tcp(TcpStream),
    #[cfg(unix)]
    Unix(UnixStream),
    #[cfg(windows)]
    Pipe(NamedPipeServer),
}

impl AsyncRead for LocalStream {
    fn poll_read(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        match self.get_mut() {
            Self::Tcp(stream) => Pin::new(stream).poll_read(cx, buf),
            #[cfg(unix)]
            Self::Unix(stream) => Pin::new(stream).poll_read(cx, buf),
            #[cfg(windows)]
            Self::Pipe(stream) => Pin::new(stream).poll_read(cx, buf),
        }
    }
}

impl AsyncWrite for LocalStream {
    fn poll_write(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &[u8],
    ) -> Poll<io::Result<usize>> {
        match self.get_mut() {
            Self::Tcp(stream) => Pin::new(stream).poll_write(cx, buf),
            #[cfg(unix)]
            Self::Unix(stream) => Pin::new(stream).poll_write(cx, buf),
            #[cfg(windows)]
            Self::Pipe(stream) => Pin::new(stream).poll_write(cx, buf),
        }
    }

    fn poll_flush(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        match self.get_mut() {
            Self::Tcp(stream) => Pin::new(stream).poll_flush(cx),
            #[cfg(unix)]
            Self::Unix(stream) => Pin::new(stream).poll_flush(cx),
            #[cfg(windows)]
            Self::Pipe(stream) => Pin::new(stream).poll_flush(cx),
        }
    }

    fn poll_shutdown(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        match self.get_mut() {
            Self::Tcp(stream) => Pin::new(stream).poll_shutdown(cx),
            #[cfg(unix)]
            Self::Unix(stream) => Pin::new(stream).poll_shutdown(cx),
            #[cfg(windows)]
            Self::Pipe(stream) => Pin::new(stream).poll_shutdown(cx),
        }
    }
}
