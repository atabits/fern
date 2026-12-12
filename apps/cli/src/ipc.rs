//! Cross-platform IPC reload notification for a running `fern` desktop instance.
//!
//! Matches the single-instance transport used by `apps/desktop/src/single_instance.rs`:
//! - **Unix (Linux / macOS)**: writes `"reload\n"` to the per-data-dir Unix domain socket.
//! - **Windows**: reads `<data_dir>/instance.hwnd`, verifies the window/PID match, and posts
//!   the registered `FernReloadData` window message without stealing focus.
//!
//! All helpers are best-effort and return `false` quietly when no desktop instance is running.

use std::path::Path;

/// Payload sent over the Unix domain socket to trigger a silent live reload.
#[cfg(any(unix, test))]
pub const RELOAD_COMMAND: &str = "reload\n";

/// Registered Win32 window message name handled silently by `fern_desktop`.
#[cfg(windows)]
const RELOAD_WINDOW_MESSAGE: windows::core::PCWSTR = windows::core::w!("FernReloadData");

#[cfg(any(unix, test))]
pub(crate) fn data_dir_hex_hash(data_dir: &Path, byte_len: usize, lowercase: bool) -> String {
    use std::fmt::Write as _;

    use sha2::{Digest as _, Sha256};

    let canonical = std::fs::canonicalize(data_dir).unwrap_or_else(|_| data_dir.to_path_buf());
    let raw = canonical.to_string_lossy();
    let normalized = if lowercase { raw.to_lowercase() } else { raw.into_owned() };
    let digest = Sha256::digest(normalized.as_bytes());
    let len = byte_len.min(digest.len());
    let mut hex = String::with_capacity(len * 2);
    for byte in &digest[..len] {
        let _ = write!(&mut hex, "{byte:02x}");
    }
    hex
}

#[cfg(any(unix, test))]
pub(crate) fn unix_socket_path_for(
    data_dir: &Path,
    runtime_dir: Option<&Path>,
    temp_dir: &Path,
    uid: u32,
) -> std::path::PathBuf {
    const MAX_UNIX_SOCKET_PATH: usize = 96;

    let hash = data_dir_hex_hash(data_dir, 8, false);
    if let Some(runtime) = runtime_dir.filter(|p| !p.as_os_str().is_empty()) {
        let candidate = runtime.join(format!("fern-{hash}.sock"));
        if candidate.as_os_str().len() < MAX_UNIX_SOCKET_PATH {
            return candidate;
        }
    }
    let direct = data_dir.join("instance.sock");
    if direct.as_os_str().len() < MAX_UNIX_SOCKET_PATH {
        return direct;
    }
    temp_dir.join(format!("fern-u{uid}-{hash}.sock"))
}

/// Returns the Unix domain socket path matching `apps/desktop/src/single_instance.rs`.
#[cfg(unix)]
pub fn socket_path(data_dir: &Path) -> std::path::PathBuf {
    platform::socket_path(data_dir)
}

/// Notifies a running `fern` desktop instance sharing `data_dir` to reload its views from SQLite.
///
/// Returns `true` if a running desktop instance was reached and signaled, or `false` if no
/// desktop instance is running or reachable.
pub fn notify_desktop_reload(data_dir: &Path) -> bool {
    platform::notify_desktop_reload(data_dir)
}

#[cfg(windows)]
mod platform {
    use std::path::Path;

    use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
    use windows::Win32::UI::WindowsAndMessaging::{
        GetWindowThreadProcessId, IsWindow, PostMessageW, RegisterWindowMessageW,
    };

    use super::RELOAD_WINDOW_MESSAGE;

    const INSTANCE_HWND_FILE: &str = "instance.hwnd";

    pub(super) fn parse_instance_hwnd(raw: &str) -> Option<(u32, usize)> {
        let mut parts = raw.split_whitespace();
        let pid: u32 = parts.next()?.parse().ok()?;
        let hwnd: usize = parts.next()?.parse().ok()?;
        if pid == 0 || hwnd == 0 {
            return None;
        }
        Some((pid, hwnd))
    }

    pub(super) fn reload_message() -> u32 {
        unsafe { RegisterWindowMessageW(RELOAD_WINDOW_MESSAGE) }
    }

    pub(super) fn notify_desktop_reload(data_dir: &Path) -> bool {
        let Ok(text) = std::fs::read_to_string(data_dir.join(INSTANCE_HWND_FILE)) else {
            return false;
        };
        let Some((pid, raw_hwnd)) = parse_instance_hwnd(&text) else {
            return false;
        };
        let hwnd = HWND(raw_hwnd as *mut std::ffi::c_void);
        if !unsafe { IsWindow(Some(hwnd)).as_bool() } {
            return false;
        }
        let mut owner_pid = 0u32;
        let _ = unsafe { GetWindowThreadProcessId(hwnd, Some(&mut owner_pid)) };
        if owner_pid != pid {
            return false;
        }
        let msg = reload_message();
        if msg == 0 {
            return false;
        }
        unsafe { PostMessageW(Some(hwnd), msg, WPARAM(0), LPARAM(0)) }.is_ok()
    }
}

#[cfg(unix)]
mod platform {
    use std::io::{Read as _, Write as _};
    use std::os::unix::fs::MetadataExt as _;
    use std::os::unix::net::UnixStream;
    use std::path::{Path, PathBuf};
    use std::time::Duration;

    use super::{RELOAD_COMMAND, unix_socket_path_for};

    fn current_uid(data_dir: &Path) -> u32 {
        std::fs::metadata("/proc/self")
            .or_else(|_| std::fs::metadata(data_dir))
            .map(|m| m.uid())
            .unwrap_or(0)
    }

    pub(super) fn socket_path(data_dir: &Path) -> PathBuf {
        let runtime = std::env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from);
        unix_socket_path_for(data_dir, runtime.as_deref(), &std::env::temp_dir(), current_uid(data_dir))
    }

    pub(super) fn notify_desktop_reload(data_dir: &Path) -> bool {
        let sock = socket_path(data_dir);
        let Ok(mut stream) = UnixStream::connect(&sock) else {
            return false;
        };
        let _ = stream.set_read_timeout(Some(Duration::from_millis(500)));
        let _ = stream.set_write_timeout(Some(Duration::from_millis(500)));
        if stream.write_all(RELOAD_COMMAND.as_bytes()).is_err() {
            return false;
        }
        let _ = stream.flush();
        let mut ack = [0u8; 3];
        let _ = stream.read(&mut ack);
        true
    }
}

#[cfg(not(any(windows, unix)))]
mod platform {
    use std::path::Path;

    pub(super) fn notify_desktop_reload(_data_dir: &Path) -> bool {
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn notify_returns_false_when_no_desktop_is_running() {
        let dir = tempfile::tempdir().unwrap();
        assert!(!notify_desktop_reload(dir.path()));
    }

    #[test]
    fn unix_socket_path_matches_desktop_layout() {
        let short_dir = Path::new("/var/lib/fern");
        let long_dir = Path::new(
            "/var/lib/very/deep/nested/directory/hierarchy/for/fern/profile/data/storage/with/extra/length",
        );
        let tmp = Path::new("/tmp");

        assert_eq!(
            unix_socket_path_for(short_dir, None, tmp, 1000),
            short_dir.join("instance.sock")
        );
        let fallback = unix_socket_path_for(long_dir, None, tmp, 1000);
        assert!(fallback.starts_with(tmp));
        assert!(fallback.to_string_lossy().contains("fern-u1000-"));

        let runtime = Path::new("/run/user/1000");
        let preferred = unix_socket_path_for(long_dir, Some(runtime), tmp, 1000);
        assert!(preferred.starts_with(runtime));
    }

    #[cfg(windows)]
    #[test]
    fn windows_hwnd_validation_rejects_missing_corrupt_and_stale_files() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(platform::parse_instance_hwnd(""), None);
        assert_eq!(platform::parse_instance_hwnd("0 123"), None);
        assert_eq!(platform::parse_instance_hwnd("123 0"), None);
        assert_eq!(platform::parse_instance_hwnd("1234 5678"), Some((1234, 5678)));
        assert_ne!(platform::reload_message(), 0);

        std::fs::write(dir.path().join("instance.hwnd"), "not-a-pid not-a-hwnd").unwrap();
        assert!(!notify_desktop_reload(dir.path()));

        // Bogus HWND/PID must never fail or panic.
        std::fs::write(dir.path().join("instance.hwnd"), "99999999 1").unwrap();
        assert!(!notify_desktop_reload(dir.path()));
    }

    #[cfg(unix)]
    #[test]
    fn unix_notify_sends_reload_command_over_socket() {
        use std::io::{BufRead as _, BufReader, Write as _};
        use std::os::unix::net::UnixListener;

        let dir = tempfile::tempdir().unwrap();
        let sock = platform::socket_path(dir.path());
        if let Some(parent) = sock.parent() {
            std::fs::create_dir_all(parent).unwrap();
        }
        let listener = UnixListener::bind(&sock).unwrap();
        let handle = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut line = String::new();
            BufReader::new(&stream).read_line(&mut line).unwrap();
            let _ = stream.write_all(b"OK\n");
            line
        });

        assert!(notify_desktop_reload(dir.path()));
        assert_eq!(handle.join().unwrap(), RELOAD_COMMAND);
        let _ = std::fs::remove_file(&sock);
    }
}
