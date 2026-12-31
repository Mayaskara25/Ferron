use super::Page;
use cpui::{Color, Style, Ui};
use serde::Deserialize;
use std::{
    path::Path,
    process::Command,
    thread::{self, JoinHandle},
    time::Duration,
};

const GIB: u64 = 1 << 30;

#[derive(Deserialize)]
struct Inventory {
    blockdevices: Vec<Device>,
}

#[derive(Deserialize)]
struct Device {
    name: String,
    #[serde(rename = "type")]
    kind: String,
    size: u64,
    ro: bool,
    rm: bool,
    tran: Option<String>,
    model: Option<String>,
    fstype: Option<String>,
    mountpoints: Option<Vec<Option<String>>>,
    #[serde(default)]
    children: Vec<Device>,
}

impl Device {
    fn in_use(&self) -> bool {
        self.mountpoints
            .iter()
            .flatten()
            .flatten()
            .any(|s| !s.is_empty())
            || self.children.iter().any(|c| c.kind != "part" || c.in_use())
    }

    fn restriction(&self) -> Option<&'static str> {
        if self.ro || self.fstype.as_deref() == Some("iso9660") {
            Some("Read-only media")
        } else if self.rm || self.tran.as_deref() == Some("usb") {
            Some("External media · View only")
        } else if self.in_use() {
            Some("Drive in use · View only")
        } else if self.size <= 2 * GIB {
            Some("Too small for this layout preview")
        } else {
            None
        }
    }

    fn label(&self) -> String {
        let model = self.model.as_deref().unwrap_or("").trim();
        let short: String = model.chars().take(17).collect();
        format!("/dev/{} · {}  {}", self.name, capacity(self.size), short)
    }
}

fn capacity(bytes: u64) -> String {
    if bytes < GIB {
        format!("{} MiB", bytes >> 20)
    } else {
        format!("{:.1} GiB", bytes as f64 / GIB as f64)
    }
}

fn parse(bytes: &[u8]) -> Result<Vec<Device>, &'static str> {
    let data: Inventory =
        serde_json::from_slice(bytes).map_err(|_| "Could not read drive information.")?;
    Ok(data
        .blockdevices
        .into_iter()
        .filter(|d| {
            d.kind == "disk"
                && d.size > 0
                && !d.name.starts_with("zram")
                && !d.name.starts_with("ram")
        })
        .collect())
}

fn discover() -> Result<Vec<Device>, &'static str> {
    let out = Command::new("/usr/bin/lsblk")
        .args([
            "--json",
            "--bytes",
            "--tree",
            "--output",
            "NAME,TYPE,SIZE,RO,RM,TRAN,FSTYPE,MOUNTPOINTS,MODEL",
        ])
        .output()
        .map_err(|_| "Could not start lsblk.")?;
    if !out.status.success() {
        return Err("Could not scan drives. Try again.");
    }
    parse(&out.stdout)
}

#[derive(Default, Clone, Copy, PartialEq, Hash)]
enum Layout {
    #[default]
    Current,
    Ext4,
    Btrfs,
}

#[derive(Default)]
pub struct Disks {
    drives: Vec<Device>,
    selected: usize,
    layout: Layout,
    job: Option<JoinHandle<Result<Vec<Device>, &'static str>>>,
    status: &'static str,
}

fn row(ui: &mut Ui<'_>, name: &str, fs: &str, size: u64) {
    ui.row().w_fill().items_center().gap(10).children(|ui| {
        ui.text(name).font_medium().text_size(13);
        ui.text(fs).muted().text_size(13);
        ui.spacer();
        ui.text(capacity(size)).text_size(13);
    });
}

fn partitions(ui: &mut Ui<'_>, disk: &Device, layout: Layout) {
    if layout == Layout::Current {
        let mut parts = disk.children.iter().filter(|p| p.kind == "part").peekable();
        if parts.peek().is_none() {
            ui.text(disk.fstype.as_deref().unwrap_or("No partitions detected"))
                .muted()
                .text_size(13);
        }
        for part in parts {
            row(
                ui,
                &part.name,
                part.fstype.as_deref().unwrap_or("Unknown"),
                part.size,
            );
        }
    } else {
        let boot = if Path::new("/sys/firmware/efi").exists() {
            row(ui, "EFI system", "FAT32", GIB);
            GIB
        } else {
            row(ui, "BIOS boot", "GPT", 2 << 20);
            2 << 20
        };
        row(
            ui,
            "Root  /",
            if layout == Layout::Ext4 {
                "ext4"
            } else {
                "Btrfs"
            },
            disk.size.saturating_sub(boot),
        );
        ui.text("Whole-drive estimate · Replaces all partitions")
            .text_size(13)
            .text_color(Color::hex(0x974509));
    }
}

impl Disks {
    pub fn scan(&mut self) {
        *self = Self {
            job: Some(thread::spawn(discover)),
            status: "Scanning drives…",
            ..Self::default()
        };
    }

    pub(super) fn show(&mut self, ui: &mut Ui<'_>, compact: bool) -> Option<Page> {
        if self.job.as_ref().is_some_and(JoinHandle::is_finished) {
            match self
                .job
                .take()
                .unwrap()
                .join()
                .unwrap_or(Err("Drive scan failed."))
            {
                Ok(drives) => {
                    self.status = "No drives found. Attach a disk and rescan.";
                    self.drives = drives;
                }
                Err(msg) => self.status = msg,
            }
        }
        if self.job.is_some() {
            ui.request_repaint_after(Duration::from_millis(120));
        }
        let width = if compact { 362 } else { 456 };
        ui.container(
            Style::column()
                .w(width)
                .p(12)
                .gap(10)
                .rounded(16)
                .bg(Color::hex(0xf4f6fa))
                .border(1, Color::hex(0xe1e6ee)),
        )
        .children(|ui| {
            if self.drives.is_empty() {
                ui.text(self.status).text_size(14);
                return;
            }
            let choices: Vec<_> = self
                .drives
                .iter()
                .enumerate()
                .map(|(i, d)| (i, d.label()))
                .collect();
            if ui.select(&mut self.selected, &choices).w_fill().changed() {
                self.layout = Layout::Current;
            }
            let disk = &self.drives[self.selected];
            if let Some(reason) = disk.restriction() {
                ui.text(reason).muted().text_size(14);
            } else {
                ui.select(
                    &mut self.layout,
                    &[
                        (Layout::Current, "Current partitions"),
                        (Layout::Ext4, "Preview whole disk · ext4"),
                        (Layout::Btrfs, "Preview whole disk · Btrfs"),
                    ],
                )
                .w_fill();
            }
            ui.separator();
            ui.key((self.selected, self.layout), |ui| {
                ui.scroll()
                    .w_fill()
                    .h(if compact { 82 } else { 144 })
                    .gap(7)
                    .children(|ui| partitions(ui, disk, self.layout));
            });
        });
        let mut next = None;
        ui.row().gap(8).children(|ui| {
            if ui.button("Back").outline().w(88).clicked() {
                next = Some(Page::Wifi);
            }
            if ui
                .button("Rescan drives")
                .outline()
                .w(132)
                .disabled(self.job.is_some())
                .clicked()
            {
                self.scan();
            }
            if ui
                .button("Continue")
                .primary()
                .w(112)
                .disabled(self.job.is_some())
                .clicked()
            {
                next = Some(Page::Account);
            }
        });
        next
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hides_virtual_memory_and_optical_media_and_protects_mounted_drives() {
        let drives=parse(br#"{"blockdevices":[
            {"name":"zram0","type":"disk","size":9000000000,"ro":false,"rm":false},
            {"name":"sr0","type":"rom","size":9000000000,"ro":true,"rm":true},
            {"name":"vda","type":"disk","size":9000000000,"ro":false,"rm":false,
             "children":[{"name":"vda1","type":"part","size":5000000000,"ro":false,"rm":false,"mountpoints":["/"]}]},
            {"name":"vdb","type":"disk","size":9000000000,"ro":false,"rm":false,"mountpoints":[null]}
        ]}"#).unwrap();
        assert_eq!(drives.len(), 2);
        assert!(drives[0].restriction().is_some());
        assert!(drives[1].restriction().is_none());
    }
}
