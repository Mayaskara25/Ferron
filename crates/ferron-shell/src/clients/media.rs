pub use ferron_services::services::media::model::{MediaInfo, PlaybackStatus};
use zbus::{Connection, Proxy};

const DESTINATION: &str = "org.ferron.Service";
const OBJECT_PATH: &str = "/org/ferron/Media";
const INTERFACE: &str = "org.ferron.Media";
const MPRIS_PREFIX: &str = "org.mpris.MediaPlayer2.";

#[derive(Clone)]
pub struct MediaClient {
    connection: Connection,
}

impl MediaClient {
    pub async fn connect() -> Result<Self, String> {
        let connection = Connection::session()
            .await
            .map_err(|e| format!("Media D-Bus connection failed: {e}"))?;

        Ok(Self { connection })
    }

    async fn proxy(&self) -> Result<Proxy<'_>, String> {
        Proxy::new(&self.connection, DESTINATION, OBJECT_PATH, INTERFACE)
            .await
            .map_err(|e| format!("Media D-Bus proxy failed: {e}"))
    }

    pub async fn get_media_info(&self) -> Result<Option<MediaInfo>, String> {
        let proxy = self.proxy().await?;

        let (
            player,
            title,
            artist,
            album,
            artwork_url,
            playback_status,
            position_us,
            duration_us,
        ): (String, String, String, String, String, String, i64, i64) =
            proxy.call("GetMediaInfo", &())
                .await
                .map_err(|e| format!("GetMediaInfo failed: {e}"))?;

        if player.is_empty() && title.is_empty() {
            return Ok(None);
        }

        let bus_name = if player.starts_with(MPRIS_PREFIX) {
            player.clone()
        } else {
            format!("{MPRIS_PREFIX}{player}")
        };

        Ok(Some(MediaInfo {
            player,
            bus_name,
            title,
            artist,
            album,
            artwork_url,
            playback_status: PlaybackStatus::from_mpris(&playback_status),
            position_us,
            duration_us,
        }))
    }

    pub async fn list_players(&self) -> Result<Vec<String>, String> {
        let proxy = self.proxy().await?;

        proxy
            .call("ListPlayers", &())
            .await
            .map_err(|e| format!("ListPlayers failed: {e}"))
    }

    pub async fn select_player(&self, bus_name: &str) -> Result<(), String> {
        let proxy = self.proxy().await?;

        proxy
            .call("SelectPlayer", &(bus_name,))
            .await
            .map_err(|e| format!("SelectPlayer failed: {e}"))
    }

    async fn command(&self, method: &str) -> Result<(), String> {
        let proxy = self.proxy().await?;

        proxy
            .call(method, &())
            .await
            .map_err(|e| format!("{method} failed: {e}"))
    }

    pub async fn play(&self) -> Result<(), String> {
        self.command("Play").await
    }

    pub async fn pause(&self) -> Result<(), String> {
        self.command("Pause").await
    }

    pub async fn play_pause(&self) -> Result<(), String> {
        self.command("PlayPause").await
    }

    pub async fn next(&self) -> Result<(), String> {
        self.command("Next").await
    }

    pub async fn previous(&self) -> Result<(), String> {
        self.command("Previous").await
    }

    pub async fn stop(&self) -> Result<(), String> {
        self.command("Stop").await
    }
}
