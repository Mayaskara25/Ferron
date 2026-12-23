use anyhow::{Context, Result, anyhow, bail};
use kdl::{KdlDocument, KdlNode, KdlValue};
use std::{fs, io::Write, path::PathBuf};

use super::{
    formatter::describe,
    model::{Keybind, Property, Trigger},
};

pub struct Service {
    path: PathBuf,
    original: String,
}

fn path() -> Result<PathBuf> {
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

// KDL slash-dash preserves an unassigned action, including nested triggers,
// while keeping it out of the compositor's active shortcut list.
const EMPTY: &str = "FerronUnassigned";
const DISABLED: &str = "/-FerronUnassigned";
fn editable(source: &str) -> Result<KdlDocument> {
    source
        .replace(DISABLED, "  FerronUnassigned")
        .parse()
        .map_err(|e| anyhow!("Invalid configuration: {e}"))
}

impl Service {
    #[cfg(test)]
    pub(super) fn test_config(path: PathBuf) -> Self {
        Self {
            original: fs::read_to_string(&path).unwrap(),
            path,
        }
    }

    pub fn new() -> Result<Self> {
        let path = path()?;

        let original = fs::read_to_string(&path)
            .with_context(|| format!("Unable to read {}", path.display()))?;

        Ok(Self { path, original })
    }

    pub fn reload(&mut self) -> Result<Vec<Keybind>> {
        let source = fs::read_to_string(&self.path)?;
        let bindings = parse(&source)?;

        self.original = source;

        Ok(bindings)
    }

    pub fn bindings(&self) -> Result<Vec<Keybind>> {
        parse(&self.original)
    }

    pub fn update(&mut self, binding: &Keybind, new_keys: &str, replace: bool) -> Result<()> {
        let new_keys = new_keys.trim();

        validate(new_keys)?;

        if fs::read_to_string(&self.path)? != self.original {
            bail!("Config was edited elsewhere. Reload shortcuts first.");
        }

        let document = editable(&self.original)?;
        let binds = document
            .nodes()
            .iter()
            .find(|node| node.name().value() == "binds")
            .and_then(KdlNode::children)
            .context("No binds section found")?;

        let nodes = binds.nodes();

        let current = nodes
            .get(binding.index)
            .context("Keybinding no longer exists")?;

        if current.name().value()
            != if binding.keys.is_empty() {
                EMPTY
            } else {
                &binding.keys
            }
        {
            bail!("Keybinding changed. Reload shortcuts first.");
        }

        // Replace only key names. The editable marker has the same byte length
        // as the slash-dash node so spans still point into the original file.
        let span = current.name().span();
        let mut start = span.offset();
        if binding.keys.is_empty() {
            start = start.checked_sub(2).context("Invalid disabled binding")?;
            if !self.original[start..].starts_with(DISABLED) {
                bail!("Invalid disabled binding")
            }
        }
        let mut edits = vec![(start..span.offset() + span.len(), new_keys)];
        let wanted = canonical(new_keys);

        for (index, node) in nodes.iter().enumerate() {
            if index != binding.index && canonical(node.name().value()) == wanted {
                if !replace {
                    bail!("{new_keys} is already assigned");
                }
                let span = node.name().span();
                edits.push((span.offset()..span.offset() + span.len(), DISABLED));
            }
        }
        edits.sort_by_key(|(range, _)| std::cmp::Reverse(range.start));
        let mut updated = self.original.clone();
        for (range, value) in edits {
            updated.replace_range(range, value);
        }
        // Check that the updated configuration remains valid KDL.
        updated
            .parse::<KdlDocument>()
            .map_err(|e| anyhow!("Invalid updated configuration: {e}"))?;

        self.save(&updated)?;

        self.original = updated;

        Ok(())
    }

    fn save(&self, updated: &str) -> Result<()> {
        let parent = self.path.parent().context("Missing config directory")?;

        let metadata = fs::symlink_metadata(&self.path)?;

        if metadata.file_type().is_symlink() {
            bail!("Refusing to replace a symbolic link");
        }

        let backup = parent.join("config.kdl.keybinds.bak");

        // Create a private temporary backup.
        let mut backup_file = tempfile::NamedTempFile::new_in(parent)?;

        backup_file.write_all(self.original.as_bytes())?;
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
            bail!("Ferron rejected this shortcut. Your configuration is unchanged.")
        }
        // Check again immediately before replacing the file.
        if fs::read_to_string(&self.path)? != self.original {
            bail!("Config changed during save. Reload shortcuts first.");
        }

        // Atomically replace config.kdl.
        temporary.persist(&self.path)?;

        Ok(())
    }
}

pub(super) fn parse(source: &str) -> Result<Vec<Keybind>> {
    let document = editable(source)?;
    let binds = document
        .get("binds")
        .and_then(KdlNode::children)
        .context("No binds section found")?;

    let mut bindings = Vec::new();

    for (index, binding) in binds.nodes().iter().enumerate() {
        let Some(children) = binding.children() else {
            continue;
        };

        for action in children.nodes() {
            match action.name().value() {
                "press" | "release" => {
                    let trigger = if action.name().value() == "release" {
                        Trigger::Release
                    } else {
                        Trigger::Press
                    };

                    if let Some(actions) = action.children() {
                        for action in actions.nodes() {
                            bindings.push(build(index, binding, action, trigger));
                        }
                    }
                }

                _ => {
                    bindings.push(build(index, binding, action, Trigger::Press));
                }
            }
        }
    }

    Ok(bindings)
}

fn build(index: usize, binding: &KdlNode, action: &KdlNode, trigger: Trigger) -> Keybind {
    let keys = if binding.name().value() == EMPTY {
        String::new()
    } else {
        binding.name().value().to_owned()
    };
    let action_name = action.name().value().to_owned();

    let arguments: Vec<String> = action
        .entries()
        .iter()
        .filter(|entry| entry.name().is_none())
        .map(|entry| value_to_string(entry.value()))
        .collect();

    let properties: Vec<Property> = binding
        .entries()
        .iter()
        .filter_map(|entry| {
            let name = entry.name()?.value().to_owned();

            Some(Property {
                name,
                value: value_to_string(entry.value()),
            })
        })
        .collect();

    let title = binding
        .get("hotkey-overlay-title")
        .and_then(|entry| entry.value().as_string())
        .map(str::to_owned)
        .unwrap_or_else(|| describe(&action_name, &arguments));

    Keybind {
        index,
        keys,
        title,
        action: action_name,
        arguments,
        trigger,
        properties,
    }
}

fn value_to_string(value: &KdlValue) -> String {
    value
        .as_string()
        .map(str::to_owned)
        .unwrap_or_else(|| value.to_string())
}
pub(super) fn canonical(keys: &str) -> Vec<String> {
    let mut parts: Vec<String> = keys
        .split('+')
        .map(|part| match part.trim().to_ascii_lowercase().as_str() {
            "mod" | "super" | "win" => "super".into(),
            "control" => "ctrl".into(),
            "enter" => "return".into(),
            other => other.to_owned(),
        })
        .collect();

    parts.sort();

    parts
}

pub(super) fn validate(keys: &str) -> Result<()> {
    if keys.is_empty() {
        bail!("Shortcut cannot be empty");
    }

    if !keys
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '_' | '-'))
    {
        bail!("Shortcut contains invalid characters");
    }

    let parts: Vec<&str> = keys.split('+').collect();

    if parts.iter().any(|part| part.is_empty()) {
        bail!("Shortcut contains an empty key");
    }

    let mut modifiers = Vec::new();

    for modifier in &parts[..parts.len() - 1] {
        let modifier = modifier.to_ascii_lowercase();

        if !matches!(
            modifier.as_str(),
            "mod" | "super" | "ctrl" | "alt" | "shift"
        ) {
            bail!("Unsupported modifier: {modifier}");
        }

        if modifiers.contains(&modifier) {
            bail!("Duplicate modifier: {modifier}");
        }

        modifiers.push(modifier);
    }

    Ok(())
}
