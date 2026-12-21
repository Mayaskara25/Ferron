#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum PlaybackStatus {
    Playing,
    Paused,
    #[default]
    Stopped,
}

impl PlaybackStatus {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Playing => "Playing",
            Self::Paused => "Paused",
            Self::Stopped => "Stopped",
        }
    }

    pub fn from_mpris(status: &str) -> Self {
        match status {
            "Playing" => Self::Playing,
            "Paused" => Self::Paused,
            _ => Self::Stopped,
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MediaInfo {
    pub player: String,
    pub bus_name: String,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub artwork_url: String,
    pub playback_status: PlaybackStatus,
    pub position_us: i64,
    pub duration_us: i64,
}

impl MediaInfo {
    pub fn is_playing(&self) -> bool {
        self.playback_status == PlaybackStatus::Playing
    }

    pub fn is_paused(&self) -> bool {
        self.playback_status == PlaybackStatus::Paused
    }

    pub fn is_active(&self) -> bool {
        matches!(
            &self.playback_status,
            PlaybackStatus::Playing | PlaybackStatus::Paused
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_mpris_playback_status() {
        assert_eq!(
            PlaybackStatus::from_mpris("Playing"),
            PlaybackStatus::Playing
        );
        assert_eq!(PlaybackStatus::from_mpris("Paused"), PlaybackStatus::Paused);
        assert_eq!(
            PlaybackStatus::from_mpris("Stopped"),
            PlaybackStatus::Stopped
        );
        assert_eq!(
            PlaybackStatus::from_mpris("Unknown"),
            PlaybackStatus::Stopped
        );
    }

    #[test]
    fn media_info_helpers_match_enum_status() {
        let info = MediaInfo {
            playback_status: PlaybackStatus::Playing,
            ..MediaInfo::default()
        };
        assert!(info.is_playing());
        assert!(!info.is_paused());

        let info = MediaInfo {
            playback_status: PlaybackStatus::Paused,
            ..MediaInfo::default()
        };
        assert!(!info.is_playing());
        assert!(info.is_paused());
        assert!(info.is_active());

        let info = MediaInfo {
            playback_status: PlaybackStatus::Stopped,
            ..MediaInfo::default()
        };
        assert!(!info.is_active());
    }
}
