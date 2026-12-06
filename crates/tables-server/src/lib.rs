//! The TABLES CMS preview server.
//!
//! The editor is a native window; this crate gives it two things that are
//! not user interface:
//!
//! * [`Workspace`]: a project open for editing, with its history, undo,
//!   uploads, and publishing to a folder, and
//! * a small local web server that shows the draft as the real site, in any
//!   browser, before anything is published. The window draws sections its
//!   own way while editing; this is where the site is seen exactly as
//!   visitors will get it.
//!
//! The server only reads: it has no endpoint that changes the project, so
//! nothing a previewed site contains (an imported site may bring scripts
//! along) can edit it. Nothing here reaches the network either: publishing
//! writes a folder on disk.

pub mod preview;
pub mod workspace;

use std::future::IntoFuture;
use std::net::{IpAddr, SocketAddr};
use std::sync::{Arc, Mutex, MutexGuard};

use tokio::net::TcpListener;
use tokio::sync::watch;

pub use workspace::{convert, Changes, PublishReport, Workspace, WorkspaceError};

/// A workspace shared between the editor and the preview server.
#[derive(Clone)]
pub struct Shared {
    workspace: Arc<Mutex<Workspace>>,
    /// The draft's revision, for open preview pages to follow.
    revision: watch::Sender<u64>,
}

impl Shared {
    pub fn new(workspace: Workspace) -> Self {
        let (revision, _) = watch::channel(workspace.revision());
        let packed = workspace.is_packed();
        let workspace = Arc::new(Mutex::new(workspace));
        if packed {
            // Brings the project file up to date once the edits pause. The
            // thread ends when the workspace is closed.
            let open = Arc::downgrade(&workspace);
            std::thread::spawn(move || loop {
                std::thread::sleep(std::time::Duration::from_millis(400));
                let Some(workspace) = open.upgrade() else {
                    break;
                };
                let mut workspace = workspace
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner());
                // A failed write is tried again on the next round.
                let _ = workspace.flush_if_idle();
            });
        }
        Shared {
            workspace,
            revision,
        }
    }

    /// The workspace. A thread that panicked while holding it must not take
    /// the editor down with it, so a poisoned lock is used as it is: every
    /// change is saved before the lock is released.
    pub fn lock(&self) -> MutexGuard<'_, Workspace> {
        self.workspace
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// Runs a change on the workspace and tells the open preview pages
    /// about it, so they reload.
    pub fn change<T>(&self, run: impl FnOnce(&mut Workspace) -> T) -> T {
        let mut workspace = self.lock();
        let result = run(&mut workspace);
        self.revision.send_replace(workspace.revision());
        result
    }

    pub fn revisions(&self) -> watch::Receiver<u64> {
        self.revision.subscribe()
    }
}

/// A preview server, bound and ready to run.
pub struct PreviewServer {
    shared: Shared,
    listener: TcpListener,
    /// Where a browser on this machine finds the preview.
    pub url: String,
}

impl PreviewServer {
    /// Binds the preview. Port 0 lets the system pick one.
    pub async fn bind(shared: Shared, host: IpAddr, port: u16) -> std::io::Result<Self> {
        let listener = TcpListener::bind(SocketAddr::new(host, port)).await?;
        let mut addr = listener.local_addr()?;
        if addr.ip().is_unspecified() {
            // An "any address" bind is reached through the loopback address.
            let loopback: IpAddr = if addr.is_ipv4() {
                std::net::Ipv4Addr::LOCALHOST.into()
            } else {
                std::net::Ipv6Addr::LOCALHOST.into()
            };
            addr.set_ip(loopback);
        }
        Ok(PreviewServer {
            shared,
            listener,
            url: format!("http://{addr}/"),
        })
    }

    /// Serves until `shutdown` resolves.
    pub async fn run(
        self,
        shutdown: impl std::future::Future<Output = ()> + Send + 'static,
    ) -> std::io::Result<()> {
        axum::serve(self.listener, preview::router(self.shared))
            .with_graceful_shutdown(shutdown)
            .into_future()
            .await
    }
}
