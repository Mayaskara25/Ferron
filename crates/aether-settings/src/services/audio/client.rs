
use zbus::{Connection, Proxy};

use aether_services::services::audio::volume::AudioState;

const SERVICE_NAME: &str = "org.aether.Service";
const OBJECT_PATH: &str = "/org/aether/Audio";
const INTERFACE: &str = "org.aether.Audio";

type ServiceResult<T> =
    Result<T, Box<dyn std::error::Error + Send + Sync>>;

pub struct AudioClient {
    connection: Connection,
}

impl AudioClient {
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

    pub async fn get_audio_state(&self) -> ServiceResult<AudioState> {
        let proxy = self.proxy().await?;

        let (volume_percent, muted): (u8, bool) =
            proxy.call("GetAudioState", &()).await?;

        Ok(AudioState {
            volume_percent,
            muted,
        })
    }

    pub async fn set_volume(
        &self,
        percent: u8,
    ) -> ServiceResult<AudioState> {
        let proxy = self.proxy().await?;

        let (volume_percent, muted): (u8, bool) = proxy
            .call("SetVolume", &(percent.min(100),))
            .await?;

        Ok(AudioState {
            volume_percent,
            muted,
        })
    }

    pub async fn set_muted(
        &self,
        muted: bool,
    ) -> ServiceResult<AudioState> {
        let proxy = self.proxy().await?;

        let (volume_percent, muted): (u8, bool) = proxy
            .call("SetMuted", &(muted,))
            .await?;

        Ok(AudioState {
            volume_percent,
            muted,
        })
    }

    pub async fn toggle_mute(&self) -> ServiceResult<AudioState> {
        let current = self.get_audio_state().await?;

        self.set_muted(!current.muted).await
    }

    pub async fn increase(
        &self,
        step: u8,
    ) -> ServiceResult<AudioState> {
        let current = self.get_audio_state().await?;

        self.set_volume(
            current.volume_percent.saturating_add(step).min(100)
        )
        .await
    }

    pub async fn decrease(
        &self,
        step: u8,
    ) -> ServiceResult<AudioState> {
        let current = self.get_audio_state().await?;

        self.set_volume(
            current.volume_percent.saturating_sub(step)
        )
        .await
    }
}
