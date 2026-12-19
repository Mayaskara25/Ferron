use std::sync::Arc;

use zbus::interface;

use super::manager::ApplicationManager;

pub struct ApplicationsService {
    manager: Arc<ApplicationManager>,
}

impl ApplicationsService {
    pub fn new(manager: Arc<ApplicationManager>) -> Self {
        Self { manager }
    }
}

#[interface(name = "org.aether.Applications")]
impl ApplicationsService {
    /// Return installed applications.
    ///
    /// Tuple fields:
    /// (desktop_id, name, description, executable, keywords, categories)
    async fn list_applications(
        &self,
    ) -> zbus::fdo::Result<Vec<(String, String, String, String, Vec<String>, Vec<String>)>> {
        let applications = self
            .manager
            .list_applications()
            .map_err(zbus::fdo::Error::Failed)?;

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
        self.manager
            .launch_application(&desktop_id)
            .map_err(zbus::fdo::Error::Failed)?;

        Ok(())
    }
}
