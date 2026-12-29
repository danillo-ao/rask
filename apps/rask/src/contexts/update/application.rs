//! Casos de uso da atualização (SPEC-0035 e SPEC-0045 seção 6): localizar o bundle, buscar,
//! instalar, reiniciar, escolher o modo.
use super::domain::{AppVersion, PublishedRelease, Update, UpdateMode, UpdateState, bundle_of, no_write_access};
use crate::shared_kernel::Clock;
use async_trait::async_trait;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

/// The latest published release (SPEC-0035 section 7). The error is the reason shown to the user.
#[async_trait]
pub trait ReleaseFeed: Send + Sync {
    async fn latest(&self) -> Result<PublishedRelease, String>;
}

/// Replaces the bundle in place and reopens it (SPEC-0035 section 7). Errors are reasons shown to the user.
#[async_trait]
pub trait Installer: Send + Sync {
    fn can_write(&self, dir: &Path) -> bool;
    /// Download, checks and swap. On error the bundle is left as it was.
    async fn install(&self, bundle: &Path, release: &PublishedRelease) -> Result<(), String>;
    /// Opens `bundle` once this process has ended; the caller then closes Rask.
    fn restart(&self, bundle: &Path) -> Result<(), String>;
}

#[derive(Clone, Debug)]
pub struct UpdateView {
    pub running: AppVersion,
    pub state: UpdateState,
    pub mode: UpdateMode,
}

pub struct UpdateService {
    feed: Arc<dyn ReleaseFeed>,
    installer: Arc<dyn Installer>,
    clock: Arc<dyn Clock>,
    bundle: Option<PathBuf>,
    update: Mutex<Update>,
}

impl UpdateService {
    /// Locates the bundle from the running executable; where Rask cannot replace itself the
    /// state is `Unavailable` for the whole execution.
    pub fn new(
        feed: Arc<dyn ReleaseFeed>,
        installer: Arc<dyn Installer>,
        clock: Arc<dyn Clock>,
        running: AppVersion,
        exe: &Path,
        mode: UpdateMode,
    ) -> Arc<Self> {
        let located = bundle_of(exe).map_err(str::to_string).and_then(|bundle| {
            let dir = bundle.parent().unwrap_or(Path::new("/"));
            if installer.can_write(dir) { Ok(bundle) } else { Err(no_write_access(dir)) }
        });
        let update = Update::new(running, located.as_ref().err().cloned(), mode);
        Arc::new(Self { feed, installer, clock, bundle: located.ok(), update: Mutex::new(update) })
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Update> {
        self.update.lock().expect("update state poisoned")
    }

    pub fn view(&self) -> UpdateView {
        let u = self.lock();
        UpdateView { running: u.running(), state: u.state().clone(), mode: u.mode() }
    }

    /// The check on open (SPEC-0035 CA-05): the same as the button, without the user; none in `Manual`.
    pub fn start(self: &Arc<Self>) {
        if self.lock().mode().checks_on_open() {
            self.check();
        }
    }

    pub fn set_mode(&self, mode: UpdateMode) {
        self.lock().set_mode(mode);
    }

    /// "Buscar atualizações": checks and, when a newer version is out, installs it in the background
    /// or, outside `Automatic`, leaves it `Available` (SPEC-0045).
    pub fn check(self: &Arc<Self>) {
        if !self.lock().begin_check() {
            return; // CA-08
        }
        let this = self.clone();
        tokio::spawn(async move { this.run().await });
    }

    async fn run(&self) {
        let Some(bundle) = self.bundle.as_deref() else { return }; // only `Unavailable` has none
        let release = match self.feed.latest().await {
            Ok(r) => r,
            Err(reason) => return self.fail(reason),
        };
        let now = self.clock.now_ms();
        let Some(release) = self.lock().release_found(release, now) else { return };
        self.install_release(bundle, &release).await;
    }

    /// "Instalar X.Y.Z": installs the release waiting in `Available`; nothing in any other state.
    pub fn install(self: &Arc<Self>) {
        let Some(release) = self.lock().begin_install() else { return };
        let this = self.clone();
        tokio::spawn(async move {
            if let Some(bundle) = this.bundle.as_deref() {
                this.install_release(bundle, &release).await;
            }
        });
    }

    async fn install_release(&self, bundle: &Path, release: &PublishedRelease) {
        match self.installer.install(bundle, release).await {
            Ok(()) => self.lock().installed(),
            Err(reason) => self.fail(reason),
        }
    }

    fn fail(&self, reason: String) {
        let now = self.clock.now_ms();
        self.lock().failed(reason, now);
    }

    /// "Reiniciar agora": only once the new version is in place.
    pub fn restart(&self) -> Result<(), String> {
        match (&self.bundle, self.lock().state()) {
            (Some(bundle), UpdateState::ReadyToRestart { .. }) => self.installer.restart(bundle),
            _ => Err("nenhuma versão nova instalada".into()),
        }
    }
}
