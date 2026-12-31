//! Optional Claude Code status line integration shared by the widget and top bar.
use serde_json::{Value, json};
use std::{
    env, fs,
    io::{self, Write},
    path::{Path, PathBuf},
};

fn settings_path() -> io::Result<PathBuf> {
    let dir = env::var_os("CLAUDE_CONFIG_DIR")
        .map(PathBuf::from)
        .or_else(|| env::var_os("HOME").map(|h| PathBuf::from(h).join(".claude")))
        .ok_or_else(|| io::Error::other("Missing Claude configuration directory"))?;
    Ok(dir.join("settings.json"))
}

fn update(path: &Path, connect: bool) -> io::Result<()> {
    if path.is_symlink() {
        return Err(io::Error::other(
            "Edit the linked Claude settings file manually.",
        ));
    }
    let mut config: Value = match fs::read(path) {
        Ok(bytes) => serde_json::from_slice(&bytes)?,
        Err(e) if e.kind() == io::ErrorKind::NotFound => json!({}),
        Err(e) => return Err(e),
    };
    let obj = config
        .as_object_mut()
        .ok_or_else(|| io::Error::other("Invalid Claude settings"))?;
    let ours = json!({"type":"command","command":"ferron-shell --claude-status"});
    match obj.get("statusLine") {
        Some(other) if *other != ours => {
            return Err(io::Error::other(
                "Custom status line preserved. Pipe its input to ferron-shell --claude-status to share limits.",
            ));
        }
        Some(_) if connect => return Ok(()),
        None if !connect => return Ok(()),
        _ => {}
    }
    if connect {
        obj.insert("statusLine".into(), ours);
    } else {
        obj.remove("statusLine");
    }
    let dir = path.parent().unwrap();
    fs::create_dir_all(dir)?;
    let mut tmp = tempfile::NamedTempFile::new_in(dir)?;
    serde_json::to_writer_pretty(&mut tmp, &config)?;
    writeln!(tmp)?;
    tmp.persist(path)?;
    Ok(())
}

pub fn connection(ui: &mut cpui::Ui<'_>) {
    ui.text("Share Claude Code’s 5-hour and weekly limits through its status line. Only usage and reset times are saved locally.").text_sm().muted().w_fill();
    ui.row().gap(8).children(|ui| {
        for (title, connect) in [("Connect Claude Code", true), ("Disconnect", false)] {
            if ui.button(title).small().outline().clicked() {
                match settings_path().and_then(|path| update(&path, connect)) {
                    Ok(()) => {
                        ui.toast(if connect {
                            "Claude Code connected"
                        } else {
                            "Claude Code disconnected"
                        })
                        .description("Restart Claude Code to refresh its status line.")
                        .success();
                    }
                    Err(e) => {
                        ui.toast("Claude settings unchanged")
                            .description(e.to_string())
                            .danger();
                    }
                }
            }
        }
    });
}

pub fn icon(ui: &mut cpui::Ui<'_>) {
    use resvg::{
        tiny_skia::{Pixmap, Transform},
        usvg,
    };
    thread_local! {
        static ICON:Option<cpui::Bitmap>=(||{
            let svg=include_bytes!("../../../../ferron-extension/extensions/crates/claude-widget/src/claude.svg");
            let tree=usvg::Tree::from_data(svg,&Default::default()).ok()?;
            let mut pixels=Pixmap::new(36,36)?;
            resvg::render(&tree,Transform::from_scale(1.5,1.5),&mut pixels.as_mut());
            let mut data=pixels.take();
            for p in data.chunks_exact_mut(4){p[..3].copy_from_slice(&[217,119,87]);}
            cpui::Bitmap::from_rgba(36,36,data)
        })();
    }
    ICON.with(|icon| {
        if let Some(bitmap) = icon {
            ui.image(bitmap).size(18, 18).alt("Claude Code");
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn connection_is_reversible_and_never_replaces_custom_commands() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        fs::write(&path, br#"{"model":"test"}"#).unwrap();
        update(&path, true).unwrap();
        let read = || serde_json::from_slice::<Value>(&fs::read(&path).unwrap()).unwrap();
        assert_eq!(
            read()["statusLine"]["command"],
            "ferron-shell --claude-status"
        );
        update(&path, false).unwrap();
        assert_eq!(read(), json!({"model":"test"}));
        let custom = br#"{"statusLine":{"command":"custom"}}"#;
        fs::write(&path, custom).unwrap();
        for connect in [true, false] {
            assert!(update(&path, connect).is_err());
        }
        assert_eq!(fs::read(path).unwrap(), custom);
    }
}
