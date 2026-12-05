//! The TABLES CMS editor server.
//!
//! One process serves two things on the local machine, on two ports:
//!
//! * the **editor** (the user interface and its JSON API), and
//! * the **preview** (the draft, built as a real site, changes and all,
//!   before anything is published).
//!
//! They are separate origins on purpose. The preview runs whatever the site
//! contains, including scripts an imported site may bring along, and a
//! separate origin keeps those away from the API that edits the project.
//! The editor shows the preview in a frame and the two talk by messages.
//!
//! Nothing here reaches the network: publishing writes a folder on disk.

pub mod api;
pub mod preview;
pub mod ui;
pub mod workspace;

use std::future::IntoFuture;
use std::net::{IpAddr, SocketAddr};
use std::sync::{Arc, Mutex, MutexGuard};

use tokio::net::TcpListener;
use tokio::sync::watch;

pub use workspace::{Workspace, WorkspaceError};

/// What the request handlers share.
#[derive(Clone)]
pub struct AppState {
    workspace: Arc<Mutex<Workspace>>,
    /// The draft's revision, for the preview pages to follow.
    revision: watch::Sender<u64>,
    /// The origins of the two listeners: `http://127.0.0.1:4700`.
    pub editor_origin: String,
    pub preview_origin: String,
    /// The `Host` values the editor answers to.
    allowed_hosts: Arc<Vec<String>>,
}

impl AppState {
    pub fn new(workspace: Workspace, editor: SocketAddr, preview: SocketAddr) -> Self {
        let (revision, _) = watch::channel(workspace.revision());
        let mut allowed_hosts = vec![editor.to_string()];
        if editor.ip().is_loopback() {
            allowed_hosts.push(format!("localhost:{}", editor.port()));
            allowed_hosts.push(format!("127.0.0.1:{}", editor.port()));
        }
        AppState {
            workspace: Arc::new(Mutex::new(workspace)),
            revision,
            editor_origin: format!("http://{}", browser_addr(editor)),
            preview_origin: format!("http://{}", browser_addr(preview)),
            allowed_hosts: Arc::new(allowed_hosts),
        }
    }

    /// The workspace. A handler that panicked while holding it must not take
    /// the editor down with it, so a poisoned lock is used as it is: every
    /// change is saved before the lock is released.
    pub fn workspace(&self) -> MutexGuard<'_, Workspace> {
        self.workspace
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// Tells the open preview pages that the draft changed.
    pub fn announce(&self, revision: u64) {
        self.revision.send_replace(revision);
    }

    pub fn revisions(&self) -> watch::Receiver<u64> {
        self.revision.subscribe()
    }
}

/// The address a browser on this machine should use for a listener: an
/// "any address" bind is reached through the loopback address.
fn browser_addr(addr: SocketAddr) -> SocketAddr {
    if addr.ip().is_unspecified() {
        let loopback: IpAddr = if addr.is_ipv4() {
            std::net::Ipv4Addr::LOCALHOST.into()
        } else {
            std::net::Ipv6Addr::LOCALHOST.into()
        };
        SocketAddr::new(loopback, addr.port())
    } else {
        addr
    }
}

/// A running editor: the two listeners, bound and ready.
pub struct Server {
    pub state: AppState,
    editor: TcpListener,
    preview: TcpListener,
}

impl Server {
    /// Binds the editor to `port` and the preview to the port after it. Port
    /// 0 lets the system pick both.
    pub async fn bind(workspace: Workspace, host: IpAddr, port: u16) -> std::io::Result<Self> {
        let editor = TcpListener::bind(SocketAddr::new(host, port)).await?;
        let preview_port = if port == 0 {
            0
        } else {
            port.checked_add(1).unwrap_or(0)
        };
        let preview = TcpListener::bind(SocketAddr::new(host, preview_port)).await?;
        let state = AppState::new(workspace, editor.local_addr()?, preview.local_addr()?);
        Ok(Server {
            state,
            editor,
            preview,
        })
    }

    /// Serves until `shutdown` resolves.
    pub async fn run(
        self,
        shutdown: impl std::future::Future<Output = ()> + Send + 'static,
    ) -> std::io::Result<()> {
        let (stop, _) = watch::channel(false);
        let wait = |mut stopped: watch::Receiver<bool>| async move {
            let _ = stopped.wait_for(|stopped| *stopped).await;
        };
        let editor = axum::serve(self.editor, api::router(self.state.clone()))
            .with_graceful_shutdown(wait(stop.subscribe()));
        let preview = axum::serve(self.preview, preview::router(self.state.clone()))
            .with_graceful_shutdown(wait(stop.subscribe()));
        let stopper = stop.clone();
        tokio::spawn(async move {
            shutdown.await;
            stopper.send_replace(true);
        });
        let (editor, preview) = tokio::join!(editor.into_future(), preview.into_future());
        editor.and(preview)
    }
}
