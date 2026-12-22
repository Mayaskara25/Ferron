use std::sync::Arc;

use ferron_themes::ThemeKind;
use tokio::sync::RwLock;

type ServiceResult<T> = Result<T, Box<dyn std::error::Error + Send + Sync>>;

pub struct ThemeManager {
    current: RwLock<ThemeKind>,
}

impl ThemeManager {
    pub fn load() -> ServiceResult<Arc<Self>> {
        let initial_theme = ThemeKind::load_saved()?;
        initial_theme.save()?;
        Ok(Arc::new(Self {
            current: RwLock::new(initial_theme),
        }))
    }

    pub async fn current(&self) -> ThemeKind {
        *self.current.read().await
    }

    pub async fn set_theme(&self, theme: ThemeKind) -> ServiceResult<bool> {
        let mut current = self.current.write().await;

        if *current == theme {
            return Ok(false);
        }

        theme.save()?;

        *current = theme;

        Ok(true)
    }
}
