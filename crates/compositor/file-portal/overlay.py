"""Integrate the Linux picker in a separate build of Ferron Files."""
from pathlib import Path

src = Path("crates/rf-app/src")
stub = src / "linux_stubs.rs"
text = stub.read_text()
start = text.index("    // The picker does not run on Linux")
end = text.index("    pub(crate) fn mirror_windows_apps", start)
text = text[:start] + text[end:]
for name in ("cancel", "accept", "picked", "pick_address_file", "footer"):
    pos = text.index(f"    pub(crate) fn {name}(", start)
    end = text.index("\n    }", pos) + 6 if name == "footer" else text.index("\n", pos)
    text = text[:pos] + text[end:]
text = text[:start] + Path(__file__).with_name("picker.rs").read_text() + text[start:]
text = text.replace("pub mode: Mode,", "pub mode: Mode, replace: std::cell::RefCell<Option<PathBuf>>,")
text = text.replace("pub fn patterns(&self) -> String { String::new() }", 'pub fn patterns(&self) -> String { std::env::var("FERRON_PATTERNS").unwrap_or_default() }')
stub.write_text(text)

main = src / "lib.rs"
text = main.read_text()
start = text.index("                // On Linux the picker is a stub")
end = text.index("\n            }", start)
main.write_text(text[:start] + text[end:])

# Reuse the existing picker workspace without Windows placement tracking.
workspace = src / "workspace.rs"
text = workspace.read_text()
start = text.index("    #[cfg(windows)]\n    pub(crate) fn set_picker(")
body = text.index("    pub(crate) fn set_picker(", start)
end = text.index("        // the dialog's size", body)
close = text.index("        // closing the window", end)
workspace.write_text(text[:start] + text[body:end] + text[close:])
