//! Run a fullscreen mirror only while both configured outputs are present.
#[path = "../display_config.rs"]
mod config;
use super::ShellApp;
use std::{
    process::{Child, Command},
    time::SystemTime,
};

#[derive(Default)]
pub(super) struct Mirror {
    modified: Option<SystemTime>,
    requested: Option<config::Pair>,
    active: Option<config::Pair>,
    child: Option<Child>,
}

impl Mirror {
    fn stop(&mut self) {
        if let Some(mut child) = self.child.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
        self.active = None;
    }
    pub(super) fn sync(&mut self, app: &ShellApp) {
        let modified = config::path().metadata().and_then(|m| m.modified()).ok();
        if self.modified != modified {
            self.modified = modified;
            self.requested = config::mirror();
            if self.child.is_none() {
                self.active = None;
            }
        }
        let connected = |name: &str| {
            app.bars.values().any(|bar| {
                bar.configured
                    && app
                        .outputs
                        .info(&bar.output)
                        .is_some_and(|o| o.name.as_deref() == Some(name))
            })
        };
        let desired = self
            .requested
            .as_ref()
            .filter(|(src, dst)| src != dst && connected(src) && connected(dst));
        if self.active.as_ref() == desired {
            if let Some(child) = self.child.as_mut() {
                if let Ok(Some(status)) = child.try_wait() {
                    self.child = None;
                    // Respect closing the fullscreen window. Retry on reconnect or reapply.
                    if !status.success() {
                        eprintln!("Ferron mirror exited: {status}");
                    }
                }
            }
            return;
        }
        let next = desired.cloned();
        self.stop();
        let Some((src, dst)) = next else { return };
        let Some(helper) = config::helper() else {
            return;
        };
        match Command::new(helper)
            .args(["--fullscreen", "--fullscreen-output", &dst, "--", &src])
            .spawn()
        {
            Ok(child) => self.child = Some(child),
            Err(err) => eprintln!("Ferron mirror could not start: {err}"),
        }
        self.active = Some((src, dst));
    }
}
impl Drop for Mirror {
    fn drop(&mut self) {
        self.stop();
    }
}
