use anyhow::{bail, Result};
use std::process::Command;

pub struct PasswordService;

impl PasswordService {
    pub fn change_password() -> Result<()> {
        let status = Command::new("passwd").status()?;

        if !status.success() {
            bail!("Password change was unsuccessful");
        }

        Ok(())
    }

    pub fn open_password_dialog() -> Result<()> {
        Command::new("alacritty")
            .args([
                "--title",
                "Change Password",
                "-e",
                "passwd",
            ])
            .spawn()?;

        Ok(())
    }
}