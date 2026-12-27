//! Keep Chromium from initializing its password store before Login is available.
use anyhow::{Result, ensure};
use oo7::dbus::Service;
use std::os::unix::process::CommandExt;

async fn unlock() -> Result<()> {
    let service = Service::encrypted().await?;
    let login = service
        .with_alias("login")
        .await?
        .ok_or_else(|| anyhow::anyhow!("No Login keyring available"))?;
    if login.is_locked().await? {
        login.unlock(None).await?;
        ensure!(!login.is_locked().await?, "Login keyring is still locked");
    }
    Ok(())
}

fn main() -> Result<()> {
    futures::executor::block_on(unlock())?;
    let mut args = std::env::args_os().skip(1);
    if let Some(browser) = args.next() {
        Err(std::process::Command::new(browser).args(args).exec().into())
    } else {
        Ok(())
    }
}
