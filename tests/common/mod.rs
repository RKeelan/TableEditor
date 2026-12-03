//! What the tests that run a real server share: a port, the wait for a server
//! to come up on it, and a temporary directory.

// Each test binary compiles this module for itself, and none uses all of it.
#![allow(dead_code)]

use std::net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread;
use std::time::{Duration, Instant, SystemTime};

/// A port nothing was listening on a moment ago, found by a listener that is
/// gone before the port is used, so something else can take the port in
/// between.
///
/// A process that another thread is starting can also hold the listener for a
/// moment: on Unix a child is a copy of this process, holding every
/// descriptor this one had open, until it replaces itself with the program it
/// runs. A connection to the port in that window is accepted by a listener
/// that nothing is serving, and one made after it is refused, whatever the
/// server that was meant to have the port has done. A test that uses a port
/// from here has to allow for that; the servers the stop tests drive choose
/// their own instead.
pub fn free_port() -> u16 {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    listener.local_addr().unwrap().port()
}

/// Whether a server accepts connections on `port` within ten seconds.
pub fn came_up(port: u16) -> bool {
    let deadline = Instant::now() + Duration::from_secs(10);
    while Instant::now() < deadline {
        if TcpStream::connect(SocketAddr::from((Ipv4Addr::LOCALHOST, port))).is_ok() {
            return true;
        }
        thread::sleep(Duration::from_millis(20));
    }
    false
}

pub fn wait_until_up(port: u16) {
    assert!(came_up(port), "server did not start on port {port}");
}

/// A temporary directory, removed when the handle drops.
pub struct TempRoot {
    path: PathBuf,
    /// The working directory to go back to, where this one was entered.
    previous: Option<PathBuf>,
}

impl TempRoot {
    pub fn new() -> Self {
        static COUNT: AtomicUsize = AtomicUsize::new(0);
        let stamp = SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let path = std::env::temp_dir().join(format!(
            "table-editor-{}-{stamp}-{}",
            std::process::id(),
            COUNT.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir_all(&path).unwrap();
        Self {
            path,
            previous: None,
        }
    }

    /// One holding a `Data/` directory, made the process's working directory
    /// for as long as the handle lives.
    pub fn enter() -> Self {
        let mut root = Self::new();
        std::fs::create_dir(root.path.join("Data")).unwrap();
        root.previous = Some(std::env::current_dir().unwrap());
        std::env::set_current_dir(&root.path).unwrap();
        root
    }

    pub fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for TempRoot {
    fn drop(&mut self) {
        if let Some(previous) = &self.previous {
            let _ = std::env::set_current_dir(previous);
        }
        let _ = std::fs::remove_dir_all(&self.path);
    }
}
