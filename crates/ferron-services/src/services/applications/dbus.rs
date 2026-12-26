use super::manager::ApplicationInfo;
use zbus::interface;

pub struct ApplicationsService;

type LegacyApplication = (String, String, String, String, Vec<String>, Vec<String>);
type ApplicationWithIcons = (
    String,
    String,
    String,
    String,
    Vec<String>,
    Vec<String>,
    Vec<String>,
);

async fn helper(args: &[&str]) -> zbus::fdo::Result<Vec<u8>> {
    let exe = std::env::current_exe().map_err(|e| zbus::fdo::Error::Failed(e.to_string()))?;
    let mut cmd = async_process::Command::new(exe.with_file_name("ferron-apps"));
    cmd.args(args).kill_on_drop(true);
    // Launched apps can inherit the helper's streams and outlive its exit.
    if args[0] == "--launch-application" {
        let status = cmd
            .status()
            .await
            .map_err(|e| zbus::fdo::Error::Failed(e.to_string()))?;
        if !status.success() {
            return Err(zbus::fdo::Error::Failed("Application launch failed".into()));
        }
        return Ok(Vec::new());
    }
    let result = cmd
        .output()
        .await
        .map_err(|e| zbus::fdo::Error::Failed(e.to_string()))?;
    if !result.status.success() {
        return Err(zbus::fdo::Error::Failed("Application scan failed".into()));
    }
    Ok(result.stdout)
}

async fn load_applications() -> zbus::fdo::Result<Vec<ApplicationInfo>> {
    serde_json::from_slice(&helper(&["--list-applications"]).await?)
        .map_err(|error| zbus::fdo::Error::Failed(error.to_string()))
}

#[interface(name = "org.ferron.Applications")]
impl ApplicationsService {
    /// Return installed applications using the original metadata shape.
    async fn list_applications(&self) -> zbus::fdo::Result<Vec<LegacyApplication>> {
        Ok(load_applications()
            .await?
            .into_iter()
            .map(|app| {
                let ApplicationInfo {
                    id,
                    name,
                    description,
                    executable,
                    keywords,
                    categories,
                    ..
                } = app;
                (id, name, description, executable, keywords, categories)
            })
            .collect())
    }

    /// Return installed applications including the icon names resolved by GIO.
    async fn list_applications_with_icons(&self) -> zbus::fdo::Result<Vec<ApplicationWithIcons>> {
        Ok(load_applications()
            .await?
            .into_iter()
            .map(|app| {
                (
                    app.id,
                    app.name,
                    app.description,
                    app.executable,
                    app.icon_names,
                    app.keywords,
                    app.categories,
                )
            })
            .collect())
    }

    /// Launch an installed application by desktop-file ID.
    async fn launch_application(&self, desktop_id: String) -> zbus::fdo::Result<()> {
        helper(&["--launch-application", &desktop_id]).await?;
        Ok(())
    }
}
