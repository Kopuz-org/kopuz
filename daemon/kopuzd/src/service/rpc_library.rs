use super::*;

impl KopuzGrpc {
    pub(super) async fn rpc_get_tracks(
        &self,
        request: Request<proto::TracksRequest>,
    ) -> Result<Response<proto::TrackPage>, Status> {
        let request = request.get_ref();
        let filter = request
            .filter
            .as_ref()
            .map(convert::track_filter_from_proto)
            .unwrap_or_default();
        let page = convert::page_from_proto(request.page.as_ref());
        let tracks = self.0.api.tracks(filter, page).await.map_err(failed)?;
        Ok(Response::new(convert::track_page_to_proto(&tracks)))
    }

    pub(super) async fn rpc_get_folder_tracks(
        &self,
        request: Request<proto::FolderRequest>,
    ) -> Result<Response<proto::TrackPage>, Status> {
        let request = request.get_ref();
        let page = convert::page_from_proto(request.page.as_ref());
        let tracks = self
            .0
            .api
            .folder_tracks(request.prefix.clone(), page)
            .await
            .map_err(failed)?;
        Ok(Response::new(convert::track_page_to_proto(&tracks)))
    }

    pub(super) async fn rpc_get_tracks_by_keys(
        &self,
        request: Request<proto::TracksByKeysRequest>,
    ) -> Result<Response<proto::TrackList>, Status> {
        let tracks = self
            .0
            .api
            .tracks_by_keys(request.into_inner().keys)
            .await
            .map_err(failed)?;
        Ok(Response::new(proto::TrackList {
            items: tracks.iter().map(convert::track_info_to_proto).collect(),
        }))
    }

    pub(super) async fn rpc_get_albums(
        &self,
        request: Request<proto::AlbumsRequest>,
    ) -> Result<Response<proto::AlbumPage>, Status> {
        let request = request.get_ref();
        let query = request
            .query
            .as_ref()
            .map(convert::album_query_from_proto)
            .unwrap_or_default();
        let page = convert::page_from_proto(request.page.as_ref());
        let albums = self.0.api.albums(query, page).await.map_err(failed)?;
        Ok(Response::new(convert::album_page_to_proto(&albums)))
    }

    pub(super) async fn rpc_get_recently_added_albums(
        &self,
        request: Request<proto::Page>,
    ) -> Result<Response<proto::AlbumPage>, Status> {
        let page = convert::page_from_proto(Some(request.get_ref()));
        let albums = self
            .0
            .api
            .albums_recently_added(page)
            .await
            .map_err(failed)?;
        Ok(Response::new(convert::album_page_to_proto(&albums)))
    }

    pub(super) async fn rpc_get_album(
        &self,
        request: Request<proto::AlbumRef>,
    ) -> Result<Response<proto::AlbumResponse>, Status> {
        let album = self
            .0
            .api
            .album(request.into_inner().id)
            .await
            .map_err(failed)?;
        Ok(Response::new(proto::AlbumResponse {
            album: album.as_ref().map(convert::album_info_to_proto),
        }))
    }

    pub(super) async fn rpc_get_album_tracks(
        &self,
        request: Request<proto::AlbumTracksRequest>,
    ) -> Result<Response<proto::TrackPage>, Status> {
        let request = request.get_ref();
        let page = convert::page_from_proto(request.page.as_ref());
        let tracks = self
            .0
            .api
            .album_tracks(request.id.clone(), page)
            .await
            .map_err(failed)?;
        Ok(Response::new(convert::track_page_to_proto(&tracks)))
    }

    pub(super) async fn rpc_get_artists(
        &self,
        request: Request<proto::ArtistsRequest>,
    ) -> Result<Response<proto::ArtistPage>, Status> {
        let request = request.get_ref();
        let query = request
            .query
            .as_ref()
            .map(convert::artist_query_from_proto)
            .unwrap_or_default();
        let page = convert::page_from_proto(request.page.as_ref());
        let artists = self.0.api.artists(query, page).await.map_err(failed)?;
        Ok(Response::new(convert::artist_page_to_proto(&artists)))
    }

    pub(super) async fn rpc_get_album_letters(
        &self,
        request: Request<proto::AlbumQuery>,
    ) -> Result<Response<proto::LetterIndex>, Status> {
        let query = convert::album_query_from_proto(request.get_ref());
        let letters = self.0.api.album_letters(query).await.map_err(failed)?;
        Ok(Response::new(convert::letter_index_to_proto(&letters)))
    }

    pub(super) async fn rpc_get_artist_letters(
        &self,
        request: Request<proto::ArtistQuery>,
    ) -> Result<Response<proto::LetterIndex>, Status> {
        let query = convert::artist_query_from_proto(request.get_ref());
        let letters = self.0.api.artist_letters(query).await.map_err(failed)?;
        Ok(Response::new(convert::letter_index_to_proto(&letters)))
    }

    pub(super) async fn rpc_get_artist_tracks(
        &self,
        request: Request<proto::ArtistTracksRequest>,
    ) -> Result<Response<proto::TrackPage>, Status> {
        let request = request.get_ref();
        let page = convert::page_from_proto(request.page.as_ref());
        let artist = request.key.clone();
        let tracks = self
            .0
            .api
            .artist_tracks(artist, page)
            .await
            .map_err(failed)?;
        Ok(Response::new(convert::track_page_to_proto(&tracks)))
    }

    pub(super) async fn rpc_get_artist(
        &self,
        request: Request<proto::ArtistRequest>,
    ) -> Result<Response<proto::ArtistDetail>, Status> {
        let artist = request.get_ref().key.clone();
        let detail = self.0.api.artist(artist).await.map_err(failed)?;
        Ok(Response::new(convert::artist_detail_to_proto(&detail)))
    }

    pub(super) async fn rpc_get_artist_info(
        &self,
        request: Request<proto::ArtistRequest>,
    ) -> Result<Response<proto::ArtistInfoResponse>, Status> {
        let artist = request.get_ref().key.clone();
        let about = self.0.api.artist_info(artist).await.map_err(failed)?;
        Ok(Response::new(proto::ArtistInfoResponse {
            about: about.as_ref().map(convert::artist_about_to_proto),
        }))
    }

    pub(super) async fn rpc_get_artist_sample_tracks(
        &self,
        request: Request<proto::Page>,
    ) -> Result<Response<proto::TrackPage>, Status> {
        let page = convert::page_from_proto(Some(request.get_ref()));
        let tracks = self
            .0
            .api
            .artist_sample_tracks(page)
            .await
            .map_err(failed)?;
        Ok(Response::new(convert::track_page_to_proto(&tracks)))
    }

    pub(super) async fn rpc_get_genres(
        &self,
        _request: Request<proto::GetGenresRequest>,
    ) -> Result<Response<proto::GenreList>, Status> {
        let genres = self.0.api.genres().await.map_err(failed)?;
        Ok(Response::new(proto::GenreList { genres }))
    }

    pub(super) async fn rpc_get_top_genre(
        &self,
        _request: Request<proto::GetTopGenreRequest>,
    ) -> Result<Response<proto::TopGenreResponse>, Status> {
        let genre = self.0.api.top_genre().await.map_err(failed)?;
        Ok(Response::new(proto::TopGenreResponse { genre }))
    }

    pub(super) async fn rpc_get_genre_tracks(
        &self,
        request: Request<proto::GenreTracksRequest>,
    ) -> Result<Response<proto::TrackPage>, Status> {
        let request = request.get_ref();
        let page = convert::page_from_proto(request.page.as_ref());
        let tracks = self
            .0
            .api
            .genre_tracks(request.genre.clone(), page)
            .await
            .map_err(failed)?;
        Ok(Response::new(convert::track_page_to_proto(&tracks)))
    }

    pub(super) async fn rpc_get_recent_tracks(
        &self,
        request: Request<proto::Page>,
    ) -> Result<Response<proto::TrackPage>, Status> {
        let page = convert::page_from_proto(Some(request.get_ref()));
        let tracks = self.0.api.recent_tracks(page).await.map_err(failed)?;
        Ok(Response::new(convert::track_page_to_proto(&tracks)))
    }

    pub(super) async fn rpc_search(
        &self,
        request: Request<proto::SearchRequest>,
    ) -> Result<Response<proto::SearchResults>, Status> {
        let results = self
            .0
            .api
            .search(convert::search_request_from_proto(request.get_ref()))
            .await
            .map_err(failed)?;
        Ok(Response::new(convert::search_results_to_proto(&results)))
    }

    pub(super) async fn rpc_get_search_suggestions(
        &self,
        request: Request<proto::SearchSuggestionsRequest>,
    ) -> Result<Response<proto::SearchSuggestions>, Status> {
        let suggestions = self
            .0
            .api
            .search_suggestions(request.into_inner().query)
            .await
            .map_err(failed)?;
        Ok(Response::new(proto::SearchSuggestions {
            suggestions: suggestions
                .iter()
                .map(convert::search_suggestion_to_proto)
                .collect(),
        }))
    }

    pub(super) async fn rpc_get_sponsor_segments(
        &self,
        request: Request<proto::TrackRef>,
    ) -> Result<Response<proto::SponsorSegments>, Status> {
        let segments = self
            .0
            .api
            .sponsor_segments(request.into_inner().key)
            .await
            .map_err(failed)?;
        let items = segments
            .into_iter()
            .map(|s| proto::sponsor_segments::Segment {
                start_ms: s.start_ms,
                end_ms: s.end_ms,
            })
            .collect();
        Ok(Response::new(proto::SponsorSegments { items }))
    }

    pub(super) async fn rpc_get_track_web_url(
        &self,
        request: Request<proto::TrackWebUrlRequest>,
    ) -> Result<Response<proto::WebUrl>, Status> {
        let url = self
            .0
            .api
            .track_web_url(request.into_inner().key)
            .await
            .map_err(failed)?;
        Ok(Response::new(proto::WebUrl { url }))
    }

    pub(super) async fn rpc_get_album_web_url(
        &self,
        request: Request<proto::AlbumWebUrlRequest>,
    ) -> Result<Response<proto::WebUrl>, Status> {
        let url = self
            .0
            .api
            .album_web_url(request.into_inner().id)
            .await
            .map_err(failed)?;
        Ok(Response::new(proto::WebUrl { url }))
    }

    pub(super) async fn rpc_get_catalog(
        &self,
        request: Request<proto::CatalogRequest>,
    ) -> Result<Response<proto::CatalogPage>, Status> {
        let page = self
            .0
            .api
            .catalog(request.into_inner().continuation)
            .await
            .map_err(failed)?;
        Ok(Response::new(convert::catalog_page_to_proto(&page)))
    }

    pub(super) async fn rpc_get_catalog_detail(
        &self,
        request: Request<proto::CatalogDetailRequest>,
    ) -> Result<Response<proto::CatalogDetail>, Status> {
        let detail = self
            .0
            .api
            .catalog_detail(convert::catalog_detail_request_from_proto(
                request.get_ref(),
            ))
            .await
            .map_err(failed)?;
        Ok(Response::new(convert::catalog_detail_to_proto(&detail)))
    }

    pub(super) async fn rpc_get_for_you(
        &self,
        _request: Request<proto::GetForYouRequest>,
    ) -> Result<Response<proto::ForYou>, Status> {
        let mix = self.0.api.for_you().await.map_err(failed)?;
        Ok(Response::new(convert::for_you_to_proto(&mix)))
    }

    pub(super) async fn rpc_refresh_for_you(
        &self,
        _request: Request<proto::RefreshForYouRequest>,
    ) -> Result<Response<proto::ForYou>, Status> {
        let mix = self.0.api.refresh_for_you().await.map_err(failed)?;
        Ok(Response::new(convert::for_you_to_proto(&mix)))
    }

    pub(super) async fn rpc_get_discover_rows(
        &self,
        _request: Request<proto::GetDiscoverRowsRequest>,
    ) -> Result<Response<proto::DiscoverRows>, Status> {
        let rows = self.0.api.discover_rows().await.map_err(failed)?;
        Ok(Response::new(convert::discover_rows_to_proto(&rows)))
    }

    pub(super) async fn rpc_refresh_discover_rows(
        &self,
        _request: Request<proto::RefreshDiscoverRowsRequest>,
    ) -> Result<Response<proto::DiscoverRows>, Status> {
        let rows = self.0.api.refresh_discover_rows().await.map_err(failed)?;
        Ok(Response::new(convert::discover_rows_to_proto(&rows)))
    }

    pub(super) async fn rpc_get_radio_stations(
        &self,
        _: Request<proto::GetRadioStationsRequest>,
    ) -> Result<Response<proto::RadioStationList>, Status> {
        let stations = self.0.api.radio_stations().await.map_err(failed)?;
        Ok(Response::new(proto::RadioStationList {
            stations: stations
                .iter()
                .map(convert::radio_station_to_proto)
                .collect(),
        }))
    }

    pub(super) async fn rpc_search_radio(
        &self,
        request: Request<proto::SearchRadioRequest>,
    ) -> Result<Response<proto::RadioStationList>, Status> {
        let request = request.into_inner();
        let stations = self
            .0
            .api
            .search_radio(request.query, request.limit)
            .await
            .map_err(failed)?;
        Ok(Response::new(proto::RadioStationList {
            stations: stations
                .iter()
                .map(convert::radio_station_to_proto)
                .collect(),
        }))
    }

    pub(super) async fn rpc_pin_radio_station(
        &self,
        request: Request<proto::PinRadioStationRequest>,
    ) -> Result<Response<proto::Unit>, Status> {
        let request = request.into_inner();
        self.0
            .api
            .pin_radio_station(request.id, request.pinned)
            .await
            .map_err(failed)?;
        Ok(Response::new(proto::Unit {}))
    }

    pub(super) async fn rpc_validate_radio_registry(
        &self,
        request: Request<proto::ValidateRadioRegistryRequest>,
    ) -> Result<Response<proto::RadioRegistryInfo>, Status> {
        let stations = self
            .0
            .api
            .validate_radio_registry(request.into_inner().url)
            .await
            .map_err(failed)?;
        Ok(Response::new(proto::RadioRegistryInfo { stations }))
    }

    pub(super) async fn rpc_update_track_metadata(
        &self,
        request: Request<proto::TrackMetadataPatch>,
    ) -> Result<Response<proto::TrackInfo>, Status> {
        let track = self
            .0
            .api
            .update_track_metadata(convert::track_patch_from_proto(request.get_ref()))
            .await
            .map_err(failed)?;
        Ok(Response::new(convert::track_info_to_proto(&track)))
    }

    pub(super) async fn rpc_delete_tracks(
        &self,
        request: Request<proto::DeleteTracksRequest>,
    ) -> Result<Response<proto::Unit>, Status> {
        let request = request.into_inner();
        self.0
            .api
            .delete_tracks(request.keys, request.from_disk)
            .await
            .map_err(failed)?;
        Ok(Response::new(proto::Unit {}))
    }

    pub(super) async fn rpc_delete_album(
        &self,
        request: Request<proto::DeleteAlbumRequest>,
    ) -> Result<Response<proto::Unit>, Status> {
        let request = request.into_inner();
        self.0
            .api
            .delete_album(request.id, request.from_disk)
            .await
            .map_err(failed)?;
        Ok(Response::new(proto::Unit {}))
    }

    pub(super) async fn rpc_upload_artwork(
        &self,
        request: Request<proto::ArtworkUpload>,
    ) -> Result<Response<proto::Unit>, Status> {
        let upload = convert::artwork_upload_from_proto(request.get_ref())
            .ok_or_else(|| Status::invalid_argument("artwork target is required"))?;
        self.0.api.upload_artwork(upload).await.map_err(failed)?;
        Ok(Response::new(proto::Unit {}))
    }

    pub(super) async fn rpc_remove_artwork(
        &self,
        request: Request<proto::ArtworkTarget>,
    ) -> Result<Response<proto::Unit>, Status> {
        let target = convert::artwork_target_from_proto(request.get_ref())
            .ok_or_else(|| Status::invalid_argument("artwork target is required"))?;
        self.0.api.remove_artwork(target).await.map_err(failed)?;
        Ok(Response::new(proto::Unit {}))
    }

    pub(super) async fn rpc_refresh_artist_artwork(
        &self,
        request: Request<proto::RefreshArtistArtworkRequest>,
    ) -> Result<Response<proto::Unit>, Status> {
        self.0
            .api
            .refresh_artist_artwork(convert::refresh_artists_from_proto(request.get_ref()))
            .await
            .map_err(failed)?;
        Ok(Response::new(proto::Unit {}))
    }

    pub(super) async fn rpc_get_similar_artists(
        &self,
        request: Request<proto::SimilarArtistsRequest>,
    ) -> Result<Response<proto::SimilarArtists>, Status> {
        let artists = self
            .0
            .api
            .similar_artists(request.into_inner().name)
            .await
            .map_err(failed)?;
        Ok(Response::new(proto::SimilarArtists {
            artists: artists
                .into_iter()
                .map(|artist| proto::SimilarArtist {
                    name: artist.name,
                    key: artist.key,
                })
                .collect(),
        }))
    }

    pub(super) async fn rpc_get_listening_stats(
        &self,
        request: Request<proto::ListeningStatsRequest>,
    ) -> Result<Response<proto::ListeningStats>, Status> {
        let stats = self
            .0
            .api
            .listening_stats(request.into_inner().days)
            .await
            .map_err(failed)?;
        Ok(Response::new(proto::ListeningStats {
            plays: stats.plays,
            seconds: stats.seconds,
            tracks: stats
                .tracks
                .into_iter()
                .map(|track| proto::RankedTrack {
                    key: track.key,
                    title: track.title,
                    artist: track.artist,
                    plays: track.plays,
                })
                .collect(),
            artists: stats.artists.into_iter().map(ranked_to_proto).collect(),
            albums: stats.albums.into_iter().map(ranked_to_proto).collect(),
            days: stats
                .days
                .into_iter()
                .map(|day| proto::DayPlays {
                    day: day.day,
                    plays: day.plays,
                })
                .collect(),
        }))
    }

    pub(super) async fn rpc_get_stats(
        &self,
        _request: Request<proto::GetStatsRequest>,
    ) -> Result<Response<proto::Stats>, Status> {
        let stats = self.0.api.stats().await.map_err(failed)?;
        Ok(Response::new(convert::stats_to_proto(&stats)))
    }

    pub(super) async fn rpc_get_lyrics(
        &self,
        request: Request<proto::TrackRef>,
    ) -> Result<Response<proto::Lyrics>, Status> {
        let lyrics = self
            .0
            .api
            .lyrics(request.get_ref().key.clone())
            .await
            .map_err(failed)?;
        Ok(Response::new(convert::lyrics_to_proto(&lyrics)))
    }

    pub(super) async fn rpc_get_favorites(
        &self,
        _request: Request<proto::GetFavoritesRequest>,
    ) -> Result<Response<proto::Favorites>, Status> {
        let favorites = self.0.api.favorites().await.map_err(failed)?;
        Ok(Response::new(convert::favorites_to_proto(&favorites)))
    }

    pub(super) async fn rpc_set_favorite(
        &self,
        request: Request<proto::FavoriteRequest>,
    ) -> Result<Response<proto::SetFavoriteResponse>, Status> {
        let request = request.get_ref();
        self.0
            .api
            .set_favorite(request.key.clone(), request.favorite)
            .await
            .map_err(failed)?;
        Ok(Response::new(proto::SetFavoriteResponse {}))
    }

    pub(super) async fn rpc_set_star_rating(
        &self,
        request: Request<proto::StarRatingRequest>,
    ) -> Result<Response<proto::Unit>, Status> {
        let request = request.get_ref();
        // A count past u8 is past 5 too, so the core refuses it as invalid.
        let stars = u8::try_from(request.stars).unwrap_or(u8::MAX);
        self.0
            .api
            .set_star_rating(request.key.clone(), stars)
            .await
            .map_err(failed)?;
        Ok(Response::new(proto::Unit {}))
    }

    pub(super) async fn rpc_dont_recommend(
        &self,
        request: Request<proto::DontRecommendRequest>,
    ) -> Result<Response<proto::Unit>, Status> {
        self.0
            .api
            .dont_recommend(request.get_ref().key.clone())
            .await
            .map_err(failed)?;
        Ok(Response::new(proto::Unit {}))
    }

    pub(super) async fn rpc_rate(
        &self,
        request: Request<proto::RateRequest>,
    ) -> Result<Response<proto::Unit>, Status> {
        let request = request.into_inner();
        let rating = convert::rating_from_proto(request.rating)
            .ok_or_else(|| failed(ApiError::invalid_input("a rating is required")))?;
        self.0
            .api
            .rate(request.item_ref, rating)
            .await
            .map_err(failed)?;
        Ok(Response::new(proto::Unit {}))
    }

    pub(super) async fn rpc_follow(
        &self,
        request: Request<proto::FollowRequest>,
    ) -> Result<Response<proto::Unit>, Status> {
        let request = request.into_inner();
        self.0
            .api
            .follow(request.artist_ref, request.follow)
            .await
            .map_err(failed)?;
        Ok(Response::new(proto::Unit {}))
    }

    pub(super) async fn rpc_save(
        &self,
        request: Request<proto::SaveRequest>,
    ) -> Result<Response<proto::Unit>, Status> {
        let request = request.into_inner();
        self.0
            .api
            .save(request.item_ref, request.saved)
            .await
            .map_err(failed)?;
        Ok(Response::new(proto::Unit {}))
    }

    pub(super) async fn rpc_remove_from_history(
        &self,
        request: Request<proto::RemoveFromHistoryRequest>,
    ) -> Result<Response<proto::Unit>, Status> {
        self.0
            .api
            .remove_from_history(request.into_inner().token)
            .await
            .map_err(failed)?;
        Ok(Response::new(proto::Unit {}))
    }

    #[allow(clippy::result_large_err)]
    pub(super) async fn rpc_get_artwork(
        &self,
        request: Request<proto::ArtworkRequest>,
    ) -> Result<Response<<Self as Kopuz>::GetArtworkStream>, Status> {
        let Some(service) = &self.0.artwork else {
            return Err(failed(ApiError::unsupported(
                "this daemon runs without artwork",
            )));
        };
        let request = request.get_ref();
        let request = convert::artwork_request_from_proto(request).ok_or_else(|| {
            Status::invalid_argument("pass one of track, album, artist, playlist, catalog, station")
        })?;
        let payload = service
            .fetch(&request.target, request.hq)
            .await
            .map_err(failed)?;
        let content_type = payload.content_type.to_string();
        let chunks: Vec<Result<proto::ArtworkChunk, Status>> = payload
            .bytes
            .chunks(ARTWORK_CHUNK)
            .enumerate()
            .map(|(index, chunk)| {
                Ok(proto::ArtworkChunk {
                    content_type: if index == 0 {
                        content_type.clone()
                    } else {
                        String::new()
                    },
                    data: chunk.to_vec(),
                })
            })
            .collect();
        Ok(Response::new(Box::pin(futures_util::stream::iter(chunks))))
    }

    pub(super) async fn rpc_get_video(
        &self,
        request: Request<proto::VideoRequest>,
    ) -> Result<Response<proto::VideoChunk>, Status> {
        let request = request.into_inner();
        let chunk = self
            .0
            .api
            .video(api::VideoRequest {
                key: request.key,
                start: request.start,
                length: request.length,
            })
            .await
            .map_err(failed)?;
        Ok(Response::new(proto::VideoChunk {
            content_type: chunk.content_type,
            start: chunk.start,
            total: chunk.total,
            data: chunk.bytes,
        }))
    }
}
