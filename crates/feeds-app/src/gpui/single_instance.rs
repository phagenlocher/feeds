//! Single-instance activation.
//!
//! The first process owns a Unix socket and listens for "activate" messages.
//! A second process connects, asks the first to raise its window, and exits.

use futures::channel::mpsc::UnboundedSender;

/// Keeps the single-instance listener alive.
#[derive(Debug)]
pub(super) struct Instance {
    #[cfg(unix)]
    _thread: Option<std::thread::JoinHandle<()>>,
}

/// Try to become the primary instance.
///
/// Returns `Ok(None)` when another instance is already running (the caller
/// should exit), and `Ok(Some(instance))` when this process is primary.
pub(super) fn acquire(activate: UnboundedSender<()>) -> std::io::Result<Option<Instance>> {
    #[cfg(unix)]
    {
        unix::acquire(activate)
    }
    #[cfg(not(unix))]
    {
        drop(activate);
        Ok(Some(Instance {}))
    }
}

#[cfg(unix)]
mod unix {
    use std::io::{self, Write as _};
    use std::os::unix::net::{UnixListener, UnixStream};
    use std::path::PathBuf;

    use futures::channel::mpsc::UnboundedSender;

    use super::Instance;

    pub(super) fn acquire(activate: UnboundedSender<()>) -> io::Result<Option<Instance>> {
        let path = socket_path();
        match UnixListener::bind(&path) {
            Ok(listener) => Ok(Some(spawn_listener(listener, activate))),
            Err(error) if error.kind() == io::ErrorKind::AddrInUse => {
                if UnixStream::connect(&path).is_ok() {
                    if let Ok(mut stream) = UnixStream::connect(&path) {
                        drop(stream.write_all(b"activate\n"));
                    }
                    return Ok(None);
                }
                // Stale socket from a process that died without cleaning up.
                drop(std::fs::remove_file(&path));
                match UnixListener::bind(&path) {
                    Ok(listener) => Ok(Some(spawn_listener(listener, activate))),
                    Err(error) => Err(error),
                }
            }
            Err(error) => Err(error),
        }
    }

    fn spawn_listener(listener: UnixListener, activate: UnboundedSender<()>) -> Instance {
        let thread = std::thread::Builder::new()
            .name("feeds-single-instance".to_string())
            .spawn(move || {
                for stream in listener.incoming() {
                    if stream.is_err() {
                        continue;
                    }
                    drop(activate.unbounded_send(()));
                }
            });
        Instance {
            _thread: thread.ok(),
        }
    }

    fn socket_path() -> PathBuf {
        let runtime = std::env::var("XDG_RUNTIME_DIR").unwrap_or_else(|_| "/tmp".to_string());
        let user = std::env::var("USER").unwrap_or_else(|_| "user".to_string());
        PathBuf::from(runtime).join(format!("feeds-{user}.sock"))
    }
}
