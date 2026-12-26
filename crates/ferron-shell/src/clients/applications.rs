use zbus::proxy;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ApplicationInfo {
    pub id: String,
    pub name: String,
    pub description: String,
    pub executable: String,
    pub icon_names: Vec<String>,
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

    async fn list_applications_with_icons(
        &self,
    ) -> zbus::Result<
        Vec<(
            String,
            String,
            String,
            String,
            Vec<String>,
            Vec<String>,
            Vec<String>,
        )>,
    >;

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
        match self.proxy.list_applications_with_icons().await {
            Ok(applications) => Ok(applications
                .into_iter()
                .map(
                    |(id, name, description, executable, icon_names, keywords, categories)| {
                        ApplicationInfo {
                            id,
                            name,
                            description,
                            executable,
                            icon_names,
                            keywords,
                            categories,
                        }
                    },
                )
                .collect()),
            Err(icon_error) => self
                .proxy
                .list_applications()
                .await
                .map(|applications| {
                    applications
                        .into_iter()
                        .map(|(id, name, description, executable, keywords, categories)| {
                            ApplicationInfo {
                                id,
                                name,
                                description,
                                executable,
                                icon_names: Vec::new(),
                                keywords,
                                categories,
                            }
                        })
                        .collect()
                })
                .map_err(|legacy_error| {
                    format!(
                        "Could not load application metadata with icons ({icon_error}) or legacy metadata ({legacy_error})"
                    )
                }),
        }
    }

    pub async fn launch_application(&self, desktop_id: &str) -> Result<(), String> {
        self.proxy
            .launch_application(desktop_id.to_owned())
            .await
            .map_err(|error| error.to_string())
    }
}
