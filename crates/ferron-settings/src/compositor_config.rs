use anyhow::{Context, Result, bail};
use std::{fs, io::Write, path::PathBuf};

pub fn path() -> Result<PathBuf> {
    let home = std::env::var_os("XDG_CONFIG_HOME")
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
        .or_else(|| {
            std::env::var_os("HOME")
                .map(PathBuf::from)
                .map(|home| home.join(".config"))
        })
        .context("Unable to locate config directory")?;

    Ok(home.join("ferron/config.kdl"))
}

pub fn save(
    path: &std::path::Path,
    original: &str,
    updated: &str,
    backup_name: &str,
) -> Result<()> {
    let parent = path.parent().context("Missing config directory")?;

    let metadata = fs::symlink_metadata(path)?;

    if metadata.file_type().is_symlink() {
        bail!("Refusing to replace a symbolic link");
    }

    if fs::read_to_string(path)? != original {
        bail!("Config changed elsewhere. Reload settings first.");
    }
    let backup = parent.join(backup_name);

    // Create a private temporary backup.
    let mut backup_file = tempfile::NamedTempFile::new_in(parent)?;

    backup_file.write_all(original.as_bytes())?;
    backup_file.as_file().sync_all()?;
    backup_file.persist(&backup)?;

    // Write the new configuration into a temporary file.
    let mut temporary = tempfile::NamedTempFile::new_in(parent)?;

    temporary.write_all(updated.as_bytes())?;

    temporary
        .as_file()
        .set_permissions(metadata.permissions())?;

    temporary.as_file().sync_all()?;

    let result = std::process::Command::new("ferron")
        .arg("validate")
        .arg("-c")
        .arg(temporary.path())
        .output()
        .context("Could not run ferron validate")?;
    if !result.status.success() {
        bail!("Ferron rejected the change. Your configuration is unchanged.")
    }
    // Check again immediately before replacing the file.
    if fs::read_to_string(path)? != original {
        bail!("Config changed during save. Reload settings first.");
    }

    // Atomically replace config.kdl.
    temporary.persist(path)?;

    Ok(())
}
