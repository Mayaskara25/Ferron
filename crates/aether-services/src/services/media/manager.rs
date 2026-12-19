use std::{collections::HashMap, sync::Mutex};

use zbus::{Connection, Proxy, zvariant::OwnedValue};

use super::model::{MediaInfo, PlaybackStatus};

const DBUS_DESTINATION: &str = "org.freedesktop.DBus";
const DBUS_PATH: &str = "/org/freedesktop/DBus";
const DBUS_INTERFACE: &str = "org.freedesktop.DBus";

const MPRIS_PREFIX: &str = "org.mpris.MediaPlayer2.";
const MPRIS_PATH: &str = "/org/mpris/MediaPlayer2";
const PLAYER_INTERFACE: &str = "org.mpris.MediaPlayer2.Player";

pub struct MediaManager {
    connection: Connection,
    selected_player: Mutex<Option<String>>,
}

impl MediaManager {
    pub async fn new() -> zbus::Result<Self> {
        let connection = Connection::session().await?;

        Ok(Self {
            connection,
            selected_player: Mutex::new(None),
        })
    }

    fn selected_name(&self) -> Result<Option<String>, String> {
        self.selected_player
            .lock()
            .map(|selected| selected.clone())
            .map_err(|error| format!("Media player lock failed: {error}"))
    }

    fn set_selected_name(&self, name: Option<String>) -> Result<(), String> {
        let mut selected = self
            .selected_player
            .lock()
            .map_err(|error| format!("Media player lock failed: {error}"))?;

        *selected = name;
        Ok(())
    }

    /// Discover all currently registered MPRIS players.
    pub async fn list_players(&self) -> Result<Vec<String>, String> {
        let reply = self
            .connection
            .call_method(
                Some(DBUS_DESTINATION),
                DBUS_PATH,
                Some(DBUS_INTERFACE),
                "ListNames",
                &(),
            )
            .await
            .map_err(|error| format!("Failed to list D-Bus names: {error}"))?;

        let names: Vec<String> = reply
            .body()
            .deserialize()
            .map_err(|error| format!("Invalid D-Bus name response: {error}"))?;

        let mut players: Vec<String> = names
            .into_iter()
            .filter(|name| name.starts_with(MPRIS_PREFIX))
            .collect();

        players.sort();

        Ok(players)
    }

    async fn read_player(&self, bus_name: &str) -> Result<MediaInfo, String> {
        let proxy = Proxy::new(&self.connection, bus_name, MPRIS_PATH, PLAYER_INTERFACE)
            .await
            .map_err(|error| format!("Failed to create MPRIS proxy: {error}"))?;

        let status: String = proxy
            .get_property("PlaybackStatus")
            .await
            .map_err(|error| format!("Failed to read playback status: {error}"))?;

        let metadata: HashMap<String, OwnedValue> = proxy
            .get_property("Metadata")
            .await
            .map_err(|error| format!("Failed to read metadata: {error}"))?;

        let position_us: i64 = proxy.get_property("Position").await.unwrap_or(0);

        let title = metadata
            .get("xesam:title")
            .and_then(|value| String::try_from(value.clone()).ok())
            .unwrap_or_default();

        let artist = metadata
            .get("xesam:artist")
            .and_then(|value| Vec::<String>::try_from(value.clone()).ok())
            .unwrap_or_default()
            .join(", ");

        let album = metadata
            .get("xesam:album")
            .and_then(|value| String::try_from(value.clone()).ok())
            .unwrap_or_default();

        let artwork_url = metadata
            .get("mpris:artUrl")
            .and_then(|value| String::try_from(value.clone()).ok())
            .unwrap_or_default();

        let duration_us = metadata
            .get("mpris:length")
            .and_then(|value| i64::try_from(value.clone()).ok())
            .unwrap_or(0);

        let playback_status = PlaybackStatus::from_mpris(&status);

        let player = bus_name
            .strip_prefix(MPRIS_PREFIX)
            .unwrap_or(bus_name)
            .to_string();

        Ok(MediaInfo {
            player,
            bus_name: bus_name.to_string(),
            title,
            artist,
            album,
            artwork_url,
            playback_status,
            position_us,
            duration_us,
        })
    }

    /// Read the currently selected player, preferring a playing player.
    pub async fn get_media_info(&self) -> Result<Option<MediaInfo>, String> {
        let players = self.list_players().await?;

        if players.is_empty() {
            self.set_selected_name(None)?;
            return Ok(None);
        }

        let mut available = Vec::new();

        for name in players {
            if let Ok(info) = self.read_player(&name).await {
                available.push(info);
            }
        }

        if available.is_empty() {
            self.set_selected_name(None)?;
            return Ok(None);
        }

        let selected_name = self.selected_name()?;

        let selected = selected_name
            .as_ref()
            .and_then(|name| available.iter().find(|info| &info.bus_name == name));

        let selected_is_playing =
            selected.is_some_and(|info| info.playback_status == PlaybackStatus::Playing);

        let chosen = if selected_is_playing {
            selected.unwrap()
        } else {
            available
                .iter()
                .find(|info| info.playback_status == PlaybackStatus::Playing)
                .or(selected)
                .unwrap_or(&available[0])
        };

        self.set_selected_name(Some(chosen.bus_name.clone()))?;

        Ok(Some(chosen.clone()))
    }

    /// Select a specific player.
    pub async fn select_player(&self, bus_name: &str) -> Result<(), String> {
        if !bus_name.starts_with(MPRIS_PREFIX) {
            return Err("Invalid MPRIS player name".into());
        }

        self.read_player(bus_name).await?;

        self.set_selected_name(Some(bus_name.to_string()))
    }

    async fn call_player_method(&self, method: &str) -> Result<(), String> {
        let bus_name = self
            .selected_name()?
            .ok_or_else(|| "No media player selected".to_string())?;

        let proxy = Proxy::new(
            &self.connection,
            bus_name.as_str(),
            MPRIS_PATH,
            PLAYER_INTERFACE,
        )
        .await
        .map_err(|error| format!("Failed to create player proxy: {error}"))?;

        proxy
            .call_method(method, &())
            .await
            .map_err(|error| format!("MPRIS {method} failed: {error}"))?;

        Ok(())
    }

    pub async fn play(&self) -> Result<(), String> {
        self.call_player_method("Play").await
    }

    pub async fn pause(&self) -> Result<(), String> {
        self.call_player_method("Pause").await
    }

    pub async fn play_pause(&self) -> Result<(), String> {
        self.call_player_method("PlayPause").await
    }

    pub async fn next(&self) -> Result<(), String> {
        self.call_player_method("Next").await
    }

    pub async fn previous(&self) -> Result<(), String> {
        self.call_player_method("Previous").await
    }

    pub async fn stop(&self) -> Result<(), String> {
        self.call_player_method("Stop").await
    }
}
