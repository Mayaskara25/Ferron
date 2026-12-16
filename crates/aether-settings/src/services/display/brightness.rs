
use zbus::{Connection, Proxy};

use aether_services::services::display::brightness::BrightnessState;

const SERVICE_NAME: &str = "org.aether.Service";
const OBJECT_PATH: &str = "/org/aether/Display";
const INTERFACE: &str = "org.aether.Display";

type ServiceResult<T> =
    Result<T, Box<dyn std::error::Error + Send + Sync>>;

pub struct BrightnessClient {
    connection: Connection,
}

impl BrightnessClient {
    pub async fn connect() -> ServiceResult<Self> {
        let connection = Connection::session().await?;

        Ok(Self { connection })
    }

    async fn proxy<'a>(&'a self) -> ServiceResult<Proxy<'a>> {
        let proxy = Proxy::new(
            &self.connection,
            SERVICE_NAME,
            OBJECT_PATH,
            INTERFACE,
        )
        .await?;

        Ok(proxy)
    }

    pub async fn get_brightness(
        &self,
    ) -> ServiceResult<BrightnessState> {
        let proxy = self.proxy().await?;

        let percent: u8 = proxy
            .call("GetBrightness", &())
            .await?;

        Ok(BrightnessState { percent })
    }

    pub async fn set_brightness(
        &self,
        percent: u8,
    ) -> ServiceResult<BrightnessState> {
        let proxy = self.proxy().await?;

        let percent: u8 = proxy
            .call("SetBrightness", &(percent.min(100),))
            .await?;

        Ok(BrightnessState { percent })
    }

    pub async fn increase(
        &self,
        step: u8,
    ) -> ServiceResult<BrightnessState> {
        let current = self.get_brightness().await?;

        self.set_brightness(
            current.percent.saturating_add(step).min(100)
        )
        .await
    }

    pub async fn decrease(
        &self,
        step: u8,
    ) -> ServiceResult<BrightnessState> {
        let current = self.get_brightness().await?;

        self.set_brightness(
            current.percent.saturating_sub(step)
        )
        .await
    }
}
