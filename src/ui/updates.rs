use gpui::{Context, SharedString};

use super::TodoApp;
use crate::update::{self, Release};
use logseq_todo::config::Config;

pub(super) struct Updates {
    pub(super) automatic: bool,
    pub(super) status: Status,
    pub(super) whats_new: Option<SharedString>,
}

pub(super) enum Status {
    Idle,
    Checking(bool),
    Current,
    CheckFailed,
    Available(Release, bool),
    #[cfg(any(target_os = "macos", target_os = "windows"))]
    Installing,
    #[cfg(any(target_os = "macos", target_os = "windows"))]
    InstallFailed(Release, String),
    #[cfg(any(target_os = "macos", target_os = "windows"))]
    Restart(update::Installed, bool),
}

impl Status {
    pub(super) fn can_check(&self) -> bool {
        match self {
            Self::Checking(_) => false,
            #[cfg(any(target_os = "macos", target_os = "windows"))]
            Self::Installing | Self::Restart(..) => false,
            _ => true,
        }
    }

    pub(super) fn can_dismiss(&self) -> bool {
        match self {
            Self::Idle | Self::Checking(_) => false,
            #[cfg(any(target_os = "macos", target_os = "windows"))]
            Self::Installing | Self::Restart(..) => false,
            _ => true,
        }
    }
}

/// What the settings row says while a downloaded update waits to be applied.
///
/// macOS restarts into the installed build, while Windows has staged an Inno Setup installer and
/// the button closes the app to let it run. The row used the macOS words on both, so a Windows
/// user was told the update was installed and offered a restart that would instead quit the app
/// and open an installer. Take the platform as a value rather than reading `cfg!` here, so a macOS
/// test run covers the Windows words too.
#[cfg(any(target_os = "macos", target_os = "windows"))]
pub(super) fn restart_copy(windows: bool, failed: bool, can_restart: bool) -> &'static str {
    match (windows, failed, can_restart) {
        (true, true, _) => "update-windows-launch-failed-short",
        (true, false, true) => "update-windows-ready-short",
        (true, false, false) => "update-windows-finish-editing-short",
        (false, true, _) => "update-restart-failed-short",
        // macOS keeps the row's installed wording when editing blocks the restart; the banner
        // above the list is what says why the button is disabled.
        (false, false, _) => "update-installed-short",
    }
}

/// The label on the row's button: what pressing it actually does on this platform.
#[cfg(any(target_os = "macos", target_os = "windows"))]
pub(super) fn restart_action(windows: bool) -> &'static str {
    if windows {
        "update-windows-launch"
    } else {
        "update-restart"
    }
}

impl Updates {
    pub(super) fn load(config: &Config, show_whats_new: bool) -> Self {
        Self {
            automatic: config.automatic_updates,
            status: Status::Idle,
            whats_new: if show_whats_new {
                update::installed_notes(config.last_seen_release_notes.as_deref()).map(Into::into)
            } else {
                None
            },
        }
    }
}

impl TodoApp {
    pub(super) fn dismiss_whats_new(&mut self, cx: &mut Context<Self>) {
        if self.updates.whats_new.take().is_some() {
            self.save_config(
                |config| config.last_seen_release_notes = Some(update::VERSION.to_owned()),
                "error-save-release-notes",
            );
            cx.notify();
        }
    }

    pub fn updates_on_startup(&mut self, cx: &mut Context<Self>) {
        if self.updates.automatic {
            self.check_for_updates(false, cx);
        }
        if self.config_file.is_none()
            || self.updates.whats_new.is_some()
            || self.config.last_seen_release_notes.as_deref() == Some(update::VERSION)
        {
            return;
        }
        let operation = cx
            .background_executor()
            .spawn(async { update::fetch_installed_notes() });
        cx.spawn(async move |this, cx| {
            if let Ok(Some(notes)) = operation.await {
                this.update(cx, |app, cx| {
                    app.updates.whats_new = Some(notes.into());
                    cx.notify();
                })
                .ok();
            }
        })
        .detach();
    }

    pub(super) fn toggle_automatic_updates(&mut self, cx: &mut Context<Self>) {
        self.set_automatic_updates(!self.updates.automatic, cx);
    }

    pub(super) fn set_automatic_updates(&mut self, enabled: bool, cx: &mut Context<Self>) {
        self.updates.automatic = enabled;
        self.save_config(
            |config| config.automatic_updates = enabled,
            "error-save-updates",
        );
        cx.notify();
    }

    pub(super) fn check_for_updates(&mut self, manual: bool, cx: &mut Context<Self>) {
        if !self.updates.status.can_check() {
            return;
        }
        self.updates.status = Status::Checking(manual);
        let operation = cx.background_executor().spawn(async {
            update::check().map(|release| {
                release.map(|release| {
                    let can_install = release.can_install();
                    (release, can_install)
                })
            })
        });
        cx.spawn(async move |this, cx| {
            let result = operation.await;
            this.update(cx, |app, cx| {
                app.updates.status = match result {
                    Ok(Some((release, can_install))) if manual || app.updates.automatic => {
                        Status::Available(release, can_install)
                    }
                    Ok(None) if manual => Status::Current,
                    Err(_) if manual => Status::CheckFailed,
                    _ => Status::Idle,
                };
                cx.notify();
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    pub(super) fn dismiss_update_notice(&mut self, cx: &mut Context<Self>) {
        if self.updates.status.can_dismiss() {
            self.updates.status = Status::Idle;
            cx.notify();
        }
    }

    pub(super) fn get_update(&mut self, cx: &mut Context<Self>) {
        match &self.updates.status {
            #[cfg(any(target_os = "macos", target_os = "windows"))]
            Status::Available(_, true) => self.install_update(cx),
            Status::Available(release, _) => cx.open_url(&release.page()),
            #[cfg(any(target_os = "macos", target_os = "windows"))]
            Status::InstallFailed(release, _) => cx.open_url(&release.page()),
            _ => {}
        }
    }

    #[cfg(any(target_os = "macos", target_os = "windows"))]
    pub(super) fn install_update(&mut self, cx: &mut Context<Self>) {
        if !matches!(self.updates.status, Status::Available(_, true)) {
            return;
        }
        let Status::Available(release, _) =
            std::mem::replace(&mut self.updates.status, Status::Installing)
        else {
            unreachable!();
        };
        let operation = cx.background_executor().spawn(async move {
            let installed = update::install(&release);
            (release, installed)
        });
        cx.spawn(async move |this, cx| {
            let (release, installed) = operation.await;
            this.update(cx, |app, cx| {
                app.updates.status = match installed {
                    Ok(app) => Status::Restart(app, false),
                    Err(error) => {
                        // The banner shows the reason for a moment of attention; the log keeps it
                        // for the report that comes later.
                        eprintln!("Update could not be installed: {error:#}");
                        Status::InstallFailed(release, format!("{error:#}"))
                    }
                };
                cx.notify();
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    #[cfg(any(target_os = "macos", target_os = "windows"))]
    pub(super) fn can_restart_update(&self) -> bool {
        // Editing never blocks the restart: the click writes the open Zoom first. Only held
        // recovered drafts that have to be copied or dismissed would be lost, so that alone
        // keeps the button off.
        self.recovered_drafts.is_empty()
    }

    #[cfg(any(target_os = "macos", target_os = "windows"))]
    pub(super) fn restart_after_update(&mut self, cx: &mut Context<Self>) {
        if !self.can_restart_update() || !matches!(self.updates.status, Status::Restart(..)) {
            return;
        }
        if self.has_unsaved_work(cx) {
            self.request_leave(super::Leave::Restart, cx);
            return;
        }
        self.launch_update_restart(cx);
    }

    /// Start the installed build, or report in the banner that it would not launch.
    #[cfg(any(target_os = "macos", target_os = "windows"))]
    pub(super) fn launch_update_restart(&mut self, cx: &mut Context<Self>) {
        if !matches!(self.updates.status, Status::Restart(..)) {
            return;
        }
        #[cfg(test)]
        let launched = match self.update_restart.take() {
            Some(mut launch) => launch(self.root.as_deref()),
            None => self.restart_installed(),
        };
        #[cfg(not(test))]
        let launched = self.restart_installed();
        match launched {
            Ok(()) => {
                #[cfg(test)]
                {
                    self.quit_completed = true;
                }
                cx.quit();
            }
            Err(_) => {
                if let Status::Restart(_, failed) = &mut self.updates.status {
                    *failed = true;
                }
                cx.notify();
            }
        }
    }

    #[cfg(any(target_os = "macos", target_os = "windows"))]
    fn restart_installed(&mut self) -> anyhow::Result<()> {
        match &mut self.updates.status {
            Status::Restart(installed, _) => installed.restart(self.root.as_deref()),
            _ => Ok(()),
        }
    }
}
