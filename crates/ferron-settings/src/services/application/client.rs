use zbus::proxy;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ApplicationInfo {
    pub id: String,
    pub name: String,
    pub description: String,
    pub executable: String,
    pub keywords: Vec<String>,
    pub categories: Vec<String>,
}

#[proxy(
    interface = "org.ferron.Applications",
    default_service = "org.ferron.Service",
    default_path = "/org/ferron/Applications"
)]
trait Applications {
    async fn list_applications(
        &self,
    ) -> zbus::Result<Vec<(String, String, String, String, Vec<String>, Vec<String>)>>;

    async fn launch_application(&self, desktop_id: String) -> zbus::Result<()>;
}

pub struct ApplicationsClient {
    proxy: ApplicationsProxy<'static>,
}

impl ApplicationsClient {
    pub async fn new() -> zbus::Result<Self> {
        let connection = zbus::Connection::session().await?;

        let proxy = ApplicationsProxy::new(&connection).await?;

        Ok(Self { proxy })
    }

    /// Retrieve installed graphical applications.
    pub async fn list_applications(&self) -> Result<Vec<ApplicationInfo>, String> {
        let applications = self
            .proxy
            .list_applications()
            .await
            .map_err(|error| error.to_string())?;

        Ok(applications
            .into_iter()
            .map(
                |(id, name, description, executable, keywords, categories)| ApplicationInfo {
                    id,
                    name,
                    description,
                    executable,
                    keywords,
                    categories,
                },
            )
            .collect())
    }

    /// Launch an application using its desktop-file ID.
    pub async fn launch_application(&self, desktop_id: &str) -> Result<(), String> {
        if desktop_id.trim().is_empty() {
            return Err("Application ID cannot be empty".into());
        }

        self.proxy
            .launch_application(desktop_id.to_string())
            .await
            .map_err(|error| error.to_string())
    }

    /// Search applications locally by name, description or executable.
    pub async fn search_applications(&self, query: &str) -> Result<Vec<ApplicationInfo>, String> {
        let applications = self.list_applications().await?;

        let query = query.trim().to_lowercase();

        if query.is_empty() {
            return Ok(applications);
        }

        Ok(applications
            .into_iter()
            .filter(|app| {
                app.name.to_lowercase().contains(&query)
                    || app.description.to_lowercase().contains(&query)
                    || app.executable.to_lowercase().contains(&query)
                    || app.id.to_lowercase().contains(&query)
                    || app
                        .keywords
                        .iter()
                        .any(|keyword| keyword.to_lowercase().contains(&query))
                    || app
                        .categories
                        .iter()
                        .any(|category| category.to_lowercase().contains(&query))
            })
            .collect())
    }
}
