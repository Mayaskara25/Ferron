use gio::prelude::*;

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ApplicationInfo {
    pub id: String,
    pub name: String,
    pub description: String,
    pub executable: String,
    #[serde(default)]
    pub icon_names: Vec<String>,
    #[serde(default)]
    pub startup_wm_class: Option<String>,
    pub keywords: Vec<String>,
    pub categories: Vec<String>,
}

pub struct ApplicationManager;

impl ApplicationManager {
    pub fn new() -> Self {
        Self
    }

    /// Discover installed applications that should appear in a launcher.
    pub fn list_applications(&self) -> Result<Vec<ApplicationInfo>, String> {
        let mut applications = Vec::new();

        for app in gio::AppInfo::all() {
            // Respect NoDisplay and desktop visibility rules.
            if !app.should_show() {
                continue;
            }

            let Some(id) = app.id() else {
                continue;
            };

            let name = app.name().to_string();

            if name.trim().is_empty() {
                continue;
            }

            let desktop_info = gio::DesktopAppInfo::new(&id);
            let icon_names = desktop_info
                .as_ref()
                .and_then(|info| info.icon())
                .map(|icon| {
                    if let Some(icon) = icon.downcast_ref::<gio::ThemedIcon>() {
                        icon.names()
                            .into_iter()
                            .map(|name| name.to_string())
                            .collect()
                    } else if let Some(icon) = icon.downcast_ref::<gio::FileIcon>() {
                        icon.file()
                            .path()
                            .map(|path| vec![path.to_string_lossy().into_owned()])
                            .unwrap_or_default()
                    } else {
                        Vec::new()
                    }
                })
                .unwrap_or_default();
            applications.push(ApplicationInfo {
                id: id.to_string(),
                name,
                description: app
                    .description()
                    .map(|value| value.to_string())
                    .unwrap_or_default(),
                executable: app.executable().to_string_lossy().into_owned(),
                icon_names,
                startup_wm_class: desktop_info
                    .as_ref()
                    .and_then(|info| info.startup_wm_class())
                    .map(|class| class.to_string()),
                keywords: desktop_info
                    .as_ref()
                    .map(|info| {
                        info.keywords()
                            .into_iter()
                            .map(|keyword| keyword.to_string())
                            .collect()
                    })
                    .unwrap_or_default(),
                categories: desktop_info
                    .and_then(|info| info.categories())
                    .map(|categories| {
                        categories
                            .split(';')
                            .filter(|category| !category.is_empty())
                            .map(str::to_owned)
                            .collect()
                    })
                    .unwrap_or_default(),
            });
        }

        // Sort alphabetically for the launcher.
        applications.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));

        // Remove duplicate desktop IDs.
        applications.dedup_by(|a, b| a.id == b.id);

        Ok(applications)
    }

    /// Launch an installed application using its desktop-file ID.
    pub fn launch_application(&self, desktop_id: &str) -> Result<(), String> {
        if desktop_id.trim().is_empty() {
            return Err("Application ID cannot be empty".into());
        }

        let app = gio::AppInfo::all()
            .into_iter()
            .find(|app| app.id().as_deref() == Some(desktop_id))
            .ok_or_else(|| format!("Application not found: {desktop_id}"))?;

        if !app.should_show() {
            return Err(format!(
                "Application is not available in the launcher: {desktop_id}"
            ));
        }

        app.launch(&[], None::<&gio::AppLaunchContext>)
            .map_err(|error| format!("Failed to launch {}: {}", desktop_id, error))?;

        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn application_metadata_without_icon_names_remains_compatible() {
        let application: ApplicationInfo = serde_json::from_str(
            r#"{"id":"rustyfiles.desktop","name":"Rusty Files","description":"","executable":"rustyfiles","keywords":[],"categories":[]}"#,
        )
        .unwrap();
        assert!(application.icon_names.is_empty());
    }
}
