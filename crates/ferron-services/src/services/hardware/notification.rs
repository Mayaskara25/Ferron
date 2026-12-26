use std::collections::HashMap;

use zbus::{Connection, Proxy, zvariant::Value};

use super::model::HardwareEvent;

pub async fn send(connection: &Connection, event: HardwareEvent) -> zbus::Result<()> {
    let (device, connected) = match event {
        HardwareEvent::Connected(device) => (device, true),
        HardwareEvent::Disconnected(device) => (device, false),
    };

    let state = if connected {
        "connected"
    } else {
        "disconnected"
    };

    let title = format!("{} {}", device.kind.label(), state);

    let icon = device.kind.icon();

    let body: String = device
        .name
        .chars()
        .filter(|c| !c.is_control() && !matches!(c, '<' | '>' | '&'))
        .take(128)
        .collect();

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
