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
    interface = "org.aether.Applications",
    default_service = "org.aether.Service",
    default_path = "/org/aether/Applications"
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

    pub async fn list_applications(&self) -> Result<Vec<ApplicationInfo>, String> {
        self.proxy
            .list_applications()
            .await
            .map(|applications| {
                applications
                    .into_iter()
                    .map(
                        |(id, name, description, executable, keywords, categories)| {
                            ApplicationInfo {
                                id,
                                name,
                                description,
                                executable,
                                keywords,
                                categories,
                            }
                        },
                    )
                    .collect()
            })
            .map_err(|error| error.to_string())
    }

    pub async fn launch_application(&self, desktop_id: &str) -> Result<(), String> {
        self.proxy
            .launch_application(desktop_id.to_owned())
            .await
            .map_err(|error| error.to_string())
    }
}
