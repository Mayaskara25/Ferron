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
    Custom,
}

#[derive(Default)]
pub struct Disks {
    drives: Vec<Device>,
    selected: usize,
    layout: Layout,
    custom: Custom,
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

#[derive(Default)]
struct Custom {
    btrfs: bool,
    home: String,
    swap: String,
}

struct Partition {
    name: &'static str,
    fs: &'static str,
    bytes: u64,
}

fn gib(text: &str) -> Result<u64, &'static str> {
    if text.is_empty() {
        return Ok(0);
    }
    text.parse::<u64>()
        .ok()
        .and_then(|n| n.checked_mul(GIB))
        .ok_or("Enter whole GiB values of zero or more.")
}

// Planning only. Reserve space for GPT headers and alignment at both ends.
fn plan(
    size: u64,
    efi: bool,
    layout: Layout,
    custom: &Custom,
) -> Result<Vec<Partition>, &'static str> {
    if layout == Layout::Current {
        return Ok(Vec::new());
    }
    let boot = if efi {
        Partition {
            name: "EFI system",
            fs: "FAT32",
            bytes: GIB,
        }
    } else {
        Partition {
            name: "BIOS boot",
            fs: "GPT",
            bytes: 2 << 20,
        }
    };
    let (home, swap) = if layout == Layout::Custom {
        (gib(&custom.home)?, gib(&custom.swap)?)
    } else {
        (0, 0)
    };
    let root = (size & !((1u64 << 20) - 1))
        .checked_sub(2 << 20)
        .and_then(|n| n.checked_sub(boot.bytes))
        .and_then(|n| n.checked_sub(home))
        .and_then(|n| n.checked_sub(swap))
        .filter(|n| *n >= GIB)
        .ok_or("Leave at least 1 GiB for the root preview.")?;
    let fs = if layout == Layout::Btrfs || (layout == Layout::Custom && custom.btrfs) {
        "Btrfs"
    } else {
        "ext4"
    };
    let mut parts = vec![
        boot,
        Partition {
            name: "Root  /",
            fs,
            bytes: root,
        },
    ];
    if home > 0 {
        parts.push(Partition {
            name: "/home",
            fs,
            bytes: home,
        });
    }
    if swap > 0 {
        parts.push(Partition {
            name: "Swap",
            fs: "swap",
            bytes: swap,
        });
    }
    Ok(parts)
}

impl Custom {
    fn controls(&mut self, ui: &mut Ui<'_>) {
        ui.select(
            &mut self.btrfs,
            &[
                (false, "Root and home · ext4"),
                (true, "Root and home · Btrfs"),
            ],
        )
        .w_fill();
        ui.row().w_fill().gap(8).items_center().children(|ui| {
            ui.text("/home GiB").text_size(13);
            ui.text_input(&mut self.home)
                .placeholder("0")
                .max_length(10)
                .w_fill();
            ui.text("Swap GiB").text_size(13);
            ui.text_input(&mut self.swap)
                .placeholder("0")
                .max_length(10)
                .w_fill();
        });
        ui.text("Zero omits a partition. Root takes the rest.")
            .muted()
            .text_size(13);
    }
}

fn current(ui: &mut Ui<'_>, disk: &Device) {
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
}

impl Disks {
    fn proposed(&self) -> Result<Vec<Partition>, &'static str> {
        if self.layout == Layout::Current {
            return Ok(vec![]);
        }
        let disk = self
            .drives
            .get(self.selected)
            .ok_or("Rescan drives first.")?;
        if let Some(reason) = disk.restriction() {
            return Err(reason);
        }
        plan(
            disk.size,
            Path::new("/sys/firmware/efi").exists(),
            self.layout,
            &self.custom,
        )
    }

    pub fn summary(&self) -> String {
        if self.layout == Layout::Current {
            return self
                .drives
                .get(self.selected)
                .map(|disk| format!("{}\nNo partition changes", disk.label()))
                .unwrap_or_else(|| "No drive selected".into());
        }
        let Ok(parts) = self.proposed() else {
            return "Invalid layout".into();
        };
        let mut text = format!("{} · Whole disk · GPT", self.drives[self.selected].label());
        for part in parts {
            text.push_str(&format!(
                "\n{} · {} · {}",
                part.name,
                part.fs,
                capacity(part.bytes)
            ));
        }
        text.push_str("\nWould replace all existing partitions.");
        text
    }

    pub fn scanned(&self) -> bool {
        !self.drives.is_empty()
    }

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
                self.custom = Custom::default();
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
                        (Layout::Custom, "Custom partitions · Whole disk"),
                    ],
                )
                .w_fill();
            }
            ui.separator();
            ui.key((self.selected, self.layout), |ui| {
                ui.scroll()
                    .w_fill()
                    .h(if compact { 100 } else { 206 })
                    .gap(8)
                    .children(|ui| {
                        if self.layout == Layout::Current {
                            current(ui, disk);
                            return;
                        }
                        ui.text("Would replace all partitions · Preview only")
                            .text_size(13)
                            .text_color(Color::hex(0x974509));
                        if self.layout == Layout::Custom {
                            self.custom.controls(ui);
                        }
                        if let Ok(parts) = plan(
                            disk.size,
                            Path::new("/sys/firmware/efi").exists(),
                            self.layout,
                            &self.custom,
                        ) {
                            for part in parts {
                                row(ui, part.name, part.fs, part.bytes);
                            }
                        }
                    });
            });
            if let Err(message) = self.proposed() {
                ui.text(message)
                    .text_size(13)
                    .text_color(Color::hex(0xb42318));
            }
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
                .disabled(self.job.is_some() || self.proposed().is_err())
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
    fn layouts_reserve_boot_and_gpt_and_reject_overflow() {
        let mut c = Custom {
            btrfs: true,
            home: "8".into(),
            swap: "2".into(),
        };
        for efi in [true, false] {
            let parts = plan(32 * GIB, efi, Layout::Custom, &c).unwrap();
            assert_eq!(parts.len(), 4);
            assert_eq!(parts[1].fs, "Btrfs");
            assert_eq!(
                parts.iter().map(|p| p.bytes).sum::<u64>(),
                32 * GIB - (2 << 20)
            );
        }
        for invalid in ["-1", "1.5", "32", "18446744073709551615"] {
            c.home = invalid.into();
            assert!(plan(32 * GIB, true, Layout::Custom, &c).is_err());
        }
    }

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
