use cpui::{Bitmap, IconName, Style, Ui};
use std::fs;

type Details = Vec<(&'static str, String)>;

pub struct About {
    logo: Option<Bitmap>,
    hardware: Details,
    software: Details,
}

fn read(path: &str) -> String {
    fs::read_to_string(path)
        .unwrap_or_default()
        .trim()
        .to_owned()
}

fn field<'a>(text: &'a str, key: &str, separator: char) -> Option<&'a str> {
    text.lines().find_map(|line| {
        let (name, value) = line.split_once(separator)?;
        let value = value.trim().trim_matches(['"', '\'']);
        (name.trim() == key && !value.is_empty()).then_some(value)
    })
}

fn model() -> String {
    let value = |key: &str| read(&format!("/sys/class/dmi/id/{key}"));
    let vendor = value("sys_vendor");
    let name = value("product_name");
    let version = value("product_version");
    // Some vendors report a machine type in product_name and the familiar model in product_version.
    let product = if version.contains(' ')
        && !name.contains(' ')
        && !version.to_lowercase().starts_with("to be filled")
    {
        version
    } else {
        name
    };
    if product.to_lowercase().starts_with(&vendor.to_lowercase()) {
        product
    } else {
        format!("{vendor} {product}").trim().to_owned()
    }
}

fn memory(text: &str) -> Option<String> {
    let kib = field(text, "MemTotal", ':')?
        .strip_suffix(" kB")?
        .trim()
        .parse::<u64>()
        .ok()?;
    Some(format!("{:.1} GiB", kib as f64 / 1_048_576.))
}

fn logo() -> Option<Bitmap> {
    use resvg::{
        tiny_skia::{Pixmap, Transform},
        usvg,
    };
    let tree = usvg::Tree::from_data(
        include_bytes!("../../ferron-themes/assets/icons/ferron.svg"),
        &Default::default(),
    )
    .ok()?;
    let mut pixels = Pixmap::new(96, 96)?;
    resvg::render(&tree, Transform::from_scale(4., 4.), &mut pixels.as_mut());
    let mut rgba = pixels.take();
    for pixel in rgba.chunks_exact_mut(4) {
        pixel[..3].fill(255);
    }
    Bitmap::from_rgba(96, 96, rgba)
}

impl About {
    pub fn load() -> Self {
        let mut os = read("/etc/os-release");
        if os.is_empty() {
            os = read("/usr/lib/os-release");
        }
        let cpu = read("/proc/cpuinfo");
        let processor = ["model name", "Hardware", "Processor"]
            .iter()
            .find_map(|key| field(&cpu, key, ':'))
            .unwrap_or("Unavailable");
        let hardware = vec![
            ("Device name", read("/proc/sys/kernel/hostname")),
            ("Model", model()),
            ("Processor", processor.to_owned()),
            (
                "Usable RAM",
                memory(&read("/proc/meminfo")).unwrap_or_default(),
            ),
            (
                "Storage",
                crate::general::home_disk()
                    .map(|d| format!("{:.1} GiB available of {:.1} GiB", d.available, d.total))
                    .unwrap_or_default(),
            ),
            ("Architecture", std::env::consts::ARCH.to_owned()),
        ];
        let software = vec![
            (
                "Operating system",
                field(&os, "PRETTY_NAME", '=')
                    .or_else(|| field(&os, "NAME", '='))
                    .unwrap_or("Linux")
                    .to_owned(),
            ),
            ("Linux kernel", read("/proc/sys/kernel/osrelease")),
            (
                "Session",
                std::env::var("XDG_SESSION_TYPE").unwrap_or_default(),
            ),
            ("Ferron Settings", env!("CARGO_PKG_VERSION").to_owned()),
        ];
        Self {
            logo: logo(),
            hardware,
            software,
        }
    }

    fn summary(&self) -> String {
        let mut text = String::from("Ferron Desktop");
        for (label, value) in self.hardware.iter().chain(&self.software) {
            if !value.is_empty() && *label != "Device name" {
                text.push_str(&format!("\n{label}: {value}"));
            }
        }
        text
    }

    pub fn show(&self, ui: &mut Ui) {
        ui.card().w_fill().gap(12).children(|ui| {
            ui.row().items_center().w_fill().gap(16).children(|ui| {
                if let Some(icon) = &self.logo {
                    let accent = ui.theme().accent;
                    ui.container(
                        Style::row()
                            .w(68)
                            .h(68)
                            .rounded(18)
                            .bg(accent)
                            .items_center()
                            .justify_center(),
                    )
                    .children(|ui| {
                        ui.image(icon).size(44, 44).alt("Ferron");
                    });
                }
                ui.column().w_fill().gap(4).children(|ui| {
                    ui.text("About").muted().text_sm();
                    ui.heading("Ferron Desktop").text_size(22);
                });
            });
        });
        for (title, rows) in [("Hardware", &self.hardware), ("Software", &self.software)] {
            ui.column().w_fill().gap(8).children(|ui| {
                ui.heading(title).text_size(14);
                ui.card().w_fill().gap(10).children(|ui| {
                    let mut first = true;
                    for (key, value) in rows {
                        if value.is_empty() {
                            continue;
                        }
                        if !first {
                            ui.separator();
                        }
                        first = false;
                        ui.row().w_fill().gap(12).items_center().children(|ui| {
                            ui.text(*key).w(132).muted().text_sm();
                            ui.text(value).w_fill().selectable();
                        });
                    }
                });
            });
        }
        if ui
            .button("Copy system details")
            .icon(IconName::Copy)
            .outline()
            .clicked()
        {
            ui.copy_text(&self.summary());
            ui.toast("System details copied")
                .description("Device name excluded.")
                .success();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn parses_linux_fields() {
        assert_eq!(
            field(
                "NAME=Linux\nPRETTY_NAME=\"Fedora Linux 45\"",
                "PRETTY_NAME",
                '='
            ),
            Some("Fedora Linux 45")
        );
        assert_eq!(
            field("model name\t: Test CPU", "model name", ':'),
            Some("Test CPU")
        );
        assert_eq!(memory("MemTotal: 16777216 kB").as_deref(), Some("16.0 GiB"));
        assert_eq!(memory("MemFree: 23 kB"), None);
    }

    #[test]
    fn summary_omits_hostname_and_missing_fields() {
        let about = About {
            logo: None,
            hardware: vec![("Device name", "private".into()), ("Model", String::new())],
            software: vec![("Session", "wayland".into())],
        };
        assert_eq!(about.summary(), "Ferron Desktop\nSession: wayland");
    }
}
