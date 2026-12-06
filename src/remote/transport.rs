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

pub enum LocalListener {
    Tcp(TcpListener),
    #[cfg(unix)]
    Unix(UnixListener),
    #[cfg(windows)]
    Pipe {
        server: std::sync::Mutex<NamedPipeServer>,
        name: String,
    },
}

impl LocalListener {
    pub async fn bind(_home: &Path) -> Result<(Self, u16, Option<PathBuf>)> {
        #[cfg(windows)]
        {
            let name = pipe_name(_home);
            match pipe_server(&name, true) {
                Ok(server) => {
                    return Ok((
                        Self::Pipe {
                            server: std::sync::Mutex::new(server),
                            name: name.clone(),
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
            Self::Pipe { server, name } => {
                let mut server = server
                    .lock()
                    .map_err(|_| io::Error::other("named pipe listener lock poisoned"))?;
                server.connect().await?;
                let next = pipe_server(name, false)?;
                let connected = std::mem::replace(&mut *server, next);
                Ok(LocalStream::Pipe(connected))
            }
        }
    }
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
