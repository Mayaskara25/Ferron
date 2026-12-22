use std::sync::Arc;

use zbus::{interface, object_server::SignalEmitter};

use super::manager::MediaManager;

pub struct MediaService {
    manager: Arc<MediaManager>,
}

impl MediaService {
    pub fn new(manager: Arc<MediaManager>) -> Self {
        Self { manager }
    }

    /// Emit MediaChanged with the latest media information.
    async fn emit_media_changed(&self, emitter: &SignalEmitter<'_>) -> zbus::Result<()> {
        let info = self
            .manager
            .get_media_info()
            .await
            .map_err(|err| zbus::Error::Failure(err.to_string()))?;

        let (player, title, artist, album, artwork, status, position, duration) = match info {
            Some(info) => (
                info.player,
                info.title,
                info.artist,
                info.album,
                info.artwork_url,
                info.playback_status.as_str().to_string(),
                info.position_us,
                info.duration_us,
            ),
            None => (
                String::new(),
                String::new(),
                String::new(),
                String::new(),
                String::new(),
                "Stopped".to_string(),
                0,
                0,
            ),
        };

        Self::media_changed(
            emitter, player, title, artist, album, artwork, status, position, duration,
        )
        .await
    }

    /// Convert a zbus error into a D-Bus method error.
    fn dbus_error(err: zbus::Error) -> zbus::fdo::Error {
        zbus::fdo::Error::Failed(err.to_string())
    }
}

#[interface(name = "org.ferron.Media")]
impl MediaService {
    /// Returns the current media information.
    async fn get_media_info(
        &self,
    ) -> zbus::fdo::Result<(String, String, String, String, String, String, i64, i64)> {
        let info = self
            .manager
            .get_media_info()
            .await
            .map_err(|err| zbus::fdo::Error::Failed(err.to_string()))?;

        match info {
            Some(info) => Ok((
                info.player,
                info.title,
                info.artist,
                info.album,
                info.artwork_url,
                info.playback_status.as_str().to_string(),
                info.position_us,
                info.duration_us,
            )),
            None => Ok((
                String::new(),
                String::new(),
                String::new(),
                String::new(),
                String::new(),
                "Stopped".to_string(),
                0,
                0,
            )),
        }
    }

    /// Returns all currently available MPRIS player bus names.
    async fn list_players(&self) -> zbus::fdo::Result<Vec<String>> {
        self.manager
            .list_players()
            .await
            .map_err(|err| zbus::fdo::Error::Failed(err.to_string()))
    }

    /// Select a particular MPRIS player.
    async fn select_player(
        &self,
        bus_name: String,
        #[zbus(signal_emitter)] emitter: SignalEmitter<'_>,
    ) -> zbus::fdo::Result<()> {
        self.manager
            .select_player(&bus_name)
            .await
            .map_err(|err| zbus::fdo::Error::Failed(err.to_string()))?;

        self.emit_media_changed(&emitter)
            .await
            .map_err(Self::dbus_error)?;

        Ok(())
    }

    async fn play(
        &self,
        #[zbus(signal_emitter)] emitter: SignalEmitter<'_>,
    ) -> zbus::fdo::Result<()> {
        self.manager
            .play()
            .await
            .map_err(|err| zbus::fdo::Error::Failed(err.to_string()))?;

        self.emit_media_changed(&emitter)
            .await
            .map_err(Self::dbus_error)?;

        Ok(())
    }

    async fn pause(
        &self,
        #[zbus(signal_emitter)] emitter: SignalEmitter<'_>,
    ) -> zbus::fdo::Result<()> {
        self.manager
            .pause()
            .await
            .map_err(|err| zbus::fdo::Error::Failed(err.to_string()))?;

        self.emit_media_changed(&emitter)
            .await
            .map_err(Self::dbus_error)?;

        Ok(())
    }

    async fn play_pause(
        &self,
        #[zbus(signal_emitter)] emitter: SignalEmitter<'_>,
    ) -> zbus::fdo::Result<()> {
        self.manager
            .play_pause()
            .await
            .map_err(|err| zbus::fdo::Error::Failed(err.to_string()))?;

        self.emit_media_changed(&emitter)
            .await
            .map_err(Self::dbus_error)?;

        Ok(())
    }

    async fn next(
        &self,
        #[zbus(signal_emitter)] emitter: SignalEmitter<'_>,
    ) -> zbus::fdo::Result<()> {
        self.manager
            .next()
            .await
            .map_err(|err| zbus::fdo::Error::Failed(err.to_string()))?;

        self.emit_media_changed(&emitter)
            .await
            .map_err(Self::dbus_error)?;

        Ok(())
    }

    async fn previous(
        &self,
        #[zbus(signal_emitter)] emitter: SignalEmitter<'_>,
    ) -> zbus::fdo::Result<()> {
        self.manager
            .previous()
            .await
            .map_err(|err| zbus::fdo::Error::Failed(err.to_string()))?;

        self.emit_media_changed(&emitter)
            .await
            .map_err(Self::dbus_error)?;

        Ok(())
    }

    async fn stop(
        &self,
        #[zbus(signal_emitter)] emitter: SignalEmitter<'_>,
    ) -> zbus::fdo::Result<()> {
        self.manager
            .stop()
            .await
            .map_err(|err| zbus::fdo::Error::Failed(err.to_string()))?;

        self.emit_media_changed(&emitter)
            .await
            .map_err(Self::dbus_error)?;

        Ok(())
    }

    /// Signal emitted whenever the current media information changes.
    #[zbus(signal)]
    async fn media_changed(
        emitter: &SignalEmitter<'_>,
        player: String,
        title: String,
        artist: String,
        album: String,
        artwork_url: String,
        playback_status: String,
        position_us: i64,
        duration_us: i64,
    ) -> zbus::Result<()>;
}
