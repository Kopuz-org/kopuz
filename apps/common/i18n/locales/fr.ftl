language-name = français 
is_rtl = false

settings = Paramètres
settings_layout = Navigation des paramètres
settings_layout_cd = CD
settings_layout_sidebar = Barre latérale
settings_layout_topbar = Barre supérieure
theme_editor = Éditeur de thème
appearance = Apparence
language = Langage 
library = Librairie
playlists = Playlists
album = Album
release_single = Single
release_ep = EP
release_audiobook = Livre audio
artist = Artiste
home = Accueil 
search = Chercher
favorites = Favoris
radio = Radio
discover = Découvrir
logs = Journaux
activity = Activité
general = Général
folder_required = Choisissez au moins un dossier
service = Service : { $name }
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
sign_in_method = Méthode de connexion
sign_in_with_browser = Se connecter avec un navigateur
sign_in_anonymously = Continuer sans se connecter
sign_in_browser = Navigateur
sign_in_browser_auto = Navigateur par défaut du système
yt_anonymous_help = Le mode anonyme permet de parcourir et d'écouter la musique publique, mais sans bibliothèque, sans titres aimés et sans Découvrir.
soundcloud_sign_in_help = La connexion ouvre une fenêtre de navigateur ; kopuz ne conserve que la session qui en résulte.
player_settings = Parametre du Player
discord_presence = Présence Discord
connectivity = Connectivité
integration_connect = Se connecter à { $name }
integration_connected = { $name } connecté
integration_connecting = Connexion…
integration_browser_title = Utiliser un navigateur connecté
integration_browser_profile = { $name } ({ $browser })
integration_browser_none = Aucun profil de navigateur trouvé. Collez plutôt votre jeton ci-dessus.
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
show_quality_column = Afficher la qualité audio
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
downloading_progress = Téléchargement de { $done } / { $total }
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
tracks = Titres
albums = Albums
artists = Artiste
all_albums = Tout les Albums
your_library = Votre Librairie
listening_logs = Logs D'écoute
browse_genres = Parcourir les genres
top_artists = Meilleurs artistes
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
        [one] { $count } titre ajouté à { $playlist }
       *[other] { $count } titres ajoutés à { $playlist }
    }
playlist_already_holds = { $playlist } contient déjà ces titres
playlist_track_count =
    { $count ->
        [one] { $count } titre
       *[other] { $count } titres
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
        [one] Musique • { $count } titre
       *[other] Musique • { $count } titres
    }
showcase_song_count =
    { $count ->
        [one] { $count } son
       *[other] { $count } sons
    }

# Modal Titles
add_playlist = Ajouter une playlist
create_new_playlist = Crée une nouvelle Playlist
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
server_name_optional = Serveur Nom (optional)
server_url_placeholder = http://localhost:8096
subsonic_url_placeholder = http://localhost:4533
nextcloud_url_placeholder = https://cloud.example.com
nextcloud_help = Indiquez votre Nextcloud, puis connectez-vous avec un mot de passe d'application. Vos dossiers de musique sont choisis une fois connecté.
apple_music_storefront = Boutique
apple_music_language = Langue
apple_music_paste_token = Coller plutôt un media-user-token
apple_music_token = Jeton media-user-token
spotify_client_id = Client ID
spotify_client_id_help = Créez une application Spotify avec l'URI de redirection http://127.0.0.1:8898/callback et collez son Client ID ici. La lecture nécessite Premium. https://developer.spotify.com/dashboard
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
playlist_folder_missing = Ce dossier n'existe plus.
no_playlists_yet = Aucune playlist pour l'instant ? Ajouter en une avec des sons de votre librairie!
add_music_to_get_started = Ajouter une musique pour commencer.

# Data Labels
title = Titre
time = Temp
genre = Genre
plays = écoutes
track_count =
    { $count ->
        [one] { $count } titre
       *[other] { $count } titres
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
refreshing_everything = Tout est relu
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
album_art_gradient = Dégradé de la pochette
default_theme = Par défaut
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
default_light = Clair par défaut
amoled_black = Noir AMOLED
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
raised = Surface surélevée
surface = Surface
text = Texte
text-muted = Texte atténué
accent = Accent
accent-soft = Accent doux
accent-alt = Accent alternatif
accent-deep = Accent profond
highlight = Surbrillance
highlight-dark = Surbrillance sombre
progress = Progression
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
downloader_status_failed = Échec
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
reset_section = Réinitialiser { $section }
reset_section_confirm = Remettre tous les réglages de { $section } à leurs valeurs par défaut ?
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

metadata_read_failed = Impossible de charger les métadonnées du titre
metadata = Métadonnées
auto_fetch_covers = Récupérer automatiquement les pochettes
prefer_local_lyrics = Préférer les paroles locales (.lrc / intégrées, sans repli en ligne)
romanize_lyrics = Romaniser les paroles
prefer_word_synced_lyrics = Chercher des paroles synchronisées mot à mot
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
bit_depth_bits = { $bits } bits
sample_rate_khz = { $khz } kHz
duration_hours_minutes = { $hours } h { $minutes } min
duration_minutes = { $minutes } min
bit_depth = Profondeur de bits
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
spotify_soloist_key = Clé d'API Spotify Soloist
spotify_soloist_help = Facultatif. Saisissez une clé personnelle et Kopuz téléchargera Soloist depuis Spotify si nécessaire. Laissez vide pour utiliser une instance de Soloist déjà lancée ou le navigateur. https://developer.spotify.com/dashboard/soloist
spotify_library_step = 1. Connecter votre bibliothèque
spotify_player_step = 2. Configurer la lecture
spotify_player = Lecteur Spotify
spotify_player_auto = Automatique (Soloist de préférence)
spotify_browser_only = Navigateur uniquement
spotify_pairing_title = En attente de l'association avec Spotify
spotify_pairing = Ouvrez Spotify sur le même réseau et choisissez Kopuz dans la liste des appareils. Votre titre démarrera automatiquement.
spotify_connect_device = Appareil de lecture Spotify
spotify_connect_device_other = Autre appareil
spotify_connect_device_this = Cette application
external_play_on = Lire sur
external_this_app = kopuz (cette application)
prefer_active_device = Appareil de lecture
prefer_active_device_help = Quand un autre appareil est déjà en lecture, le reprendre au lieu de lancer la lecture ici.
settings_managed_notice = Certains réglages proviennent d'un fichier de réglages que l'application ne peut pas modifier (en lecture seule ou géré par Nix/hjem) et ne peuvent pas être changés ici.
setting_managed_by_system = Géré par la configuration système
settings_dropin_notice = Certains réglages sont définis par des fichiers complémentaires et ne peuvent pas être modifiés ici.
settings_env_notice = Certains réglages sont définis par des variables d'environnement KOPUZ_CONFIG_* et ne peuvent pas être modifiés ici.
setting_locked_by_file = Défini par { $path }
setting_locked_by_dropin = Défini par le fichier complémentaire { $path }
setting_locked_by_env = Défini par { $var }

settings_interface = Interface
interface_general = Général
interface_motion = Mouvement
interface_motion_description = Degré d'animation de l'interface.
interface_motion_full = Complet
interface_motion_reduced = Réduit
interface_motion_off = Désactivé
interface_accent = Accent d'après la pochette
interface_accent_description = Teinter le lecteur avec la couleur de la pochette en cours.
interface_accent_on = Partout
interface_accent_sheet = Lecture en cours uniquement
interface_accent_off = Désactivé
interface_scale = Taille de l'interface
interface_scale_description = Met à l'échelle le texte et les commandes dans toute l'application.

choose = Choisir
daemon_unreachable = Impossible de joindre le démon kopuz
download_offline = Télécharger hors ligne
go_to_album = Aller à l'album
go_to_artist = Aller à l'artiste
new_playlist_name = Nom de la nouvelle playlist
playlist_name_required = Le nom de la playlist est requis
remove_download = Supprimer le téléchargement
settings_connectivity = Connectivité
settings_customization = Apparence
settings_general = Général
settings_library = Bibliothèque
settings_metadata = Métadonnées
settings_offline = Téléchargements hors ligne
settings_player = Lecteur
settings_tools = Outils
share = Partager
share_copied = Lien copié
share_no_page = Impossible de trouver une page pour ce titre
share_no_album_page = Impossible de trouver une page pour cet album
link_unknown = Impossible d'ouvrir ce lien
explicit = Explicite

first_run_title = Bienvenue dans Kopuz
first_run_subtitle = Indiquez votre musique à Kopuz, il s'occupe du reste.
first_run_step_source = Source
first_run_step_connect = Connexion
first_run_step_scan = Analyse
first_run_server = Serveur multimédia
first_run_server_detail = Jellyfin, Subsonic, Navidrome ou Nextcloud
first_run_streaming = Service de streaming
first_run_streaming_detail = YouTube Music, SoundCloud, Apple Music ou Spotify
first_run_scan = Analyser ma bibliothèque
first_run_server_title = Choisissez un serveur multimédia
first_run_server_hint = Choisissez un service et Kopuz demandera ce dont il a besoin.
first_run_streaming_title = Choisissez un service de streaming
first_run_streaming_hint = La connexion ouvre votre navigateur ; Kopuz ne voit jamais votre mot de passe.
first_run_services_failed = Impossible de charger les services
first_run_no_services = Aucun service disponible
first_run_sync_title = Création de votre bibliothèque
first_run_sync_hint = Cela se fait en arrière-plan. Les titres apparaissent au fur et à mesure.
first_run_waiting_sign_in = En attente de la fin de votre connexion…
first_run_progress = { $current } sur { $total }
first_run_go_to_library = Aller à la bibliothèque
first_run_back = Retour
first_run_skip = Passer pour l'instant

play_pause = Lecture/Pause
next_track = Titre suivant
previous_track = Titre précédent
seek_forward = Avancer dans le titre
seek_backward = Reculer dans le titre
volume_up = Augmenter le volume
volume_down = Baisser le volume
toggle_mute = Couper le son
toggle_fullscreen = Lecteur plein écran
command_palette = Palette de commandes
go_back = Retour
go_forward = Avancer
keyboard_shortcuts = Raccourcis clavier

settings_search = Rechercher dans les paramètres
settings_unavailable = Les paramètres ne sont pas disponibles
settings_unavailable_hint = Kopuz n'a pas encore lu la configuration du démon.
setting_saved = Enregistré
secret_saved = enregistré ••••
waiting_for_browser = En attente de votre navigateur…
signed_in = Connecté
metadata_number_invalid = Saisissez un nombre, ou laissez vide pour effacer l'étiquette.
metadata_batch_keep = Laisser inchangé
metadata_batch_partial = { $saved } titres sur { $total } enregistrés, puis : { $error }
metadata_batch_count =
    { $count ->
        [one] Modification de { $count } titre
       *[other] Modification de { $count } titres
    }
interface_font_load_failed = Impossible de charger la police personnalisée. Vérifiez que le fichier est une police OpenType ou TrueType lisible.
interface_font = Police de l'interface
interface_font_missing = { $font } n'est pas installée ici, la police du thème est donc utilisée.
interface_font_description = La famille de polices utilisée pour dessiner l'interface.
interface_font_placeholder = Valeur par défaut du thème
theme_description = La palette de couleurs avec laquelle toute l'application est dessinée.
auto_check_updates_description = Rechercher une nouvelle version de Kopuz au démarrage.
minimize_to_tray_description = Fermer la fenêtre laisse Kopuz actif dans la zone de notification.
back_behavior_description = Ce que fait le bouton Retour en milieu de titre.
cover_art_background_description = Utiliser la pochette en cours comme arrière-plan de la fenêtre.
cover_art_background_off = Désactivé
cover_art_background_cover = Pochette
cover_art_background_blurred = Floue
custom_background_description = Une image à utiliser à la place de l'arrière-plan de pochette.
custom_font_description = Un fichier de police à charger pour dessiner l'interface.
reduce_animations_description = Supprimer les transitions et les mouvements dans l'application.
show_source_toggle_description = Placer le sélecteur de source dans le cadre de la fenêtre.
show_row_images_description = Afficher les miniatures de pochette dans les listes de titres et d'albums.
download_quality_description = Le débit auquel les téléchargements sont enregistrés, quand la source propose un choix.
prefer_local_lyrics_description = Utiliser uniquement les fichiers .lrc et les paroles intégrées, sans jamais interroger un service de paroles.
romanize_lyrics_description = Afficher une transcription en alphabet latin sous les lignes de paroles dans d'autres écritures, comme le coréen, les kana japonais, le chinois ou le cyrillique.
prefer_word_synced_lyrics_description = Demander à chaque fournisseur de paroles un minutage mot à mot, et revérifier les paroles enregistrées sans lui. Utilise davantage de requêtes réseau.
lyrics_offset_description = Décaler les paroles par rapport à l'audio, en millisecondes.
lyrics_offset_auto_description = Décaler selon la latence de sortie mesurée par le moteur, actuellement { $latency } ms.
crossfade_description = Superposer la fin d'un titre et le début du suivant.
smart_crossfade = Fondu intelligent
smart_crossfade_description = Enchaîne les pistes d'un album sans fondu et commence le fondu là où la musique s'arrête plutôt qu'après son silence.
volume_scroll_step_description = De combien un cran de défilement sur la commande de volume la déplace.
channel_mode_description = Réassigner les canaux de sortie, pour une seule enceinte ou un casque défectueux.
device_change_behavior_description = Ce que fait la lecture quand le périphérique de sortie audio change.
sample_rate_mode_description = Rééchantillonner à la fréquence du système, ou suivre celle de chaque titre.
equalizer_description = Une courbe de gain appliquée à tout ce qui est lu.
enable_tracing_description = Écrire une trace de performance pour diagnostiquer les lenteurs.
language_auto = Langue du système

interface_nav = Navigation
interface_nav_position = Barre de navigation
interface_nav_position_description = Où se placent les destinations.
interface_nav_position_top = En haut
interface_nav_position_left = À gauche
interface_nav_start = S'ouvre sur
interface_nav_start_description = La destination affichée par l'application au démarrage.
interface_panel = Panneau des playlists
interface_panel_shown = Afficher le panneau
interface_panel_shown_description = Une colonne de vos playlists et dossiers, à gauche du contenu.
interface_panel_width = Largeur du panneau
interface_panel_width_description = La largeur d'ouverture du panneau ; faire glisser son bord la règle aussi.
toggle_playlists_panel = Panneau des playlists

palette_placeholder = Rechercher, ou saisir > pour les commandes
palette_mode_commands = Commandes
palette_mode_artists = Artistes
palette_mode_albums = Albums
palette_mode_playlists = Playlists
palette_current_track = Titre en cours · { $title }
palette_recent_commands = Récentes
palette_recent_searches = Recherches récentes
palette_commands = Commandes
palette_navigate = Aller à
palette_empty = Saisissez pour rechercher, ou > @ # : pour affiner
palette_hint_move = Déplacer
palette_hint_open = Ouvrir
palette_hint_actions = Actions
palette_hint_close = Fermer
interface_palette = Palette de commandes
palette_history = Mémoriser les commandes et recherches récentes
palette_history_description = Une palette vide propose ce qui a été utilisé en dernier.
palette_recents = Nombre d'éléments à mémoriser
palette_recents_description = Au-delà, le plus ancien est oublié.
palette_recents_count = { $count }
palette_current_track_first = Actions du titre en cours en premier
palette_current_track_first_description = Pendant une lecture, ses propres actions passent en tête de la liste.

downloads = Téléchargements
notifications = Notifications
activity_idle = Rien en cours
downloads_idle = Aucun téléchargement pour l'instant
notifications_empty = Aucune notification pour l'instant
stop = Arrêter
stopping = Arrêt…
starting = Démarrage…
clear = Effacer
retry_failed = Réessayer les échecs
retry_now = Réessayer maintenant
view = Voir
undo = Annuler
quit = Quitter
menu_hide = Masquer { $app }
menu_hide_others = Masquer les autres
menu_show_all = Tout afficher
menu_services = Services
menu_quit = Quitter { $app }
menu_window = Fenêtre
menu_zoom = Zoom
menu_toggle_full_screen = Passer en plein écran
redo = Rétablir
cut = Couper
paste = Coller
scanning_library = Analyse de la bibliothèque…
network_offline_banner = Pas de connexion internet — passage en mode hors ligne
network_online_banner = De nouveau en ligne — passage en mode serveur
keep_server_mode = Rester en mode serveur
tray_show_hide = Afficher / Masquer Kopuz
tray_quit = Quitter Kopuz
tray_unavailable_title = Icône de la zone de notification indisponible
tray_unavailable_message = Zone de notification indisponible : la bibliothèque appindicator est introuvable. Installez libayatana-appindicator (Debian/Ubuntu/Arch) ou libappindicator-gtk3 (Fedora). Fermer la fenêtre quittera l'application au lieu de la réduire dans la zone de notification.
reconnecting_attempt = Reconnexion… (tentative { $attempt })
downloads_summary = { $done } téléchargé(s), { $failed } échoué(s)
job_scan = Analyse de la bibliothèque
job_library_sync = Synchronisation de la bibliothèque
job_favorites_sync = Synchronisation des favoris
job_playlist_sync = Synchronisation des playlists
job_download = Téléchargement de titres
job_url_download = Téléchargement depuis une URL
job_audio_rip = Extraction de disque
job = Tâche en arrière-plan
job_finished = { $job } : terminé
job_failed = { $job } : échec
job_scheduled = Planifié
job_done = Terminé
job_stopped = Arrêté
removed_from_queue = « { $title } » retiré de la file d'attente
queue_replaced = File d'attente remplacée
unfavorited_count = { $count } retiré(s) des favoris
track_removed_from_playlist = Retiré de la playlist
interface_notifications = Notifications
interface_notifications_errors = Notifications d'erreur
interface_notifications_errors_description = Les erreurs interrompent avec une notification. Elles arrivent toujours dans le centre de notifications.
interface_notifications_job_description = Afficher une notification à la fin, ou seulement la lister dans le centre de notifications.

now_playing = Lecture en cours
pause = Pause
playing_from = Lecture depuis
queue_history = Historique
queue_now = Lecture en cours
queue_next_up = À suivre
clear_upcoming = Effacer la suite
cleared_upcoming = { $count } effacé(s) de la file d'attente
shuffle_upcoming = Mélanger la suite
save_queue_as_playlist = Enregistrer la file d'attente comme playlist
related = Similaires
related_soon = Les titres similaires ne sont pas encore disponibles
playback_extras = Lecture
sleep_timer = Minuteur de sommeil
playback_speed = Vitesse de lecture
interface_player = Barre du lecteur
interface_player_cover = Taille de la pochette
interface_player_cover_description = La taille de la pochette dans la barre.
interface_player_cover_small = Petite
interface_player_cover_medium = Moyenne
interface_player_cover_large = Grande
interface_player_cover_extra_large = Très grande
interface_sheet_cover_description = La taille de la pochette dans l'écran de lecture en cours.
interface_player_size = Taille de la barre du lecteur
interface_player_shuffle = Afficher le mode aléatoire
interface_player_repeat = Afficher la répétition
interface_player_volume = Afficher le volume
interface_player_queue = Afficher le bouton de la file d'attente
interface_player_lyrics = Afficher le bouton des paroles
interface_player_favorite = Afficher le bouton des favoris
interface_player_quality = Afficher la qualité audio
interface_player_quality_description = Le format, la profondeur de bits et la fréquence d'échantillonnage du titre à côté dans la barre, et ses statistiques complètes dans Lecture en cours.
interface_player_mini_frameless = Masquer la barre de titre du mini-lecteur
interface_player_mini_frameless_description = Faire glisser le mini-lecteur par son bord supérieur à la place.
interface_player_mini_hides_main = Réduire Kopuz tant que le mini-lecteur est ouvert
interface_player_mini_hides_main_description = La fenêtre principale revient à la fermeture du mini-lecteur. Sous Wayland, cliquez dessus dans votre barre des tâches pour la rétablir.
interface_sheet = Lecture en cours
interface_sheet_tab = S'ouvre sur
interface_sheet_tab_description = L'onglet affiché en premier par l'écran de lecture en cours.
interface_sheet_side = Côté du panneau
interface_sheet_side_description = De quel côté de l'écran se trouvent la file d'attente et les paroles.
interface_sheet_side_left = Gauche
interface_sheet_side_right = Droite
interface_queue_style = Style de la file d'attente
interface_queue_style_description = Sections replie ce qui a été lu et revient en haut à chaque nouveau titre. Classique est une seule liste qui garde le titre en cours visible, comme l'ancienne barre de droite.
interface_queue_style_sections = Sections
interface_queue_style_classic = Classique
interface_sheet_backdrop = Arrière-plan
interface_sheet_backdrop_description = Ce qui se trouve derrière l'écran.
interface_sheet_backdrop_artwork = La pochette
interface_sheet_backdrop_palette = Couleur de la pochette
interface_sheet_backdrop_solid = Rien

discover_search_hint = Tout rechercher
discover_clear_search = Effacer la recherche
discover_results_for = Résultats pour « { $query } »
discover_no_results_hint = Essayez avec moins de mots, ou changez de source et recherchez à nouveau.
discover_show_less = Afficher moins
discover_genre_count =
    { $count ->
        [one] { $count } genre
       *[other] { $count } genres
    }
discover_read_failed = Impossible de charger votre bibliothèque : { $error }
palette_all_results = Tous les résultats pour « { $query } » dans Découvrir
palette_suggestions = Suggestions

library_count =
    { $count ->
        [one] { $count } élément
       *[other] { $count } éléments
    }
library_filter_placeholder = Filtrer la bibliothèque…
library_chip_downloaded = Téléchargé
library_chip_years = Années
library_chip_folder = Dossier
library_chip_any = Tous
library_group_by = Grouper par
library_group_none = Aucun
library_group_unknown = Inconnu
library_columns = Colonnes
library_column_plays = Écoutes
library_column_format = Format
library_column_rating = Note
rate_stars =
    { $count ->
        [one] Noter { $count } étoile
       *[other] Noter { $count } étoiles
    }
clear_rating = Effacer la note
library_column_quality = Qualité
library_density = Hauteur des lignes
library_density_description = L'espace accordé à chaque ligne.
library_density_compact = Compact
library_density_comfortable = Confortable
library_tile_size = Taille des vignettes
library_tile_size_description = La taille des vignettes dans une grille.
library_tile_small = Petite
library_tile_medium = Moyenne
library_tile_large = Grande
library_default_view = Les grilles s'ouvrent en
library_default_view_description = Si les albums, artistes et playlists s'affichent d'abord en vignettes ou en lignes.
library_artist_tracks =
    { $count ->
        [one] { $count } titre
       *[other] { $count } titres
    }
library_selected = { $count } sélectionné(s)
library_whole_selection = Tout ce qui correspond
settings_read_failed = Impossible de charger cette section
library_read_failed = Impossible de lire la bibliothèque
library_no_matches = Rien ne correspond à ces filtres
library_no_matches_detail = Retirez un filtre, ou modifiez votre saisie.
library_empty_signed_out = Connectez-vous pour voir cette bibliothèque
library_sign_in = Se connecter
library_empty_no_folder = Aucun dossier de musique pour l'instant
library_empty_no_folder_detail = Indiquez un dossier à Kopuz et il analysera son contenu.
library_add_folder = Ajouter un dossier de musique
library_empty_not_synced = Rien ici pour l'instant
library_empty_not_synced_detail = Récupérez la bibliothèque depuis le serveur pour la remplir.
interface_library = Bibliothèque
playlist_empty = Cette playlist est vide
playlist_empty_detail = Ajoutez-y des titres depuis n'importe où dans la bibliothèque.

home_continue = Continuer
home_queue_left = { $count } restant(s)
recently_played = Écoutés récemment

shortcuts_playback = Lecture
shortcuts_queue = File d'attente
shortcuts_app = Application
shortcuts_editor_hint = Choisissez un raccourci pour le modifier, puis appuyez sur les touches voulues. Escape annule.
shortcuts_recording = Appuyez sur une touche…
shortcuts_unbound = Non assigné
shortcuts_conflict = { $key } est déjà attribué à { $command }.
theme_unsaved_title = Modifications du thème non enregistrées
theme_unsaved_body = Changer de thème maintenant annule les couleurs que vous avez modifiées.
discard_changes = Abandonner

downloader_add_url = Ajouter une URL…
downloader_url_title = Télécharger depuis une URL
downloader_history = Téléchargements par URL

home_plays =
    { $count ->
        [one] { $count } écoute
       *[other] { $count } écoutes
    }

interface_ambient = Lumière ambiante
interface_ambient_description = Laisser la pochette en cours projeter sa couleur sur la fenêtre.
interface_ambient_glow = Halo
interface_ambient_off = Désactivée
interface_ambient_full = Toute la fenêtre

daemon_older = Le service d'arrière-plan est plus ancien que cette application. Mettez-le à jour ou redémarrez-le.
daemon_newer = Kopuz a été mis à jour pendant qu'il était ouvert. Redémarrez-le pour terminer la mise à jour.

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

clippsly_help = Créez un mot de passe d'application sur clippsly.app, puis connectez-vous avec votre nom d'utilisateur Clippsly et ce mot de passe d'application. Les limites de stockage dépendent de votre compte Clippsly.
cloud_storage_usage = Stockage cloud : { $used } utilisés sur { $total }
upload_music = Téléverser de la musique
uploading_music = Téléversement de { $name }…
music_uploaded =
    { $count ->
        [one] { $count } fichier téléversé.
       *[other] { $count } fichiers téléversés.
    }
music_upload_too_large = Les fichiers audio ne doivent pas dépasser 500 Mio.
upload_tags_hint = Le titre, l'artiste, le genre et la pochette viennent des étiquettes de chaque fichier. Un fichier peut peser jusqu'à 500 Mio.
upload_drop_hint = Déposez des fichiers audio ici
upload_choose_files = Choisir des fichiers
upload_album_from_tags = D'après les étiquettes de chaque fichier
upload_album_new = Nouvel album…
upload_album_artist_hint = D'après les étiquettes du premier fichier
upload_album_too_large = Un album ne peut pas dépasser 500 Mio par téléversement.
upload_done = Téléversé
upload_start =
    { $count ->
        [one] Téléverser { $count } fichier
       *[other] Téléverser { $count } fichiers
    }
cloud_storage_loading = Chargement de l'utilisation du stockage…

smb_url_placeholder = smb://nas/Music
smb_help = Accédez à un partage SMB 2/3 ou à l'un de ses sous-dossiers, puis connectez-vous avec votre compte NAS. Les comptes de domaine peuvent utiliser DOMAIN\username. Les fichiers sont lus sans monter le partage.
invalid_smb_url = Saisissez smb://host/share ou smb://host/share/folder, sans identifiants dans l'URL.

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

sync_interval = Synchroniser et réanalyser toutes les
sync_interval_never = Jamais
sync_interval_minutes = { $count } min
sync_interval_hours = { $count } h
sync_interval_days = { $count } j

error_setting_locked = Un fichier de réglages géré impose ce réglage, il ne peut donc pas être modifié ici.
error_connect_not_offered = Cette intégration ne se connecte pas de cette façon.
error_api_key_missing = Renseignez d'abord la clé d'API et le secret.
error_sign_in_not_started = Le service n'a pas lancé la connexion. Vérifiez la clé d'API et votre connexion.
error_browser_not_opened = Impossible d'ouvrir un navigateur pour la connexion.
error_sign_in_timed_out = La connexion n'a pas été approuvée à temps.
error_browser_profile_gone = Ce profil de navigateur n'existe plus.
error_browser_cookies_unreadable = Impossible de lire les cookies de ce profil de navigateur.
error_browser_open = Fermez ce navigateur, puis réessayez. Il garde ses cookies verrouillés tant qu'il est ouvert.
error_browser_profile_signed_out = Ce profil de navigateur n'est pas connecté au service. Connectez-vous-y, ou collez plutôt votre jeton.
error_browser_profile_no_token = Le service n'a affiché aucun jeton pour ce profil. Collez-le plutôt.
error_integration_unreachable = Impossible de joindre le service. Vérifiez votre connexion.
error_credential_rejected = Le service n'accepte pas ce jeton. Collez plutôt votre jeton.
error_default_source_undeletable = La source de dossier par défaut ne peut pas être supprimée.
error_empty_source_folder = Un dossier source ne peut pas être vide.
error_code_invalid_input = Refusé : { $detail }
error_code_not_found = Cet élément n'existe plus.
error_code_conflict = Déjà utilisé ou en cours : { $detail }
error_code_source_auth_expired = La source n'a pas accepté la connexion. Reconnectez-vous dans les Paramètres.
error_code_source_unreachable = Impossible de joindre la source. Vérifiez votre connexion.
error_code_unsupported = Non pris en charge ici : { $detail }
error_code_internal = Un problème est survenu : { $detail }
error_code_source_challenged = La source veut vérifier que vous n'êtes pas un robot. Patientez quelques minutes et réessayez.
error_code_source_refused = La source a refusé la requête. Le problème vient d'elle et se résout généralement tout seul.
error_code_item_unavailable = La source ne peut pas lire ceci. Il a peut-être été supprimé, rendu privé ou bloqué dans votre région.
copy_image = Copier l'image
save_image = Enregistrer l'image…
image_copied = Image copiée
image_saved = Image enregistrée
image_copy_failed = Impossible de copier l'image : { $error }
image_save_failed = Impossible d'enregistrer l'image : { $error }
for_you = Pour vous
service_summary_folders = Fichiers musicaux sur cet ordinateur ou un disque monté
service_summary_jellyfin = La musique de votre propre serveur Jellyfin
service_summary_subsonic = Navidrome, Airsonic ou votre propre serveur Subsonic
service_summary_custom = Tout autre serveur avec une API compatible Subsonic, à l'adresse que vous saisissez
service_summary_ytmusic = YouTube Music avec un compte gratuit ou Premium, ou continuer sans se connecter
service_summary_soundcloud = Titres, playlists et mentions J'aime de votre compte SoundCloud
service_summary_applemusic = Le catalogue d'Apple Music et votre bibliothèque ; la lecture nécessite un abonnement
service_summary_spotify = Votre bibliothèque Spotify, avec lecture via Soloist sur ordinateur ou Spotify Connect
service_summary_nextcloud = Fichiers musicaux stockés dans votre Nextcloud
service_summary_clippsly = La musique que vous téléversez dans votre espace cloud Clippsly, diffusée depuis celui-ci
service_summary_smb = Fichiers musicaux sur un partage réseau (SMB), lus sans le monter
onboarding_welcome_blurb = Kopuz lit la musique de cet ordinateur, de votre propre serveur et de vos services de streaming, le tout au même endroit.
onboarding_desktop_library_note = Si vous utilisez l'application de bureau Kopuz, votre bibliothèque est déjà ici
onboarding_privacy_title = Confidentialité
onboarding_privacy_discord = La présence Discord affiche le titre que vous écoutez sur votre profil Discord.
onboarding_privacy_updates = La vérification des mises à jour demande à GitHub la dernière version de Kopuz au lancement de l'application.
onboarding_privacy_watch_history = L'historique de visionnage YouTube ajoute les titres que vous écoutez ici à votre historique YouTube, ce qui influence ses recommandations.
onboarding_fill_failed = Impossible de remplir la bibliothèque. Vous pouvez resynchroniser depuis Paramètres, Sources.
onboarding_ready_summary =
    { $tracks ->
        [one] { $tracks } titre
       *[other] { $tracks } titres
    }, { $albums ->
        [one] { $albums } album
       *[other] { $albums } albums
    }
onboarding_start_listening = Commencer à écouter
onboarding_run_again = Relancer la configuration
onboarding_probe_found =
    { $count ->
        [one] { $count } titre trouvé
       *[other] { $count } titres trouvés
    }
onboarding_probe_empty = Aucune musique trouvée dans ce dossier
onboarding_probe_unreachable = Impossible de joindre { $url }
onboarding_step = Étape { $current } sur { $total }
edit_url = Modifier l'URL
continue = Continuer
onboarding_group_local = Sur cet ordinateur
tips_title = Quelques points à connaître
tips_search = recherche partout et exécute des commandes
tips_now_playing = Cliquez sur la pochette dans la barre du lecteur pour ouvrir Lecture en cours
tips_source_switcher = Passez d'une source à l'autre depuis le menu de la barre supérieure
daemon_down_title = Kopuz a besoin de son service d'arrière-plan
daemon_not_answering = Un démon Kopuz est déjà lancé mais ne répond pas. Quittez-le, puis réessayez.
retry = Réessayer
connectivity_check_urls = Vérifications de connectivité
connectivity_check_urls_description = Adresses interrogées quand une source cesse de répondre, pour distinguer une connexion coupée d'un serveur en panne. Laissez vide pour ignorer la vérification.
error_network_down = Vous êtes hors ligne. Tant que la connexion n'est pas rétablie, seule la musique de cet ordinateur ou de votre réseau local peut être lue.
offline_mode = Mode hors ligne
offline_mode_on = Le mode hors ligne est activé. Seuls les téléchargements et les titres en cache sont lus.
offline_mode_off = Le mode hors ligne est désactivé.
offline_mark = Hors ligne
cached_mark = En cache
offline_cache = Cache hors ligne
offline_cache_enabled = Conserver les titres écoutés pour une écoute hors ligne
offline_cache_max_size = Taille maximale
offline_cache_used = { $used } utilisés sur { $max }
offline_cache_clear = Vider le cache
offline_cache_description = Les titres que vous écoutez en streaming sur Internet sont conservés sur cet ordinateur pour être lus sans connexion, et le titre suivant est récupéré à l'avance. Quand le cache est plein, les titres écoutés le plus anciennement partent en premier. Les téléchargements sont conservés à part et jamais supprimés. Désactiver cette option conserve ce qui est en cache.
back_online_switch_to = De retour en ligne, passer à { $source } ?
onboarding_offline_cache = Conserver les titres écoutés pour une écoute hors ligne (jusqu'à { $size })
error_offline_mode = Le mode hors ligne est activé, et ce titre n'a pas de copie téléchargée ou en cache à lire.
offline_mode_description = Seuls les téléchargements et les titres en cache sont lus, et rien n'atteint Internet tant que vous ne le désactivez pas.
offline_mode_turn_off = Désactiver le mode hors ligne
network_moved_offline = Pas de connexion internet. Passage à { $source }, qui fonctionne sans.
back_online = De retour en ligne.
back_online_still_offline = De retour en ligne. Le mode hors ligne reste activé tant que vous ne le désactivez pas.
source_needs_internet = Nécessite Internet
discover_your_mixes = Vos mix
discover_never_played = Jamais écoutés
discover_forgotten_favorites = Favoris oubliés
plugins = Plugins
plugins_description = Plugins add sources to Kopuz. Official ones ship with it and update with it. Community ones come from the marketplace: they run sandboxed, reach only the hosts they list, and install or remove with one click.
plugins_installed = Installés
plugins_marketplace = Boutique
plugins_marketplace_unreachable = Impossible de joindre la boutique : { $error }
plugins_marketplace_empty = La boutique ne propose pas encore de plugins communautaires.
plugin_official = Officiel
plugin_native = Dans Kopuz
plugin_community = Communauté
plugin_system = Système
plugin_reads_folders = Lit les fichiers des dossiers que vous choisissez pour ses sources. Ne l'installez que si vous lui faites confiance.
plugin_by = par { $author }
plugin_reaches = Accède à { $hosts }
plugin_update_reaches = La mise à jour accède aussi à { $hosts }
plugin_your_server = votre serveur
plugin_install = Installer
plugin_update = Mettre à jour
plugin_remove = Retirer
plugin_working = En cours…
plugin_integration = Intégration
plugin_integration_hint = Ajoute une intégration plutôt qu'une source. Activez-la sous Connectivité.
plugin_set_up = Configurer
plugin_controls_playback = Peut lire, mettre en pause, passer au suivant et modifier la file d'attente. Ne l'installez que si vous lui faites confiance.
plugin_reads_library = Peut voir votre bibliothèque, vos playlists et vos favoris. Ne l'installez que si vous lui faites confiance.
plugin_reads_audio = Peut lire l'audio de vos titres. Ne l'installez que si vous lui faites confiance.
plugin_keeps_storage = Conserve ses propres données. Ne l'installez que si vous lui faites confiance.
plugin_tab_empty = Rien ici pour ce titre
library_empty_offline = Rien n'est encore disponible hors ligne
library_empty_offline_detail = Téléchargez des titres, ou écoutez-les en ligne, pour les conserver pour une écoute hors ligne.

# Audio CDs
cd_rip_flac = Extraire en FLAC
cd_rip_help = Enregistrer tous les titres en fichiers FLAC sans perte. La lecture s'arrête pendant l'extraction. Les fichiers existants sont conservés. Nécessite ffmpeg.
cd_output_directory = Dossier de sortie (chemin absolu sur l'ordinateur qui exécute Kopuz)
cd_rip_finished = Extraction terminée. Vous pouvez ajouter le dossier de sortie à une bibliothèque locale.
cd_rip_cancelled = Extraction annulée. Les titres terminés ont été conservés.

removable_found = Support amovible détecté
removable_listen_help = Passer à ce disque et commencer à écouter ? Il reste disponible tant qu'il est inséré. Le retirer vous ramène à votre source précédente, lecture arrêtée.
removable_later = Pas maintenant
removable_listen = Écouter
removable_temporary = Temporaire : jusqu'à l'éjection
discord_presence_upload_cover = Téléverser les pochettes que Discord ne peut pas atteindre
discord_presence_upload_cover_help = Quand un titre n'a pas de pochette que MusicBrainz ou iTunes peuvent trouver, sa propre image (intégrée à un fichier local, ou issue de votre serveur Subsonic) est réduite et téléversée sur Litterbox (ou Uguu) pendant un jour pour que Discord puisse l'afficher. L'image quitte votre ordinateur.
discord_presence_listen_button = Afficher un bouton « Listen on Kopuz »
discord_presence_listen_button_help = Pour les titres d'une source que tout le monde peut lire, comme YouTube Music, votre carte Discord reçoit un bouton qui lance le titre là où vous en êtes, suivi de ce que vous avez en file d'attente. Les amis sans Kopuz arrivent sur sa page de téléchargement.
listen_link_playing = Lecture du titre partagé
listen_link_invalid = Ce lien Kopuz est cassé ou provient d'une version plus récente
listen_link_no_source = Ce lien lit depuis une source que vous n'avez pas ajoutée
listen_link_failed = Impossible de lire le titre partagé
import_playlist = Importer une playlist M3U
playlist_imported = Titres importés : { $matched }.
playlist_imported_partly = Titres importés : { $matched }. Titres absents de votre bibliothèque : { $missing }.
listen_address = Servir l'API sur une adresse TCP
listen_address_description = Une adresse <ip>:<port> par laquelle kopuzctl et d'autres clients peuvent joindre Kopuz sans le socket local. Quiconque peut l'atteindre peut contrôler la lecture : gardez-la sur 127.0.0.1 sauf si vous faites confiance à votre réseau. Prend effet après un redémarrage.
output_device = Périphérique de sortie
output_device_description = L'endroit où Kopuz lit. Un périphérique choisi ici reste en place quand le périphérique système par défaut change.
output_device_missing = { $device } (non connecté)
output_device_system_default = Par défaut du système
output_route_playing_on = Lecture sur { $device }
output_airplay_picker_failed = La liste des enceintes AirPlay n'a pas pu s'ouvrir, la lecture est donc restée où elle était.
output_target_lost = L'enceinte a cessé de répondre, la lecture est donc revenue sur cet ordinateur.
output_target_lost_paused = L'enceinte a cessé de répondre. La lecture est revenue sur cet ordinateur et est en pause.
output_target_lost_stopped = L'enceinte a cessé de répondre et la lecture s'est arrêtée.
output_target_refused = L'enceinte n'a pas accepté l'audio, la lecture est donc restée où elle était.
exclusive_output = Mode exclusif
exclusive_output_description = Réserver seul le périphérique matériel de la carte choisie, sans mixage, à la fréquence d'échantillonnage propre à chaque titre. Rien d'autre ne peut y jouer entre-temps ; sous PipeWire, libérez d'abord la carte avec pw-reserve.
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
playlist_exported = Titres enregistrés dans le fichier de la playlist : { $count }.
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
integration_controls = Commandes du plugin
hub_account = Compte Kopuz
hub_public_title = Serveur Kopuz central
hub_public_description = Connectez-vous avec votre e-mail et votre mot de passe pour synchroniser favoris, nombres d'écoutes et réglages de l'application sur vos appareils. Le contrôle à distance est facultatif. Le serveur central ne prend pas en charge Jam, la mise en ligne de musique ni le partage de fichiers. Ne l'utilisez pas pour partager du contenu protégé par le droit d'auteur.
hub_public_key_missing = Créez une clé de chiffrement sur votre premier appareil. Sur vos autres appareils, saisissez son code de récupération pour restaurer sources, thèmes, disposition et plugins de la boutique. Connectez-vous séparément aux services de musique.
hub_account_description = Connectez-vous pour synchroniser votre bibliothèque, contrôler la lecture entre appareils et rejoindre des sessions Jam.
hub_server_url = URL du serveur Hub
hub_server_url_description = Utilisez le hub Kopuzer par défaut ou indiquez votre propre instance auto-hébergée.
hub_sync_enabled = Synchroniser la bibliothèque entre appareils
hub_remote_control_enabled = Autoriser le contrôle à distance
hub_email = E-mail
hub_display_name = Nom affiché
hub_sign_in = Se connecter
hub_create_account = Créer un compte
hub_sign_out = Se déconnecter
hub_signing_in = Connexion…
hub_continue_with = Continuer avec { $provider }
hub_linked_accounts = Comptes liés
hub_linked_existing_account = Lié à votre compte Kopuz existant.
hub_devices = Appareils
hub_this_device = Cet appareil
hub_revoke_device = Révoquer
hub_passkeys = Clés d'accès
hub_no_passkeys = Aucune clé d'accès enregistrée
hub_no_devices = Aucun appareil enregistré
hub_switch_to_register = Pas de compte ? Créez-en un
hub_switch_to_login = Déjà un compte ? Connectez-vous

hub_jam = Jam
hub_jam_description = Écoutez ensemble avec vos amis, en synchronisation, depuis différentes sources musicales.
hub_jam_start = Démarrer un Jam
hub_jam_join = Rejoindre un Jam
hub_jam_leave = Quitter le Jam
hub_jam_invite_code = Code d'invitation ou lien
hub_jam_copy_invite = Copier le lien d'invitation
hub_jam_invite_copied = Lien d'invitation au Jam copié
hub_jam_members = Auditeurs
hub_jam_queue = File d'attente du Jam
hub_jam_add_current = Ajouter le titre en cours

hub_sync_now = Synchroniser maintenant
hub_sync_status_synced = Synchronisé
hub_sync_status_syncing = Synchronisation...
hub_sync_status_pending = { $count } en attente
hub_sync_status_off = Synchronisation désactivée

hub_key_title = Clé de chiffrement
hub_key_missing = La synchronisation et le contrôle à distance restent désactivés sur cet appareil tant qu'il n'a pas la clé de chiffrement de votre compte. Créez-en une sur votre premier appareil, ou saisissez le code de récupération d'un appareil qui l'a.
hub_key_create = Créer une nouvelle clé
hub_key_import = Utiliser un code de récupération
hub_key_code_placeholder = Code de récupération
hub_key_fingerprint = Clé { $fingerprint }
hub_key_show = Afficher le code de récupération
hub_key_hide = Masquer le code de récupération
hub_key_code_hint = Gardez ce code en lieu sûr. Quiconque l'a peut lire vos données synchronisées, et le hub ne peut pas le récupérer pour vous.
hub_key_copy = Copier
hub_key_copied = Code de récupération copié
hub_key_needed = Clé de chiffrement requise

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
no_artists_found = Aucun artiste dans votre bibliothèque pour l'instant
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
sign_out = Se déconnecter
source_use = Utiliser cette source
system_language = Par défaut du système
welcome_title = Bienvenue dans Kopuz
source_state_auth_expired = Connexion expirée
source_state_offline = Injoignable
source_state_checking = Vérification…
source_state_online = En ligne
change_cover = Changer la pochette
refresh_artist_image = Actualiser l'image de l'artiste
refresh_discover = Actualiser Découvrir
genres = Genres
folders = Dossiers
import_playlist_csv = Importer une playlist CSV
listening_top_tracks = Titres les plus écoutés
jam_host = Hôte
jam_error = Jam n'est pas connecté
jam_name = Nom de la session
jam_seed_queue = Partir de la file d'attente actuelle
jam_policy_shared_queue = File d'attente partagée
jam_policy_everyone = Tout le monde contrôle
jam_policy_host_only = Hôte uniquement
source_tools = Gérer
source_validate = Vérifier l'état
daemon_version = Version du démon
daemon_uptime = En marche depuis
protocol_revision = Révision du protocole
integration_disconnect = Se déconnecter
offline_quality_original = Original
rating = Note
radio_registries = Registres de radio
radio_registry_found = { $count } stations trouvées.
nothing_playing = Aucune lecture
theme = Thème
skip = Passer
ui_style_material = Material You
ui_style_material_description = Les formes et le mouvement d'Android avec les couleurs de votre téléphone ou de la pochette de l'album.
phone_colors = Couleurs du téléphone
album_colors = Couleurs de l’album
ui_style_kopuz = Kopuz
ui_style_kopuz_description = Les thèmes de l'application de bureau, avec des angles plus plats et un mouvement plus calme.
theme_mode_system = Système

# Android playback and lyrics
share_card = Partager une carte de paroles
share_card_failed = Impossible de partager cette carte de paroles.
lyric_translate = Traduire les paroles
lyric_translation_download = Traduire en { $language } sur cet appareil avec Google ML Kit ? Cela peut télécharger des modules de langue via votre connexion actuelle.
lyric_translation_failed = Impossible de traduire ces paroles. Vérifiez la langue et votre connexion.
lyric_edit_hint = Enregistré uniquement sur ce téléphone. Utilisez du texte brut ou commencez chaque ligne par [mm:ss.xxx]. Effacez et enregistrez pour utiliser l'original.
video_unavailable = Vidéo indisponible. La lecture audio peut continuer.
video_pip = Image dans l'image
system_output = Sortie audio Android
system_output_unavailable = Android n'a pas pu ouvrir le sélecteur de sortie.
identify_song = Identifier un titre
identify_install = Installez la recherche de chansons Google ou Shazam pour identifier la musique.
skip_sponsors = Passer les segments sponsorisés
skip_sponsors_hint = Demander à SponsorBlock les segments correspondants à partir d'une partie du hachage de l'ID de la vidéo YouTube. SponsorBlock peut voir votre adresse IP.
hide_generated = Masquer la musique étiquetée comme générée par IA
hide_generated_hint = Filtrer l'accueil et la recherche à partir d'étiquettes comme « AI cover » et « made with Suno ». Certaines correspondances peuvent être incorrectes.
motion_artwork = Boucles vidéo d'album
motion_artwork_hint = Choisissez une vidéo muette en boucle pour un album depuis le menu du lecteur. Les autres pochettes restent fixes.
canvas_add = Choisir une vidéo de pochette
canvas_remove = Retirer la vidéo de pochette

# Qt desktop
qt_add = Ajouter { $name }
qt_album_load = Impossible de charger cet album
qt_missing = Cet élément a peut-être été retiré de la librairie ou de la source.
qt_days_hours = { $days } j { $hours } h
qt_error = Une erreur est survenue
qt_artist_load = Impossible de charger cet artiste
qt_mix = Mix
qt_copied = Copié
qt_open_link = Ouvrir un lien Kopuz
qt_switch_source = Changer de source
qt_tags = Les champs vides conservent les tags. L’écriture dans les fichiers est irréversible.
qt_images = Images
qt_files = Afficher dans le gestionnaire de fichiers
qt_toggle_lyrics = Afficher ou masquer les paroles sur le bureau
qt_invite = Code d’invitation : { $code }
qt_ok = OK
qt_created = Création : { $name }
qt_refreshing = Actualisation : { $name }
qt_remove_from = Retirer de { $name }
qt_sonic = Parcours sonore de { $name } jusqu’ici
qt_sleep = Pause après ce titre
qt_from_file = Depuis un fichier (M3U ou CSV)
qt_all_files = Tous les fichiers
qt_read = Lecture de { $path } impossible
qt_imported = Playlist importée
qt_deleted = Suppression : { $name }
qt_following = Vous suivez { $name }
qt_unfollowed = Vous ne suivez plus { $name }
qt_searching = Recherche d’une image…
qt_changed = Image modifiée
qt_removed = Image supprimée
qt_collapse = Réduire la navigation
qt_expand = Développer la navigation
qt_playlist_load = Impossible de charger cette playlist
qt_dial = Accès rapide
qt_local = Local uniquement
qt_theme_source = Source du thème
qt_themes = Thèmes Kopuz
qt_desktop = Utiliser les couleurs et polices du bureau.
qt_setup = Revoir vos choix initiaux.
qt_status = { $label }: { $value }
qt_rescan = Rechercher les titres ajoutés, modifiés ou supprimés.
qt_tray = Fermer la fenêtre laisse la musique jouer dans la zone de notification.
qt_player_size = Taille de la vue de lecture
qt_zoom = Redimensionnez la pochette, le titre et les paroles avec Ctrl+= et Ctrl+-.
qt_hypr = Uniquement sous Hyprland
qt_ipc = Ces paramètres utilisent l’IPC de Hyprland et restent masqués ailleurs.
qt_rounding = Reprendre les coins de Hyprland
qt_radius = Appliquer le rayon des fenêtres ({ $radius } px) au rechargement.
qt_accent = Utiliser la couleur de bordure comme accent
qt_border = La première couleur de general:col.active_border ({ $color }) remplace celle de la pochette.
qt_no_border = Aucune couleur lisible dans general:col.active_border.
qt_lyrics = Paroles sur le bureau
qt_overlay = Hyprland épingle la ligne même après rechargement. Les clics passent au travers.
qt_synced = Afficher les paroles synchronisées
qt_workspaces = Afficher la ligne actuelle sur chaque espace de travail.
qt_shortcuts = Raccourcis globaux
qt_bind = Copiez une ligne et attribuez-lui une touche dans Hyprland pour l’activer.
qt_enable = Activer les raccourcis globaux
qt_list = Consultez hyprctl globalshortcuts quand Kopuz fonctionne.
qt_copy_all = Tout copier
qt_colors = Couleurs du bureau
qt_write = Enregistrer les modifications dans { $path } (colors.json, colors.css, hyprland.conf, hyprland.lua).
qt_share = Partager les couleurs de Kopuz
qt_export = Exporter les couleurs du thème et de la pochette pour Waybar, Hyprlock et Hyprland.
qt_hyprland = Hyprland
qt_hyprlock = Hyprlock
qt_waybar = Waybar
qt_queue_width = Largeur de la file d’attente
qt_lyrics_width = Largeur des paroles
qt_mode = Mode
qt_no_settings = Aucun paramètre correspondant
qt_seconds = { $seconds } s
qt_additional = Autoriser un accès supplémentaire pour { $name } ?
qt_switched = Passage à { $name }
qt_current = Lecture depuis cette source
qt_account = Changer de compte
qt_free = { $size } disponibles
qt_remove = Retirer « { $name } » ?
qt_classic = Barre supérieure, volets plats et couleurs du thème.
qt_material = Material 3 Expressive
qt_expressive = Barre latérale, volets arrondis et couleurs de la pochette.
qt_lists = Listes
qt_focus = Lire le titre ciblé
qt_menu = Ouvrir le menu
qt_range = Sélectionner une plage
qt_extend = Ajouter à la sélection
qt_reset = Tout réinitialiser
qt_no_colors = Aucune couleur dans { $path }
qt_json = JSON non valide dans { $path }
qt_fonts = Polices
qt_video = Identifiant vidéo manquant
qt_selection = Sélection non valide
qt_upload = Envoi non valide
qt_method = Méthode du service inconnue : { $method }
qt_stream = Flux terminé sans réponse
qt_cache = Aucun dossier de cache
qt_apple = Apple
qt_google = Google
qt_facebook = Facebook
qt_json_format = JSON
qt_png_format = PNG

## macOS

mac_add_a_source = Ajouter une source
mac_add_and_sign_in = Ajouter et se connecter
mac_add_current_song_to_favorites = Ajouter le titre en cours aux favoris
mac_add_folders_to_this_source_in_settings = Ajoutez des dossiers à cette source dans les paramètres.
mac_add_to_jam = Ajouter à la Jam
mac_added_to_the_jam = Ajouté à la Jam
mac_address = Adresse
mac_advanced = Avancé
mac_airplay_and_sound_settings = Réglages AirPlay et son
mac_album_artwork = Pochette de l’album
mac_album_gain = Gain de l’album
mac_album_gain_for_albums_track_gain_otherwise = Gain de l’album pour les albums, du titre sinon
mac_all_folders = Tous les dossiers
mac_allow = Autoriser
mac_allow_these_permissions_for_arg1_question = Accorder ces autorisations à { $v1 } ?
mac_always_go_back = Toujours revenir en arrière
mac_artwork = Pochette
mac_autoplay = Lecture automatique
mac_channels = Canaux
mac_check_for_updates_automatically = Rechercher automatiquement les mises à jour
mac_check_now = Vérifier maintenant
mac_clear_up_next = Vider la liste À suivre
mac_connected = Connecté
mac_connecting = Connexion
mac_control = Contrôle
mac_controls_playback = Contrôle la lecture
mac_copy_link = Copier le lien
mac_delete_named_arg1_question = Supprimer « { $v1 } » ?
mac_don_t_add_what_you_play = Ne pas ajouter les écoutes à l’historique du service.
mac_edit_info = Modifier les informations
mac_end_of_song = Fin du titre
mac_everyone_controls_playback = Tout le monde contrôle la lecture
mac_exclusive_access = Accès exclusif
mac_fetch_missing_artwork_automatically = Récupérer automatiquement les pochettes manquantes
mac_follow_the_system = Suivre le système
mac_gain_for_untagged_songs = Gain des titres sans balises
mac_host_controls_playback_everyone_adds_songs = L’hôte contrôle la lecture, tout le monde ajoute des titres
mac_import_link = Importer un lien
mac_import_playlist = Importer une playlist
mac_integrations = Intégrations
mac_its_library_goes_with_it_music = Sa librairie sera aussi supprimée. Les fichiers musicaux sur le disque et les comptes du service seront conservés.
mac_keep_playing_similar_music_when_the_queue_ends = Continuez avec des titres similaires à la fin de la file.
mac_keeps_its_own_data = Conserve ses propres données
mac_kopuz_asks_github_for_the_latest_release = Kopuz demande la dernière version à GitHub.
mac_level_songs_from_streaming_services_by = Égalisez le volume perçu des titres en streaming, même sans balises.
mac_listening = Écoute
mac_loading = Chargement
mac_locked = Verrouillé
mac_match_each_track = Adapter à chaque piste
mac_moving_a_band_switches_the_preset_to_custom = Modifier une bande active le préréglage Personnalisé.
mac_network = Réseau
mac_new_playlist = Nouvelle playlist
mac_next_song = Titre suivant
mac_no_genres = Aucun genre
mac_no_music_folders = Aucun dossier musical
mac_no_source = Aucune source
mac_normalize_streamed_music = Normaliser la musique en streaming
mac_not_connected = Déconnecté
mac_not_sandboxed = Sans isolation
mac_nothing_queued = File d’attente vide
mac_only_the_host_controls_anything = Seul l’hôte peut tout contrôler
mac_optional = Facultatif
mac_overlap_the_end_of_one_song = Faites chevaucher la fin d’un titre et le début du suivant.
mac_pause_listening_history = Suspendre l’historique d’écoute
mac_play_or_pause = Lecture ou pause
mac_playback_when_signed_in = Lecture avec connexion au compte
mac_playback_when_signed_out = Lecture sans connexion au compte
mac_position = Position
mac_previous_button = Bouton Précédent
mac_previous_song = Titre précédent
mac_public_spotify_playlist_or_album_link = Lien public vers une playlist ou un album Spotify
mac_reach_the_server = Joindre le serveur
mac_reads_audio = Lit l’audio
mac_reads_music_folders = Lit les dossiers musicaux
mac_reads_your_library = Lit votre librairie
mac_reload_a_theme_file_when_it_changes = Rechargez le fichier du thème après modification.
mac_remote_access = Accès à distance
mac_remove_current_song_from_favorites = Retirer le titre en cours des favoris
mac_remove_the_selected_source = Retirer la source sélectionnée
mac_rename = Renommer
mac_repeat = Répéter
mac_rescan = Analyser à nouveau
mac_rewind_then_go_back = Repartir du début puis revenir en arrière
mac_run = Exécuter
mac_save_audio_to = Enregistrer l’audio dans
mac_service = Service
mac_session = Session
mac_setup = Configuration
mac_show_lyrics = Afficher les paroles
mac_show_up_next = Afficher À suivre
mac_shuffle_up_next = Mélanger les titres à suivre
mac_signed_out = Déconnecté
mac_skip_explicit_songs = Ignorer les titres explicites
mac_skip_the_fade_inside_an_album_and_over_silence = Évitez le fondu au sein d’un album et pendant les silences.
mac_sound = Son
mac_start_station = Démarrer une station
mac_start_station_from_current_song = Démarrer une station depuis le titre en cours
mac_status = État
mac_storage = Stockage
mac_swap_left_and_right = Inverser gauche et droite
mac_sync_with_the_server = Synchroniser avec le serveur
mac_take_the_device_for_kopuz_alone = Réservez l’appareil à Kopuz pour éviter de mélanger d’autres sons au signal.
mac_the_internet_is_unreachable_kopuz_plays = Internet est inaccessible. En attendant le retour de la connexion, Kopuz lit la musique hors ligne.
mac_timing = Synchronisation des paroles
mac_track_gain = Gain du titre
mac_transitions = Transitions
mac_up_to_date = À jour
mac_updates = Mises à jour
mac_website = Site web
mac_when_the_output_device_changes = Lors du changement de sortie audio
mac_work_offline = Travailler hors ligne
mac_you_ll_hear_less_like_this = Vous entendrez moins de titres de ce genre
