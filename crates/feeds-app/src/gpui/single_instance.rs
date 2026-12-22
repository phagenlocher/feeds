//! Single-instance activation.
//!
//! The first process owns a Unix socket on Unix or a named pipe on Windows and
//! listens for "activate" messages. A second process connects, asks the first
//! to raise its window, and exits.

use futures::channel::mpsc::UnboundedSender;

/// Keeps the single-instance listener alive.
#[derive(Debug)]
pub(super) struct Instance {
    #[cfg(any(unix, windows))]
    _thread: Option<std::thread::JoinHandle<()>>,
    /// Keeps the activation channel open on platforms without a listener.
    #[cfg(not(any(unix, windows)))]
    _activate: UnboundedSender<()>,
}

/// Try to become the primary instance.
///
/// Returns `Ok(None)` when another instance is already running (the caller
/// should exit), and `Ok(Some(instance))` when this process is primary.
#[cfg(unix)]
pub(super) fn acquire(activate: UnboundedSender<()>) -> std::io::Result<Option<Instance>> {
    unix::acquire(activate)
}

/// Try to become the primary instance on Windows.
///
/// Returns `Ok(None)` when another instance is already running (the caller
/// should exit), and `Ok(Some(instance))` when this process is primary.
#[cfg(windows)]
pub(super) fn acquire(activate: UnboundedSender<()>) -> std::io::Result<Option<Instance>> {
    windows::acquire(activate)
}

/// Platforms without a single-instance listener always become primary.
#[cfg(not(any(unix, windows)))]
#[expect(
    clippy::unnecessary_wraps,
    reason = "the fallback stub keeps the platform signature"
)]
pub(super) const fn acquire(activate: UnboundedSender<()>) -> std::io::Result<Option<Instance>> {
    Ok(Some(Instance {
        _activate: activate,
    }))
}

#[cfg(windows)]
mod windows {
    use core::time::Duration;
    use std::io::{self, Write as _};

    use futures::channel::mpsc::UnboundedSender;
    use interprocess::ConnectWaitMode;
    use interprocess::local_socket::traits::Listener as _;
    use interprocess::local_socket::{
        ConnectOptions, GenericNamespaced, Listener, ListenerOptions, Name, ToNsName as _,
    };

    use super::Instance;

    /// Message written after connecting to the primary instance.
    const ACTIVATE: &[u8] = b"activate\n";
    /// How long a second process waits for a busy primary pipe to accept it.
    const CONNECT_TIMEOUT: Duration = Duration::from_secs(2);

    pub(super) fn acquire(activate: UnboundedSender<()>) -> io::Result<Option<Instance>> {
        let name = pipe_name();
        acquire_named(&name, activate)
    }

    fn acquire_named(
        raw_name: &str,
        activate: UnboundedSender<()>,
    ) -> io::Result<Option<Instance>> {
        let name = raw_name.to_ns_name::<GenericNamespaced>()?;

        if notify_primary(&name).is_ok() {
            return Ok(None);
        }

        match ListenerOptions::new().name(name.clone()).create_sync() {
            Ok(listener) => Ok(Some(spawn_listener(listener, activate))),
            Err(error) => {
                // Another process may have created the pipe between our
                // connect attempt and our bind attempt.
                if notify_primary(&name).is_ok() {
                    Ok(None)
                } else {
                    Err(error)
                }
            }
        }
    }

    fn notify_primary(name: &Name<'_>) -> io::Result<()> {
        let mut stream = ConnectOptions::new()
            .name(name.borrow())
            .wait_mode(ConnectWaitMode::Timeout(CONNECT_TIMEOUT))
            .connect_sync()?;
        // The connection itself wakes the primary; the write is best effort.
        drop(stream.write_all(ACTIVATE));
        Ok(())
    }

    fn spawn_listener(listener: Listener, activate: UnboundedSender<()>) -> Instance {
        let thread = std::thread::Builder::new()
            .name("feeds-single-instance".to_string())
            .spawn(move || {
                loop {
                    let Ok(stream) = listener.accept() else {
                        continue;
                    };
                    drop(stream);
                    if activate.unbounded_send(()).is_err() {
                        break;
                    }
                }
            });
        Instance {
            _thread: thread.ok(),
        }
    }

    /// Per-user pipe name derived from the Windows user identity.
    fn pipe_name() -> String {
        let user = std::env::var("USERNAME")
            .or_else(|_| std::env::var("USER"))
            .unwrap_or_else(|_| "user".to_string());
        let domain = std::env::var("USERDOMAIN").unwrap_or_default();
        let identity = format!("{domain}\\{user}");
        let encoded = hex_encode(&identity);
        format!("feeds-{encoded}")
    }

    fn hex_encode(value: &str) -> String {
        const DIGITS: &[u8; 16] = b"0123456789abcdef";
        let mut encoded = String::with_capacity(value.len().saturating_mul(2));
        for byte in value.bytes() {
            encoded.push(char::from(DIGITS[usize::from(byte >> 4)]));
            encoded.push(char::from(DIGITS[usize::from(byte & 0x0f)]));
        }
        encoded
    }

    #[cfg(test)]
    mod tests {
        use core::sync::atomic::{AtomicUsize, Ordering};
        use core::time::Duration;
        use std::time::Instant;

        use futures::channel::mpsc::{self, UnboundedReceiver};

        use super::{acquire_named, hex_encode, pipe_name};

        static NEXT_ID: AtomicUsize = AtomicUsize::new(0);

        fn test_name() -> String {
            let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
            format!("feeds-test-{}-{id}", std::process::id())
        }

        fn wait_for_activation(rx: &mut UnboundedReceiver<()>) -> bool {
            let deadline = Instant::now() + Duration::from_secs(2);
            while Instant::now() < deadline {
                if rx.try_recv().is_ok() {
                    return true;
                }
                std::thread::sleep(Duration::from_millis(10));
            }
            false
        }

        #[test]
        fn hex_encodes_user_identity() {
            assert_eq!(hex_encode("DOM\\alice"), "444f4d5c616c696365");
        }

        #[test]
        fn pipe_name_is_stable_and_safe() {
            let first = pipe_name();
            assert_eq!(first, pipe_name());
            assert!(first.starts_with("feeds-"));
            assert!(first.bytes().all(|byte| {
                byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-'
            }));
        }

        #[test]
        fn second_instance_activates_the_primary() {
            let name = test_name();
            let (activate_tx, mut activate_rx) = mpsc::unbounded();
            let _primary =
                acquire_named(&name, activate_tx).expect("primary should acquire the pipe");

            let (second_tx, _second_rx) = mpsc::unbounded();
            let second = acquire_named(&name, second_tx).expect("second launch should not fail");
            assert!(second.is_none());
            assert!(wait_for_activation(&mut activate_rx));
        }

        #[test]
        fn repeated_launches_are_forwarded() {
            let name = test_name();
            let (activate_tx, mut activate_rx) = mpsc::unbounded();
            let _primary =
                acquire_named(&name, activate_tx).expect("primary should acquire the pipe");

            for _ in 0..3 {
                let (second_tx, _second_rx) = mpsc::unbounded();
                let second =
                    acquire_named(&name, second_tx).expect("second launch should not fail");
                assert!(second.is_none());
            }
            for _ in 0..3 {
                assert!(wait_for_activation(&mut activate_rx));
            }
        }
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
