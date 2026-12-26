use std::{collections::HashMap, io, os::fd::AsRawFd, path::PathBuf};

use tokio::sync::mpsc::Sender;

use udev::{Device, Enumerator, EventType, MonitorBuilder};

use super::model::{DeviceKind, HardwareDevice, HardwareEvent};

fn property(device: &Device, key: &str) -> Option<String> {
    device
        .property_value(key)
        .map(|value| value.to_string_lossy().into_owned())
}

fn classify(device: &Device) -> DeviceKind {
    let interfaces = property(device, "ID_USB_INTERFACES")
        .unwrap_or_default()
        .to_lowercase();

    let classes: Vec<&str> = interfaces
        .split(':')
        .filter(|value| !value.is_empty())
        .collect();

    let keyboard = classes.contains(&"030101");
    let mouse = classes.contains(&"030102");

    if keyboard && mouse {
        return DeviceKind::KeyboardMouse;
    }

    if keyboard {
        return DeviceKind::Keyboard;
    }

    if mouse {
        return DeviceKind::Mouse;
    }

    if property(device, "ID_MTP_DEVICE").as_deref() == Some("1") {
        return DeviceKind::Phone;
    }

    if classes.iter().any(|class| class.starts_with("08")) {
        return DeviceKind::Storage;
    }

    if classes.iter().any(|class| class.starts_with("01")) {
        return DeviceKind::Audio;
    }

    if classes.iter().any(|class| class.starts_with("0e")) {
        return DeviceKind::Camera;
    }

    if classes
        .iter()
        .any(|class| class.starts_with("02") || class.starts_with("0a") || class.starts_with("e0"))
    {
        return DeviceKind::Network;
    }

    DeviceKind::Usb
}

fn describe(device: &Device) -> HardwareDevice {
    let kind = classify(device);

    let name = property(device, "ID_MODEL_FROM_DATABASE")
        .or_else(|| {
            device
                .attribute_value("product")
                .map(|value| value.to_string_lossy().into_owned())
        })
        .or_else(|| property(device, "ID_MODEL"))
        .unwrap_or_else(|| kind.label().to_owned());

    HardwareDevice {
        name: name.replace('_', " "),
        kind,
    }
}

fn is_usb_device(device: &Device) -> bool {
    device.devtype().is_some_and(|value| value == "usb_device")
}

pub fn run(tx: Sender<HardwareEvent>) -> Result<(), Box<dyn std::error::Error>> {
    let monitor = MonitorBuilder::new()?.match_subsystem("usb")?.listen()?;

    let mut devices: HashMap<PathBuf, HardwareDevice> = HashMap::new();

    // Register existing devices without showing
    // notifications during desktop startup.
    let mut enumerator = Enumerator::new()?;

    enumerator.match_subsystem("usb")?;

    for device in enumerator.scan_devices()? {
        if is_usb_device(&device) {
            devices.insert(device.syspath().to_path_buf(), describe(&device));
        }
    }

    println!("Ferron hardware monitor started");

    let mut poll_fd = libc::pollfd {
        fd: monitor.as_raw_fd(),
        events: libc::POLLIN,
        revents: 0,
    };

    loop {
        // Sleep until the kernel reports a hardware event.
        let result = unsafe { libc::poll(&mut poll_fd, 1, -1) };

        if result < 0 {
            let error = io::Error::last_os_error();

            if error.kind() == io::ErrorKind::Interrupted {
                continue;
            }

            return Err(error.into());
        }

        if poll_fd.revents & (libc::POLLERR | libc::POLLHUP | libc::POLLNVAL) != 0 {
            return Err(io::Error::other("udev monitor disconnected").into());
        }

        for event in monitor.iter() {
            let path = event.syspath().to_path_buf();

            match event.event_type() {
                EventType::Add => {
                    if !is_usb_device(&event.device()) {
                        continue;
                    }

                    if devices.contains_key(&path) {
                        continue;
                    }

                    let device = describe(&event.device());

                    devices.insert(path, device.clone());

                    if tx.blocking_send(HardwareEvent::Connected(device)).is_err() {
                        return Ok(());
                    }
                }

                EventType::Remove => {
                    if let Some(device) = devices.remove(&path) {
                        if tx
                            .blocking_send(HardwareEvent::Disconnected(device))
                            .is_err()
                        {
                            return Ok(());
                        }
                    }
                }

                _ => {}
            }
        }
    }
}
