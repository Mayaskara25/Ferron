use super::manager::ApplicationInfo;
use zbus::interface;

pub struct ApplicationsService;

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

#[interface(name = "org.ferron.Applications")]
impl ApplicationsService {
    /// Return installed applications.
    ///
    /// Tuple fields:
    /// (desktop_id, name, description, executable, keywords, categories)
    async fn list_applications(
        &self,
    ) -> zbus::fdo::Result<Vec<(String, String, String, String, Vec<String>, Vec<String>)>> {
        let applications: Vec<ApplicationInfo> =
            serde_json::from_slice(&helper(&["--list-applications"]).await?)
                .map_err(|e| zbus::fdo::Error::Failed(e.to_string()))?;

        Ok(applications
            .into_iter()
            .map(|app| {
                (
                    app.id,
                    app.name,
                    app.description,
                    app.executable,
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
