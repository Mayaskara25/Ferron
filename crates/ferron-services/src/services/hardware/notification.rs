use std::collections::HashMap;

use zbus::{Connection, Proxy, zvariant::Value};

use super::model::{HardwareDevice, HardwareEvent};

fn notification_content(device: &HardwareDevice, connected: bool) -> (String, String) {
    let state = if connected {
        "connected"
    } else {
        "disconnected"
    };

    let name: String = device
        .name
        .chars()
        .filter(|c| !c.is_control() && !matches!(c, '<' | '>' | '&'))
        .take(128)
        .collect();

    let name = if name.trim().is_empty() {
        device.kind.label()
    } else {
        name.as_str()
    };

    (format!("{name} {state}"), device.kind.label().to_owned())
}

pub async fn send(connection: &Connection, event: HardwareEvent) -> zbus::Result<()> {
    let (device, connected) = match event {
        HardwareEvent::Connected(device) => (device, true),
        HardwareEvent::Disconnected(device) => (device, false),
    };

    let (title, body) = notification_content(&device, connected);
    let icon = device.kind.icon();

    let proxy = Proxy::new(
        connection,
        "org.freedesktop.Notifications",
        "/org/freedesktop/Notifications",
        "org.freedesktop.Notifications",
    )
    .await?;

    let actions: Vec<String> = Vec::new();

    let mut hints: HashMap<&str, Value<'_>> = HashMap::new();

    hints.insert("urgency", Value::from(1u8));

    hints.insert(
        "category",
        Value::from(if connected {
            "device.added"
        } else {
            "device.removed"
        }),
    );

    let _: u32 = proxy
        .call(
            "Notify",
            &(
                "Ferron",
                0u32,
                icon,
                title.as_str(),
                body.as_str(),
                actions,
                hints,
                4000i32,
            ),
        )
        .await?;

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::services::hardware::model::DeviceKind;

    fn device(name: &str) -> HardwareDevice {
        HardwareDevice {
            name: name.to_owned(),
            kind: DeviceKind::Storage,
        }
    }

    #[test]
    fn notification_title_uses_product_name_and_connection_state() {
        let connected = notification_content(&device("SanDisk Ultra"), true);
        assert_eq!(
            connected,
            ("SanDisk Ultra connected".into(), "USB storage".into())
        );

        let disconnected = notification_content(&device("SanDisk Ultra"), false);
        assert_eq!(
            disconnected,
            ("SanDisk Ultra disconnected".into(), "USB storage".into())
        );
    }

    #[test]
    fn notification_title_sanitizes_and_falls_back_for_missing_product_name() {
        let sanitized = notification_content(&device("Drive <&>\n"), true);
        assert_eq!(sanitized.0, "Drive  connected");

        let missing = notification_content(&device(" \n"), true);
        assert_eq!(missing.0, "USB storage connected");
    }
}
