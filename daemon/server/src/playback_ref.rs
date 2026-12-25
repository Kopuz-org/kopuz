//! Playback classification from domain identities and resolved stream markers.

use std::path::Path;

use reader::TrackId;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlaybackItemRef<'a> {
    Local(&'a Path),
    Server {
        item_id: &'a str,
    },
    Radio {
        station_id: &'a str,
        stream_id: &'a str,
    },
}

/// A source's station id holds a colon (`server-nd:r-1`), a stream id never does,
/// so `radio:<station>:<stream>` splits at the last one.
impl<'a> PlaybackItemRef<'a> {
    pub fn parse(value: &'a str) -> Self {
        if let Some((station_id, stream_id)) = value
            .strip_prefix("radio:")
            .and_then(|rest| rest.rsplit_once(':'))
        {
            return Self::Radio {
                station_id,
                stream_id,
            };
        }
        let Some((prefix, rest)) = value.split_once(':') else {
            return Self::Local(Path::new(value));
        };
        let Some(service) = config::MusicService::from_id(prefix)
            .or_else(|| (prefix == "plugin").then_some(config::MusicService::Plugin))
        else {
            return Self::Local(Path::new(value));
        };
        // Both take the rest whole: a path, or an id a plugin chose.
        let item_id = if matches!(
            service,
            config::MusicService::Smb | config::MusicService::Plugin
        ) {
            rest
        } else {
            rest.split(':').next().unwrap_or_default()
        };
        Self::Server { item_id }
    }

    pub fn from_id(id: &'a TrackId) -> Self {
        match id {
            TrackId::Server { item_id, .. } => Self::Server { item_id },
            TrackId::Local(path) => match path
                .to_str()
                .and_then(|value| value.strip_prefix("radio:"))
                .and_then(|value| value.rsplit_once(':'))
            {
                Some((station_id, stream_id)) => Self::Radio {
                    station_id,
                    stream_id,
                },
                None => Self::Local(path),
            },
        }
    }

    pub fn is_radio(self) -> bool {
        matches!(self, Self::Radio { .. })
    }

    pub fn is_server(self) -> bool {
        matches!(self, Self::Server { .. })
    }

    pub fn primary_id(self) -> Option<&'a str> {
        match self {
            Self::Server { item_id, .. } => Some(item_id),
            Self::Radio { station_id, .. } => Some(station_id),
            Self::Local(_) => None,
        }
    }

    pub fn stream_id(self) -> Option<&'a str> {
        match self {
            Self::Radio { stream_id, .. } => Some(stream_id),
            Self::Server { .. } | Self::Local(_) => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResolvedStreamRef<'a> {
    Pending(&'a str),
    SoundCloudHls(&'a str),
    /// Apple Music encrypted fMP4. Payload is
    /// `adam_id:storefront:language:base64_media_user_token` — the ref carries
    /// everything the decode factory needs, so it never re-reads the config.
    /// Written by `AppleMusicSource::resolve_stream`.
    AppleMusicFmp4(&'a str),
    Direct(&'a str),
}

impl<'a> ResolvedStreamRef<'a> {
    pub fn pending_marker(item_id: &str) -> String {
        format!("__PENDING:{item_id}")
    }

    pub(crate) fn hls_marker(url: &str) -> String {
        format!("__SC_HLS:{url}")
    }

    pub fn parse(value: &'a str) -> Self {
        if let Some(item_id) = value.strip_prefix("__PENDING:") {
            Self::Pending(item_id)
        } else if let Some(url) = value.strip_prefix("__SC_HLS:") {
            Self::SoundCloudHls(url)
        } else if let Some(payload) = value.strip_prefix("__AM_FMP4:") {
            Self::AppleMusicFmp4(payload)
        } else {
            Self::Direct(value)
        }
    }

    /// Split an [`Self::AppleMusicFmp4`] payload into
    /// `(adam_id, storefront, language, base64_token)`. The token comes last so
    /// its base64 padding can't be mistaken for a field separator.
    pub fn apple_music_parts(payload: &'a str) -> Option<(&'a str, &'a str, &'a str, &'a str)> {
        let mut parts = payload.splitn(4, ':');
        Some((parts.next()?, parts.next()?, parts.next()?, parts.next()?))
    }
}

#[cfg(test)]
mod tests {
    use super::{PlaybackItemRef, ResolvedStreamRef};

    #[test]
    fn parses_stream_markers() {
        assert_eq!(
            ResolvedStreamRef::parse("__PENDING:abc"),
            ResolvedStreamRef::Pending("abc")
        );
        assert_eq!(
            ResolvedStreamRef::parse("__SC_HLS:https://example.invalid/x.m3u8"),
            ResolvedStreamRef::SoundCloudHls("https://example.invalid/x.m3u8")
        );
    }

    #[test]
    fn parses_radio_item_refs() {
        assert_eq!(
            PlaybackItemRef::from_id(&reader::TrackId::Local("radio:station:stream".into())),
            PlaybackItemRef::Radio {
                station_id: "station",
                stream_id: "stream",
            }
        );
    }

    #[test]
    fn a_source_station_id_keeps_its_colon() {
        let expected = PlaybackItemRef::Radio {
            station_id: "server-nd:r-1",
            stream_id: "live",
        };
        assert_eq!(PlaybackItemRef::parse("radio:server-nd:r-1:live"), expected);
        assert_eq!(
            PlaybackItemRef::from_id(&reader::TrackId::Local("radio:server-nd:r-1:live".into())),
            expected
        );
    }

    #[test]
    fn server_item_ids_are_opaque_for_every_service() {
        use config::MusicService;
        for &service in MusicService::ALL {
            let id = reader::TrackId::Server {
                service,
                item_id: "folder:item:42".into(),
            };
            assert_eq!(
                PlaybackItemRef::from_id(&id),
                PlaybackItemRef::Server {
                    item_id: "folder:item:42"
                }
            );
        }
    }

    #[test]
    fn local_paths_are_not_reclassified_as_services() {
        let id = reader::TrackId::Local("nextcloud:track.flac".into());
        assert_eq!(
            PlaybackItemRef::from_id(&id),
            PlaybackItemRef::Local(std::path::Path::new("nextcloud:track.flac"))
        );
    }

    #[test]
    fn a_plugin_item_keeps_its_whole_id() {
        assert_eq!(
            PlaybackItemRef::parse("plugin:gd77:01 Turning.flac"),
            PlaybackItemRef::Server {
                item_id: "gd77:01 Turning.flac"
            }
        );
        let id = reader::TrackId::Server {
            service: config::MusicService::Plugin,
            item_id: "gd77:01 Turning.flac".into(),
        };
        assert_eq!(
            PlaybackItemRef::from_id(&id),
            PlaybackItemRef::Server {
                item_id: "gd77:01 Turning.flac"
            }
        );
    }

    #[test]
    fn every_service_routes_track_keys_to_a_server() {
        for service in config::MusicService::ALL {
            let key = format!("{}:track_id", service.id());
            assert_eq!(
                PlaybackItemRef::from_id(&reader::TrackId::from_legacy_path(&key)),
                PlaybackItemRef::Server {
                    item_id: "track_id",
                }
            );
        }
    }

    #[test]
    fn smb_item_refs_preserve_the_complete_path() {
        assert_eq!(
            PlaybackItemRef::from_id(&reader::TrackId::from_legacy_path(
                "smb:Artist/Vol 1: Deluxe/01.flac"
            )),
            PlaybackItemRef::Server {
                item_id: "Artist/Vol 1: Deluxe/01.flac",
            }
        );
    }
}
