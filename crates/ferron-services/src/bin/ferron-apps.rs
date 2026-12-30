use ferron_services::services::applications::ApplicationManager;
use std::time::Duration;

const SCOPE_TIMEOUT: Duration = Duration::from_secs(1);

fn scope_name(desktop_id: &str, pid: u32) -> String {
    use std::fmt::Write as _;
    let name = desktop_id.strip_suffix(".desktop").unwrap_or(desktop_id);
    let mut scope = String::from("app-ferron-");
    // Same escaping as the compositor; the cap keeps the unit name valid.
    for c in name.bytes().take(48) {
        if c.is_ascii_alphanumeric() || matches!(c, b':' | b'_' | b'.') {
            scope.push(char::from(c));
        } else {
            let _ = write!(scope, "\\x{c:02x}");
        }
    }
    let _ = write!(scope, "-{pid}.scope");
    scope
}

async fn start_scope(name: &str) -> zbus::Result<()> {
    use zbus::{OwnedObjectPath, Variant};
    let bus = zbus::Connection::session().await?;
    let pids: &[u32] = &[std::process::id()];
    let properties: &[(&str, Variant)] = &[
        (
            "Description",
            Variant::new("Application launched by Ferron"),
        ),
        ("PIDs", Variant::new(pids)),
        ("Slice", Variant::new("app.slice")),
        ("CollectMode", Variant::new("inactive-or-failed")),
    ];
    let aux: &[(&str, &[(&str, Variant)])] = &[];
    let _job: OwnedObjectPath = bus
        .call_method(
            Some("org.freedesktop.systemd1"),
            "/org/freedesktop/systemd1",
            Some("org.freedesktop.systemd1.Manager"),
            "StartTransientUnit",
            &(name, "fail", properties, aux),
        )
        .await?
        .body()
        .deserialize()?;
    // The job is asynchronous: wait until this process has actually moved.
    while !std::fs::read_to_string("/proc/self/cgroup")?.contains(name) {
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    Ok(())
}

/// Move this process into its own scope, so the app it launches does not
/// belong to (and die with) the service that asked for it. Best effort.
fn leave_caller_cgroup(desktop_id: &str) {
    let name = scope_name(desktop_id, std::process::id());
    let result = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|error| error.to_string())
        .and_then(|runtime| {
            runtime.block_on(async {
                match tokio::time::timeout(SCOPE_TIMEOUT, start_scope(&name)).await {
                    Ok(result) => result.map_err(|error| error.to_string()),
                    Err(_) => Err("systemd did not respond".into()),
                }
            })
        });
    if let Err(error) = result {
        eprintln!("ferron-apps: launching without a scope: {error}");
    }
}

fn main() -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    // Keep GIO's desktop catalog and monitors out of the long-lived service.
    let mut args = std::env::args().skip(1);
    match args.next().as_deref() {
        Some("--list-applications") => {
            serde_json::to_writer(
                std::io::stdout().lock(),
                &ApplicationManager::new().list_applications()?,
            )?;
            Ok(())
        }
        Some("--launch-application") => {
            let desktop_id = args.next().ok_or("missing desktop ID")?;
            leave_caller_cgroup(&desktop_id);
            ApplicationManager::new().launch_application(&desktop_id)?;
            Ok(())
        }
        _ => Err("expected an application command".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scope_names_are_escaped_and_bounded() {
        assert_eq!(
            scope_name("org.gnome.Text-Editor.desktop", 42),
            "app-ferron-org.gnome.Text\\x2dEditor-42.scope"
        );
        assert_eq!(
            scope_name("a b/c.desktop", 7),
            "app-ferron-a\\x20b\\x2fc-7.scope"
        );
        assert!(scope_name(&"-".repeat(300), u32::MAX).len() < 256);
    }
}
