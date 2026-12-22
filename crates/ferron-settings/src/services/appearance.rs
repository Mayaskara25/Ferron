use zbus::{Connection, Proxy};

const SERVICE_NAME: &str = "org.ferron.Service";
const OBJECT_PATH: &str = "/org/ferron/Appearance";
const INTERFACE: &str = "org.ferron.Appearance";

type ServiceResult<T> = Result<T, Box<dyn std::error::Error + Send + Sync>>;

pub struct AppearanceClient {
    connection: Connection,
}

impl AppearanceClient {
    pub async fn connect() -> ServiceResult<Self> {
        Ok(Self {
            connection: Connection::session().await?,
        })
    }

    pub async fn current_theme(&self) -> ServiceResult<String> {
        let result = async {
            let proxy = self.proxy().await?;
            proxy.call("GetTheme", &()).await
        }
        .await;

        match result {
            Ok(theme) => Ok(theme),
            Err(error) if service_unavailable(&error) => load_saved_theme(),
            Err(error) => Err(Box::new(error)),
        }
    }

    pub async fn set_theme(&self, theme: &str) -> ServiceResult<()> {
        let result = async {
            let proxy = self.proxy().await?;
            proxy.call::<_, _, ()>("SetTheme", &(theme,)).await
        }
        .await;

        match result {
            Ok(()) => Ok(()),
            Err(error) if service_unavailable(&error) => save_theme(theme),
            Err(error) => Err(Box::new(error)),
        }
    }

    async fn proxy(&self) -> zbus::Result<Proxy<'_>> {
        Proxy::new(&self.connection, SERVICE_NAME, OBJECT_PATH, INTERFACE).await
    }
}

fn service_unavailable(error: &zbus::Error) -> bool {
    matches!(
        error,
        zbus::Error::FDO(error)
            if matches!(
                error.as_ref(),
                zbus::fdo::Error::ServiceUnknown(_) | zbus::fdo::Error::NameHasNoOwner(_)
            )
    )
}

fn load_saved_theme() -> ServiceResult<String> {
    Ok(ferron_themes::ThemeKind::load_saved()?.name().to_string())
}

fn save_theme(theme: &str) -> ServiceResult<()> {
    let theme_kind = ferron_themes::ThemeKind::from_name(theme)
        .ok_or_else(|| format!("Invalid Ferron theme: {theme}"))?;
    theme_kind.save()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn service_unavailability_is_limited_to_missing_dbus_name() {
        assert!(service_unavailable(&zbus::Error::FDO(Box::new(
            zbus::fdo::Error::ServiceUnknown("org.ferron.Service".into())
        ))));
        assert!(service_unavailable(&zbus::Error::FDO(Box::new(
            zbus::fdo::Error::NameHasNoOwner("org.ferron.Service".into())
        ))));
        assert!(!service_unavailable(&zbus::Error::FDO(Box::new(
            zbus::fdo::Error::AccessDenied("denied".into())
        ))));
    }
}
