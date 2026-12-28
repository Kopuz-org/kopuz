language-name = français
is_rtl = false

settings = Paramètres
settings_layout = Navigation des paramètres
settings_layout_cd = CD
settings_layout_sidebar = Sidebar
settings_layout_topbar = Barre supérieure
theme_editor = Éditeur de thème
appearance = Apparence
language = Langue
library = Bibliothèque
playlists = Playlists
album = Album
release_single = Single
release_ep = EP
release_audiobook = Livre audio
artist = Artiste
home = Accueil
search = Rechercher
favorites = Favoris
radio = Radio
discover = Découvrir
logs = Logs
activity = Activité
general = General
folder_required = Choisissez au moins un dossier
service = Service: { $name }
connected = ● Connecté
disconnected = ● déconnecté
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
login_to_service = Se connecter à { $service }
username = Nom d'Utilisateur
password = Mot de Passe
sign_in_method = Comment se connecter
sign_in_with_browser = Se connecter avec un navigateur web
sign_in_anonymously = Continuer sans se connected
sign_in_browser = Navigateur
sign_in_browser_auto = Navigateur par défaut du système
yt_anonymous_help = Le mode anonyme navigue et joue la musique, mais n'a ni bibliothèque, ni chansons likées, ni Discover.
soundcloud_sign_in_help = Se connecter ouvre une fenêtre de navigateur; kopuz garde seulement la session qu'il produit.
player_settings = Paramètres du Lecteur
discord_presence = Discord Presence
connectivity = Connectivité
integration_connect = Se connecter à { $name }
integration_connected = { $name } connecté
integration_connecting = Connexion…
integration_browser_title = Utiliser un navigateur connecté
integration_browser_profile = { $name } ({ $browser })
integration_browser_none = Aucun profil de navigateur trouvé. Collez vote token de connexion au dessus à la place.
discord_presence_paused = Afficher le statut Discord en pause
discord_presence_source = Afficher la source multimédia dans le statut Discord
reduce_animations = Réduire Les Animation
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
show_source_toggle = Afficher la source
show_row_images = Afficher les images des lignes
show_quality_column = Afficher la qualité de l'audio
titlebar_mode = Barre de titre
titlebar_custom = Personnalisé (dessiné par l'app)
titlebar_system = Décorations système
titlebar_off = Sans barre de titre
volume = Volume
source = Source
sources = Sources
manage_sources = Gérer les sources
source_on_this_device = Sur cet appareil
server = Serveur
downloader = Téléchargements

# UI Actions & Buttons
add_to_favorites = Ajouter au Favoris
remove_from_favorites = Supprimer des Favoris
dont_recommend = Ne plus recommander
add_to_queue = Ajouter à la file d'attente
play_next = Lire ensuite
add_to_playlist = Ajouter à la playlist
remove_from_playlist = Supprimer de la Playlist
start_radio = Lancer la Radio
radio_starting = Lancement de la radio…
radio_empty = Aucun titre similaire trouvé
radio_failed = Impossible de lancer la radio
remove_from_queue = Retirer de la file d'attente
downloading = Téléchargement…
downloading_progress = Téléchargement de { $done } / { $total }
more_actions_for = Plus d'actions pour { $name }
share_musicbrainz = Partager (MusicBrainz)
share_link_copied = Lien MusicBrainz copié
delete = Supprimer
delete_from_device = Supprimer de l'appareil
delete_song = Supprimer le son
delete_album = Supprimer l'album
add_all_to_queue = Ajouter tout à la file d'attente
add_all_to_playlist = Ajouter à la playlist
select_all = Tout sélectionner
select_all_tracks = Sélectionner toutes les pistes
deselect_all_tracks = Désélectionner toutes les pistes
remove_from_cache = Supprimer du cache
create = Créer
save = Sauvegarder
enabled = Activé
disabled = Désactivé
play = Lire
shuffle = Aléatoire

# Navigation & Headers
tracks = Chansons
albums = Albums
artists = Artiste
your_library = Votre Librairie
listening_logs = Logs d'écoute
browse_genres = Parcourir les genres
top_artists = Top Artistes
new_releases = Nouvelle Sortie

# Navigation Buttons
up_next = À suivre
lyrics = Paroles
track_version = Version
track_version_song = Titre
track_version_video = Vidéo
music_video = Clip vidéo

# Player/Media
loading_lyrics = Chargement des Paroles...
lyrics_not_found = Paroles non trouvée
instrumental_break = Instrumental
no_previous_songs = Aucune musique précédente
playlist_tracks_added =
    { $count ->
        [one] Ajouté une chanson à { $playlist }
       *[other] Ajouté { $count } chansons à { $playlist }
    }
playlist_already_holds = { $playlist } a déjà ces chansons
playlist_track_count =
    { $count ->
        [one] { $count } chanson
       *[other] { $count } chansons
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
add_playlist = Ajouter une playlist
create_new_playlist = Créer une nouvelle Playlist
playlist_name_placeholder = Nom de la Playlist
playlist_name_input = Nom de la Playlist
browser_sign_in_needs_host = La connexion via le navigateur nécessite un accès à l'hôte. Exécutez la commande ci-dessous et redémarrez kopuz.
browser_playback_needs_host = La lecture s'exécute dans un navigateur sur l'hôte, auquel ce Flatpak n'a pas encore accès. Exécutez la commande ci-dessous et redémarrez kopuz.
experimental = expérimental
sponsored = sponsorisé
copy = Copier
media_server = Serveur multimédia
saved_servers = Serveurs enregistrés
switch_to_server = Changer
active_server = Actif
no_saved_servers = Aucun serveur enregistré
jellyfin = Jellyfin
subsonic = Subsonic
custom_manual = Personnalisé (API manuelle)
server_name_optional = Nom du serveur (optionnel)
server_url_placeholder = http://localhost:8096
subsonic_url_placeholder = http://localhost:4533
nextcloud_url_placeholder = https://cloud.example.com
nextcloud_help = Pointez ceci vers votre Nextcloud, puis connectez vous avez un mot de passe d'application. Vos dossiers de musique sont syncronisés après la connexion.
apple_music_storefront = Storefront
apple_music_language = Langue
apple_music_paste_token = Collez un media-user-token à la place
apple_music_token = Media user token
spotify_client_id = ID Client
spotify_client_id_help = Créez une application à developer.spotify.com, ajoutez http://127.0.0.1:8898/callback comme URI de redirection, et collez son ID Client ici. Playback nécessite un compte Premium. https://developer.spotify.com/dashboard
change = Changer
heart_track_to_add = Ajoutez ce morceau aux favoris pendant la lecture pour l’ajouter ici.
heart_track_to_add_server = Ajoutez ce morceau aux favoris pendant la lecture pour l’ajouter ici et le synchroniser au Serveur.

# Search & Placeholders
search_placeholder = Chercher Des Artistes, albums ou chansons..
quick_search_placeholder = Tapez pour rechercher, Tapez entrée pour lire…
no_results_found = Aucun résultat pour "{ $query }"
listenbrainz_token_placeholder = Entrez votre token ListenBrainz

# Empty States
album_not_found = Album non trouvé
artist_not_found = Artiste introuvable
artist_load_failed = Impossible de charger cet artiste : { $error }
playlist_not_found = Playlist non trouvée
no_playlists_found = Aucune playlist trouvée
playlist_folder_missing = Ce dossier n'existe plus.
no_playlists_yet = Aucune playlist pour l'instant ? Ajoutez en une avec des sons de votre librairie !
add_music_to_get_started = Ajoutez une musique pour commencer.

# Data Labels
title = Titre
time = Temps
genre = Genre
plays = écoutes
track_count =
    { $count ->
        [one] { $count } chanson
       *[other] { $count } chansons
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
invalid_server_url = URL Serveur invalide
server_name_required = Le nom du serveur est requis
username_and_password_required = Nom d'utilisateur Et mot de passe requis !
login_failed = Erreur de connexion: { $error }
apple_music_storefront_required = Saisissez un identifiant de boutique Apple Music.
apple_music_token_required = Saisissez votre media-user-token Apple Music, ou connectez-vous via le navigateur.
spotify_client_id_required = Saisissez le Client ID de votre application Spotify (à créer sur developer.spotify.com).
signin_failed = Échec de la connexion : { $error }
error_server_not_configured = Serveur non configuré ou credential manquant
error_fetch_songs = Échec de récupération des morceaux de l’album '{ $album_id }': { $error }
unsupported_provider = { $service } Est configuré, mais cette page n'est pas disponible pour le provider
unsupported_provider_desc = La navigation propre à { $service } sera bientôt ajoutée grâce à la nouvelle couche serveur.

# Additional Keys
no_genres_found = Aucun genre trouvé dans votre librairie
jump_back_in = Recommencer
by_artist = Par
by_artist_full = Par { $artist }
start_listening = Commencer a écouter
listen_now = En écoute
no_albums_found = Aucun album trouvés dans votre librairie.
no_favorites = Aucuns favoris pour l'instant.
no_tracks_found = Aucune chanson trouvée.
unknown_artist = Artiste Inconnu.
unknown_album = Album Inconnu.
unknown_title = Titre Inconnu.
unknown_genre = Genre Inconnu.
no_tracks_in_library = Aucune chanson trouvée dans votre librairie.
no_songs_here = Aucuns sons ici.
syncing_with_server = Synchronisation avec le serveur.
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
refreshing_everything = Rafraichissement de tout à nouveau
refresh = Actualiser
most_played_tracks = Vos chansons les plus écoutées.
no_more_songs = Plus aucune chanson dans la liste.
server_playlist = Playlist du Serveur
folder_playlists = Playlists de dossiers
shuffle_on = Aléatoire: Activée
shuffle_off = Aléatoire: Désactivé
repeat_off = Repeter: Désactivé
repeat_queue = Répeter: En attente
repeat_track = Répeter: Chanson
rescan_library = Rescanner la Librairie
refresh_music_library = Rafraichir la librairie musicale
listenbrainz = ListenBrainz
librefm = Libre.fm
enable_tracing = Activer le traçage des performances
tracing_warning = Ajoute une surcharge et agrandit le fichier de trace ; prend effet après un redémarrage.
export_logs = Exporter les logs
open_logs_folder = Ouvrir le dossier des logs
album_art_gradient = Dégradé de la pochette de l'album
default_theme = Défaut
gruvbox_material = Gruvbox Material
gruvbox_classic = Gruvbox Classique
gruvbox_dark_soft = Gruvbox Sombre Doux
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
default_light = Clair par défaut
amoled_black = AMOLED Noir
catppuccin_latte = Catppuccin Latte
rosepine_dawn = Rosé Pine Dawn
everforest_light = Everforest Light
ayu_light = Ayu Light
one_light = One Light
gruvbox_light_soft = Gruvbox Clair Doux
flexoki_light = Flexoki Clair

# Theme Editor
new_theme = Nouveau Thème
theme_name = Nom du thème
my_custom_theme = Mon thème personnalisé
theme_group_dynamic = Dynamique
theme_group_dark = Sombre
theme_group_light = Clair
theme_group_custom = Personnalisé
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
downloader_status_failed = Raté
downloader_status_waiting = En attente...

featured_album = Album en vedette
minimize = Réduire
restore_window = Restaurer la fenêtre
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
eq_preset_loudness = Volume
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
back_behavior_rewind = REVENIR AU DÉBUT → PRÉCÉDENT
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
autoplay = Lecture automatique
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
reset_section = Réinitialiser { $section }
reset_section_confirm = Mette chaque paramètre de { $section } à son défaut ?
reset_home = Réinitialiser
hide_section = Masquer
show_section = Afficher
move_up = Monter
move_down = Descendre
home_section_catalog = Recommandations
home_section_speed_dial = Accès rapide
speed_dial_random = Aléatoire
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

metadata_read_failed = Impossible de charger les metadonnées de la chanson
metadata = Métadonnées
auto_fetch_covers = Récupérer automatiquement les pochettes
prefer_local_lyrics = Préférer les paroles locales (.lrc / intégrées, sans fallback en ligne)
romanize_lyrics = Romaniser les paroles
prefer_word_synced_lyrics = Rechercher pour des paroles au mot-pour-mot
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
check_for_updates = Rechercher des mises à jour
update_up_to_date = Kopuz est à jour.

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
discover_more_failed = Impossible de charger plus de résultats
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
metadata_date_invalid = Utilisez AAAA, AAAA-MM ou AAAA-MM-JJ, ou laissez vide pour supprimer l'étiquette.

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
prefer_active_device = Appareil de sortie
prefer_active_device_help = Si un autre appareil joue déjà de la musique, commencer la lecture dessus au lieu de le faire ici.
settings_managed_notice = Certains réglages proviennent d'un fichier de réglages que l'application ne peut pas modifier (en lecture seule ou géré par Nix/hjem) et ne peuvent pas être changés ici.
setting_managed_by_system = Géré par la configuration système
settings_dropin_notice = Certains réglages sont définis par des fichiers complémentaires et ne peuvent pas être modifiés ici.
settings_env_notice = Certains réglages sont définis par des variables d'environnement KOPUZ_CONFIG_* et ne peuvent pas être modifiés ici.
setting_locked_by_file = Défini par { $path }
setting_locked_by_dropin = Défini par le fichier complémentaire { $path }
setting_locked_by_env = Défini par { $var }

settings_interface = Interface
interface_general = General
interface_motion = Taux d'animation
interface_motion_description = À quel taux l'interface s'anime.
interface_motion_full = Complet
interface_motion_reduced = Réduit
interface_motion_off = Off
interface_snow = Neige de Noël
interface_snow_description = Il neige un instant à l'ouverture de Kopuz le 24 décembre et le jour de Noël.
interface_snow = Neige de Noël
interface_snow_description = Il neige un instant à l'ouverture de Kopuz le 24 décembre et le jour de Noël.
interface_accent = Accent à partir de la pochette
interface_accent_description = Tinter le lecteur avec une couleur prise de la pochette actuelle.
interface_accent_on = Partout
interface_accent_sheet = Seulement sur l'écran de lecture en cours
interface_accent_off = Off
interface_scale = Taille de l'interface
interface_scale_description = Met le texte et les contrôles à l'échelle dans toute l'application.

choose = Choisir
daemon_unreachable = Impossible de trouver le daemon de kopuz
download_offline = Télécharger hors ligne
go_to_album = Aller à l'album
go_to_artist = Aller à l'artiste
new_playlist_name = Nom de la nouvelle playlist
playlist_name_required = Le nom de la playlist est nécessaire
remove_download = Supprimer le téléchargement
settings_connectivity = Connectivitée
settings_customization = Apparence
settings_general = Général
settings_library = Librairie
settings_metadata = Metadonnées
settings_offline = Téléchargements hors-ligne
settings_player = Lecteur
settings_tools = Outils
share = Partager
share_copied = Lien copié
share_no_page = Impossible de trouver une page pour ce morceau
share_no_album_page = Impossible de trouver une page pour cet album
link_unknown = Impossible d'ouvrir ce lien
explicit = Explicite

first_run_title = Bienvenue sur Kopuz
first_run_subtitle = Pointez Kopuz vers votre musique, il se chargera du reste.
first_run_step_source = Source
first_run_step_connect = Connecter
first_run_step_scan = Scanner
first_run_server = Serveur multimédia
first_run_server_detail = Jellyfin, Subsonic, Navidrome ou Nextcloud
first_run_streaming = Service de streaming
first_run_streaming_detail = YouTube Music, SoundCloud, Apple Music or Spotify
first_run_scan = Scanner ma librairie
first_run_server_title = Choisir un serveur multimédia
first_run_server_hint = Choisissez un service et Kopuz va demander ce qui lui faut.
first_run_streaming_title = Choisissez un service de streaming
first_run_streaming_hint = Se connecter utilise votre navigateur web; Kopuz ne voit pas votre mot de passe.
first_run_services_failed = Impossible de charger le service
first_run_no_services = Aucun service disponible
first_run_sync_title = Chargement de votre bibliothèque
first_run_sync_hint = La recherche tourne en arrière plan. Les chansons apparaissent à mesure qu'elles sont trouvées.
first_run_waiting_sign_in = En attente que vous finissiez la connexion…
first_run_progress = { $current } de { $total }
first_run_go_to_library = Aller vers la librairie
first_run_back = Retour
first_run_skip = PAsser pour le moment

play_pause = Play/Pause
next_track = Suivant
previous_track = Précédent
seek_forward = Aller vers l'avant
seek_backward = Aller vers l'arrière
volume_up = Augmenter le volume
volume_down = Diminuer le volume
toggle_mute = Rendre muet
toggle_fullscreen = Lecteur plein écran
command_palette = Palette de commandes
go_back = Retour
go_forward = Suivant
keyboard_shortcuts = Raccourcis clavier

settings_search = Paramètres de la recherche
settings_unavailable = Les paramètres ne sont pas disponibles
settings_unavailable_hint = Kopuz n'a pas encore lu la configuration du daemon.
setting_saved = Enregistré
secret_saved = enregistré ••••
waiting_for_browser = En attente de votre navigateur…
signed_in = Connecté
metadata_number_invalid = Entrez un nombre, ou laissez le vide pour supprimer le tag.
metadata_batch_keep = Garder sans changer
metadata_batch_partial = Enregistré { $saved } de { $total } chansons, mais: { $error }
metadata_batch_count =
    { $count ->
        [one] Édition de { $count } chanson
       *[other] Édition de { $count } chansons
    }
interface_font_load_failed = Impossible de charger la police personnalisée. Vérifiez que le fichier est une police OpenType ou une police TrueType lisible.
interface_font = Police de l'interface
interface_font_missing = { $font } n'est pas installée, donc la police de l'interface est utilisée.
interface_font_description = La famille de police utilisée pour l'interface.
interface_font_placeholder = Police par défaut du thème
theme_description = La palette de couleur utilisée par l'interface.
auto_check_updates_description = Rechercher une nouvelle mise à jour de Kopuz au démarrage.
minimize_to_tray_description = Fermer la fenêtre continue de faire tourner Kopuz dans la barre d'état.
back_behavior_description = Ce que le bouton précédent fait durant une chanson.
cover_art_background_description = Utiliser la pochette actuelle comme arrière plan de la fenêtre.
cover_art_background_off = Off
cover_art_background_cover = Pochette
cover_art_background_blurred = Flouté
custom_background_description = Une image a utiliser à la place de la pochette de l'album comme arrière plan.
custom_font_description = Un fichier de police pour l'interface.
reduce_animations_description = Enlève des transitions et mouvements dans l'application.
show_source_toggle_description = Placer le switcher de sources de l'interface.
show_row_images_description = Afficher les pochettes d'album dans les listes de musiques et d'albums.
download_quality_description = La bitrate utilisée pour les téléchargements, si la source laisse un choix.
prefer_local_lyrics_description = Utiliser seulement des fichiers .lrc files ou des paroles attachées, sans jamais en télécharger en ligne.
romanize_lyrics_description = Afficher une écriture Latine en dessous des paroles quand elles sont dans d'autres écritures, comme le Coréen, les kanas Japonais, le Chinois ou le Cyrillique.
prefer_word_synced_lyrics_description = Demander à chaque fournisseur de paroles pour des timings mot-pour-mot, et vérifier les paroles téléchargées sans. Utilise plus de requêtes externes.
lyrics_offset_description = Décalage entre les paroles et l'audio, en millisecondes.
lyrics_offset_auto_description = Décalage par la latence mesurée par le moteur, pour l'instant { $latency } ms.
crossfade_description = Faire un fondu entre la fin d'une musique et le début d'une autre.
smart_crossfade = Fondu intelligent
smart_crossfade_description = Enchaîne les pistes d'un album sans fondu et commence le fondu là où la musique s'arrête plutôt qu'après son silence.
volume_scroll_step_description = De combien le volume change lorse qu'on scrolle sur son contrôle.
channel_mode_description = Remappe les chaines de sortie, s'il n'y a qu'un seul haut-parleur ou un casque cassé.
device_change_behavior_description = Ce qu'il se passe si l'appareil de sortie change.
sample_rate_mode_description = Resample au taux du système, ou suit le taux de chaque musique.
equalizer_description = Une curve de gain appliquée à chaque musique jouée.
enable_tracing_description = Écrit une trace de performances pour diagnostiquer la lenteur.
language_auto = Langue du système

interface_nav = Navigation
interface_nav_position = Barre de navigation
interface_nav_position_description = Où se trouve la ddestination.
interface_nav_position_top = Au desus
interface_nav_position_left = À gauche
interface_nav_start = Ouvre sur
interface_nav_start_description = L'interface que l'application affiche au démarrage.
interface_panel = Panneau des playlists
interface_panel_shown = Afficher le panneau
interface_panel_shown_description = Une colonne avec vos playlists et dossiers, à gauche du contenu.
interface_panel_width = Largeur du panneau
interface_panel_width_description = La largeur que le panneau prend quand il est ouvert; le redimmensionner en bougeant son bord la change aussi.
toggle_playlists_panel = Panneau des playlists

palette_placeholder = Cherchez, ou écrivez > pour voir les commandes
palette_mode_commands = Commandes
palette_mode_artists = Artistes
palette_mode_albums = Albums
palette_mode_playlists = Playlists
palette_current_track = Morceau en cours · { $title }
palette_recent_commands = Récent
palette_recent_searches = Recherches récentes
palette_commands = Commandes
palette_navigate = Aller vers
palette_empty = Écrivez pour rechercher, ou > @ # : pour affiner la recherche
palette_hint_move = Bouger
palette_hint_open = Ouvrir
palette_hint_actions = Actions
palette_hint_close = Fermer
interface_palette = Palette de commandes
palette_history = Se souvenir des commandes et recherches récentes
palette_history_description = La palette vide offre les options dernièrement utilisées.
palette_recents = De combien se souvenir
palette_recents_description = Après ça, la plus vieille est oublié.
palette_recents_count = { $count }
palette_current_track_first = Les actions du morceau en cours en premier
palette_current_track_first_description = Quand quelque chose est en cours de lecture, ses propres commandes sont affichées en premier.

downloads = Téléchargements
notifications = Notifications
activity_idle = Rien en cours
downloads_idle = Pas encore de téléchargements
notifications_empty = Pas encore de notifications
stop = Stop
stopping = Arrêt…
starting = Démarrage…
clear = Vider
retry_failed = Réessayer les tentatives échouées
retry_now = Réessaie maintenant
view = Vue
undo = Annuler
quit = Quitter
menu_hide = Cacher { $app }
menu_hide_others = Cacher les autres
menu_show_all = Tout afficher
menu_services = Services
menu_quit = Quitter { $app }
menu_window = Fenêtre
menu_zoom = Zoom
menu_toggle_full_screen = Activer/Désactiver le plein écran
redo = Refaire
cut = Couper
paste = Coller
scanning_library = Scan de la librairie…
network_offline_banner = Pas de connexion internet — passage en mode hors ligne
network_online_banner = De nouveau en ligne — passage en mode serveur
keep_server_mode = Rester en mode serveur
tray_show_hide = Afficher / Masquer Kopuz
tray_quit = Quitter Kopuz
tray_unavailable_title = Icône de la zone de notification indisponible
tray_unavailable_message = Zone de notification indisponible : la bibliothèque appindicator est introuvable. Installez libayatana-appindicator (Debian/Ubuntu/Arch) ou libappindicator-gtk3 (Fedora). Fermer la fenêtre quittera l'application au lieu de la réduire dans la zone de notification.
reconnecting_attempt = Reconnexion… (attempt { $attempt })
downloads_summary = { $done } téléchargé, { $failed } raté
job_scan = Scan de librairie
job_library_sync = Synchronisation de libraire
job_favorites_sync = Synchronisation des favoris
job_playlist_sync = Synchronisation des playlists
job_download = Téléchargement des morceaux
job_url_download = Téléchargement d'URL
job_audio_rip = Ripper un disque
job = Travail en arrière-plan
job_finished = { $job } fini
job_failed = { $job } raté
job_scheduled = Prévu
job_done = Fini
job_stopped = Arrêté
removed_from_queue = Enlevé "{ $title }" de la file d'attente
queue_replaced = File d'attente remplacée
unfavorited_count = Enlevé { $count } des Favoris
track_removed_from_playlist = Enlevé de la playlist
interface_notifications = Notifications
interface_notifications_errors = Toasts d'erreur
interface_notifications_errors_description = Les erreurs affichent un toast. Elles vont aussi dans le centre de notification.
interface_notifications_job_description = Afficher un toast quand ça fini, ou seulement l'afficher dans le centre de notifications.

now_playing = Lecture en cours
pause = Pause
playing_from = Joue de
queue_history = Historique
queue_now = Lecture en cours
queue_next_up = Suivant
clear_upcoming = Enlever la file d'attente
cleared_upcoming = Enlevé { $count } de la file d'attente
shuffle_upcoming = Mettre la file d'attente en aléatoire
save_queue_as_playlist = Enregistrer la file d'attente comme playlist
related = Similaire
related_soon = Les morceaux similaires ne sont pas encore là
playback_extras = Playback
sleep_timer = Timer de sommeil
playback_speed = Vitesse de lecture
interface_player = Barre du lecteur
interface_player_cover = Taille de la pochette
interface_player_cover_description = La taille de la pochette dans la barre du lecteur.
interface_player_cover_small = Petit
interface_player_cover_medium = Moyen
interface_player_cover_large = Grand
interface_player_cover_extra_large = Super grand
interface_sheet_cover_description = La taille de la pochette de l'album dans l'indicateur de la lecture en cours.
interface_player_size = Taille de la barre de lecture
interface_player_shuffle = Afficher aléatoire
interface_player_repeat = Afficher répéter
interface_player_volume = Afficher le volume
interface_player_queue = Afficher le bouton de file d'attente
interface_player_lyrics = Afficher le bouton des paroles
interface_player_favorite = Afficher le bouton de favoris
interface_player_quality = Afficher la qualité audio
interface_player_quality_description = Le format de la musique, profondeur de bit et sample rate s'affiche en desous sur la barre du lecteur, et les stats complètes dans Now Playing.
interface_player_mini_frameless = Cacher la barre de titre du mini player
interface_player_mini_frameless_description = Bouger le mini player par son bord supérieur.
interface_player_mini_hides_main = Minimiser Kopuz pendant que le mini player est affiché
interface_player_mini_hides_main_description = La fenêtre principlae s'affiche à nouveau si vous fermez le mini player. Sur Wayland, clickez dessus dans votre taskbar pour la faire réapparaitre.
interface_sheet = Lecture en cours
interface_sheet_tab = Ouvre sur
interface_sheet_tab_description = La section que l'interface Now-Playing affiche en premier
interface_sheet_side = Coté du panneau
interface_sheet_side_description = Le coté où le panneau de la file d'attente et des paroles s'affiche.
interface_sheet_side_left = Gauche
interface_sheet_side_right = Droite
interface_queue_style = Style de la file d'attente
interface_queue_style_description = Sections replie ce qui a été joué et retourne en haut en cas de nouvelle chanson. Classique est une liste qui garde la musique actuelle dans la vue, comme l'ancienne barre de gauche.
interface_queue_style_sections = Sections
interface_queue_style_classic = Classique
interface_sheet_backdrop = Backdrop
interface_sheet_backdrop_description = Ce qui est derrière le panneau.
interface_sheet_backdrop_artwork = La pochette
interface_sheet_backdrop_palette = La couleur de la pochette
interface_sheet_backdrop_solid = Rien

discover_search_hint = Recherche n'importe quoi
discover_clear_search = Effacer la recherche
discover_results_for = Résultats pour "{ $query }"
discover_no_results_hint = Essayez moins de mots, ou changez de source et cherchez à nouveau.
discover_show_less = Afficher moins
discover_genre_count =
    { $count ->
        [one] { $count } genre
       *[other] { $count } genres
    }
discover_read_failed = Impossible de charger votre librairie: { $error }
palette_all_results = Tous les résultats pour "{ $query }" dans Discover
palette_suggestions = Suggestions

library_count =
    { $count ->
        [one] { $count } élément
       *[other] { $count } éléments
    }
library_filter_placeholder = Filtrer la librairie…
library_chip_downloaded = Téléchargé
library_chip_years = Années
library_chip_folder = Dossier
library_chip_any = N'importe
library_group_by = Grouper par
library_group_none = Aucun
library_group_unknown = Iconnu
library_columns = Colonnes
library_column_plays = Lectures
library_column_format = Format
library_column_rating = Note
rate_stars =
    { $count ->
        [one] Noter { $count } étoile
       *[other] Noter { $count } étoiles
    }
clear_rating = Effacer la note
library_column_quality = Qualitée
library_density = Hauteur d'une ligne
library_density_description = La place donnée à une ligne.
library_density_compact = Compact
library_density_comfortable = Comfortable
library_tile_size = Taille des tuiles
library_tile_size_description = La taille des tuiles dans une grille.
library_tile_small = Petit
library_tile_medium = Moyen
library_tile_large = Grand
library_default_view = La grille s'ouvre quand
library_default_view_description = Si les albums, artistes et playlists commencent comme tuiles ou comme colonnes.
library_artist_tracks =
    { $count ->
        [one] { $count } musique
       *[other] { $count } musiques
    }
library_selected =
    { $count ->
        [one] { $count } sélectioné
        *[other] { $count } sélectionés
    }
library_whole_selection = Tout ece qui corresponds
settings_read_failed = Impossible de charger cette sélection
library_read_failed = Impossible de lire la librairie
library_no_matches = Rien ne corresponds à ces filtres
library_no_matches_detail = Enlevez un filtre, ou changez ce que vous avez écrit.
library_empty_signed_out = Connectez-vous pour voir cette librairie
library_sign_in = Se connecter
library_empty_no_folder = Pas encore de dossiers de musique
library_empty_no_folder_detail = Pointez Kopuz vers un dossier et il va scanner ce qu'il y a dedans.
library_add_folder = Ajoutez un dossier de musique
library_empty_not_synced = Rien pour l'instant
library_empty_not_synced_detail = Téléchargez la librairie du serveur pour la remplit.
interface_library = Librairie
playlist_empty = Cette playlist est vide
playlist_empty_detail = Ajoutez des morceaux dedans depuis n'importer où dans votre librairie.

home_continue = Continuer
home_queue_left = { $count } restant
recently_played = Joué récemment

shortcuts_playback = Lecture
shortcuts_queue = File d'attente
shortcuts_app = App
shortcuts_editor_hint = Choissiez un raccourci à changer, puis appuyer sur les touches que vous souhaitez. Escape annule.
shortcuts_recording = Appuyez sur une touche…
shortcuts_unbound = Pas assigné
shortcuts_conflict = { $key } est déjà { $command }.
theme_unsaved_title = Changements du thème non-sauvegardés
theme_unsaved_body = Changer de thème maintenant va faire oublier les couleurs que vous avez séléctionné.
discard_changes = Abandonner les modifications

downloader_add_url = Ajouter une URL…
downloader_url_title = Télécharger d'une URL
downloader_history = Téléchargements d'URL

home_plays =
    { $count ->
        [one] { $count } lecture
       *[other] { $count } lectures
    }

interface_ambient = Lumière ambiente
interface_ambient_description = Faire que la pochette fasse passer ses couleurs sur toute la fenêtre.
interface_ambient_glow = GLow
interface_ambient_off = Off
interface_ambient_full = Fenêtre entière

daemon_older = Le service d'arrière plan est plus vieux que l'application. Updatez le ou remémarrez le.
daemon_newer = Kopuz a été mis à jour pendant son utilisation. Redémarrez le pour finir la mise à jour.

sign_in_with_webview = Se connecter dans Kopuz
webview_sign_in_help = La connexion s'ouvre dans Kopuz. Fermez la fenêtre de connexion pour annuler.

settings_group_playback = Lecture
settings_group_services = Services
settings_group_theme = Thème
settings_group_background = Arrière-plan
settings_group_interface = Interface
settings_group_output = Sortie
settings_group_loudness = Volume
browse = Parcourir

clippsly_help = Créez un mot de passe d'application à clippsly.app, puis connectez vous avec votre nom d'utilisateur Clippsly et ce mot de passe d'application. Les limites de stockage sont définies par votre compte Clippsly.
cloud_storage_usage = Stockage Cloud: { $used } de { $total } utilisé
upload_music = Upload la musique
uploading_music = Upload de { $name }…
music_uploaded =
    { $count ->
        [one] Uploadé { $count } fichier.
       *[other] Uploadé { $count } fichiers.
    }
music_upload_too_large = Les fichiers audio ne peuvent pas être plus large que 500 MiB.
upload_tags_hint = Le titre, l'aritste, le genre et la pochette vient de chaque tag des fichiers. Un fichier ne peut aller que jusqu'à 500 MiB.
upload_drop_hint = Déposez des fichiers audio ici
upload_choose_files = Choisir des fichiers
upload_album_from_tags = Des tags de chaque fichiers
upload_album_new = Nouvel album…
upload_album_artist_hint = Des tags du premier fichier
upload_album_too_large = Un album ne peut pas être plus gros que 500 MiB en un upload.
upload_done = Uploadé
upload_start =
    { $count ->
        [one] Upload de { $count } fichier
       *[other] Upload de { $count } fichiers
    }
cloud_storage_loading = Chargemet de l'usage du stockage…

smb_url_placeholder = smb://nas/Musique
smb_help = Connectez vous dans un share ou sous-dossier de serveur SMB 2/3, puis connectez vous avec le compte de votre NAS. Les comptes de domaine peuvent utiliser DOMAIN\username. Les fichiers sont lu sans monter le partage.
invalid_smb_url = Entrez smb://host/share ou smb://host/share/folder, sans mot de passe ni nom d'utilisateur dans URL.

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

sync_interval = Synchroniser et rescanner tous les
sync_interval_never = Jamais
sync_interval_minutes = { $count } min
sync_interval_hours = { $count } h
sync_interval_days = { $count } j

error_setting_locked = Un fichier de paramètres épingle ceci, donc ça ne peut pas être changé.
error_connect_not_offered = Cette intégration ne se connecte pas comme ceci.
error_api_key_missing = Entrez la clé API et le secret d'abord.
error_sign_in_not_started = Le service n'a pas commencé la connexion. Vérifiez la clée API et votre connexion.
error_browser_not_opened = Impossible d'ouvrir un navigateur pour la connexion.
error_sign_in_timed_out = La connexion n'a pas été approuvée depuis longtemps.
error_browser_profile_gone = Le profil de navigateur n'est plus là.
error_browser_cookies_unreadable = Impossible de lire les cookies de ce profil de navigateur.
error_browser_open = Fermez ce navigateur, puis essayez à nouveau. Il garde les cookies verouillés pendant qu'il tourne.
error_browser_profile_signed_out = Ce profil de navigateur n'est pas connecté au service. COnnectez vous là, ou collez votre token à la place.
error_browser_profile_no_token = Ce service n'a pas affiché de token pour ce profil. Collez le à la place.
error_integration_unreachable = Impossible de trouver le service. Vérifiez votre connexion.
error_credential_rejected = Ce service n'accepte pas ce token. Collez votre token à la place.
error_default_source_undeletable = Le dossier source défaut ne peut être supprimé.
error_empty_source_folder = Un dossier source ne peut être vide.
error_code_invalid_input = Pas accepté: { $detail }
error_code_not_found = Ce n'est plus là.
error_code_conflict = Déja en utilisation ou en cours: { $detail }
error_code_source_auth_expired = Cette source n'a pas acceptée la connexion. Connectez vous à nouveau dans les paramètres.
error_code_source_unreachable = La source ne pouvait être contactée. Vérifiez votre connexion.
error_code_unsupported = Pas supporté ici: { $detail }
error_code_internal = Quelque chose s'est mal passé: { $detail }
error_code_source_challenged = La source souhaite vérifier que vous n'êtes pas un robot. Attendez quelques minutes et essayez à nouveau.
error_code_source_refused = La source a refusée la requête. C'est de sa faute et se règle souvent tout seul.
error_code_item_unavailable = La source ne peut jouer ça. C'est peut être enlevé, fait privé ou bloqué dans votre région.
copy_image = Copier l'image
save_image = Sauvegarde l'image…
image_copied = Image copiée
image_saved = Image sauvegardée
image_copy_failed = Impossible de copier l'image: { $error }
image_save_failed = Impossible de sauvegarder l'image: { $error }
for_you = Pour vous
service_summary_folders = Fichiers de musique sur cette ordinateur ou un disque monté
service_summary_jellyfin = Musique de votre serveur Jellyfin
service_summary_subsonic = Votre serveur Navidrome, Airsonic ou Subsonic
service_summary_custom = N'importe quel autre serveur avec une API compatible Subsonic, a l'addresse que vous entrez
service_summary_ytmusic = La catalogue de Youtube Music, plus votre librairie et favoris quand vous vous connectez
service_summary_soundcloud = Morceaux, playlists et favoris de votre compte SoundCloud
service_summary_applemusic = le catalogue Apple Music et votre bibliothèque; la lecture necessite un abonnement
service_summary_spotify = Votre librairie Spotify, jouée avec Spotify via un navigateur; a besoin de Premium
service_summary_nextcloud = Fichiers musicaux stockés dans votre Nextcloud
service_summary_clippsly = Musique que vous uploadez dans votre casier cloud Clippsly, streamé de là-bas
service_summary_smb = FIchiers musiquaux sur un partage réseau (SMB), lus sans le monter
onboarding_welcome_blurb = Kopuz joue la musique sur cet ordinateur, votre serveur et vos services de streaming, depuis un seul endroit.
onboarding_desktop_library_note = Si vous utilisez déjà l'application Kopuz sur votre ordinateur, votre librairie est déjà là
onboarding_privacy_title = Confidentialitée
onboarding_privacy_discord = Discord presence affiche la musique que vous écoutez sur votre profil Discord.
onboarding_privacy_updates = La vérification d'updates demande à GitHub pour la dernière version de Kopuz quand l'application démarre.
onboarding_privacy_watch_history = L'historique de visionnage YouTube ajoute les musique jouées ici dans votre historique YouTube, pour influencer ses recommandations.
onboarding_fill_failed = La librairie n'a pas pu être remplie. Vous pouvez synchroniser à nouveau dans Paramètres -> Sources.
onboarding_ready_summary =
    { $tracks ->
        [one] { $tracks } musique
       *[other] { $tracks } musiques
    }, { $albums ->
        [one] { $albums } album
       *[other] { $albums } albums
    }
onboarding_start_listening = Commencer la lecture
onboarding_run_again = Relancer le setup
onboarding_probe_found =
    { $count ->
        [one] Trouvé { $count } musique
       *[other] Trouvé { $count } musiques
    }
onboarding_probe_empty = Aucunes musique trouvée dans ce dossier
onboarding_probe_unreachable = Impossible de communiquer avec { $url }
onboarding_step = Étape { $current } de { $total }
edit_url = Editer l'URL
continue = Continuer
onboarding_group_local = Sur cet ordinateur
tips_title = Quelques choses à savoir
tips_search = recherche tout et exécute des commandes
tips_now_playing = Appuyez sur la pochette dans la barre de lecture pour ouvrir Now Playing
tips_source_switcher = Changez entre vos sources dans le menu de la barre supérieure
daemon_down_title = Kopuz a besoin de son service d'arrière plan
daemon_not_answering = Un daemon Kopuz tourne déjà mais ne réponds pas. Quittez le, puis réessayez.
retry = Réessayer
connectivity_check_urls = Vérifications de connectivitée
connectivity_check_urls_description = Addresses appellées quand une source arrête de répondre, pour différencier une connexion coupée d'un serveur mort. Laissez vide pour passer la vérification.
error_network_down = Vous êtes hors ligne. En attendant que la connexion soit de retour, seule la musique sur cet ordinateur ou le réseau local peut être jouée.
offline_mode = Mode hors-ligne
offline_mode_on = Le mode hors-ligne est activé. Seul les chansons téléchargées ou cachées peuvent être jouées.
offline_mode_off = Le mode hors-ligne est désactivé.
offline_mark = Hors-ligne
cached_mark = Caché
offline_cache = Cache hors-ligne
offline_cache_enabled = Garde les chansons jouées pour l'écoute hors-ligne
offline_cache_max_size = Taille maximum
offline_cache_used = { $used } utilisé de { $max }
offline_cache_clear = Vider le cache
offline_cache_description = Les chansons jouées via internet sont gardées sur cet ordinateur pour être jouées hors-connexion, et la prochaine chanson est déja téléchargée. Quand le cache est plein, les plus vieilles chansons sont d'abord supprimées. Les téléchargements sont gardés et jamais supprimés. Désactiver ceci garde ce qui est caché.
back_online_switch_to = Retour en ligne, retourner sur { $source }?
onboarding_offline_cache = Garde les chansons que vous écoutez pour l'écoute hors-ligne (jusqu'à { $size })
error_offline_mode = Le mode hors-ligne est activé, et cette chanson n'est ni téléchargée, ni cachée.
offline_mode_description = Seulement les téléchargements et chansons cachées peuvent être jouées, et rien ne va sur internet tant que vous ne le désactiviez pas.
offline_mode_turn_off = Désactiver le mode hors-ligne
network_moved_offline = Pas de connexion internet. Changé à { $source }, qui fonctionne sans.
back_online = De retour en ligne.
back_online_still_offline = De retour en ligne. Le mode hors-ligne reste tant que vous ne le désactivez pas.
source_needs_internet = Nécessite internet
discover_your_mixes = Vos mixs
discover_never_played = Jamais joué
discover_forgotten_favorites = Favoris oubliés
plugins = Plugins
plugins_description = Les plugins ajoutent des sources à Kopuz. Les officiels sont intégrés et se mettent à jour avec. Ceux communautaires viennent du marketplace: ils tournent dans un bac à sable, ne peuvent qu'appeller les hôtes qu'ils définissent, et sont installables ou enlevables en un clic.
plugins_installed = Installé
plugins_marketplace = Marketplace
plugins_marketplace_unreachable = Le marketplace ne peut être trouvé: { $error }
plugins_marketplace_empty = Le marketplace n'a pas encore de plugins communautaire à offrir.
plugin_official = Officiel
plugin_native = Dans Kopuz
plugin_community = Communautée
plugin_system = Système
plugin_reads_folders = Lis les fichiers dans les dossiers que vous sélectionnez pour ses sources. N'installez que si vous y avez confiance.
plugin_by = par { $author }
plugin_reaches = Appelle { $hosts }
plugin_update_reaches = Les mises à jour appelles aussi { $hosts }
plugin_your_server = votre serveur
plugin_install = Installer
plugin_update = Mettre à jour
plugin_remove = Enlever
plugin_working = Chargement…
plugin_integration = Intégration
plugin_integration_hint = Ajoute une inégration au lieu d'une source. Activez-la dans Connectivity.
plugin_set_up = Configuration
plugin_controls_playback = Peut jouer, pauser, passer et changer la file d'attente. N'installez que si vous y avez confiance.
plugin_reads_library = Peut voir votre librairie, playlists et favoris. N'installez que si vous y avez confiance.
plugin_reads_audio = Peut lire l'audio de vos morceaux. N'installez que si vous y avez confiance.
plugin_keeps_storage = Garde ses données. N'installez que si vous y avez confiance.
plugin_tab_empty = Rien ici pour ce morceau
library_empty_offline = Rien n'est encore disponible hors-ligne
library_empty_offline_detail = Téléchargez des chansons, ou jouez les en-ligne, pour les garder pour l'écoute hors-ligne.

# Audio CDs
cd_rip_flac = Ripper en FLAC
cd_rip_help = Sauvegarde chaque morceau en fichier FLAC lossless. La lexture s'arrète pendant le rip. Les fichiers existants sont gardés. A besoin de ffmpeg.
cd_output_directory = Dossier de destination (chemin absolu sur l'ordinateur qui fait tourner Kopuz Kopuz)
cd_rip_finished = Ripping finished. Vous pouvez ajouter le dossier de destination a une librairie locale.
cd_rip_cancelled = Le rip a été annulé. Les mocrzaux déjà finis ont été gardés.
removable_found = Média détachable trouvé
removable_listen_help = Changer à ce disque et commencer à écouter? Il reste disponible tant qu'il est inséré. L'enlver vous fait retourner à votre source précédente en arrêtant la lecture.
removable_later = Pas maintenant
removable_listen = Écouter
removable_temporary = Temporaire — avant l'éjection
discord_presence_upload_cover = Upload les pochettes que Discord ne peut pas trouver
discord_presence_upload_cover_help = Quand une musique n'a pas de pochette que MusicBrainz ou iTunes peut trouver, sa propre pochette (d'un fichier local, ou d'un serveur Subsonic) est réduite et envoyée vers un hébergeur temporaire (Litterbox, pomf.lain.la ou tmpfiles.org) pour que Discord puisse l'afficher. L'image va donc quitter votre ordinateur.
discord_presence_listen_button = Affiche un bouton "Écoute sur Kopuz"
discord_presence_listen_button_help = Pour des sources que n'importe qui peut accéder, comme YouTube Music, votre carte Discord ajoute un bouton qui commence la musique à l'endroit où vous êtes, suivi par la file d'attente. Vos amis sans Kopuz arrivent sur sa page de téléchargement.
listen_link_playing = Lecture la chanson partagée
listen_link_invalid = Ce lien Kopuz est cassé ou d'une version plus récente
listen_link_no_source = Ce lien joué d'une source que vous n'avez pas ajouté
listen_link_failed = Impossible de jouer la chanson partagée
import_playlist = Importer une playlist M3U
playlist_imported = Importé { $matched } musiques.
playlist_imported_partly = Importé { $matched } musiques. { $missing } ne sont pas dans votre librairie.
listen_address = Sert l'API sur une addresse TCP
listen_address_description = Une <ip>:<port> où kopuzctl et d'autres clients peuvent trouver Kopuz sans le socket local. N'importe qui peut gérer la lecture, donc gardez le sur 127.0.0.1 sauf si vous avez confiance en votre réseau. Prends effet après un redémarrage.
output_device = Appareil de sortie
output_device_description = Où Kopuz joue. Un appareil mis ici reste même si le défaut du système change.
output_device_missing = { $device } (non connecté)
output_device_system_default = Défaut du système
output_route_playing_on = Lecture sur { $device }
output_airplay_picker_failed = Impossible d'ouvrir la liste des haut-parleurs AirPlay, donc la lecture est restée où elle était.
output_target_lost = Le haut-parleur a arrêté de répondre, donc la lecture est revenue à cet ordinateur.
output_target_lost_paused = Le haut-parleur a arrêté de répondre. La lecture est revenue à cet ordinateur et est mise en pause.
output_target_lost_stopped = Le haut-parleur a arrêté de répondre et la lecture est mise en pause.
output_target_refused = Le haut-parleur n'a pas accepcté l'audio, donc la lecture est restée où elle était.
exclusive_output = Mode exclusif
exclusive_output_description = Hold the chosen card's hardware device alone, with no mixing, at each track's own sample rate. Nothing else can play on it meanwhile; under PipeWire, release the card first with pw-reserve.
spatialize_stereo = Spatialiser la stéréo (macOS)
spatialize_stereo_description = Permet au centre de contrôle d'activer « Spatialiser la stéréo » pour les AirPods et les casques compatibles. Indisponible en mode exclusif ou quand un appareil de sortie précis est choisi.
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
integration_controls = Contrôle des plugins
hub_account = Compte Kopuz
hub_public_title = Serveur Kopuz central
hub_public_description = Connectez vous avez un email et un mot de passe pour synchroniser vos favoris, votre compte de lectures et les paramètres de l'application à travers vos appareils. Le contrôle à distance est optionnel. Le serveur central ne supporte pas Jam, l'upload de musiques ou le partage de fichiers. Ne l'utilisez pas pour partager du contenu copyrighté.
hub_public_key_missing = Créez une clé d'encryption sur un premier appareil. Sur vos autres appareils, entrez le code de récupération pour restaurer les sources, thèmes, layouts et plugins du Marketplace. Connectez vous aux servcies de musique séparrement.
hub_account_description = Connectez vous pour synchroniser votre librairie, contrôler la lecture entre les apprails, et joindre des sessions de Jam.
hub_server_url = URL du serveur hub
hub_server_url_description = Utilisez le hub Kopuzer par défaut ou pointez vers votre propre instance self-hostée.
hub_sync_enabled = Synchroniser la librairie entre les appareils
hub_remote_control_enabled = Autoriser le contrôle à distance
hub_email = Email
hub_display_name = Nom d'affichage
hub_sign_in = Se connecter
hub_create_account = Créer un compte
hub_sign_out = Se déconnecter
hub_signing_in = Connexion…
hub_devices = Appareils
hub_this_device = Cet appareil
hub_revoke_device = Revoquer
hub_passkeys = Passkeys
hub_no_passkeys = Pas de passkeys enregistrés
hub_no_devices = Pas d'appareils enregistrés
hub_switch_to_register = Besoin d'un compte? En créer un
hub_switch_to_login = Déjà un compte? Se connecter

hub_jam = Jam
hub_jam_description = Écoute avec des amis en synchronisation entre les différentes sources de musique.
hub_jam_start = Commencer une Jam
hub_jam_join = Joindre une Jam
hub_jam_leave = Quitter une Jam
hub_jam_invite_code = Code d'invitation ou lien
hub_jam_copy_invite = Copier le lien d'invitation
hub_jam_invite_copied = Lien d'invitation à la Jam copié
hub_jam_members = Écouteurs
hub_jam_queue = File d'attente de la Jam
hub_jam_add_current = Ajouter la chanson actuelle

hub_sync_now = Synchroniser maintenant
hub_sync_status_synced = Synchronisé
hub_sync_status_syncing = Synchronisation...
hub_sync_status_pending = { $count } en cours
hub_sync_status_off = Synchronisation désactivée

hub_key_title = Clé d'encryption
hub_key_missing = La synchronisation et le contrôle de lecture restent désactivés sur cet appareil tant qu'il n'a pas la clé d'encryption de votre compte. Créez en une sur votre premier appareil, ou entrez un code de récupération d'un appareil qui en a un.
hub_key_create = Créer une nouvelle clé
hub_key_import = Utiliser un code de récupération
hub_key_code_placeholder = Code de récupération
hub_key_fingerprint = Clé { $fingerprint }
hub_key_show = Afficher le code de récupération
hub_key_hide = Cacher le code de récupération
hub_key_code_hint = Gardez ce code quelque part de sécurisé. N'importe qui avec peut lire vos données synchronisées, et le hub ne peut pas le récupérer.
hub_key_copy = Copier
hub_key_copied = Code de récupération copié
hub_key_needed = Besoin d'une clé d'encryption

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
eq_device_rule_default = This rule covers every output the system default can switch to. For a rule of its own, pick the device under Output device.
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
scrobble_threshold_help = Part minimale d'une piste à écouter avant le scrobble.
scrobble_four_minute_rule = Règle des 4 minutes
scrobble_four_minute_rule_help = Scrobbler les pistes longues après 4 minutes.
scrobble_skip_source = Ne pas scrobbler { $name } vers l'extérieur
scrobble_skip_source_help = Ne pas envoyer les écoutes de cette source aux scrobblers externes.
listenbrainz_token_refused = ListenBrainz a refusé votre jeton. Les écoutes sont conservées jusqu'à l'enregistrement d'un nouveau jeton dans les paramètres.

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
album_artist = Artiste de l'album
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
discord_presence_preview_public = The album line only shows with a cover Discord can reach, and the artist photo only when a public one is found.
stay_awake = Rester éveillé pendant la lecture
stay_awake_description = Empêche l'ordinateur de se mettre en veille pendant la lecture et garde l'écran allumé quand le plein écran est au premier plan.
launch_at_login = Lancer à l'ouverture de session
launch_at_login_description = Lancer Kopuz automatiquement à l'ouverture de votre session.
launch_at_login_failed = Impossible de modifier le lancement de Kopuz à l'ouverture de session
launch_at_login_foreign = Il existe déjà une entrée de démarrage pour Kopuz que Kopuz n'a pas créée ; elle n'a pas été modifiée
random_order = Ordre aléatoire
reshuffle = Mélanger à nouveau
dropped_tracks_queued =
    { $count ->
        [one] { $count } titre ajouté à la file d’attente
       *[other] { $count } titres ajoutés à la file d’attente
    }
dropped_files_skipped = Ajout impossible : { $count }
dropped_nothing_found = Rien à lire dans ce qui a été déposé
file_dialog_failed = Couldn't open the file dialog: { $error }
opened_nothing_found = Nothing to play in what was opened

jam_link_confirm = Un lien vous invite au Jam { $code }. Kopuz lira ce que ce Jam est en train de lire.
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
automatic = Automatique

block_ai_music = Bloquer la musique générée par IA
block_ai_music_description = Ignorer automatiquement les pistes signalées comme générées par IA dans les files d'attente et les radios.
yes = Oui
offline_availability = Disponibilité hors ligne
downloaded = Téléchargé
cached = En cache
song_credits = Artistes crédités
in_playlists = Dans les playlists
start_track_radio = Lancer la radio du titre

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
copy_kopuz_link = Copier le lien Kopuz
service_summary_plex = La musique de votre propre serveur Plex
plex_url_placeholder = http://192.168.1.10:32400
plex_paste_token = Coller plutôt un X-Plex-Token
plex_token_required = Saisissez votre X-Plex-Token, ou connectez-vous via le navigateur.
