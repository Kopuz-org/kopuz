language-name = français 
is_rtl = false

settings = Paramètres
settings_layout = Navigation des paramètres
settings_layout_cd = CD
settings_layout_sidebar = Sidebar
settings_layout_topbar = Barre supérieure
theme_editor = Éditeur de thème
appearance = Apparence
language = Langage 
library = Librairie
playlists = Playlists
album = Album
release_single = Single
release_ep = EP
release_audiobook = Audiobook
artist = Artiste
home = Accueil 
search = Chercher
favorites = Favoris
radio = Radio
discover = Découvrir
logs = Logs
activity = Activité
general = General
folder_required = Choisissez au moins un dossier
service = Service: { $name }
connected = ● Connecter
disconnected = ● déconnecter
connecting = ● Connexion…
reconnect = Reconnexion
remove = Enlever
add = Ajouter
add_folder = Ajouter un dossier
no_music_folders = Aucun dossier de musique configuré
remote_music_folders = Dossiers de musique
source_account = Compte
source_account_help = Chaque compte a sa propre bibliothèque. Changer de compte la resynchronise.
source_accounts_failed = Impossible de charger les comptes : { $error }
parent_folder = Remonter
use_this_folder = Ajouter ce dossier
no_subfolders = Aucun sous-dossier
loading_folders = Chargement des dossiers…
folder_browse_failed = Impossible de lister les dossiers : { $error }
add_source = Ajouter une source
connect_to_librefm = Se connecter à Libre.fm
librefm_connected = Connecté à Libre.fm
server_details = Détails du serveur
source_name = Nom
server_url = URL Serveur
choose_service = Choisir Un Service
cancel = Annuler
login = Se Connecter
logging_in = Connexion...
login_to_service = Connecter a { $service }
username = Nom Utilisateur
password = Mot de Passe
sign_in_method = How to sign in
sign_in_with_browser = Sign in with a browser
sign_in_anonymously = Continue without signing in
sign_in_browser = Browser
sign_in_browser_auto = Navigateur par défaut du système
yt_anonymous_help = Anonymous mode browses and plays public music, but has no library, no liked songs and no Discover.
soundcloud_sign_in_help = Signing in opens a browser window; kopuz keeps only the session it produces.
player_settings = Parametre du Player
discord_presence = Discord Presence
connectivity = Connectivité
integration_connect = Connect to { $name }
integration_connected = { $name } connected
integration_connecting = Connecting…
integration_browser_title = Use a signed-in browser
integration_browser_profile = { $name } ({ $browser })
integration_browser_none = No browser profiles found. Paste your token above instead.
discord_presence_paused = Afficher le statut Discord en pause
discord_presence_source = Afficher la source multimédia dans le statut Discord
reduce_animations = Reduire Les Animation
fullscreen_use_player_bar = Utiliser la barre de lecture comme commandes en plein écran
cover_art_background = Pochette en arrière-plan
cover_art_darkening = Assombrissement de la pochette
cover_art_blur = Flou de la pochette
custom_background = Arrière-plan personnalisé
choose_image = Choisir une image
custom_font = Police personnalisée
choose_font = Choisir une police
live_theme = Matugen / Pywal (en direct)
live_theme_file = Fichier de palette
choose_palette = Choisir une palette
jump_to_current_song = Aller à la chanson en cours
hide_side_panel = Masquer le panneau latéral
show_side_panel = Afficher le panneau latéral
show_source_toggle = Afficheur De Source Toggle
show_row_images = Afficher les images des lignes
show_quality_column = Show audio quality
titlebar_mode = Barre de titre
titlebar_custom = Personnalisé (dessiné par l'app)
titlebar_system = Décorations système
titlebar_off = Sans barre de titre
volume = Volume
source = Source
sources = Sources
manage_sources = Manage sources
source_on_this_device = On this device
server = Serveur
downloader = Téléchargements

# UI Actions & Buttons
add_to_favorites = Ajouter au Favoris
remove_from_favorites = Supprimer Des Favoris
dont_recommend = Ne plus recommander
add_to_queue = Ajouter à la file d'attente
play_next = Lire ensuite
add_to_playlist = Ajouter a la playlist
remove_from_playlist = Supprimer De La Playlist
start_radio = Lancer La Radio
radio_starting = Lancement de la radio…
radio_empty = Aucun titre similaire trouvé
radio_failed = Impossible de lancer la radio
remove_from_queue = Retirer de la file d'attente
downloading = Téléchargement…
downloading_progress = Downloading { $done } / { $total }
more_actions_for = Plus d'actions pour { $name }
share_musicbrainz = Partager (MusicBrainz)
share_link_copied = Lien MusicBrainz copié
delete = Supprimer
delete_from_device = Supprimer de l'appareil
delete_song = Supprimer le son
delete_album = Supprimer L'album
add_all_to_queue = Ajouter tout à la file d'attente
add_all_to_playlist = Ajouter a la playlist
select_all = Tout sélectionner
select_all_tracks = Sélectionner toutes les pistes
deselect_all_tracks = Désélectionner toutes les pistes
remove_from_cache = Supprimer du cache
create = Crée
save = Sauvegarder
enabled = Activé
disabled = Désactivé
play = Lecture
shuffle = Aléatoire

# Navigation & Headers
tracks = Tracks
albums = Albums
artists = Artiste
your_library = Votre Librairie
listening_logs = Logs D'écoute
browse_genres = Parcourir les genres
top_artists = Top Artists
new_releases = Nouvelle Sortie

# Navigation Buttons
up_next = A suivre
lyrics = Paroles
track_version = Version
track_version_song = Titre
track_version_video = Vidéo
music_video = Clip vidéo

# Player/Media
loading_lyrics = Chargement des Paroles...
lyrics_not_found = Paroles non trouvée
instrumental_break = Instrumental
no_previous_songs = Aucun sons ne suit
playlist_tracks_added =
    { $count ->
        [one] Added { $count } track to { $playlist }
       *[other] Added { $count } tracks to { $playlist }
    }
playlist_already_holds = { $playlist } already has these tracks
playlist_track_count =
    { $count ->
        [one] { $count } track
       *[other] { $count } tracks
    }
playlist_folder_count =
    { $count ->
        [one] { $count } playlist
       *[other] { $count } playlists
    }
playlists_synced_count =
    { $count ->
        [one] { $count } playlist synchronisée
       *[other] { $count } playlists synchronisées
    }
playlists_loading_tracks = Chargement des titres — playlists { $done } / { $count } (reste { $remaining })
music_playlist_count =
    { $count ->
        [one] Music • { $count } track
       *[other] Music • { $count } tracks
    }
showcase_song_count =
    { $count ->
        [one] { $count } son
       *[other] { $count } sons
    }

# Modal Titles
add_playlist = Add playlist
create_new_playlist = Crée une nouvelle Playlist
playlist_name_placeholder = Nom de la Playlist
playlist_name_input = Nom de la Playlist
browser_sign_in_needs_host = La connexion via le navigateur nécessite un accès à l'hôte. Exécutez la commande ci-dessous et redémarrez kopuz.
browser_playback_needs_host = La lecture s'exécute dans un navigateur sur l'hôte, auquel ce Flatpak n'a pas encore accès. Exécutez la commande ci-dessous et redémarrez kopuz.
experimental = experimental
sponsored = sponsored
copy = Copy
media_server = Media Server
saved_servers = Serveurs enregistrés
switch_to_server = Changer
active_server = Actif
no_saved_servers = Aucun serveur enregistré
jellyfin = Jellyfin
subsonic = Subsonic
custom_manual = Custom (manual API)
server_name_optional = Serveur Nom (optional)
server_url_placeholder = http://localhost:8096
subsonic_url_placeholder = http://localhost:4533
nextcloud_url_placeholder = https://cloud.example.com
nextcloud_help = Point this at your Nextcloud, then sign in with an app password. Your music folders are picked after it connects.
apple_music_storefront = Storefront
apple_music_language = Language
apple_music_paste_token = Paste a media-user-token instead
apple_music_token = Media user token
spotify_client_id = Client ID
spotify_client_id_help = Create a Spotify app with redirect URI http://127.0.0.1:8898/callback and paste its Client ID here. Playback requires Premium. https://developer.spotify.com/dashboard
change = Changer
heart_track_to_add = Ajoutez ce morceau aux favoris pendant la lecture pour l’ajouter ici.
heart_track_to_add_server = Ajoutez ce morceau aux favoris pendant la lecture pour l’ajouter ici et syncronisée le au Serveur.

# Search & Placeholders
search_placeholder = Chercher Des Artistes , albums ou tracks..
quick_search_placeholder = Tapez pour rechercher, Entrée pour lire…
no_results_found = Aucun Résultat pour "{ $query }"
listenbrainz_token_placeholder = Entrez vous token ListenBrainz 

# Empty States
album_not_found = Album non trouver
artist_not_found = Artiste introuvable
artist_load_failed = Impossible de charger cet artiste : { $error }
playlist_not_found = Playlist non trouver
no_playlists_found = No playlists non trouver
playlist_folder_missing = This folder no longer exists.
no_playlists_yet = Aucune playlist pour l'instant ? Ajouter en une avec des sons de votre librairie!
add_music_to_get_started = Ajouter une musique pour commencer.

# Data Labels
title = Titre
time = Temp
genre = Genre
plays = écoutes
track_count =
    { $count ->
        [one] { $count } track
       *[other] { $count } tracks
    }
album_count =
    { $count ->
        [one] { $count } album
       *[other] { $count } albums
    }
artist_count =
    { $count ->
        [one] { $count } artiste
       *[other] { $count } artistes
    }
songs = sons
min = Minute

# Error Messages
invalid_server_url = URL Serveur Invalid
server_name_required = Le nom du serveur est requis
username_and_password_required = Nom d'utilisateur Et Mot de passe Réquis !
login_failed = Connexion fail: { $error }
apple_music_storefront_required = Saisissez un identifiant de boutique Apple Music.
apple_music_token_required = Saisissez votre media-user-token Apple Music, ou connectez-vous via le navigateur.
spotify_client_id_required = Saisissez le Client ID de votre application Spotify (à créer sur developer.spotify.com).
signin_failed = Échec de la connexion : { $error }
error_server_not_configured = Serveur non configurée ou credential manquant
error_fetch_songs = Échec de récupération des morceaux de l’album '{ $album_id }': { $error }
unsupported_provider = { $service } Est configurée , mes cette page n'est pas disponible pour le provider
unsupported_provider_desc = La navigation propre à { $service } sera bientôt ajoutée grâce à la nouvelle couche serveur.

# Additional Keys
no_genres_found = Aucun Genre Trouvée dans votre librairie
jump_back_in = Resauter dans
by_artist = Par
by_artist_full = Par { $artist }
start_listening = Commencer a écouter
listen_now = En écoute
no_albums_found = Aucun Albums trouver dans votre librairie.
no_favorites = Aucun favoris pour l'instant.
no_tracks_found = Aucune tracks trouvée.
unknown_artist = Artiste Inconnus.
unknown_album = Album Inconnus;
unknown_title = Titre Inconnus.
unknown_genre = Inconnus.
no_tracks_in_library = Aucune tracks trouver dans votre librairie.
no_songs_here = Aucun sons ici.
syncing_with_server = Syncronisation avec le Serveur.
yt_syncing_progress =
    { $count ->
        [one] Synchronisation — { $count } piste chargée
       *[other] Synchronisation — { $count } pistes chargées
    }
yt_synced_total =
    { $count ->
        [one] { $count } piste aimée synchronisée
       *[other] { $count } pistes aimées synchronisées
    }
refreshing_everything = Reading everything again
refresh = Actualiser
most_played_tracks = Votre tracks les plus écouter.
no_more_songs = Plus aucun sons dans la liste.
server_playlist = Serveur Playlist
folder_playlists = Playlists de dossiers
shuffle_on = Aléatoire: Activée
shuffle_off = Aléatoire: Désactivé
repeat_off = Repeter: Désactivé
repeat_queue = Répeter: En attente
repeat_track = Répeter: Track
rescan_library = Rescanner la Librairie
refresh_music_library = Rafraichir la music librairie
listenbrainz = ListenBrainz
librefm = Libre.fm
enable_tracing = Activer le traçage des performances
tracing_warning = Ajoute une surcharge et agrandit le fichier de trace ; prend effet après un redémarrage.
export_logs = Exporter les logs
open_logs_folder = Ouvrir le dossier des logs
album_art_gradient = Album art gradient
default_theme = Default
gruvbox_material = Gruvbox Material
gruvbox_classic = Gruvbox Classic
gruvbox_dark_soft = Gruvbox Dark Soft
dracula = Dracula
nord = Nord
catppuccin_mocha = Catppuccin Mocha
ef_night = Ef Night
ayu_dark = Ayu Dark
ayu_mirage = Ayu Mirage
vague = Vague
one_dark_pro = One Dark Pro
osmium = Osmium
kanagawa_dragon = Kanagawa Dragon
everforest = Everforest
rosepine = Rosé Pine
flexoki = Flexoki
default_light = Default Light
amoled_black = AMOLED Black
catppuccin_latte = Catppuccin Latte
rosepine_dawn = Rosé Pine Dawn
everforest_light = Everforest Light
ayu_light = Ayu Light
one_light = One Light
gruvbox_light_soft = Gruvbox Light Soft
flexoki_light = Flexoki Light

# Theme Editor
new_theme = Nouveau Theme
theme_name = Nom du theme
my_custom_theme = Mon thème personnalisé
theme_group_dynamic = Dynamic
theme_group_dark = Sombre
theme_group_light = Clair
theme_group_custom = Custom
colors = Couleurs
preview = Prévisualisation
save_theme = Sauvegarder le thème
track_title = Titre de la piste

# Color Labels
bg = Fond
raised = Raised Surface
surface = Surface
text = Text
text-muted = Text Muted
accent = Accent
accent-soft = Accent Soft
accent-alt = Accent Alt
accent-deep = Accent Deep
highlight = Highlight
highlight-dark = Highlight Dark
progress = Progress
danger = Danger

downloader_title = Téléchargements
downloader_subtitle = YouTube · YouTube Music
downloader_options = Options
downloader_url_placeholder = Titre, artiste ou album, ou collez un lien…
downloader_download = Télécharger
downloader_output_dir_placeholder = Dossier de sortie (par défaut : dossier Musique)
downloader_pick_folder = Choisir un dossier
downloader_clear_history = Effacer l'historique
downloader_empty_state = Cherchez un morceau pour commencer, ou collez un lien YouTube
downloader_section_embed = Intégrer dans le fichier
downloader_section_write = Écrire des fichiers séparés
downloader_section_behavior = Comportement
downloader_embed_metadata = Intégrer les métadonnées
downloader_embed_thumbnail = Intégrer la miniature
downloader_write_thumbnail = Écrire la miniature
downloader_organize_by_album = Classer par album
downloader_overwrite_existing = Écraser les fichiers existants
downloader_format_best_audio = Meilleur Audio
downloader_format_mp3 = MP3
downloader_format_flac = FLAC
downloader_format_opus = OPUS
downloader_format_wav = WAV
downloader_needs_ffmpeg = Nécessite ffmpeg
downloader_status_downloading = { $percent }%
downloader_status_processing = Traitement en cours...
downloader_status_completed = Terminé
downloader_status_failed = Failed
downloader_status_waiting = En attente...

featured_album = Album en vedette
minimize = Réduire
restore_window = Restore window
maximize = Agrandir
close = Fermer
mini_player = Mini-lecteur
restore_full_player = Restaurer le lecteur complet
delete_playlist = Supprimer la playlist
delete_folder = Supprimer le dossier
rename_playlist = Renommer la playlist
rename_folder = Renommer le dossier
equalizer = Égaliseur
eq_preset = Préréglage
eq_preamp = Préampli
eq_preamp_desc = Marge avant la courbe EQ
eq_graph_hint = Ajuster une bande fait passer le préréglage sur Personnalisé.
eq_preset_flat = Plat
eq_preset_bass_boost = Amplification des basses
eq_preset_treble_boost = Amplification des aigus
eq_preset_vocal_boost = Amplification des voix
eq_preset_loudness = Loudness
eq_preset_custom = Personnalisé
replay_gain = Normalisation du volume
replay_gain_mode_off = Désactivée
replay_gain_mode_track = Piste
replay_gain_mode_album = Album
replay_gain_mode_auto = Automatique
replay_gain_prevent_clipping = Éviter la saturation
replay_gain_preamp = Préamplification
replay_gain_fallback = Gain par défaut
replay_gain_youtube_loudness = Normaliser YouTube Music
move_to_folder = Déplacer vers le dossier
no_folders_yet = Aucun dossier pour le moment.
folder_name = Nom du dossier...
new_folder = Nouveau dossier
remove_from_folder = Retirer du dossier
back_behavior = Comportement du bouton Retour
back_behavior_rewind = REMBOBINER → PRÉCÉDENT
back_behavior_always_prev = TOUJOURS PRÉCÉDENT
folder_playlist = Dossier

channel_mode = Mode de canal
channel_mode_stereo = Stéréo
channel_mode_mono = Mono
channel_mode_left_only = Gauche uniquement
channel_mode_right_only = Droite uniquement
channel_mode_swap_left_right = Inverser G/D
device_change_behavior = Au changement de périphérique
device_change_resume = Continuer la lecture
device_change_pause = Mettre en pause
sample_rate_mode = Fréquence d'échantillonnage de sortie
sample_rate_mode_system = Suivre le système
sample_rate_mode_source = Adapter à la piste
settings_group_streaming = Streaming
stream_quality = Qualité du streaming
stream_quality_low = Basse
stream_quality_normal = Normale
stream_quality_high = Haute
autoplay_radio = Lancer une radio à la fin de la file d’attente
skip_explicit = Ignorer les titres explicites
pause_watch_history = Suspendre l’historique des vidéos regardées

crossfade = Fondu enchaîné
crossfade_off = Désactivé

continue_listening = Continuer l'écoute
music = Musique
made_for_you = Fait pour vous
recently_added = Ajouté récemment
customize_home = Personnaliser l'accueil
customize_sidebar = Personnaliser la barre latérale…
artist_about = À propos
interface_sidebar = Barre latérale
done_editing = Terminé
reset_section = Reset { $section }
reset_section_confirm = Put every { $section } setting back to its default?
reset_home = Réinitialiser
hide_section = Masquer
show_section = Afficher
move_up = Monter
move_down = Descendre
home_section_catalog = Recommandations
home_section_hero = En vedette
home_section_continue_listening = Continuer l'écoute
home_section_listen_now = Écouter maintenant
home_section_top_artists = Meilleurs artistes
home_section_new_releases = Nouveautés
home_section_made_for_you = Fait pour vous
home_section_recently_added = Ajouté récemment
home_section_playlists = Playlists
layout_cards = Cartes
layout_list = Liste
listen_now_layout = Disposition
ui_style = Style d'interface
ui_normal = Normal
ui_vaxry = Vaxry
ui_material3 = Material 3
system_colors = Couleurs du système
player_bar_position = Position de la barre du lecteur
position_bottom = Bas
position_top = Haut

metadata_read_failed = Could not load track metadata
metadata = Métadonnées
auto_fetch_covers = Récupérer automatiquement les pochettes
prefer_local_lyrics = Préférer les paroles locales (.lrc / intégrées, sans repli en ligne)
romanize_lyrics = Romaniser les paroles
prefer_word_synced_lyrics = Look for word-synced lyrics
lyrics_depth_blur = Flouter les lignes de paroles selon leur distance par rapport à la ligne active
lyrics_depth_blur_strength = Intensité du flou des paroles
lyrics_offset = Décalage des paroles
lyrics_offset_auto = Déterminer le décalage des paroles automatiquement
cover_fetch_strategy = Stratégie de récupération des pochettes
musicbrainz_first = MusicBrainz en premier
musicbrainz_only = MusicBrainz uniquement
remove_cover = Retirer la pochette

# Radio Page
radio_filter_stations = Filtrer les stations…
radio_search_stations = Rechercher des stations…
radio_selected = Sélection
radio_top_stations = Stations populaires
radio_search_results = Résultats de recherche
radio_powered_by = Propulsé par radio-browser.info
radio_loading_stations = Chargement des stations… 
radio_search_failed = Impossible de joindre radio-browser.info!
radio_subtitle = Écoutez des stations de radio Internet en direct
radio_no_stations_match = Aucune station ne correspond à votre recherche
radio_station_col = Station
radio_description_col = Description
radio_streams_col = Flux
radio_listen_moe_desc = Musique d'anime et de pop coréenne, 24/7.
radio_j1_desc = Succès actuels et chansons classiques du Japon.
radio_doujinstyle_desc = Musique doujin, bandes originales de jeux vidéo et plus.
radio_vocaloid_desc = Succès Vocaloid du Japon. Nous jouons de tout !
radio_asiadreamradio_desc = Le cœur de la musique J-Pop - J-Pop, J-Rock, J-HipHop, J-Jazz, classiques.
radio_live_stream = Flux en direct

auto_check_updates = Vérifier automatiquement les mises à jour
minimize_to_tray = Réduire dans la barre d'état système
update_available = Mise à jour disponible
update_banner_message = Kopuz { $version } est disponible.
view_release = Voir la version
update_install = Mettre à jour et redémarrer
update_downloading = Téléchargement de Kopuz { $version }…
update_restarting = Redémarrage pour terminer la mise à jour…
update_failed = Impossible d'installer Kopuz { $version }.
update_retry = Réessayer

volume_scroll_step = Pas de défilement du volume

# Radio Registries
radio_registry_url_placeholder = URL ou chemin local vers index.json
add_radio_registry = Ajouter un Registre de Radio
radio_default_registry = Registre par Défaut

radio_registry_empty_path = Le chemin du registre ne peut pas être vide
radio_registry_exists = Le registre existe déjà
radio_registry_import_failed = Échec de l"importation du registre : { $error }
radio_registry_enable_failed = Échec de l"activation du registre : { $error }
radio_registries_active = { $enabled_count }/{ $total } actifs
radio_registries_empty = Aucun registre configuré
offline_downloads = Téléchargements hors ligne
download_quality = Qualité du téléchargement
saving = Enregistrement...
discover_more_failed = Couldn't load more results
discover_more_loading = Chargement…
discover_failed = Impossible de charger Découvrir : { $error }
discover_show_all = Tout voir
catalog_page_explore = Explorer
catalog_page_charts = Classements
catalog_page_moods = Ambiances et genres
catalog_page_podcasts = Podcasts
catalog_page_library_songs = Vos titres
catalog_page_library_albums = Vos albums
catalog_page_library_artists = Vos artistes
catalog_page_subscriptions = Abonnements
catalog_page_library_podcasts = Vos podcasts
catalog_page_uploads = Mises en ligne
catalog_page_history = Historique
search_filter_all = Tout
search_filter_songs = Titres
search_filter_videos = Vidéos
search_filter_community_playlists = Playlists de la communauté
search_filter_featured_playlists = Playlists à la une
search_filter_episodes = Épisodes
search_filter_profiles = Profils
discover_show_more = Afficher plus
discover_scroll_back = Défiler vers l’arrière
discover_scroll_forward = Défiler vers l’avant
catalog_page_empty = Rien ici pour l’instant
search_prompt = Cherchez des titres, albums, artistes et plus
search_showing_results_for = Résultats pour « { $query } »
catalog_like = J’aime
catalog_unlike = Retirer le J’aime
catalog_dislike = Je n’aime pas
catalog_undislike = Retirer le Je n’aime pas
catalog_save = Enregistrer dans la bibliothèque
catalog_unsave = Retirer de la bibliothèque
catalog_follow = Suivre
catalog_unfollow = Ne plus suivre
catalog_following = Abonné
catalog_remove_history = Retirer de l’historique
playlist_edit_details = Modifier les détails
playlist_description = Description
playlist_privacy = Qui peut la voir
playlist_privacy_public = Publique
playlist_privacy_unlisted = Non répertoriée
playlist_privacy_private = Privée
playlist_delete_title = Supprimer cette playlist ?
playlist_delete_body = « { $name } » sera supprimée définitivement de { $service }.
playlist_unsave_title = Retirer de votre bibliothèque ?
playlist_unsave_body = « { $name } » quitte votre bibliothèque { $service }. La playlist reste sur { $service }.
source_anon_playlists = Connectez-vous à YouTube Music pour voir vos playlists.
source_anon_favorites = Connectez-vous à YouTube Music pour voir vos titres aimés.
source_anon_discover = Connectez-vous à YouTube Music pour parcourir Découvrir.
artist_none_selected = Aucun artiste sélectionné

# Metadata Viewer / Editor
view_metadata = Voir les métadonnées
edit_metadata = Modifier les métadonnées
edit = Modifier
track_number = Piste n°
disc_number = Disque n°
disc_heading = Disque { $number }
duration = Durée
sample_rate = Fréquence d'échantillonnage
bitrate = Débit
bitrate_kbps = { $kbps } kbps
bit_depth_bits = { $bits }-bit
sample_rate_khz = { $khz } kHz
duration_hours_minutes = { $hours } hr { $minutes } min
duration_minutes = { $minutes } min
bit_depth = Bit depth
musicbrainz_release = Album MusicBrainz
musicbrainz_recording = Enregistrement MusicBrainz
musicbrainz_track = Piste MusicBrainz
path = Chemin
add_photo = Ajouter une photo
change_photo = Changer la photo
remove_photo = Supprimer la photo
metadata_edit_warning = Les champs vides suppriment l'étiquette. Écrit directement dans le fichier — aucune annulation possible.

sort_by = Trier par
sort_then = puis
sort_none = Aucun tri
sort_add_criterion = Ajouter un critère
sort_remove = Enlever
sort_ascending = Croissant
sort_descending = Décroissant
sort_field_title = Titre
sort_field_artist = Artiste
sort_field_year = Année
sort_field_genre = Genre
sort_field_album = Album
sort_field_duration = Durée
sort_field_date_added = Date d'ajout
sort_field_last_played = Dernière écoute
sort_field_name = Nom
sort_field_tracks = Pistes
sort_field_albums = Albums
view_grid = Vue grille
view_list = Vue liste
spotify_soloist_key = Spotify Soloist API key
spotify_soloist_help = Optional. Enter a personal key and Kopuz will download Soloist from Spotify if needed. Leave blank to use a running Soloist instance or the browser. https://developer.spotify.com/dashboard/soloist
spotify_library_step = 1. Connect your library
spotify_player_step = 2. Set up playback
spotify_player = Spotify player
spotify_player_auto = Automatic (prefer Soloist)
spotify_browser_only = Browser only
spotify_pairing_title = Waiting for Spotify pairing
spotify_pairing = Open Spotify on the same network and choose Kopuz from the device list. Your track will start automatically.
spotify_connect_device = Appareil de lecture Spotify
spotify_connect_device_other = Autre appareil
spotify_connect_device_this = Cette application
external_play_on = Lire sur
external_this_app = kopuz (cette application)
prefer_active_device = Playback device
prefer_active_device_help = When another device is already playing, take it over instead of starting playback here.
settings_managed_notice = Certains réglages proviennent d'un fichier de réglages que l'application ne peut pas modifier (en lecture seule ou géré par Nix/hjem) et ne peuvent pas être changés ici.
setting_managed_by_system = Géré par la configuration système
settings_dropin_notice = Certains réglages sont définis par des fichiers complémentaires et ne peuvent pas être modifiés ici.
settings_env_notice = Certains réglages sont définis par des variables d'environnement KOPUZ_CONFIG_* et ne peuvent pas être modifiés ici.
setting_locked_by_file = Défini par { $path }
setting_locked_by_dropin = Défini par le fichier complémentaire { $path }
setting_locked_by_env = Défini par { $var }

settings_interface = Interface
interface_general = General
interface_motion = Motion
interface_motion_description = How much the interface animates.
interface_motion_full = Full
interface_motion_reduced = Reduced
interface_motion_off = Off
interface_accent = Accent from artwork
interface_accent_description = Tint the player with colour taken from the current cover.
interface_accent_on = Everywhere
interface_accent_sheet = Now playing only
interface_accent_off = Off
interface_scale = Interface size
interface_scale_description = Scales text and controls across the whole app.

choose = Choose
daemon_unreachable = Can't reach the kopuz daemon
download_offline = Télécharger hors ligne
go_to_album = Aller à l'album
go_to_artist = Aller à l'artiste
new_playlist_name = New playlist name
playlist_name_required = Playlist name is required
remove_download = Supprimer le téléchargement
settings_connectivity = Connectivity
settings_customization = Appearance
settings_general = General
settings_library = Library
settings_metadata = Metadata
settings_offline = Offline Downloads
settings_player = Player
settings_tools = Tools
share = Share
share_copied = Copied link
share_no_page = Couldn't find a page for this track
share_no_album_page = Couldn't find a page for this album
link_unknown = Impossible d'ouvrir ce lien
explicit = Explicite

first_run_title = Welcome to Kopuz
first_run_subtitle = Point Kopuz at your music and it takes care of the rest.
first_run_step_source = Source
first_run_step_connect = Connect
first_run_step_scan = Scan
first_run_server = Media server
first_run_server_detail = Jellyfin, Subsonic, Navidrome or Nextcloud
first_run_streaming = Streaming service
first_run_streaming_detail = YouTube Music, SoundCloud, Apple Music or Spotify
first_run_scan = Scan my library
first_run_server_title = Choose a media server
first_run_server_hint = Pick a service and Kopuz will ask for what it needs.
first_run_streaming_title = Choose a streaming service
first_run_streaming_hint = Signing in opens your browser; Kopuz never sees your password.
first_run_services_failed = Could not load services
first_run_no_services = No services available
first_run_sync_title = Building your library
first_run_sync_hint = This runs in the background. Tracks appear as they are found.
first_run_waiting_sign_in = Waiting for you to finish signing in…
first_run_progress = { $current } of { $total }
first_run_go_to_library = Go to library
first_run_back = Back
first_run_skip = Skip for now

play_pause = Play/Pause
next_track = Next Track
previous_track = Previous Track
seek_forward = Seek Forward
seek_backward = Seek Backward
volume_up = Volume Up
volume_down = Volume Down
toggle_mute = Mute
toggle_fullscreen = Fullscreen Player
command_palette = Command Palette
go_back = Retour
go_forward = Forward
keyboard_shortcuts = Keyboard Shortcuts

settings_search = Search settings
settings_unavailable = Settings aren't available
settings_unavailable_hint = Kopuz hasn't read the daemon's configuration yet.
setting_saved = Saved
secret_saved = saved ••••
waiting_for_browser = Waiting for your browser…
signed_in = Signed in
metadata_number_invalid = Enter a number, or leave it empty to clear the tag.
metadata_date_invalid = Utilisez AAAA, AAAA-MM ou AAAA-MM-JJ, ou laissez vide pour supprimer l'étiquette.
metadata_batch_keep = Leave unchanged
metadata_batch_partial = Saved { $saved } of { $total } tracks, then: { $error }
metadata_batch_count =
    { $count ->
        [one] Editing { $count } track
       *[other] Editing { $count } tracks
    }
interface_font_load_failed = Could not load the custom font. Check that the file is a readable OpenType or TrueType font.
interface_font = Interface font
interface_font_missing = { $font } is not installed here, so the theme's font is used.
interface_font_description = The font family to draw the interface with.
interface_font_placeholder = Theme default
theme_description = The colour palette the whole app is drawn with.
auto_check_updates_description = Look for a new Kopuz release on startup.
minimize_to_tray_description = Closing the window keeps Kopuz running in the tray.
back_behavior_description = What the back button does partway through a track.
cover_art_background_description = Use the current cover as the window background.
cover_art_background_off = Off
cover_art_background_cover = Cover
cover_art_background_blurred = Blurred
custom_background_description = An image to use instead of the cover art background.
custom_font_description = A font file to load and draw the interface with.
reduce_animations_description = Cut transitions and motion across the app.
show_source_toggle_description = Put the source switcher in the chrome.
show_row_images_description = Draw cover thumbnails in track and album lists.
download_quality_description = The bitrate downloads are saved at, where the source offers a choice.
prefer_local_lyrics_description = Use .lrc files and embedded lyrics only; never ask a lyrics service.
romanize_lyrics_description = Show a Latin reading under lyric lines in other scripts, such as Korean, Japanese kana, Chinese or Cyrillic.
prefer_word_synced_lyrics_description = Ask every lyrics provider for word-by-word timing, and check lyrics saved without it again. Uses more network requests.
lyrics_offset_description = Shift the lyrics against the audio, in milliseconds.
lyrics_offset_auto_description = Shift by the engine's measured output latency, currently { $latency } ms.
crossfade_description = Overlap the end of one track with the start of the next.
smart_crossfade = Fondu intelligent
smart_crossfade_description = Enchaîne les pistes d'un album sans fondu et commence le fondu là où la musique s'arrête plutôt qu'après son silence.
volume_scroll_step_description = How far one scroll over the volume control moves it.
channel_mode_description = Remap the output channels, for one speaker or a broken headphone.
device_change_behavior_description = What playback does when the audio output device changes.
sample_rate_mode_description = Rééchantillonner à la fréquence du système, suivre celle de chaque piste ou garder une fréquence fixe.
equalizer_description = A gain curve applied to everything that plays.
enable_tracing_description = Write a performance trace for diagnosing slowness.
language_auto = Langue du système

interface_nav = Navigation
interface_nav_position = Navigation bar
interface_nav_position_description = Where the destinations sit.
interface_nav_position_top = Across the top
interface_nav_position_left = Down the left
interface_nav_start = Opens on
interface_nav_start_description = The destination the app shows when it starts.
interface_panel = Playlists panel
interface_panel_shown = Show the panel
interface_panel_shown_description = A column of your playlists and folders, left of the content.
interface_panel_width = Panel width
interface_panel_width_description = How wide the panel opens; dragging its edge also sets this.
toggle_playlists_panel = Playlists panel

palette_placeholder = Search, or type > for commands
palette_mode_commands = Commands
palette_mode_artists = Artists
palette_mode_albums = Albums
palette_mode_playlists = Playlists
palette_current_track = Current track · { $title }
palette_recent_commands = Recent
palette_recent_searches = Recent searches
palette_commands = Commands
palette_navigate = Go to
palette_empty = Type to search, or > @ # : to narrow
palette_hint_move = Move
palette_hint_open = Open
palette_hint_actions = Actions
palette_hint_close = Close
interface_palette = Command palette
palette_history = Remember recent commands and searches
palette_history_description = An empty palette offers what was used last.
palette_recents = How many to remember
palette_recents_description = Beyond this, the oldest is forgotten.
palette_recents_count = { $count }
palette_current_track_first = Current track actions first
palette_current_track_first_description = While something is playing, its own verbs lead the list.

downloads = Downloads
notifications = Notifications
activity_idle = Nothing running
downloads_idle = No downloads yet
notifications_empty = No notifications yet
stop = Stop
stopping = Stopping…
starting = Starting…
clear = Clear
retry_failed = Retry failed
retry_now = Retry now
view = View
undo = Annuler
quit = Quit
menu_hide = Hide { $app }
menu_hide_others = Hide Others
menu_show_all = Show All
menu_services = Services
menu_quit = Quit { $app }
menu_window = Window
menu_zoom = Zoom
menu_toggle_full_screen = Toggle Full Screen
redo = Rétablir
cut = Cut
paste = Paste
scanning_library = Scanning library…
network_offline_banner = Pas de connexion internet — passage en mode hors ligne
network_online_banner = De nouveau en ligne — passage en mode serveur
keep_server_mode = Rester en mode serveur
tray_show_hide = Afficher / Masquer Kopuz
tray_quit = Quitter Kopuz
tray_unavailable_title = Icône de la zone de notification indisponible
tray_unavailable_message = Zone de notification indisponible : la bibliothèque appindicator est introuvable. Installez libayatana-appindicator (Debian/Ubuntu/Arch) ou libappindicator-gtk3 (Fedora). Fermer la fenêtre quittera l'application au lieu de la réduire dans la zone de notification.
reconnecting_attempt = Reconnecting… (attempt { $attempt })
downloads_summary = { $done } downloaded, { $failed } failed
job_scan = Library scan
job_library_sync = Library sync
job_favorites_sync = Favorites sync
job_playlist_sync = Playlist sync
job_download = Downloading tracks
job_url_download = URL download
job_audio_rip = Disc rip
job = Background job
job_finished = { $job } finished
job_failed = { $job } failed
job_scheduled = Scheduled
job_done = Finished
job_stopped = Stopped
removed_from_queue = Removed "{ $title }" from the queue
queue_replaced = File d'attente remplacée
unfavorited_count = Removed { $count } from Favorites
track_removed_from_playlist = Removed from the playlist
interface_notifications = Notifications
interface_notifications_errors = Error toasts
interface_notifications_errors_description = Errors interrupt with a toast. They always land in the notification centre.
interface_notifications_job_description = Toast when this finishes, or only list it in the notification centre.

now_playing = Now playing
pause = Pause
playing_from = Playing from
queue_history = History
queue_now = Now playing
queue_next_up = Next up
clear_upcoming = Clear what's next
cleared_upcoming = Cleared { $count } from the queue
shuffle_upcoming = Shuffle what's next
save_queue_as_playlist = Save queue as a playlist
related = Related
related_soon = Related tracks are not here yet
playback_extras = Playback
sleep_timer = Sleep timer
playback_speed = Playback speed
interface_player = Player bar
interface_player_cover = Cover size
interface_player_cover_description = How large the cover is drawn in the bar.
interface_player_cover_small = Small
interface_player_cover_medium = Medium
interface_player_cover_large = Large
interface_player_cover_extra_large = Extra large
interface_sheet_cover_description = How large the cover is drawn in the now-playing sheet.
interface_player_size = Player bar size
interface_player_shuffle = Show shuffle
interface_player_repeat = Show repeat
interface_player_volume = Show volume
interface_player_queue = Show the queue button
interface_player_lyrics = Show the lyrics button
interface_player_favorite = Show the favourite button
interface_player_quality = Show audio quality
interface_player_quality_description = The track's format, bit depth and sample rate beside it in the bar, and its full stats in Now Playing.
interface_player_mini_frameless = Hide the mini player's title bar
interface_player_mini_frameless_description = Drag the mini player by its top edge instead.
interface_player_mini_hides_main = Minimize Kopuz while the mini player is open
interface_player_mini_hides_main_description = The main window comes back when the mini player closes. On Wayland, click it in your taskbar to bring it back.
interface_sheet = Now playing
interface_sheet_tab = Opens on
interface_sheet_tab_description = The tab the now-playing sheet shows first.
interface_sheet_side = Panel side
interface_sheet_side_description = Which side of the sheet the queue and lyrics sit on.
interface_sheet_side_left = Left
interface_sheet_side_right = Right
interface_queue_style = Queue style
interface_queue_style_description = Sections folds away what has played and jumps back to the top on a new song. Classic is one list that keeps the playing song in view, like the old right bar.
interface_queue_style_sections = Sections
interface_queue_style_classic = Classic
interface_sheet_backdrop = Backdrop
interface_sheet_backdrop_description = What is behind the sheet.
interface_sheet_backdrop_artwork = The cover
interface_sheet_backdrop_palette = Colour from the cover
interface_sheet_backdrop_solid = Nothing

discover_search_hint = Search everything
discover_clear_search = Clear search
discover_results_for = Results for "{ $query }"
discover_no_results_hint = Try fewer words, or switch source and look again.
discover_show_less = Show less
discover_genre_count =
    { $count ->
        [one] { $count } genre
       *[other] { $count } genres
    }
discover_read_failed = Couldn't load your library: { $error }
palette_all_results = All results for "{ $query }" in Discover
palette_suggestions = Suggestions

library_count =
    { $count ->
        [one] { $count } item
       *[other] { $count } items
    }
library_filter_placeholder = Filter the library…
library_chip_downloaded = Downloaded
library_chip_years = Years
library_chip_folder = Folder
library_chip_any = Any
library_group_by = Group by
library_group_none = None
library_group_unknown = Unknown
library_columns = Columns
library_column_plays = Plays
library_column_format = Format
library_column_rating = Note
rate_stars =
    { $count ->
        [one] Noter { $count } étoile
       *[other] Noter { $count } étoiles
    }
clear_rating = Effacer la note
library_column_quality = Quality
library_density = Row height
library_density_description = How much room each row is given.
library_density_compact = Compact
library_density_comfortable = Comfortable
library_tile_size = Tile size
library_tile_size_description = How big the tiles in a grid are drawn.
library_tile_small = Small
library_tile_medium = Medium
library_tile_large = Large
library_default_view = Grids open as
library_default_view_description = Whether albums, artists and playlists start as tiles or as rows.
library_artist_tracks =
    { $count ->
        [one] { $count } track
       *[other] { $count } tracks
    }
library_selected = { $count } selected
library_whole_selection = Everything that matches
settings_read_failed = Could not load this section
library_read_failed = Could not read the library
library_no_matches = Nothing matches those filters
library_no_matches_detail = Take a chip off, or change what you typed.
library_empty_signed_out = Sign in to see this library
library_sign_in = Sign in
library_empty_no_folder = No music folder yet
library_empty_no_folder_detail = Point Kopuz at a folder and it will scan what is in it.
library_add_folder = Add a music folder
library_empty_not_synced = Nothing here yet
library_empty_not_synced_detail = Pull the library from the server to fill it.
interface_library = Library
playlist_empty = This playlist is empty
playlist_empty_detail = Add tracks to it from anywhere in the library.

home_continue = Continue
home_queue_left = { $count } left
recently_played = Recently played

shortcuts_playback = Playback
shortcuts_queue = Queue
shortcuts_app = App
shortcuts_editor_hint = Choose a shortcut to change it, then press the keys you want. Escape cancels.
shortcuts_recording = Press a key…
shortcuts_unbound = Not bound
shortcuts_conflict = { $key } is already { $command }.
theme_unsaved_title = Unsaved theme changes
theme_unsaved_body = Switching themes now throws away the colours you changed.
discard_changes = Discard

downloader_add_url = Add a URL…
downloader_url_title = Download from a URL
downloader_history = URL downloads

home_plays =
    { $count ->
        [one] { $count } play
       *[other] { $count } plays
    }

interface_ambient = Ambient light
interface_ambient_description = Let the current cover cast its colour across the window.
interface_ambient_glow = Glow
interface_ambient_off = Off
interface_ambient_full = Whole window

daemon_older = The background service is older than this app. Update it or restart it.
daemon_newer = Kopuz was updated while it was open. Restart it to finish updating.

sign_in_with_webview = Sign in within Kopuz
webview_sign_in_help = Sign-in opens inside Kopuz. Close the sign-in window to cancel.

settings_group_playback = Lecture
settings_group_services = Services
settings_group_theme = Thème
settings_group_background = Arrière-plan
settings_group_interface = Interface
settings_group_output = Sortie
settings_group_loudness = Volume
browse = Parcourir

clippsly_help = Create an App Password at clippsly.app, then sign in with your Clippsly username and that App Password. Storage limits are set by your Clippsly account.
cloud_storage_usage = Cloud storage: { $used } of { $total } used
upload_music = Upload music
uploading_music = Uploading { $name }…
music_uploaded =
    { $count ->
        [one] Uploaded { $count } file.
       *[other] Uploaded { $count } files.
    }
music_upload_too_large = Audio files must be no larger than 500 MiB.
upload_tags_hint = Title, artist, genre and cover come from each file's tags. A file can be up to 500 MiB.
upload_drop_hint = Drop audio files here
upload_choose_files = Choose files
upload_album_from_tags = From each file's tags
upload_album_new = New album…
upload_album_artist_hint = From the first file's tags
upload_album_too_large = An album can be no larger than 500 MiB in one upload.
upload_done = Uploaded
upload_start =
    { $count ->
        [one] Upload { $count } file
       *[other] Upload { $count } files
    }
cloud_storage_loading = Loading storage usage…

smb_url_placeholder = smb://nas/Music
smb_help = Connect to an SMB 2/3 share or subfolder, then sign in with your NAS account. Domain accounts can use DOMAIN\username. Files are read without mounting the share.
invalid_smb_url = Enter smb://host/share or smb://host/share/folder, without credentials in the URL.

browser_sessions_heading = Déjà connecté
browser_sessions_checking = Vérification de vos navigateurs…
browser_session_name = { $browser } · { $profile }
browser_session_use = Utiliser
browser_session_importing = Connexion…
browser_session_help = Kopuz copie la session du profil de navigateur choisi. Le navigateur peut rester ouvert.

playback_error_session_expired = Votre connexion à { $source } a expiré. Reconnectez-vous pour continuer la lecture.
playback_error_challenged = { $source } veut vérifier que vous n'êtes pas un robot. Patientez quelques minutes et réessayez.
playback_error_refused = { $source } a refusé de lire ce morceau. Votre connexion est correcte : le problème vient de { $source } et se résout généralement tout seul.
playback_error_unreachable = Impossible de joindre { $source }. Vérifiez votre connexion et réessayez.
playback_error_unavailable = { $source } ne peut pas lire ce morceau. Il a peut-être été supprimé, rendu privé ou bloqué dans votre région.
playback_sign_in_again = Se reconnecter
playback_try_again = Réessayer
playback_skip = Passer le morceau
playback_copy_details = Copier les détails
playback_details_copied = Détails copiés
source_signed_out = ● Déconnecté
source_not_responding = ● Ne répond pas
connection_test = Tester la connexion
connection_testing = Test en cours…
connection_test_failed = Impossible de lancer le test : { $error }
connection_copy_report = Copier le rapport
connection_report_copied = Rapport copié
connection_step_reach = Service joignable
connection_step_session = Connexion acceptée
connection_step_signed_in_playback = Lecture avec votre compte
connection_step_anonymous_playback = Lecture sans compte
connection_step_playback_token = Jeton de lecture
connection_step_passed = Réussi
connection_step_failed = Échec
connection_step_skipped = Ignoré

sync_interval = Sync and rescan every
sync_interval_never = Never
sync_interval_minutes = { $count } min
sync_interval_hours = { $count } h
sync_interval_days = { $count } d

error_setting_locked = A managed settings file pins this setting, so it cannot be changed here.
error_connect_not_offered = This integration does not connect that way.
error_api_key_missing = Set the API key and secret first.
error_sign_in_not_started = The service did not start the sign-in. Check the API key and your connection.
error_browser_not_opened = Could not open a browser for the sign-in.
error_sign_in_timed_out = The sign-in was not approved in time.
error_browser_profile_gone = That browser profile is no longer there.
error_browser_cookies_unreadable = Could not read the cookies of that browser profile.
error_browser_open = Close that browser, then try again. It keeps its cookies locked while it runs.
error_browser_profile_signed_out = That browser profile is not signed in to the service. Sign in there, or paste your token instead.
error_browser_profile_no_token = The service did not show a token for that profile. Paste it instead.
error_integration_unreachable = Could not reach the service. Check your connection.
error_credential_rejected = The service does not accept that token. Paste your token instead.
error_default_source_undeletable = The default folder source cannot be deleted.
error_empty_source_folder = A source folder cannot be empty.
error_code_invalid_input = Not accepted: { $detail }
error_code_not_found = That is no longer there.
error_code_conflict = Already in use or in progress: { $detail }
error_code_source_auth_expired = The source did not accept the sign-in. Sign in again in Settings.
error_code_source_unreachable = The source could not be reached. Check your connection.
error_code_unsupported = Not supported here: { $detail }
error_code_internal = Something went wrong: { $detail }
error_code_source_challenged = The source wants to check that you're not a bot. Wait a few minutes and try again.
error_code_source_refused = The source refused the request. This is on its side and usually clears up on its own.
error_code_item_unavailable = The source can't play this. It may have been removed, made private or blocked in your region.
copy_image = Copy image
save_image = Save image…
image_copied = Image copied
image_saved = Image saved
image_copy_failed = Couldn't copy the image: { $error }
image_save_failed = Couldn't save the image: { $error }
for_you = For you
service_summary_folders = Music files on this computer or a mounted drive
service_summary_jellyfin = Music from your own Jellyfin server
service_summary_subsonic = Navidrome, Airsonic or a Subsonic server of your own
service_summary_custom = Any other server with a Subsonic-compatible API, at the address you enter
service_summary_ytmusic = YouTube Music with a free or Premium account, or continue without signing in
service_summary_soundcloud = Tracks, playlists and likes from your SoundCloud account
service_summary_applemusic = Apple Music's catalog and your library; playback needs a subscription
service_summary_spotify = Your Spotify library with playback through Soloist on desktop or Spotify Connect
service_summary_nextcloud = Music files stored in your Nextcloud
service_summary_clippsly = Music you upload to your Clippsly cloud locker, streamed back from there
service_summary_smb = Music files on a network share (SMB), read without mounting it
onboarding_welcome_blurb = Kopuz plays the music on this computer, on your own server and on your streaming services, all from one place.
onboarding_desktop_library_note = If you use the Kopuz desktop app, your library is already here
onboarding_privacy_title = Privacy
onboarding_privacy_discord = Discord presence shows the song you're playing on your Discord profile.
onboarding_privacy_updates = Update checks ask GitHub for the newest Kopuz release when the app starts.
onboarding_privacy_watch_history = YouTube watch history adds the songs you play here to your YouTube history, which shapes its recommendations.
onboarding_fill_failed = The library could not be filled. You can sync again from Settings, Sources.
onboarding_ready_summary =
    { $tracks ->
        [one] { $tracks } track
       *[other] { $tracks } tracks
    }, { $albums ->
        [one] { $albums } album
       *[other] { $albums } albums
    }
onboarding_start_listening = Start listening
onboarding_run_again = Run setup again
onboarding_probe_found =
    { $count ->
        [one] Found { $count } track
       *[other] Found { $count } tracks
    }
onboarding_probe_empty = No music found in this folder
onboarding_probe_unreachable = Can't reach { $url }
onboarding_step = Step { $current } of { $total }
edit_url = Edit URL
continue = Continue
onboarding_group_local = On this computer
tips_title = A few things to know
tips_search = searches everything and runs commands
tips_now_playing = Click the cover in the player bar to open Now Playing
tips_source_switcher = Switch between your sources from the menu in the top bar
daemon_down_title = Kopuz needs its background service
daemon_not_answering = A Kopuz daemon is already running but not answering. Quit it, then retry.
retry = Retry
connectivity_check_urls = Connectivity checks
connectivity_check_urls_description = Addresses asked when a source stops answering, to tell a dropped connection from a server that is down. Leave empty to skip the check.
error_network_down = You're offline. Until the connection is back, only music on this computer or your local network can play.
offline_mode = Offline mode
offline_mode_on = Offline mode is on. Only downloads and cached songs play.
offline_mode_off = Offline mode is off.
offline_mark = Offline
cached_mark = Cached
offline_cache = Offline cache
offline_cache_enabled = Keep songs you play for offline listening
offline_cache_max_size = Maximum size
offline_cache_used = { $used } of { $max } used
offline_cache_clear = Clear cache
offline_cache_description = Songs you stream from across the internet are kept on this computer so they play without a connection, and the next song is fetched ahead. Once the cache is full, the songs played longest ago go first. Downloads are kept apart and never removed. Turning this off keeps what is cached.
back_online_switch_to = Back online, switch to { $source }?
onboarding_offline_cache = Keep songs you play for offline listening (up to { $size })
error_offline_mode = Offline mode is on, and this song has no downloaded or cached copy to play.
offline_mode_description = Only downloads and cached songs play, and nothing reaches the internet until you turn it off.
offline_mode_turn_off = Turn off offline mode
network_moved_offline = No internet connection. Moved to { $source }, which works without it.
back_online = Back online.
back_online_still_offline = Back online. Offline mode stays on until you turn it off.
source_needs_internet = Needs the internet
discover_your_mixes = Your mixes
discover_never_played = Never played
discover_forgotten_favorites = Forgotten favorites
plugins = Plugins
plugins_description = Plugins add sources to Kopuz. Official ones ship with it and update with it. Community ones come from the marketplace: they run sandboxed, reach only the hosts they list, and install or remove with one click.
plugins_installed = Installed
plugins_marketplace = Marketplace
plugins_marketplace_unreachable = The marketplace could not be reached: { $error }
plugins_marketplace_empty = The marketplace has no community plugins to offer yet.
plugin_official = Official
plugin_native = In Kopuz
plugin_community = Community
plugin_system = System
plugin_reads_folders = Reads the files in the folders you pick for its sources. Only install it if you trust it.
plugin_by = by { $author }
plugin_reaches = Reaches { $hosts }
plugin_update_reaches = The update also reaches { $hosts }
plugin_your_server = your server
plugin_install = Install
plugin_update = Update
plugin_remove = Remove
plugin_working = Working…
plugin_integration = Integration
plugin_integration_hint = Adds an integration rather than a source. Turn it on under Connectivity.
plugin_set_up = Set up
plugin_controls_playback = Can play, pause, skip and change what is queued. Only install it if you trust it.
plugin_reads_library = Can see your library, playlists and favorites. Only install it if you trust it.
plugin_reads_audio = Can read the audio of your tracks. Only install it if you trust it.
plugin_keeps_storage = Keeps data of its own. Only install it if you trust it.
plugin_tab_empty = Nothing here for this track
library_empty_offline = Nothing is available offline yet
library_empty_offline_detail = Download songs, or play them while online, to keep them for offline listening.

# Audio CDs
cd_rip_flac = Rip to FLAC
cd_rip_help = Save all tracks as lossless FLAC files. Playback stops while ripping. Existing files are kept. Requires ffmpeg.
cd_output_directory = Output folder (absolute path on the computer running Kopuz)
cd_rip_finished = Ripping finished. You can add the output folder to a local library.
cd_rip_cancelled = Ripping cancelled. Completed tracks have been kept.

removable_found = Removable media found
removable_listen_help = Switch to this disc and start listening? It stays available while inserted. Removing it returns you to your previous source with playback stopped.
removable_later = Not now
removable_listen = Listen
removable_temporary = Temporary — until ejected
discord_presence_upload_cover = Upload covers Discord can't reach
discord_presence_upload_cover_help = Quand MusicBrainz et iTunes ne trouvent pas la pochette d'un titre, sa propre image (intégrée au fichier local, enregistrée à côté, ou venant de votre propre serveur ou partage réseau) est réduite et envoyée pour une journée sur un hébergeur d'images temporaire afin que Discord puisse l'afficher. L'image quitte votre ordinateur.
discord_presence_listen_button = Show a "Listen on Kopuz" button
discord_presence_listen_button_help = For songs from a source anyone can play, such as YouTube Music, your Discord card gets a button that starts the song where you are in it, followed by what you have queued. Friends without Kopuz land on its download page.
listen_link_playing = Playing the shared song
listen_link_invalid = That Kopuz link is broken or from a newer version
listen_link_no_source = That link plays from a source you haven't added
listen_link_failed = Couldn't play the shared song
import_playlist = Import M3U playlist
playlist_imported = Imported { $matched } songs.
playlist_imported_partly = Imported { $matched } songs. { $missing } are not in your library.
listen_address = Serve the API on a TCP address
listen_address_description = An <ip>:<port> where kopuzctl and other clients can reach Kopuz without the local socket. Anyone who can reach it can control playback, so keep it on 127.0.0.1 unless you trust your network. Takes effect after a restart.
output_device = Output device
output_device_description = Where Kopuz plays. A device picked here stays put when the system default changes.
output_device_missing = { $device } (not connected)
output_device_system_default = System default
output_route_playing_on = Playing on { $device }
output_route_sound_settings = AirPlay and Sound Settings
output_target_lost = The speaker stopped responding, so playback moved back to this computer.
output_target_lost_paused = The speaker stopped responding. Playback moved back to this computer and is paused.
output_target_lost_stopped = The speaker stopped responding and playback stopped.
output_target_refused = The speaker didn't accept the audio, so playback stayed where it was.
exclusive_output = Mode exclusif
exclusive_output_description = Lit directement sur l'appareil choisi, à la fréquence propre à chaque piste et sans mixage du système. Rien d'autre ne peut y jouer pendant ce temps. Sous Linux avec PipeWire, libérez d'abord la carte avec pw-reserve.
pin_to_sidebar = Épingler dans la barre latérale
unpin_from_sidebar = Retirer de la barre latérale
pinned = Épinglés
pinned_playlist = Playlist
pinned_folder = Dossier
interface_lyrics_size = Taille des paroles
interface_lyrics_size_description = La taille des paroles dans le lecteur.
sleep_timer_off = Désactivé
sleep_timer_minutes = { $count } minutes
sleep_timer_end_of_track = Fin du titre
sleep_timer_left = Arrêt dans { $minutes } min
export_m3u = Exporter en M3U
playlist_exported = { $count } titres enregistrés dans le fichier.
interface_notifications_track = Lecture en cours
interface_notifications_track_description = Indique quel titre commence quand la piste change.
interface_notifications_track_in_app = Dans l'app
interface_notifications_track_desktop = Notification du bureau
player_on_other_display = Lecteur sur l'autre écran
import_playlist_link = Importer un lien de playlist Spotify
listening_day = 24 heures
listening_week = 7 jours
listening_month = 30 jours
listening_year = Année
listening_all_time = Depuis toujours
listening_minutes = { $count } min
listening_hours = { $hours } heures
listening_top_artists = Artistes les plus écoutés
listening_top_albums = Albums les plus écoutés
interface_panel_show_pins = Afficher les éléments épinglés
interface_panel_show_playlists = Afficher les playlists
interface_panel_playlist_covers = Afficher les pochettes des playlists
interface_panel_no_pins = Rien d'épinglé. Faites un clic droit sur un album, un artiste ou une playlist et choisissez Épingler dans la barre latérale.
interface_nav_controls_up_top = Commandes en haut
interface_nav_controls_up_top_description = Placer précédent, suivant, recherche et les boutons d'état dans une fine barre en haut, et garder la barre latérale pour les lieux.
toggle_sidebar = Afficher ou masquer la barre latérale
listening_nothing_yet = Rien d'écouté sur cette période. Les écoutes sont comptées à partir de cette version.
duplicate = Dupliquer
export = Exporter
import = Importer
theme_exported = Thème enregistré dans un fichier.
theme_copy_of = Copie de { $name }
theme_import_failed = Impossible de lire ce thème : { $error }
interface_player_tray_lyrics = Paroles dans la zone de notification
interface_player_tray_lyrics_description = Afficher la ligne chantée comme titre et info-bulle de l'icône. Sur macOS, elle défile dans la barre des menus. Nécessite l'icône de notification.
interface_page_width = Largeur des pages
interface_page_width_description = Jusqu'où les pages s'élargissent dans une grande fenêtre avant de se centrer.
interface_page_width_standard = Standard
interface_page_width_wide = Large
interface_page_width_full = Pleine largeur
similar_artists = Artistes similaires
interface_similar_artists = Artistes similaires sur les pages d'artiste
interface_similar_artists_description = Demander à MusicBrainz et ListenBrainz ce que les auditeurs écoutent avec un artiste. Le nom de l'artiste leur est envoyé.
interface_panel_side = Côté
interface_panel_side_description = De quel côté de la page se trouve la colonne des playlists.
interface_queue_side = Côté de la colonne file et paroles
interface_queue_side_description = De quel côté de la page s'ouvre la colonne file d'attente et paroles.
artist_info_link = En savoir plus sur cet artiste
radio_from_server = Depuis votre serveur
radio_metadata_basis = AudioMuse ne connaît pas encore ces morceaux ; cette radio suit donc les tags et Last.fm.
mix_from_queue = Mix depuis la file d'attente
sonic_path_start = Démarrer le parcours sonore ici
sonic_path_end = Parcours sonore jusqu'ici
sonic_path_marked = Le parcours sonore commence ici. Choisissez « Parcours sonore jusqu'ici » sur un autre morceau.
integration_controls = Plugin controls
hub_account = Kopuz Account
hub_public_title = Central Kopuz server
hub_public_description = Sign in with email and password to sync favorites, play counts and app settings across your devices. Remote control is optional. The central server does not support Jam, music uploads or file sharing. Do not use it to share copyrighted material.
hub_public_key_missing = Create an encryption key on your first device. On your other devices, enter its recovery code to restore sources, themes, layout and Marketplace plugins. Sign in to music services separately.
hub_account_description = Sign in to sync your library, control playback across devices, and join Jam sessions.
hub_server_url = Hub server URL
hub_server_url_description = Use the default Kopuzer hub or point to your own self-hosted instance.
hub_sync_enabled = Sync library across devices
hub_remote_control_enabled = Allow remote control
hub_email = Email
hub_display_name = Display name
hub_sign_in = Sign in
hub_create_account = Create account
hub_sign_out = Sign out
hub_signing_in = Signing in…
hub_continue_with = Continue with { $provider }
hub_linked_accounts = Linked accounts
hub_linked_existing_account = Linked to your existing Kopuz account.
hub_devices = Devices
hub_this_device = This device
hub_revoke_device = Revoke
hub_passkeys = Passkeys
hub_no_passkeys = No passkeys registered
hub_no_devices = No devices registered
hub_switch_to_register = Need an account? Create one
hub_switch_to_login = Already have an account? Sign in

hub_jam = Jam
hub_jam_description = Listen together with friends in sync across different music sources.
hub_jam_start = Start Jam
hub_jam_join = Join Jam
jam_link_confirm = Un lien vous invite au Jam { $code }. Kopuz lira ce que ce Jam est en train de lire.
hub_jam_leave = Leave Jam
hub_jam_invite_code = Invite code or link
hub_jam_copy_invite = Copy invite link
hub_jam_invite_copied = Jam invite link copied
hub_jam_members = Listeners
hub_jam_queue = Jam queue
hub_jam_add_current = Add current track

hub_sync_now = Sync now
hub_sync_status_synced = Synced
hub_sync_status_syncing = Syncing...
hub_sync_status_pending = { $count } pending
hub_sync_status_off = Sync disabled

hub_key_title = Encryption key
hub_key_missing = Sync and remote control stay off on this device until it has your account's encryption key. Create one on your first device, or enter the recovery code from a device that has it.
hub_key_create = Create new key
hub_key_import = Use recovery code
hub_key_code_placeholder = Recovery code
hub_key_fingerprint = Key { $fingerprint }
hub_key_show = Show recovery code
hub_key_hide = Hide recovery code
hub_key_code_hint = Keep this code somewhere safe. Anyone with it can read your synced data, and the hub cannot recover it for you.
hub_key_copy = Copy
hub_key_copied = Recovery code copied
hub_key_needed = Needs encryption key

# Playlist & Sidebar commands
tracks_removed_from_playlist =
    { $count ->
        [one] { $count } titre retiré de la playlist
       *[other] { $count } titres retirés de la playlist
    }
playlist_track_move_up = Monter le titre dans la playlist
playlist_track_move_down = Descendre le titre dans la playlist
panel_move_up = Monter dans la barre latérale
panel_move_down = Descendre dans la barre latérale
panel_reset_order = Réinitialiser l'ordre de la barre latérale
panel_order_reset = Ordre de la barre latérale réinitialisé
switch_to_source = Passer à { $source }
delete_from_disk = Supprimer du disque
remove_from_library = Retirer de la bibliothèque
delete_tracks_disk_body =
    { $count ->
        [one] « { $name } » sera supprimé du disque. Cette action est irréversible.
       *[other] { $count } titres seront supprimés du disque. Cette action est irréversible.
    }
delete_tracks_library_body =
    { $count ->
        [one] « { $name } » sera retiré de votre bibliothèque.
       *[other] { $count } titres seront retirés de votre bibliothèque.
    }
album_delete_disk_body = « { $name } » et ses titres seront supprimés du disque. Cette action est irréversible.
album_delete_cache_body = « { $name } » sera retiré du cache.
playlist_delete_local_body = « { $name } » sera supprimée. Ses titres restent dans votre bibliothèque.
folder_delete_body = Le dossier « { $name } » sera supprimé. Les playlists qu'il contient sont conservées.
shortcuts_reassign = L'utiliser ici à la place

# Shared components
unmute = Réactiver le son
step_down = Diminuer
step_up = Augmenter
seek_position = Position de lecture
form_discard_title = Abandonner vos modifications ?
form_discard_body = Vos modifications non enregistrées seront perdues.
color_invalid = Saisissez une couleur au format #rrggbb.
remove_cover_body = L'image actuelle sera retirée.
radio_live = En direct
radio_connecting = Connexion…
radio_no_streams = Cette station n'a aucun flux
radio_pin = Ajouter à la sélection
radio_unpin = Retirer de la sélection
radio_more_streams = Afficher les { $count } flux
radio_fewer_streams = Afficher moins de flux
column_move_left = Déplacer { $column } vers la gauche
column_move_right = Déplacer { $column } vers la droite

# Pages: home, library, playlists, radio
reset_home_confirm = Remettre chaque section de l'accueil à sa place et réafficher celles qui sont masquées ?
hero_shorter = Rendre l'album en vedette plus court
hero_taller = Rendre l'album en vedette plus haut
for_you_failed = Impossible de charger votre mix
source_signed_out_discover = Connectez-vous à { $source } pour parcourir Découvrir.
server_playlist_detail = Playlist du serveur · { $detail }
cd_rip_hide = Masquer
cd_rip_runs_on = L'extraction se poursuit en arrière-plan.
playlist_tracks_unavailable = Ces titres ne sont pas encore dans votre bibliothèque
playlist_tracks_unavailable_detail = Ils apparaîtront une fois la bibliothèque synchronisée.
playlist_folder_empty = Ce dossier est vide
playlist_folder_empty_detail = Déplacez une playlist ici depuis son menu.
radio_no_stations = Aucune station disponible pour le moment
radio_showing_top = Top { $count }
radio_selected_hidden =
    { $count ->
        [one] { $count } station sélectionnée masquée par votre recherche
       *[other] { $count } stations sélectionnées masquées par votre recherche
    }

# Pages: settings, onboarding, lyrics, metadata
settings_locked_count =
    { $count ->
        [one] { $count } réglage est fixé hors de l'application et ne peut pas être modifié ici.
       *[other] { $count } réglages sont fixés hors de l'application et ne peuvent pas être modifiés ici.
    }
theme_delete_body = « { $name } » sera supprimé définitivement.
theme_delete_in_use_body = « { $name } » sera supprimé définitivement, et Kopuz revient au thème par défaut.
theme_name_required = Donnez un nom au thème avant de l'enregistrer.
theme_contrast_low = Le texte est difficile à lire sur ce fond (contraste { $ratio }:1, visez 4,5:1).
custom_font_overridden = Non utilisée : la police d'interface { $font } sous Interface la remplace.
reduce_animations_overrides_motion = Tant que cette option est activée, le réglage Mouvement sous Interface n'a aucun effet.
interface_motion_overridden = « Réduire les animations » est activé sous Apparence, donc le mouvement reste désactivé.
interface_font_overrides_file = Cette famille est utilisée à la place du fichier de police personnalisé choisi sous Apparence.
eq_applies_when_on = Activez l'égaliseur pour entendre ces modifications.
logs_open_failed = Impossible d'ouvrir le dossier des journaux : { $error }
logs_export_failed = Impossible d'exporter les journaux : { $error }
logs_exported = Journaux exportés.
plugin_remove_body = { $name } est retiré de Kopuz. Les sources et intégrations qu'il a ajoutées cessent de fonctionner.
source_delete_body = « { $name } » et sa connexion sont supprimés, et ses titres quittent votre bibliothèque.
folder_removed = { $folder } a été retiré de cette source.
radio_registry_removed = { $url } a été retiré.
radio_registry_enabled = { $url } est activé.
radio_registry_url = URL du registre
username_required = Saisissez votre nom d'utilisateur.
password_required = Saisissez votre mot de passe.
music_upload_read_failed = Impossible de lire ce fichier : { $error }
lyrics_load_failed = Impossible de charger les paroles
lyrics_idle = Les paroles s'affichent ici pendant la lecture d'un titre.
onboarding_connect_slow = Cela prend plus de temps que d'habitude. Vérifiez l'adresse ou réessayez.
onboarding_skip_hint = Vous pouvez relancer la configuration depuis Paramètres, Général.
onboarding_source_removed = { $name } a été retiré.
onboarding_ready_no_source = Vous pourrez ajouter de la musique à tout moment dans Paramètres, Bibliothèque.
onboarding_ready_title = Configuration terminée
palette_search_failed = Impossible de rechercher
downloads_status = Téléchargements : { $pending } en attente, { $failed } échoué(s)
metadata_batch_progress = Enregistrement de { $done } sur { $total }…
metadata_batch_saved =
    { $count ->
        [one] { $count } titre mis à jour.
       *[other] { $count } titres mis à jour.
    }
cover_read_failed = Impossible de lire cette image : { $error }
more_options = Plus d'options
folder_name_required = Le nom du dossier est requis
playlist_link_required = Collez un lien de playlist
prompt_answer_required = Saisissez une réponse
onboarding_connect_slow_no_address = Cela prend plus de temps que d'habitude. Réessayez dans un instant.
listening_show_stats = Afficher les statistiques d'écoute
listening_hide_stats = Masquer les statistiques d'écoute

marketplace = Boutique
marketplace_themes = Thèmes
marketplace_themes_description = Parcourez et installez des thèmes partagés par la communauté.
marketplace_themes_empty = Aucun thème communautaire pour le moment. Partagez le vôtre depuis Apparence dans les Paramètres.
marketplace_themes_unreachable = Impossible de joindre la boutique de thèmes : { $error }
marketplace_theme_apply = Appliquer
marketplace_theme_active = Actif
marketplace_theme_open_editor = Ouvrir l’éditeur de thèmes
theme_share_marketplace = Partager dans la boutique
theme_share_author = Auteur
theme_share_author_placeholder = Votre nom ou pseudo
theme_share_author_required = Indiquez un nom d’auteur avant de publier.
theme_share_description = Description
theme_share_description_placeholder = Courte description (facultatif)
theme_share_publish = Publier
theme_share_published = Thème publié dans la boutique.
theme_quick_start = Démarrage rapide
theme_from_preset = Partir d’un préréglage
theme_seed_color = Couleur de base
theme_generate = Générer
theme_from_image = Depuis une image
theme_from_cover = Depuis le titre en cours
theme_image_failed = Impossible d’extraire les couleurs de cette image.
theme_live_preview = Aperçu en direct
theme_reset = Réinitialiser
sign_out = Sign out
source_use = Use this source
system_language = System default
welcome_title = Welcome to Kopuz
source_state_auth_expired = Sign-in expired
source_state_offline = Unreachable
source_state_checking = Checking…
source_state_online = Online
change_cover = Change Cover
refresh_artist_image = Refresh Artist Image
refresh_discover = Refresh Discover
genres = Genres
folders = Folders
import_playlist_csv = Import CSV playlist
listening_top_tracks = Top tracks
jam_host = Host
jam_error = Jam isn't connected
jam_name = Session name
jam_seed_queue = Start from the current queue
jam_policy_shared_queue = Shared queue
jam_policy_everyone = Everyone controls
jam_policy_host_only = Host only
source_tools = Manage
source_validate = Check status
daemon_version = Daemon version
daemon_uptime = Running for
protocol_revision = Protocol revision
integration_disconnect = Disconnect
offline_quality_original = Original
rating = Rating
radio_registries = Radio Registries
radio_registry_found = Found { $count } stations.
nothing_playing = Nothing playing
theme = Theme
skip = Skip
ui_style_material = Material You
ui_style_material_description = Android’s shapes and motion with colors from your phone or album cover.
phone_colors = Couleurs du téléphone
album_colors = Couleurs de l’album
ui_style_kopuz = Kopuz
ui_style_kopuz_description = The desktop app's themes, with flatter corners and calmer motion.
theme_mode_system = Système

# Android playback and lyrics
share_card = Share lyric card
share_card_failed = Couldn’t share this lyric card.
lyric_translate = Translate lyrics
lyric_translation_download = Translate to { $language } on this device using Google ML Kit? This may download language packs over your current connection.
lyric_translation_failed = Couldn’t translate these lyrics. Check the language and your connection.
lyric_edit_hint = Saved only on this phone. Use plain text or start each line with [mm:ss.xxx]. Clear and save to use the original.
video_unavailable = Video unavailable. Audio playback can continue.
video_pip = Picture in picture
system_output = Android audio output
system_output_unavailable = Android couldn’t open the output picker.
identify_song = Identify a song
identify_install = Install Google song search or Shazam to identify music.
skip_sponsors = Skip sponsored segments
skip_sponsors_hint = Ask SponsorBlock for matching segments using part of a hash of the YouTube video ID. SponsorBlock can see your IP address.
hide_generated = Hide music labeled as AI-generated
hide_generated_hint = Filter Home and Search using labels like “AI cover” and “made with Suno”. Some matches may be incorrect.
motion_artwork = Album video loops
motion_artwork_hint = Choose a silent looping video for an album from the player menu. Other covers stay still.
canvas_add = Choose artwork video
canvas_remove = Remove artwork video
log_collection = Diagnostic log collection
log_collection_description = Optionally send scrubbed warning, error, and crash logs over HTTPS to help improve Kopuz. Credentials, emails, home-directory paths, and private LAN IPs are stripped before upload.
log_collection_url = Log collector endpoint
log_collection_url_description = HTTPS endpoint for diagnostic logs (defaults to https://logs.kopuz.moe; plain HTTP is allowed on localhost only).
log_collection_prompt_title = Help improve Kopuz with diagnostic logs?
log_collection_prompt_body = Kopuz can optionally send recent warning and error logs plus crash reports over HTTPS to help diagnose bugs. This is off by default, and credentials, tokens, emails, home-directory paths, and private LAN IPs are automatically redacted before anything leaves your device. You can change this anytime in Settings.
log_collection_enable = Enable log collection
log_collection_keep_disabled = Keep disabled

settings_scrobbling = Scrobbling
scrobble_threshold = Seuil de scrobble
scrobble_threshold_help = Pourcentage minimal d'une piste à écouter avant que les scrobblers externes ne l'envoient.
scrobble_four_minute_rule = Règle des 4 minutes
scrobble_four_minute_rule_help = Scrobbler les pistes de plus de 4 minutes après 4 minutes d'écoute, même si le seuil en pourcentage n'est pas atteint.
scrobble_skip_source = Ne pas scrobbler { $name } vers l'extérieur
scrobble_skip_source_help = Ne pas envoyer les écoutes de cette source aux scrobblers externes (utile quand le serveur scrobble lui-même).
interface_panel_lyrics_size = Taille des paroles dans le panneau latéral
interface_panel_lyrics_size_description = Régler la taille des paroles du panneau latéral indépendamment du plein écran.
romanize_script_japanese = Japonais (kana et kanji)
romanize_script_chinese = Chinois (hanzi)
romanize_script_korean = Coréen (hangul)
romanize_script_cyrillic = Cyrillique
romanize_script_greek = Grec
romanize_script_arabic = Arabe
romanize_script_other = Autres écritures
lyrics_providers_heading = Priorité des sources de paroles
lyrics_provider_paxsenix = Apple Music (Paxsenix)
lyrics_provider_unison = Unison (synchronisé mot à mot)
lyrics_provider_netease = NetEase Cloud Music
lyrics_provider_kugou = Kugou Music
lyrics_provider_lrclib = LRCLIB
lyrics_provider_genius = Genius (texte simple)
discord_presence_name_template = Modèle du nom d'activité
discord_name_kopuz = Kopuz
discord_name_provider = Nom du service
discord_name_artist_title = Artiste - Titre
discord_presence_small_badge = Petite icône de badge
discord_badge_artist = Photo de l'artiste
discord_badge_kopuz = Icône de Kopuz
discord_presence_show_album = Afficher la ligne de l'album
discord_presence_hide_details = Masquer les détails du titre
discord_presence_hide_remote = Masquer pendant le contrôle d'un autre appareil
discord_presence_provider_links = Afficher un lien cliquable vers le service
discord_presence_own_cover_only = Utiliser uniquement la pochette du titre
discord_presence_own_cover_only_help = Ne pas interroger MusicBrainz ni iTunes, et utiliser la pochette propre au titre.
discord_presence_cover_server = Sites d'envoi de pochettes personnalisés
discord_presence_cover_server_placeholder = https://host1.example/upload, https://host2.example/upload
discord_presence_cover_server_help = Adresses d'envoi facultatives, séparées par des virgules ou des espaces, essayées dans l'ordre avant les hébergeurs intégrés. Préférez un hébergeur temporaire, car toute personne ayant le lien peut voir la pochette.
stay_awake = Rester éveillé pendant la lecture
stay_awake_description = Empêche l'ordinateur de se mettre en veille pendant la lecture et garde l'écran allumé quand le plein écran est au premier plan.
launch_at_login = Lancer à l'ouverture de session
launch_at_login_description = Lancer Kopuz automatiquement à l'ouverture de votre session.
launch_at_login_failed = Impossible de modifier le lancement de Kopuz à l'ouverture de session
launch_at_login_foreign = Il existe déjà une entrée de démarrage pour Kopuz que Kopuz n'a pas créée ; elle n'a pas été modifiée
sample_rate_mode_fixed = Fréquence d'échantillonnage fixe
fixed_sample_rate = Fréquence de sortie fixe
fixed_sample_rate_description = La fréquence d'échantillonnage à laquelle tout est lu.
audio_buffer_frames = Taille du tampon audio
audio_buffer_frames_description = Taille du tampon de sortie en trames. Une petite valeur réduit la latence, une grande évite les coupures sur un système chargé.
audio_buffer_frames_count = { $count } trames
signal_path = Chemin du signal
signal_path_bit_perfect = Bit-perfect
signal_path_lossless = Sans perte
signal_path_processed = Traité
signal_path_source = Source
signal_path_resampler = Rééchantillonneur
signal_path_dsp = DSP et volume
signal_path_output = Sortie matérielle
signal_path_bypassed = Contourné
output_mode_shared = Mixeur partagé
output_mode_wasapi_exclusive = WASAPI exclusif
output_mode_coreaudio_hog = CoreAudio en mode Hog
output_mode_alsa_hardware = ALSA, accès direct au matériel
eq_mode_graphic = Graphique (10 bandes)
eq_mode_parametric = Paramétrique (20 bandes)
eq_import_apo = Importer un fichier APO
eq_export_apo = Exporter en APO
eq_apo_imported = Profil Equalizer APO importé : { $name }
eq_apo_imported_partly = Profil Equalizer APO importé : { $name }. Lignes non prises en charge ignorées : { $count }
eq_apo_exported = Profil Equalizer APO exporté
eq_apo_read_failed = Impossible de lire le fichier APO : { $error }
eq_apo_write_failed = Impossible d'écrire le fichier APO : { $error }
eq_apo_no_filters = Ce fichier ne contient aucune ligne de préampli ou de filtre Equalizer APO.
eq_auto_preamp = Préampli automatique
eq_limiter = Limiteur de sortie
eq_bass = Graves
eq_treble = Aigus
eq_response_graph = Réponse en fréquence
eq_clip_warning = Risque de saturation ({ $db } dB)
eq_peak_level = Crête { $db } dB
eq_parametric_bands = Bandes paramétriques
eq_add_band = Ajouter une bande
eq_filter_peak = Cloche
eq_filter_low_shelf = Plateau bas
eq_filter_high_shelf = Plateau haut
eq_filter_low_pass = Passe-bas
eq_filter_high_pass = Passe-haut
eq_filter_notch = Coupe-bande
eq_filter_band_pass = Passe-bande
eq_filter_all_pass = Passe-tout
eq_profiles = Profils
eq_profile_none = Aucun
eq_save_profile = Enregistrer le profil
eq_profile_numbered = Profil { $number }
eq_rename_profile = Renommer le profil
eq_profile_name_required = Le nom du profil est requis
eq_profile_name_taken = Il existe déjà un profil nommé { $name }.
eq_delete_profile = Supprimer le profil
eq_current_device = Sortie actuelle
eq_device_rule_for = Profil automatique pour { $device }
eq_device_rule_fallback = Profil de secours pour les autres appareils
eq_device_rule_plays = Cette sortie utilise le profil { $name }. Les modifications de la courbe y sont enregistrées.

spatialize_stereo = Spatialiser la stéréo (macOS)
spatialize_stereo_description = Permet au centre de contrôle d'activer « Spatialiser la stéréo » pour les AirPods et les casques compatibles. Indisponible en mode exclusif ou quand un appareil de sortie précis est choisi.

show_file_in_folder = Afficher le fichier dans son dossier
appears_on = Apparaît sur
album_artist = Artiste de l'album
track_total = Nombre de pistes
disc_total = Nombre de disques
release_date = Date de sortie
composer = Compositeur
publisher = Éditeur
isrc = ISRC
comment = Commentaire
keep_file_dates = Conserver la date de modification du fichier
keep_file_dates_description = Garder la date de modification d'origine du fichier audio lors de l'enregistrement des tags.

random_order = Ordre aléatoire
reshuffle = Mélanger à nouveau
dropped_tracks_queued =
    { $count ->
        [one] { $count } titre ajouté à la file d’attente
       *[other] { $count } titres ajoutés à la file d’attente
    }
dropped_files_skipped = Ajout impossible : { $count }
dropped_nothing_found = Rien à lire dans ce qui a été déposé

artwork = Pochette
view_full_cover = Voir la pochette en taille réelle
theme_link_applied = Thème { $name } appliqué
interface_player_bar_style = Style de la barre du lecteur
interface_player_bar_style_description = Ancrer la barre du lecteur au bord de la fenêtre ou la laisser flotter.
interface_player_bar_style_docked = Ancrée
interface_player_bar_style_island = Flottante
interface_player_transparent_bar = Barre du lecteur transparente
interface_player_transparent_bar_description = Utiliser un fond plus clair et translucide pour que la pochette se voie à travers la barre du lecteur.
interface_sheet_controls_policy = Commandes en plein écran
interface_sheet_controls_policy_description = Choisir si les commandes de lecture du plein écran restent visibles, apparaissent au survol ou restent masquées.
interface_sheet_controls_always_shown = Toujours affichées
interface_sheet_controls_always_hidden = Toujours masquées

block_ai_music = Bloquer la musique générée par IA
block_ai_music_description = Ignorer automatiquement les pistes signalées comme générées par IA dans les files d'attente et les radios.
yes = Oui
automatic = Automatique
offline_availability = Disponibilité hors ligne
downloaded = Téléchargé
cached = En cache
song_credits = Artistes crédités
in_playlists = Dans les playlists
start_track_radio = Lancer la radio du titre
copy_kopuz_link = Copier le lien Kopuz

removed_from_queue_many = { $count } pistes retirées de la file d'attente
interface_window_backdrop = Fond de la fenêtre
interface_window_backdrop_description = À quel point la fenêtre est transparente, et si le bureau derrière elle est flouté.
window_backdrop_opaque = Opaque
window_backdrop_blurred = Flouté
window_backdrop_transparent = Transparent
interface_window_corners = Window corners
interface_window_corners_description = Corner rounding for client-decorated windows
window_corners_default = Default
window_corners_rounded = Rounded
window_corners_square = Square
interface_traffic_lights = Boutons de la fenêtre
interface_traffic_lights_description = Le style des boutons de fenêtre dessinés par Kopuz.
traffic_lights_macos = Style macOS
interface_frame_cap = Limite d'images par seconde
interface_frame_cap_description = Le nombre maximal d'images par seconde pour les animations et les fonds animés.
frame_cap_unlimited = Illimité
interface_battery_saver = Économie de batterie
interface_battery_saver_description = Moins d'animations quand Kopuz est en arrière-plan ou en pause.
interface_compact_folding = En-têtes réduits au défilement
interface_compact_folding_description = Réduire les en-têtes des albums, artistes et playlists pendant le défilement.
customize_panels = Personnaliser la barre du haut
customize_panels_description = Réorganiser la navigation, la recherche, les sources et les commandes dans la barre du haut.
panel_slot_navigation = Navigation
panel_slot_controls = Commandes

service_summary_plex = La musique de votre propre serveur Plex
plex_url_placeholder = http://192.168.1.10:32400
plex_paste_token = Coller plutôt un X-Plex-Token
plex_token_required = Saisissez votre X-Plex-Token, ou connectez-vous via le navigateur.
eq_device_rule_default = This rule covers every output the system default can switch to. For a rule of its own, pick the device under Output device.
listenbrainz_token_refused = ListenBrainz refused your token, so your listens are being kept here. Paste a new token in Settings.
file_dialog_failed = Couldn't open the file dialog: { $error }
add_source_sign_in_refused = The source did not accept that sign-in. Check it and try again.
opened_nothing_found = Nothing to play in what was opened
discord_presence_preview_public = The album line only shows with a cover Discord can reach, and the artist photo only when a public one is found.
metadata_batch_warning = Fields left empty keep their tags. Writes directly to the files. No undo.
