#![allow(non_snake_case)]

use serde::Deserialize;

#[derive(Debug, Clone, Default, Deserialize)]
pub struct Artwork {
    #[serde(default)]
    pub url: String,
    #[serde(default)]
    pub width: u32,
    #[serde(default)]
    pub height: u32,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct PlayParams {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub kind: String,
    #[serde(default)]
    #[serde(rename = "catalogId")]
    pub catalog_id: Option<String>,
    #[serde(default)]
    #[serde(rename = "isLibrary")]
    pub is_library: Option<bool>,
    #[serde(default)]
    #[serde(rename = "reportingId")]
    pub reporting_id: Option<String>,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct ArtistRef {
    pub id: String,
    #[serde(default)]
    pub attributes: Option<ArtistRefAttributes>,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct ArtistRefAttributes {
    #[serde(default)]
    pub name: String,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct AlbumRef {
    pub id: String,
    #[serde(default)]
    pub attributes: Option<AlbumRefAttributes>,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct AlbumRefAttributes {
    #[serde(default)]
    pub name: String,
    #[serde(default, rename = "artistName")]
    pub artist_name: String,
    #[serde(default)]
    pub artwork: Option<Artwork>,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct TrackData {
    pub id: String,
    #[serde(default)]
    #[serde(rename = "type")]
    pub track_type: String,
    #[serde(default)]
    pub attributes: TrackAttributes,
    #[serde(default)]
    pub relationships: TrackRelationships,
}

#[allow(non_snake_case)]
#[derive(Debug, Clone, Default, Deserialize)]
pub struct TrackAttributes {
    #[serde(default)]
    pub name: String,
    #[serde(default, rename = "artistName")]
    pub artist_name: String,
    #[serde(default, rename = "albumName")]
    pub album_name: String,
    #[serde(default)]
    pub artwork: Artwork,
    #[serde(default)]
    pub durationInMillis: u64,
    #[serde(default)]
    pub trackNumber: u32,
    #[serde(default)]
    pub discNumber: u32,
    #[serde(default)]
    pub genreNames: Vec<String>,
    #[serde(default)]
    pub releaseDate: String,
    #[serde(default)]
    pub isrc: String,
    #[serde(default)]
    pub audioTraits: Vec<String>,
    #[serde(default)]
    pub contentRating: String,
    #[serde(default)]
    pub playParams: Option<PlayParams>,
    #[serde(default)]
    pub url: String,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct TrackRelationships {
    #[serde(default)]
    pub artists: RelationshipData<Vec<ArtistRef>>,
    #[serde(default)]
    pub albums: RelationshipData<Vec<AlbumRef>>,
    /// The song-seeded station for this track. Needs `include=station`, and is
    /// absent for anything Apple doesn't sell — an uploaded library track has
    /// no catalog song and so no station either.
    #[serde(default)]
    pub station: RelationshipData<Vec<LibraryCatalogRef>>,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct RelationshipData<T> {
    #[serde(default)]
    pub data: T,
    #[serde(default)]
    pub next: Option<String>,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct TrackResp {
    #[serde(default)]
    pub href: String,
    #[serde(default)]
    pub next: Option<String>,
    #[serde(default)]
    pub data: Vec<TrackData>,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct SongResp {
    #[serde(default)]
    pub href: String,
    #[serde(default)]
    pub next: String,
    #[serde(default)]
    pub data: Vec<TrackData>,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct AlbumData {
    pub id: String,
    #[serde(default)]
    #[serde(rename = "type")]
    pub album_type: String,
    #[serde(default)]
    pub attributes: AlbumAttributes,
    #[serde(default)]
    pub relationships: AlbumRelationships,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct EditorialNotes {
    #[serde(default)]
    pub standard: Option<String>,
    #[serde(default)]
    pub short: Option<String>,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub tagline: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(untagged)]
pub enum EditorialBio {
    Plain(String),
    Structured(EditorialNotes),
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct ArtistHero {
    #[serde(default)]
    pub content: Vec<ArtistHeroContent>,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct ArtistHeroContent {
    #[serde(default)]
    pub artwork: Option<Artwork>,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct ArtistViewAttributes {
    #[serde(default)]
    pub title: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(bound(deserialize = "T: serde::Deserialize<'de>"))]
pub struct ArtistViewSection<T> {
    #[serde(default)]
    pub href: String,
    #[serde(default)]
    pub next: Option<String>,
    #[serde(default)]
    pub attributes: ArtistViewAttributes,
    #[serde(default)]
    pub data: Vec<T>,
}

impl<T> Default for ArtistViewSection<T> {
    fn default() -> Self {
        Self {
            href: String::new(),
            next: None,
            attributes: ArtistViewAttributes::default(),
            data: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct CatalogArtistResp {
    #[serde(default)]
    pub data: Vec<CatalogArtistData>,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct CatalogArtistData {
    pub id: String,
    #[serde(default, rename = "type")]
    pub artist_type: String,
    #[serde(default)]
    pub attributes: CatalogArtistAttributes,
    #[serde(default)]
    pub views: CatalogArtistViews,
}

#[allow(non_snake_case)]
#[derive(Debug, Clone, Default, Deserialize)]
pub struct CatalogArtistAttributes {
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub genreNames: Vec<String>,
    #[serde(default)]
    pub artwork: Option<Artwork>,
    #[serde(default, rename = "editorialNotes")]
    pub editorial_notes: Option<EditorialNotes>,
    #[serde(default, rename = "editorialBio")]
    pub editorial_bio: Option<EditorialBio>,
    #[serde(default)]
    pub hero: Vec<ArtistHero>,
    #[serde(default)]
    pub url: String,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct CatalogArtistViews {
    #[serde(default, rename = "latest-release")]
    pub latest_release: Option<ArtistViewSection<AlbumData>>,
    #[serde(default, rename = "top-songs")]
    pub top_songs: Option<ArtistViewSection<TrackData>>,
    #[serde(default, rename = "featured-albums")]
    pub featured_albums: Option<ArtistViewSection<AlbumData>>,
    #[serde(default, rename = "full-albums")]
    pub full_albums: Option<ArtistViewSection<AlbumData>>,
    #[serde(default, rename = "singles")]
    pub singles: Option<ArtistViewSection<AlbumData>>,
    #[serde(default, rename = "live-albums")]
    pub live_albums: Option<ArtistViewSection<AlbumData>>,
    #[serde(default, rename = "compilation-albums")]
    pub compilation_albums: Option<ArtistViewSection<AlbumData>>,
    #[serde(default, rename = "appears-on-albums")]
    pub appears_on_albums: Option<ArtistViewSection<AlbumData>>,
    #[serde(default, rename = "featured-playlists")]
    pub featured_playlists: Option<ArtistViewSection<PlaylistData>>,
    #[serde(default, rename = "similar-artists")]
    pub similar_artists: Option<ArtistViewSection<ArtistSearchData>>,
}

#[allow(non_snake_case)]
#[derive(Debug, Clone, Default, Deserialize)]
pub struct AlbumAttributes {
    #[serde(default)]
    pub name: String,
    #[serde(default, rename = "artistName")]
    pub artist_name: String,
    #[serde(default)]
    pub artwork: Artwork,
    #[serde(default)]
    pub genreNames: Vec<String>,
    #[serde(default)]
    pub trackCount: u32,
    #[serde(default)]
    pub releaseDate: String,
    #[serde(default)]
    pub copyright: String,
    #[serde(default)]
    pub upc: String,
    #[serde(default)]
    pub isSingle: bool,
    #[serde(default)]
    pub isCompilation: bool,
    #[serde(default, rename = "contentRating")]
    pub content_rating: String,
    #[serde(default, rename = "editorialNotes")]
    pub editorial_notes: Option<EditorialNotes>,
    #[serde(default)]
    pub playParams: Option<PlayParams>,
    #[serde(default)]
    pub url: String,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct AlbumRelationships {
    #[serde(default)]
    pub artists: RelationshipData<Vec<ArtistRef>>,
    #[serde(default)]
    pub tracks: TrackResp,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct AlbumResp {
    #[serde(default)]
    pub href: String,
    #[serde(default)]
    pub next: String,
    #[serde(default)]
    pub data: Vec<AlbumData>,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct PlaylistData {
    pub id: String,
    #[serde(default)]
    #[serde(rename = "type")]
    pub playlist_type: String,
    #[serde(default)]
    pub attributes: PlaylistAttributes,
    #[serde(default)]
    pub relationships: AlbumRelationships,
}

#[allow(non_snake_case)]
#[derive(Debug, Clone, Default, Deserialize)]
pub struct PlaylistAttributes {
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub artwork: Option<Artwork>,
    #[serde(default)]
    pub description: Option<PlaylistDescription>,
    #[serde(default)]
    pub trackCount: u32,
    #[serde(default, rename = "curatorName")]
    pub curator_name: String,
    #[serde(default)]
    pub url: String,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct PlaylistDescription {
    #[serde(default)]
    pub short: Option<String>,
    #[serde(default)]
    pub standard: Option<String>,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct PlaylistResp {
    #[serde(default)]
    pub href: String,
    #[serde(default)]
    pub next: String,
    #[serde(default)]
    pub data: Vec<PlaylistData>,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct SearchResp {
    #[serde(default)]
    pub results: SearchResults,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct SearchResults {
    #[serde(default)]
    pub songs: Option<SearchResultList<TrackData>>,
    #[serde(default)]
    pub albums: Option<SearchResultList<AlbumData>>,
    #[serde(default)]
    pub artists: Option<SearchResultList<ArtistSearchData>>,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct SearchResultList<T> {
    #[serde(default)]
    pub href: String,
    #[serde(default)]
    pub next: String,
    #[serde(default)]
    pub data: Vec<T>,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct ArtistSearchData {
    pub id: String,
    #[serde(default)]
    pub attributes: ArtistSearchAttributes,
}

#[allow(non_snake_case)]
#[derive(Debug, Clone, Default, Deserialize)]
pub struct ArtistSearchAttributes {
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub genreNames: Vec<String>,
    #[serde(default)]
    pub artwork: Option<Artwork>,
    #[serde(default)]
    pub url: String,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct LibrarySongResource {
    pub id: String,
    #[serde(rename = "type")]
    pub resource_type: String,
    #[serde(default)]
    pub attributes: LibrarySongAttributes,
    #[serde(default)]
    pub relationships: LibrarySongRelationships,
}

#[allow(non_snake_case)]
#[derive(Debug, Clone, Default, Deserialize)]
pub struct LibrarySongAttributes {
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub artistName: String,
    #[serde(default)]
    pub albumName: String,
    #[serde(default)]
    pub artwork: Option<Artwork>,
    #[serde(default)]
    pub durationInMillis: u64,
    #[serde(default)]
    pub trackNumber: u32,
    #[serde(default)]
    pub discNumber: u32,
    #[serde(default)]
    pub genreNames: Vec<String>,
    #[serde(default)]
    pub releaseDate: String,
    #[serde(default)]
    pub contentRating: String,
    #[serde(default)]
    pub playParams: Option<PlayParams>,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct LibrarySongRelationships {
    #[serde(default)]
    pub catalog: RelationshipData<Vec<LibraryCatalogSongRef>>,
    /// The library album this song sits in. Needs `include=albums`; without it
    /// the field is simply absent rather than empty.
    #[serde(default)]
    pub albums: RelationshipData<Vec<LibraryCatalogRef>>,
    #[serde(default)]
    pub artists: RelationshipData<Vec<ArtistRef>>,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct LibraryCatalogSongRef {
    pub id: String,
    #[serde(default, rename = "type")]
    pub ref_type: String,
    #[serde(default)]
    pub relationships: TrackRelationships,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct LibraryCatalogAlbumRef {
    pub id: String,
    #[serde(default, rename = "type")]
    pub ref_type: String,
    #[serde(default)]
    pub relationships: AlbumRelationships,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct LibraryCatalogRef {
    pub id: String,
    #[serde(rename = "type")]
    pub ref_type: String,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct LibraryAlbumResource {
    pub id: String,
    #[serde(rename = "type")]
    pub resource_type: String,
    #[serde(default)]
    pub attributes: LibraryAlbumAttributes,
    #[serde(default)]
    pub relationships: LibraryAlbumRelationships,
}

#[allow(non_snake_case)]
#[derive(Debug, Clone, Default, Deserialize)]
pub struct LibraryAlbumAttributes {
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub artistName: String,
    #[serde(default)]
    pub artwork: Option<Artwork>,
    #[serde(default)]
    pub trackCount: u32,
    #[serde(default)]
    pub genreNames: Vec<String>,
    #[serde(default)]
    pub releaseDate: String,
    #[serde(default)]
    pub playParams: Option<PlayParams>,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct LibraryAlbumRelationships {
    #[serde(default)]
    pub artists: RelationshipData<Vec<ArtistRef>>,
    #[serde(default)]
    pub catalog: RelationshipData<Vec<LibraryCatalogAlbumRef>>,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct LibraryArtistResp {
    #[serde(default)]
    pub data: Vec<LibraryArtistResource>,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct LibraryArtistResource {
    pub id: String,
    #[serde(rename = "type")]
    pub resource_type: String,
    #[serde(default)]
    pub attributes: LibraryArtistAttributes,
    #[serde(default)]
    pub relationships: LibraryArtistRelationships,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct LibraryArtistAttributes {
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub artwork: Option<Artwork>,
    #[serde(default)]
    pub genreNames: Vec<String>,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct LibraryArtistRelationships {
    #[serde(default)]
    pub albums: RelationshipData<Vec<LibraryCatalogRef>>,
    #[serde(default)]
    pub catalog: RelationshipData<Vec<ArtistSearchData>>,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct LibraryPlaylistResource {
    pub id: String,
    #[serde(rename = "type")]
    pub resource_type: String,
    #[serde(default)]
    pub attributes: LibraryPlaylistAttributes,
    #[serde(default)]
    pub relationships: LibraryPlaylistRelationships,
}

#[allow(non_snake_case)]
#[derive(Debug, Clone, Default, Deserialize)]
pub struct LibraryPlaylistAttributes {
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub artwork: Option<Artwork>,
    #[serde(default)]
    pub trackCount: u32,
    #[serde(default)]
    pub canEdit: bool,
    #[serde(default)]
    pub canDelete: bool,
    #[serde(default)]
    #[serde(rename = "isPublic")]
    pub is_public: Option<bool>,
    #[serde(default)]
    #[serde(rename = "dateAdded")]
    pub date_added: Option<String>,
    #[serde(default)]
    pub description: Option<LibraryPlaylistDescription>,
    #[serde(default)]
    pub tags: Option<Vec<String>>,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct LibraryPlaylistDescription {
    #[serde(default)]
    pub standard: String,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct LibraryPlaylistRelationships {
    #[serde(default)]
    pub catalog: RelationshipData<Vec<LibraryCatalogRef>>,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct SongLyricsResponse {
    #[serde(default)]
    pub data: Vec<SongLyricsData>,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct SongLyricsData {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    #[serde(rename = "type")]
    pub data_type: String,
    #[serde(default)]
    pub attributes: SongLyricsAttributes,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct SongLyricsAttributes {
    #[serde(default)]
    pub ttml: String,
    #[serde(default)]
    #[serde(rename = "ttmlLocalizations")]
    pub ttml_localizations: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Apple sends camelCase throughout. This file copes three different ways —
    /// raw camelCase fields, per-field `rename`, and snake_case — and because
    /// every field is `#[serde(default)]`, a snake_case field with no `rename`
    /// doesn't fail to parse. It quietly reads as `Default`, so a missing
    /// mapping surfaces as blank text in the UI rather than an error anywhere.
    ///
    /// Both album shapes carry the artist and both had it wrong; tracks, which
    /// do carry the `rename`, are the control.
    #[test]
    fn album_artists_come_from_apples_camel_case_key() {
        let json = serde_json::json!({
            "name": "an album",
            "artistName": "a band",
        });

        let full: AlbumAttributes =
            serde_json::from_value(json.clone()).expect("album attributes parse");
        assert_eq!(full.artist_name, "a band");

        let reference: AlbumRefAttributes =
            serde_json::from_value(json.clone()).expect("album ref attributes parse");
        assert_eq!(reference.artist_name, "a band");

        let track: TrackAttributes = serde_json::from_value(json).expect("track attributes parse");
        assert_eq!(track.artist_name, "a band");
    }

    /// The snake_case spelling is *not* what Apple sends, so accepting it would
    /// mean the mapping above could be removed without any test noticing.
    #[test]
    fn the_snake_case_spelling_is_not_accepted() {
        let json = serde_json::json!({ "artist_name": "a band" });
        let full: AlbumAttributes = serde_json::from_value(json).expect("parses via defaults");
        assert_eq!(full.artist_name, "", "only Apple's own key should bind");
    }
}
