language-name = Español
is_rtl = false

settings = Ajustes
settings_layout = Navegación de ajustes
settings_layout_cd = CD
settings_layout_sidebar = Sidebar
settings_layout_topbar = Barra superior
theme_editor = Editar tema
appearance = Apariencia
language = Idioma
library = Biblioteca
playlists = Playlists
album = Álbum
release_single = Sencillo
release_ep = EP
release_audiobook = Audiobook
artist = Artista
home = Inicio
search = Buscar
favorites = Favoritos
radio = Radio
discover = Descubrir
logs = Logs
activity = Actividad
general = General
folder_required = Elige al menos una carpeta
service = Servicio: { $name }
connected = ● Conectado
disconnected = ● Desconectado
connecting = ● Conectando…
reconnect = Reconectar
remove = Eliminar
add = Agregar
add_folder = Agregar carpeta
no_music_folders = No hay carpetas de música configuradas
remote_music_folders = Carpetas de música
source_account = Cuenta
source_account_help = Cada cuenta tiene su propia biblioteca. Al cambiar, se vuelve a sincronizar.
source_accounts_failed = No se pudieron cargar las cuentas: { $error }
parent_folder = Subir
use_this_folder = Añadir esta carpeta
no_subfolders = Sin subcarpetas
loading_folders = Cargando carpetas…
folder_browse_failed = No se pudieron listar las carpetas: { $error }
add_source = Agregar fuente
connect_to_librefm = Conectar con Libre.fm
librefm_connected = Conectado a Libre.fm
server_details = Detalles del servidor
source_name = Nombre
server_url = URL del servidor
choose_service = Elegir Servicio
cancel = Cancelar
login = Iniciar sesión
logging_in = Conectando...
login_to_service = Iniciar sesión en { $service }
username = Nombre de usuario
password = Contraseña
sign_in_method = How to sign in
sign_in_with_browser = Sign in with a browser
sign_in_anonymously = Continue without signing in
sign_in_browser = Browser
sign_in_browser_auto = Predeterminado del sistema
yt_anonymous_help = Anonymous mode browses and plays public music, but has no library, no liked songs and no Discover.
soundcloud_sign_in_help = Signing in opens a browser window; kopuz keeps only the session it produces.
player_settings = Configuración del reproductor
discord_presence = Presencia de Discord
connectivity = Conectividad
integration_connect = Connect to { $name }
integration_connected = { $name } connected
integration_connecting = Connecting…
integration_browser_title = Use a signed-in browser
integration_browser_profile = { $name } ({ $browser })
integration_browser_none = No browser profiles found. Paste your token above instead.
discord_presence_paused = Mostrar estado de Discord en pausa
discord_presence_source = Mostrar la fuente multimedia en el estado de Discord
reduce_animations = Reducir animaciones
fullscreen_use_player_bar = Usar la barra del reproductor como controles en pantalla completa
cover_art_background = Portada como fondo
cover_art_darkening = Oscurecimiento de la portada
cover_art_blur = Desenfoque de la portada
custom_background = Fondo personalizado
choose_image = Elegir imagen
custom_font = Fuente personalizada
choose_font = Elegir fuente
live_theme = Matugen / Pywal (en vivo)
live_theme_file = Archivo de paleta
choose_palette = Elegir paleta
jump_to_current_song = Ir a la canción actual
hide_side_panel = Ocultar panel lateral
show_side_panel = Mostrar panel lateral
show_source_toggle = Mostrar interruptor de fuente
show_row_images = Mostrar imágenes en las filas
show_quality_column = Show audio quality
titlebar_mode = Barra de título
titlebar_custom = Personalizado (dibujado por la app)
titlebar_system = Decoraciones del sistema
titlebar_off = Sin barra de título
volume = Volumen
source = Source
sources = Sources
manage_sources = Manage sources
source_on_this_device = On this device
server = Servidor
downloader = Descargas

# UI Actions & Buttons
add_to_favorites = Agregar a Favoritos
remove_from_favorites = Eliminar de Favoritos
dont_recommend = No recomendar
add_to_queue = Agregar a la Cola
play_next = Reproducir a continuación
add_to_playlist = Agregar a Playlist
remove_from_playlist = Eliminar de Playlist
start_radio = Iniciar Radio
radio_starting = Iniciando radio…
radio_empty = No se encontraron canciones similares
radio_failed = No se pudo iniciar la radio
remove_from_queue = Quitar de la Cola
downloading = Descargando…
downloading_progress = Downloading { $done } / { $total }
more_actions_for = Más acciones para { $name }
share_musicbrainz = Compartir (MusicBrainz)
share_link_copied = Enlace de MusicBrainz copiado
delete = Borrar
delete_from_device = Borrar del dispositivo
delete_song = Eliminar canción
delete_album = Eliminar álbum
delete_playlist = Eliminar lista de reproducción
delete_folder = Eliminar carpeta
rename_playlist = Renombrar lista de reproducción
rename_folder = Renombrar carpeta
add_all_to_queue = Agregar todo a la Cola
add_all_to_playlist = Agregar todo a la playlist
select_all = Seleccionar todo
select_all_tracks = Seleccionar todas las pistas
deselect_all_tracks = Deseleccionar todas las pistas
remove_from_cache = Eliminar de caché
create = Crear
save = Guardar
enabled = Habilitado
disabled = Deshabilitado
play = Reproducir
shuffle = Aleatorio

# Navigation & Headers
tracks = Pistas
albums = Álbumes
artists = Artistas
your_library = Tu biblioteca
listening_logs = Registros de escucha
browse_genres = Explorar géneros
top_artists = Principales artistas
new_releases = Nuevos lanzamientos

# Navigation Buttons
up_next = Siguiente

lyrics = Letra
track_version = Versión
track_version_song = Canción
track_version_video = Vídeo
music_video = Videoclip

# Player/Media
loading_lyrics = Cargando letra...
lyrics_not_found = Letra no encontrada
instrumental_break = Instrumental
no_previous_songs = No hay canciones anteriores
playlist_tracks_added =
    { $count ->
        [one] Added { $count } track to { $playlist }
       *[other] Added { $count } tracks to { $playlist }
    }
playlist_already_holds = { $playlist } already has these tracks
playlist_track_count =
    { $count ->
        [one] { $count } pista
       *[other] { $count } pistas
    }
playlist_folder_count =
    { $count ->
        [one] { $count } playlist
       *[other] { $count } playlists
    }
playlists_synced_count =
    { $count ->
        [one] { $count } playlist sincronizada
       *[other] { $count } playlists sincronizadas
    }
playlists_loading_tracks = Cargando pistas — playlists { $done } / { $count } (quedan { $remaining })
music_playlist_count =
    { $count ->
        [one] Música • { $count } pista
       *[other] Música • { $count } pistas
    }
showcase_song_count =
    { $count ->
        [one] { $count } canción
       *[other] { $count } canciones
    }

# Modal Titles
add_playlist = Agregar playlist
create_new_playlist = Crear nueva playlist
playlist_name_placeholder = Nombre de la playlist
playlist_name_input = Nombre de la Playlist
browser_sign_in_needs_host = El inicio de sesión en el navegador necesita acceso al sistema anfitrión. Ejecuta el comando de abajo y reinicia kopuz.
browser_playback_needs_host = La reproducción se ejecuta en un navegador del sistema anfitrión, al que este Flatpak aún no puede acceder. Ejecuta el comando de abajo y reinicia kopuz.
experimental = experimental
sponsored = sponsored
copy = Copy
media_server = Servidor multimedia
saved_servers = Servidores guardados
switch_to_server = Cambiar
active_server = Activo
no_saved_servers = No hay servidores guardados
jellyfin = Jellyfin
subsonic = Subsonic
custom_manual = Personalizado (API manual)
server_name_optional = Nombre del servidor (opcional)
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
change = Cambiar
heart_track_to_add = Dale corazón a una pista mientras se reproduce para agregarla aquí.
heart_track_to_add_server = Dale corazón a una pista mientras se reproduce para agregarla aquí y sincronizarla con tu servidor.

# Search & Placeholders
search_placeholder = Buscar artistas, álbumes o pistas...
quick_search_placeholder = Escribe para buscar, Enter para reproducir…
no_results_found = No se encontraron resultados para "{ $query }"
listenbrainz_token_placeholder = Introduce tu token de ListenBrainz

# Empty States
album_not_found = Álbum no encontrado
artist_not_found = Artista no encontrado
artist_load_failed = No se pudo cargar este artista: { $error }
playlist_not_found = Playlist no encontrada
no_playlists_found = No hay playlists encontradas
playlist_folder_missing = This folder no longer exists.
no_playlists_yet = Todavía no hay playlists. ¡Agrega canciones de tu biblioteca!
add_music_to_get_started = Agrega música para empezar

# Data Labels
title = Título
time = Tiempo
genre = Género
plays = Reproducciones
track_count =
    { $count ->
        [one] { $count } pista
       *[other] { $count } pistas
    }
album_count =
    { $count ->
        [one] { $count } álbum
       *[other] { $count } álbumes
    }
artist_count =
    { $count ->
        [one] { $count } artista
       *[other] { $count } artistas
    }
songs = canciones
min = min

# Error Messages
invalid_server_url = URL de servidor no válida
server_name_required = El nombre del servidor es obligatorio
username_and_password_required = Se requiere nombre de usuario y contraseña
login_failed = Fallo al iniciar sesión: { $error }
apple_music_storefront_required = Introduce un ID de tienda de Apple Music.
apple_music_token_required = Introduce tu media-user-token de Apple Music o inicia sesión en el navegador.
spotify_client_id_required = Introduce el Client ID de tu app de Spotify (créala en developer.spotify.com).
signin_failed = Error al iniciar sesión: { $error }
error_server_not_configured = Servidor no configurado o credenciales faltantes
error_fetch_songs = Fallo al obtener canciones para el álbum '{ $album_id }': { $error }
unsupported_provider = { $service } está configurado, pero esta página aún no está disponible para ese proveedor
unsupported_provider_desc = La navegación específica del proveedor para { $service } se agregará a través de la nueva abstracción de servidor

# Additional Keys
no_genres_found = No hay géneros encontrados en tu biblioteca.
jump_back_in = Seguir escuchando
by_artist = Por
by_artist_full = Por { $artist }
start_listening = Empezar a escuchar
listen_now = Escuchar ahora
no_albums_found = No hay álbumes encontrados en tu biblioteca.
no_favorites = Todavía no hay favoritos.
no_tracks_found = No se encontraron pistas.
unknown_artist = Artista desconocido
unknown_album = Álbum desconocido
unknown_title = Título desconocido
unknown_genre = Desconocido
no_tracks_in_library = No hay pistas encontradas en tu biblioteca.
no_songs_here = No hay canciones aquí.
syncing_with_server = Sincronizando con el servidor...
yt_syncing_progress =
    { $count ->
        [one] Sincronizando — { $count } pista cargada
       *[other] Sincronizando — { $count } pistas cargadas
    }
yt_synced_total =
    { $count ->
        [one] { $count } pista favorita sincronizada
       *[other] { $count } pistas favoritas sincronizadas
    }
refreshing_everything = Reading everything again
refresh = Actualizar
most_played_tracks = Tus pistas más reproducidas.
no_more_songs = No hay más canciones en cola
server_playlist = Playlist del servidor
folder_playlists = Playlists de carpetas
folder_playlist = Carpeta
featured_album = Álbum destacado
minimize = Minimizar
restore_window = Restore window
maximize = Maximizar
close = Cerrar
mini_player = Reproductor mini
restore_full_player = Restaurar reproductor completo
shuffle_on = Aleatorio: Sí
shuffle_off = Aleatorio: No
repeat_off = Repetición: No
repeat_queue = Repetición: Cola
repeat_track = Repetición: Pista
rescan_library = Re-escanear biblioteca
refresh_music_library = Refrescar biblioteca de música
listenbrainz = ListenBrainz
librefm = Libre.fm
enable_tracing = Activar rastreo de rendimiento
tracing_warning = Añade sobrecarga y agranda el archivo de rastreo; surte efecto tras reiniciar.
export_logs = Exportar logs
open_logs_folder = Abrir carpeta de logs
album_art_gradient = Degradado de la carátula
default_theme = Tema predeterminado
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
new_theme = Nuevo tema
theme_name = Nombre del tema
my_custom_theme = Mi Tema Personalizado
theme_group_dynamic = Dinámico
theme_group_dark = Oscuro
theme_group_light = Claro
theme_group_custom = Personalizado
colors = Colores
preview = Previsualización
save_theme = Guardar tema
track_title = Título de la pista

# Color Labels
bg = Fondo
raised = Superficie elevada
surface = Superficie
text = Texto
text-muted = Texto atenuado
accent = Acento
accent-soft = Acento Suave
accent-alt = Acento Alternativo
accent-deep = Acento Profundo
highlight = Resalte
highlight-dark = Resalte Oscuro
progress = Progreso
danger = Peligro
equalizer = Ecualizador
eq_preset = Preajuste
eq_preamp = Preamplificación
eq_preamp_desc = Margen antes de la curva del ecualizador
eq_graph_hint = Ajustar una banda cambia el preajuste a Personalizado.
eq_preset_flat = Plano
eq_preset_bass_boost = Refuerzo de graves
eq_preset_treble_boost = Refuerzo de agudos
eq_preset_vocal_boost = Refuerzo vocal
eq_preset_loudness = Sonoridad
eq_preset_custom = Personalizado
replay_gain = Normalización de volumen
replay_gain_mode_off = Desactivada
replay_gain_mode_track = Pista
replay_gain_mode_album = Álbum
replay_gain_mode_auto = Automática
replay_gain_prevent_clipping = Evitar saturación
replay_gain_preamp = Preamplificación
replay_gain_fallback = Ganancia predeterminada
replay_gain_youtube_loudness = Normalizar YouTube Music
move_to_folder = Mover a la carpeta
no_folders_yet = Aún no hay carpetas.
folder_name = Nombre de la carpeta...
new_folder = Nueva carpeta
remove_from_folder = Quitar de la carpeta
back_behavior = Comportamiento del botón atrás
back_behavior_rewind = REBOBINAR → ANTERIOR
back_behavior_always_prev = SIEMPRE ANTERIOR

downloader_title = Descargas
downloader_subtitle = YouTube · YouTube Music
downloader_options = Opciones
downloader_url_placeholder = Título, artista o álbum, o pega un enlace…
downloader_download = Descargar
downloader_output_dir_placeholder = Directorio de salida (por defecto la carpeta de música)
downloader_pick_folder = Elegir carpeta
downloader_clear_history = Borrar historial
downloader_empty_state = Busca una canción para empezar, o pega un enlace de YouTube
downloader_section_embed = Incrustar en el archivo
downloader_section_write = Escribir archivos separados
downloader_section_behavior = Comportamiento
downloader_embed_metadata = Incrustar metadatos
downloader_embed_thumbnail = Incrustar miniatura
downloader_write_thumbnail = Escribir miniatura
downloader_organize_by_album = Organizar por álbum
downloader_overwrite_existing = Sobrescribir archivos existentes
downloader_format_best_audio = Mejor Audio
downloader_format_mp3 = MP3
downloader_format_flac = FLAC
downloader_format_opus = OPUS
downloader_format_wav = WAV
downloader_needs_ffmpeg = Requiere ffmpeg
downloader_status_downloading = { $percent }%
downloader_status_processing = Procesando…
downloader_status_completed = Completado
downloader_status_failed = Failed
downloader_status_waiting = Esperando…

channel_mode = Modo de canal
channel_mode_stereo = Estéreo
channel_mode_mono = Mono
channel_mode_left_only = Solo izquierdo
channel_mode_right_only = Solo derecho
channel_mode_swap_left_right = Intercambiar I/D
device_change_behavior = Al cambiar el dispositivo de salida
device_change_resume = Seguir reproduciendo
device_change_pause = Pausar
sample_rate_mode = Frecuencia de muestreo de salida
sample_rate_mode_system = Seguir al sistema
sample_rate_mode_source = Igualar a la pista
settings_group_streaming = Streaming
stream_quality = Calidad de streaming
stream_quality_low = Baja
stream_quality_normal = Normal
stream_quality_high = Alta
autoplay_radio = Reproducir una radio cuando termine la cola
skip_explicit = Omitir pistas explícitas
pause_watch_history = Pausar el historial de reproducciones

crossfade = Fundido cruzado
crossfade_off = Apagado

continue_listening = Seguir escuchando
music = Música
made_for_you = Hecho para ti
recently_added = Añadido recientemente
customize_home = Personalizar inicio
customize_sidebar = Personalizar barra lateral…
artist_about = Acerca de
interface_sidebar = Barra lateral
done_editing = Listo
reset_section = Reset { $section }
reset_section_confirm = Put every { $section } setting back to its default?
reset_home = Restablecer
hide_section = Ocultar
show_section = Mostrar
move_up = Mover arriba
move_down = Mover abajo
home_section_catalog = Recomendaciones
home_section_hero = Destacado
home_section_continue_listening = Seguir escuchando
home_section_listen_now = Escuchar ahora
home_section_top_artists = Artistas destacados
home_section_new_releases = Lanzamientos nuevos
home_section_made_for_you = Hecho para ti
home_section_recently_added = Añadido recientemente
home_section_playlists = Listas
layout_cards = Tarjetas
layout_list = Lista
listen_now_layout = Diseño
ui_style = Estilo de interfaz
ui_normal = Normal
ui_vaxry = Vaxry
ui_material3 = Material 3
system_colors = Colores del sistema
player_bar_position = Posición de la barra del reproductor
position_bottom = Abajo
position_top = Arriba

metadata_read_failed = Could not load track metadata
metadata = Metadatos
auto_fetch_covers = Obtener portadas automáticamente
prefer_local_lyrics = Preferir letras locales (.lrc / incrustadas, sin recurso en línea)
romanize_lyrics = Romanizar letras
prefer_word_synced_lyrics = Look for word-synced lyrics
lyrics_depth_blur = Difuminar las líneas de la letra según su distancia a la línea activa
lyrics_depth_blur_strength = Intensidad del desenfoque de la letra
lyrics_offset = Desfase de la letra
lyrics_offset_auto = Determinar el desfase de la letra automáticamente
cover_fetch_strategy = Estrategia de obtención de portadas
musicbrainz_first = MusicBrainz primero
musicbrainz_only = Solo MusicBrainz
remove_cover = Eliminar portada

# Radio Page
radio_filter_stations = Filtrar estaciones…
radio_search_stations = Buscar estaciones…
radio_selected = Selección
radio_top_stations = Estaciones populares
radio_search_results = Resultados de búsqueda
radio_powered_by = Con tecnología de radio-browser.info
radio_loading_stations = Cargando estaciones…
radio_search_failed = No se pudo conectar con radio-browser.info
radio_subtitle = Sintoniza transmisiones de radio por internet en vivo
radio_no_stations_match = Ninguna estación coincide con tu búsqueda
radio_station_col = Estación
radio_description_col = Descripción
radio_streams_col = Transmisiones
radio_listen_moe_desc = Música pop coreana y anime, 24/7.
radio_j1_desc = Éxitos actuales y canciones clásicas de Japón.
radio_doujinstyle_desc = Música doujin, bandas sonoras de videojuegos y más.
radio_vocaloid_desc = Éxitos de Vocaloid de Japón. ¡Tocamos de todo!
radio_asiadreamradio_desc = El corazón de la música J-Pop - J-Pop, J-Rock, J-HipHop, J-Jazz, clásicos.
radio_live_stream = Transmisión en vivo

auto_check_updates = Buscar actualizaciones automáticamente
minimize_to_tray = Minimizar a la bandeja del sistema
update_available = Actualización disponible
update_banner_message = Kopuz { $version } está disponible.
view_release = Ver lanzamiento
update_install = Actualizar y reiniciar
update_downloading = Descargando Kopuz { $version }…
update_restarting = Reiniciando para terminar la actualización…
update_failed = No se pudo instalar Kopuz { $version }.
update_retry = Reintentar

volume_scroll_step = Paso de desplazamiento del volumen

# Radio Registries
radio_registry_url_placeholder = URL o ruta local a index.json
add_radio_registry = Añadir Registro de Radio
radio_default_registry = Registro Predeterminado

radio_registry_empty_path = La ruta del registro no puede estar vacía
radio_registry_exists = El registro ya existe
radio_registry_import_failed = Error al importar el registro: { $error }
radio_registry_enable_failed = Error al habilitar el registro: { $error }
radio_registries_active = { $enabled_count }/{ $total } activos
radio_registries_empty = No hay registros configurados
offline_downloads = Descargas sin conexión
download_quality = Calidad de descarga
saving = Guardando...
discover_more_failed = Couldn't load more results
discover_more_loading = Cargando más…
discover_failed = No se pudo cargar Descubrir: { $error }
discover_show_all = Ver todo
catalog_page_explore = Explorar
catalog_page_charts = Listas
catalog_page_moods = Estados de ánimo y géneros
catalog_page_podcasts = Pódcasts
catalog_page_library_songs = Tus canciones
catalog_page_library_albums = Tus álbumes
catalog_page_library_artists = Tus artistas
catalog_page_subscriptions = Suscripciones
catalog_page_library_podcasts = Tus pódcasts
catalog_page_uploads = Subidas
catalog_page_history = Historial
search_filter_all = Todo
search_filter_songs = Canciones
search_filter_videos = Vídeos
search_filter_community_playlists = Listas de la comunidad
search_filter_featured_playlists = Listas destacadas
search_filter_episodes = Episodios
search_filter_profiles = Perfiles
discover_show_more = Mostrar más
discover_scroll_back = Desplazar hacia atrás
discover_scroll_forward = Desplazar hacia adelante
catalog_page_empty = Aún no hay nada aquí
search_prompt = Busca canciones, álbumes, artistas y más
search_showing_results_for = Mostrando resultados de “{ $query }”
catalog_like = Me gusta
catalog_unlike = Quitar me gusta
catalog_dislike = No me gusta
catalog_undislike = Quitar no me gusta
catalog_save = Guardar en la biblioteca
catalog_unsave = Quitar de la biblioteca
catalog_follow = Seguir
catalog_unfollow = Dejar de seguir
catalog_following = Siguiendo
catalog_remove_history = Quitar del historial
playlist_edit_details = Editar detalles
playlist_description = Descripción
playlist_privacy = Quién puede verla
playlist_privacy_public = Pública
playlist_privacy_unlisted = No listada
playlist_privacy_private = Privada
playlist_delete_title = ¿Eliminar esta lista?
playlist_delete_body = “{ $name }” se eliminará de { $service } para siempre.
playlist_unsave_title = ¿Quitar de tu biblioteca?
playlist_unsave_body = “{ $name }” sale de tu biblioteca de { $service }. La lista sigue en { $service }.
source_anon_playlists = Inicia sesión en YouTube Music para ver tus listas de reproducción.
source_anon_favorites = Inicia sesión en YouTube Music para ver tus canciones marcadas.
source_anon_discover = Inicia sesión en YouTube Music para explorar Descubrir.
artist_none_selected = Ningún artista seleccionado

# Metadata Viewer / Editor
view_metadata = Ver metadatos
edit_metadata = Editar metadatos
edit = Editar
track_number = N.º de pista
disc_number = N.º de disco
disc_heading = Disco { $number }
duration = Duración
sample_rate = Frecuencia de muestreo
bitrate = Tasa de bits
bitrate_kbps = { $kbps } kbps
bit_depth_bits = { $bits }-bit
sample_rate_khz = { $khz } kHz
duration_hours_minutes = { $hours } hr { $minutes } min
duration_minutes = { $minutes } min
bit_depth = Bit depth
musicbrainz_release = Lanzamiento de MusicBrainz
musicbrainz_recording = Grabación de MusicBrainz
musicbrainz_track = Pista de MusicBrainz
path = Ruta
add_photo = Añadir foto
change_photo = Cambiar foto
remove_photo = Quitar foto
metadata_edit_warning = Los campos vacíos eliminan esa etiqueta. Se escribe directamente en el archivo, sin deshacer.

sort_by = Ordenar por
sort_then = luego
sort_none = Sin ordenar
sort_add_criterion = Añadir criterio
sort_remove = Eliminar
sort_ascending = Ascendente
sort_descending = Descendente
sort_field_title = Título
sort_field_artist = Artista
sort_field_year = Año
sort_field_genre = Género
sort_field_album = Álbum
sort_field_duration = Duración
sort_field_date_added = Fecha de adición
sort_field_last_played = Última reproducción
sort_field_name = Nombre
sort_field_tracks = Pistas
sort_field_albums = Álbumes
view_grid = Vista de cuadrícula
view_list = Vista de lista
spotify_soloist_key = Spotify Soloist API key
spotify_soloist_help = Optional. Enter a personal key and Kopuz will download Soloist from Spotify if needed. Leave blank to use a running Soloist instance or the browser. https://developer.spotify.com/dashboard/soloist
spotify_library_step = 1. Connect your library
spotify_player_step = 2. Set up playback
spotify_player = Spotify player
spotify_player_auto = Automatic (prefer Soloist)
spotify_browser_only = Browser only
spotify_pairing_title = Waiting for Spotify pairing
spotify_pairing = Open Spotify on the same network and choose Kopuz from the device list. Your track will start automatically.
spotify_connect_device = Dispositivo de reproducción de Spotify
spotify_connect_device_other = Otro dispositivo
spotify_connect_device_this = Esta aplicación
external_play_on = Reproducir en
external_this_app = kopuz (esta aplicación)
prefer_active_device = Playback device
prefer_active_device_help = When another device is already playing, take it over instead of starting playback here.
settings_managed_notice = Algunos ajustes vienen de un archivo de ajustes que la aplicación no puede escribir (de solo lectura o gestionado por Nix/hjem) y no se pueden cambiar aquí.
setting_managed_by_system = Gestionado por la configuración del sistema
settings_dropin_notice = Algunos ajustes están definidos por archivos adicionales y no se pueden cambiar aquí.
settings_env_notice = Algunos ajustes están definidos por variables de entorno KOPUZ_CONFIG_* y no se pueden cambiar aquí.
setting_locked_by_file = Definido por { $path }
setting_locked_by_dropin = Definido por el archivo adicional { $path }
setting_locked_by_env = Definido por { $var }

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
download_offline = Descargar sin Conexión
go_to_album = Ir al Álbum
go_to_artist = Ir al Artista
new_playlist_name = New playlist name
playlist_name_required = Playlist name is required
remove_download = Quitar Descarga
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
link_unknown = No se puede abrir este enlace
explicit = Explícito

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
go_back = Atrás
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
metadata_date_invalid = Usa AAAA, AAAA-MM o AAAA-MM-DD, o déjalo vacío para eliminar la etiqueta.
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
smart_crossfade = Fundido inteligente
smart_crossfade_description = Reproduce las pistas de un álbum sin fundido y empieza a fundir donde termina la música y no tras su silencio.
volume_scroll_step_description = How far one scroll over the volume control moves it.
channel_mode_description = Remap the output channels, for one speaker or a broken headphone.
device_change_behavior_description = What playback does when the audio output device changes.
sample_rate_mode_description = Convertir a la frecuencia del sistema, seguir la de cada pista o mantener una fija.
equalizer_description = A gain curve applied to everything that plays.
enable_tracing_description = Write a performance trace for diagnosing slowness.
language_auto = System default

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
undo = Deshacer
quit = Quit
menu_hide = Hide { $app }
menu_hide_others = Hide Others
menu_show_all = Show All
menu_services = Services
menu_quit = Quit { $app }
menu_window = Window
menu_zoom = Zoom
menu_toggle_full_screen = Toggle Full Screen
redo = Rehacer
cut = Cut
paste = Paste
scanning_library = Scanning library…
network_offline_banner = Sin conexión a internet — se cambió al modo sin conexión
network_online_banner = De nuevo en línea — se cambió al modo servidor
keep_server_mode = Mantener el modo servidor
tray_show_hide = Mostrar / Ocultar Kopuz
tray_quit = Salir de Kopuz
tray_unavailable_title = Icono de bandeja no disponible
tray_unavailable_message = Bandeja del sistema no disponible: no se encontró la biblioteca appindicator. Instala libayatana-appindicator (Debian/Ubuntu/Arch) o libappindicator-gtk3 (Fedora). Al cerrar la ventana se saldrá de la aplicación en lugar de minimizarla a la bandeja.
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
queue_replaced = Cola reemplazada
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
library_column_rating = Valoración
rate_stars =
    { $count ->
        [one] Valorar con { $count } estrella
       *[other] Valorar con { $count } estrellas
    }
clear_rating = Borrar valoración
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

settings_group_playback = Reproducción
settings_group_services = Servicios
settings_group_theme = Tema
settings_group_background = Fondo
settings_group_interface = Interfaz
settings_group_output = Salida
settings_group_loudness = Volumen
browse = Explorar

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

browser_sessions_heading = Sesión ya iniciada
browser_sessions_checking = Comprobando tus navegadores…
browser_session_name = { $browser } · { $profile }
browser_session_use = Usar
browser_session_importing = Iniciando sesión…
browser_session_help = Kopuz copia la sesión del perfil de navegador que elijas. El navegador puede seguir abierto.

playback_error_session_expired = Tu sesión de { $source } ha caducado. Inicia sesión de nuevo para seguir reproduciendo.
playback_error_challenged = { $source } quiere comprobar que no eres un bot. Espera unos minutos e inténtalo de nuevo.
playback_error_refused = { $source } se negó a reproducir esta pista. Tu sesión está bien: el problema está en { $source } y suele resolverse solo.
playback_error_unreachable = No se pudo conectar con { $source }. Revisa tu conexión e inténtalo de nuevo.
playback_error_unavailable = { $source } no puede reproducir esta pista. Puede que se haya eliminado, hecho privada o bloqueado en tu región.
playback_sign_in_again = Iniciar sesión de nuevo
playback_try_again = Reintentar
playback_skip = Saltar pista
playback_copy_details = Copiar detalles
playback_details_copied = Detalles copiados
source_signed_out = ● Sesión cerrada
source_not_responding = ● Sin respuesta
connection_test = Probar conexión
connection_testing = Probando…
connection_test_failed = No se pudo ejecutar la prueba: { $error }
connection_copy_report = Copiar informe
connection_report_copied = Informe copiado
connection_step_reach = Servicio accesible
connection_step_session = Inicio de sesión aceptado
connection_step_signed_in_playback = Se reproduce con tu cuenta
connection_step_anonymous_playback = Se reproduce sin cuenta
connection_step_playback_token = Token de reproducción
connection_step_passed = Correcto
connection_step_failed = Fallido
connection_step_skipped = Omitido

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
discord_presence_upload_cover = Subir portadas que Discord no puede ver
discord_presence_upload_cover_help = Cuando MusicBrainz o iTunes no encuentran la portada de una canción, se usa la suya (incrustada en el archivo local, guardada junto a él, o la de tu propio servidor o recurso compartido de red): se reduce y se sube a un alojamiento temporal de imágenes por un día para que Discord la muestre. La imagen sale de tu equipo.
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
exclusive_output = Modo exclusivo
exclusive_output_description = Reproduce directamente en el dispositivo elegido, a la frecuencia propia de cada pista y sin la mezcla del sistema. Mientras tanto, nada más puede sonar en él. En Linux con PipeWire, libera antes la tarjeta con pw-reserve.
pin_to_sidebar = Fijar en la barra lateral
unpin_from_sidebar = Quitar de la barra lateral
pinned = Fijados
pinned_playlist = Lista de reproducción
pinned_folder = Carpeta
interface_lyrics_size = Tamaño de la letra
interface_lyrics_size_description = Qué tan grande se muestra la letra en el reproductor.
sleep_timer_off = Desactivado
sleep_timer_minutes = { $count } minutos
sleep_timer_end_of_track = Al terminar la canción
sleep_timer_left = Se detiene en { $minutes } min
export_m3u = Exportar como M3U
playlist_exported = Se guardaron { $count } canciones en el archivo.
interface_notifications_track = Reproduciendo ahora
interface_notifications_track_description = Avisa qué canción empezó al cambiar de pista.
interface_notifications_track_in_app = En la app
interface_notifications_track_desktop = Notificación del escritorio
player_on_other_display = Reproductor en la otra pantalla
import_playlist_link = Importar enlace de lista de Spotify
listening_day = 24 horas
listening_week = 7 días
listening_month = 30 días
listening_year = Año
listening_all_time = Siempre
listening_minutes = { $count } min
listening_hours = { $hours } horas
listening_top_artists = Artistas más escuchados
listening_top_albums = Álbumes más escuchados
interface_panel_show_pins = Mostrar fijados
interface_panel_show_playlists = Mostrar listas
interface_panel_playlist_covers = Mostrar portadas de las listas
interface_panel_no_pins = Aún no hay nada fijado. Haz clic derecho en un álbum, artista o lista y elige Fijar en la barra lateral.
interface_nav_controls_up_top = Controles arriba
interface_nav_controls_up_top_description = Pon atrás, adelante, buscar y los botones de estado en una barra fina arriba, y deja la barra lateral para los lugares.
toggle_sidebar = Mostrar u ocultar la barra lateral
listening_nothing_yet = Aún no se reprodujo nada en este periodo. Las reproducciones cuentan desde esta versión.
duplicate = Duplicar
export = Exportar
import = Importar
theme_exported = Tema guardado en un archivo.
theme_copy_of = Copia de { $name }
theme_import_failed = No se pudo leer el tema: { $error }
interface_player_tray_lyrics = Letra en la bandeja
interface_player_tray_lyrics_description = Muestra la línea que se canta como título y descripción del icono de la bandeja. En macOS aparece en la barra de menús. Requiere el icono de la bandeja.
interface_page_width = Ancho de página
interface_page_width_description = Cuánto se ensanchan las páginas en una ventana grande antes de centrarse.
interface_page_width_standard = Estándar
interface_page_width_wide = Ancho
interface_page_width_full = Ancho completo
similar_artists = Artistas similares
interface_similar_artists = Artistas similares en las páginas de artista
interface_similar_artists_description = Pregunta a MusicBrainz y ListenBrainz qué escuchan los oyentes junto a un artista. Se les envía el nombre del artista.
interface_panel_side = Lado
interface_panel_side_description = En qué lado de la página va la columna de listas.
interface_queue_side = Lado de la columna de cola y letra
interface_queue_side_description = En qué lado de la página se abre la columna de cola y letra.
artist_info_link = Más sobre este artista
radio_from_server = De tu servidor
radio_metadata_basis = AudioMuse aún no conoce estas canciones, así que esta radio se guía por las etiquetas y Last.fm.
mix_from_queue = Mezcla desde la cola
sonic_path_start = Iniciar ruta sonora aquí
sonic_path_end = Ruta sonora hasta aquí
sonic_path_marked = La ruta sonora empieza aquí. Elige «Ruta sonora hasta aquí» en otra canción.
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
jam_link_confirm = Un enlace te invita al Jam { $code }. Kopuz reproducirá lo que suene en ese Jam.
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
        [one] Se quitó { $count } canción de la lista de reproducción
       *[other] Se quitaron { $count } canciones de la lista de reproducción
    }
playlist_track_move_up = Subir la canción en la lista de reproducción
playlist_track_move_down = Bajar la canción en la lista de reproducción
panel_move_up = Subir en la barra lateral
panel_move_down = Bajar en la barra lateral
panel_reset_order = Restablecer el orden de la barra lateral
panel_order_reset = Orden de la barra lateral restablecido
switch_to_source = Cambiar a { $source }
delete_from_disk = Eliminar del disco
remove_from_library = Quitar de la biblioteca
delete_tracks_disk_body =
    { $count ->
        [one] «{ $name }» se eliminará del disco. No se puede deshacer.
       *[other] Se eliminarán { $count } canciones del disco. No se puede deshacer.
    }
delete_tracks_library_body =
    { $count ->
        [one] «{ $name }» se quitará de tu biblioteca.
       *[other] Se quitarán { $count } canciones de tu biblioteca.
    }
album_delete_disk_body = «{ $name }» y sus canciones se eliminarán del disco. No se puede deshacer.
album_delete_cache_body = «{ $name }» se quitará de la caché.
playlist_delete_local_body = «{ $name }» se eliminará. Sus canciones se quedan en tu biblioteca.
folder_delete_body = La carpeta «{ $name }» se eliminará. Las listas de reproducción que contiene se conservan.
shortcuts_reassign = Usarlo aquí en su lugar

# Shared components
unmute = Activar sonido
step_down = Disminuir
step_up = Aumentar
seek_position = Posición de reproducción
form_discard_title = ¿Descartar los cambios?
form_discard_body = Se perderán los cambios sin guardar.
color_invalid = Introduce un color en formato #rrggbb.
remove_cover_body = Se quitará la imagen actual.
radio_live = En vivo
radio_connecting = Conectando…
radio_no_streams = Esta emisora no tiene streams
radio_pin = Añadir a la selección
radio_unpin = Quitar de la selección
radio_more_streams = Mostrar los { $count } streams
radio_fewer_streams = Mostrar menos streams
column_move_left = Mover { $column } a la izquierda
column_move_right = Mover { $column } a la derecha

# Pages: home, library, playlists, radio
reset_home_confirm = ¿Devolver cada sección de Inicio a su lugar y volver a mostrar las ocultas?
hero_shorter = Hacer más bajo el álbum destacado
hero_taller = Hacer más alto el álbum destacado
for_you_failed = No se pudo cargar tu mezcla
source_signed_out_discover = Inicia sesión en { $source } para explorar Descubrir.
server_playlist_detail = Lista de reproducción del servidor · { $detail }
cd_rip_hide = Ocultar
cd_rip_runs_on = La extracción continúa en segundo plano.
playlist_tracks_unavailable = Estas canciones todavía no están en tu biblioteca
playlist_tracks_unavailable_detail = Aparecerán cuando la biblioteca se haya sincronizado.
playlist_folder_empty = Esta carpeta está vacía
playlist_folder_empty_detail = Mueve aquí una lista de reproducción desde su menú.
radio_no_stations = No hay emisoras disponibles en este momento
radio_showing_top = Top { $count }
radio_selected_hidden =
    { $count ->
        [one] { $count } emisora seleccionada oculta por tu búsqueda
       *[other] { $count } emisoras seleccionadas ocultas por tu búsqueda
    }

# Pages: settings, onboarding, lyrics, metadata
settings_locked_count =
    { $count ->
        [one] { $count } ajuste está fijado fuera de la app y no se puede cambiar aquí.
       *[other] { $count } ajustes están fijados fuera de la app y no se pueden cambiar aquí.
    }
theme_delete_body = «{ $name }» se eliminará para siempre.
theme_delete_in_use_body = «{ $name }» se eliminará para siempre y Kopuz vuelve al tema predeterminado.
theme_name_required = Ponle un nombre al tema antes de guardarlo.
theme_contrast_low = El texto es difícil de leer sobre este fondo (contraste { $ratio }:1, busca 4,5:1).
custom_font_overridden = No se usa: en su lugar está la fuente de interfaz { $font } en Interfaz.
reduce_animations_overrides_motion = Mientras esto esté activado, el ajuste Movimiento de Interfaz no tiene efecto.
interface_motion_overridden = «Reducir animaciones» está activado en Apariencia, así que el movimiento sigue desactivado.
interface_font_overrides_file = Se usa esta familia en lugar del archivo de fuente personalizado elegido en Apariencia.
eq_applies_when_on = Activa el ecualizador para oír estos cambios.
logs_open_failed = No se pudo abrir la carpeta de registros: { $error }
logs_export_failed = No se pudieron exportar los registros: { $error }
logs_exported = Registros exportados.
plugin_remove_body = { $name } se quita de Kopuz. Las fuentes y las integraciones que añadió dejan de funcionar.
source_delete_body = «{ $name }» y su inicio de sesión se eliminan, y sus canciones salen de tu biblioteca.
folder_removed = Se quitó { $folder } de esta fuente.
radio_registry_removed = Se quitó { $url }.
radio_registry_enabled = { $url } está activado.
radio_registry_url = URL del registro
username_required = Introduce tu nombre de usuario.
password_required = Introduce tu contraseña.
music_upload_read_failed = No se pudo leer el archivo: { $error }
lyrics_load_failed = No se pudo cargar la letra
lyrics_idle = La letra se muestra aquí cuando suena una canción.
onboarding_connect_slow = Esto tarda más de lo habitual. Revisa la dirección o inténtalo de nuevo.
onboarding_skip_hint = Puedes volver a ejecutar la configuración desde Ajustes, General.
onboarding_source_removed = Se quitó { $name }.
onboarding_ready_no_source = Puedes añadir música en cualquier momento desde Ajustes, Biblioteca.
onboarding_ready_title = Configuración completada
palette_search_failed = No se pudo buscar
downloads_status = Descargas: { $pending } en cola, { $failed } fallidas
metadata_batch_progress = Guardando { $done } de { $total }…
metadata_batch_saved =
    { $count ->
        [one] Se actualizó { $count } canción.
       *[other] Se actualizaron { $count } canciones.
    }
cover_read_failed = No se pudo leer la imagen: { $error }
more_options = Más opciones
folder_name_required = El nombre de la carpeta es obligatorio
playlist_link_required = Pega un enlace de playlist
prompt_answer_required = Introduce una respuesta
onboarding_connect_slow_no_address = Esto tarda más de lo habitual. Inténtalo de nuevo en un momento.
listening_show_stats = Mostrar estadísticas de escucha
listening_hide_stats = Ocultar estadísticas de escucha

marketplace = Tienda
marketplace_themes = Temas
marketplace_themes_description = Explora e instala temas compartidos por la comunidad.
marketplace_themes_empty = Aún no hay temas de la comunidad. Comparte el tuyo desde Apariencia en Ajustes.
marketplace_themes_unreachable = No se pudo conectar con la tienda de temas: { $error }
marketplace_theme_apply = Aplicar
marketplace_theme_active = Activo
marketplace_theme_open_editor = Abrir editor de temas
theme_share_marketplace = Compartir en la tienda
theme_share_author = Autor
theme_share_author_placeholder = Tu nombre o alias
theme_share_author_required = Introduce un nombre de autor antes de publicar.
theme_share_description = Descripción
theme_share_description_placeholder = Descripción breve (opcional)
theme_share_publish = Publicar
theme_share_published = Tema publicado en la tienda.
theme_quick_start = Inicio rápido
theme_from_preset = Empezar desde plantilla
theme_seed_color = Color base
theme_generate = Generar
theme_from_image = Desde imagen
theme_from_cover = Desde pista actual
theme_image_failed = No se pudieron extraer colores de esa imagen.
theme_live_preview = Vista previa en vivo
theme_reset = Restablecer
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
phone_colors = Colores del teléfono
album_colors = Colores del álbum
ui_style_kopuz = Kopuz
ui_style_kopuz_description = The desktop app's themes, with flatter corners and calmer motion.
theme_mode_system = Sistema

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
scrobble_threshold = Umbral de scrobble
scrobble_threshold_help = Porcentaje mínimo de una pista que debe sonar antes de que los scrobblers externos la envíen.
scrobble_four_minute_rule = Regla de los 4 minutos
scrobble_four_minute_rule_help = Hacer scrobble de las pistas de más de 4 minutos cuando hayan sonado 4 minutos, aunque no lleguen al porcentaje.
scrobble_skip_source = Omitir el scrobbling externo de { $name }
scrobble_skip_source_help = No enviar las reproducciones de esta fuente a scrobblers externos (útil si el servidor ya hace scrobbling).
interface_panel_lyrics_size = Tamaño de la letra en el panel lateral
interface_panel_lyrics_size_description = Ajusta el tamaño de la letra del panel lateral sin cambiar el de pantalla completa.
romanize_script_japanese = Japonés (kana y kanji)
romanize_script_chinese = Chino (hanzi)
romanize_script_korean = Coreano (hangul)
romanize_script_cyrillic = Cirílico
romanize_script_greek = Griego
romanize_script_arabic = Árabe
romanize_script_other = Otras escrituras
lyrics_providers_heading = Prioridad de las fuentes de letras
lyrics_provider_paxsenix = Apple Music (Paxsenix)
lyrics_provider_unison = Unison (sincronizada por palabra)
lyrics_provider_netease = NetEase Cloud Music
lyrics_provider_kugou = Kugou Music
lyrics_provider_lrclib = LRCLIB
lyrics_provider_genius = Genius (texto simple)
discord_presence_name_template = Plantilla del nombre de actividad
discord_name_kopuz = Kopuz
discord_name_provider = Nombre del servicio
discord_name_artist_title = Artista - Título
discord_presence_small_badge = Icono pequeño de insignia
discord_badge_artist = Foto del artista
discord_badge_kopuz = Icono de Kopuz
discord_presence_show_album = Mostrar la línea del álbum
discord_presence_hide_details = Ocultar los detalles de la canción
discord_presence_hide_remote = Ocultar mientras se controla otro dispositivo
discord_presence_provider_links = Mostrar un enlace al servicio
discord_presence_own_cover_only = Usar solo la portada propia de la canción
discord_presence_own_cover_only_help = No buscar en MusicBrainz ni iTunes y usar la portada propia de la canción.
discord_presence_cover_server = Sitios propios para subir portadas
discord_presence_cover_server_placeholder = https://host1.example/upload, https://host2.example/upload
discord_presence_cover_server_help = Direcciones de subida opcionales, separadas por comas o espacios, que se prueban en orden antes que los alojamientos incluidos. Es mejor un alojamiento temporal, porque cualquiera con el enlace puede ver la portada.
stay_awake = Mantener activo durante la reproducción
stay_awake_description = Evita que el equipo se suspenda durante la reproducción y mantiene la pantalla encendida mientras la pantalla completa está en primer plano.
launch_at_login = Abrir al iniciar sesión
launch_at_login_description = Abrir Kopuz automáticamente al iniciar sesión en tu equipo.
launch_at_login_failed = No se pudo cambiar si Kopuz se abre al iniciar sesión
launch_at_login_foreign = Ya hay una entrada de inicio para Kopuz que Kopuz no creó, así que no se modificó
sample_rate_mode_fixed = Frecuencia de muestreo fija
fixed_sample_rate = Frecuencia de salida fija
fixed_sample_rate_description = La frecuencia de muestreo a la que se reproduce todo.
audio_buffer_frames = Tamaño del búfer de audio
audio_buffer_frames_description = Tamaño del búfer de salida en muestras. Los valores pequeños reducen la latencia; los grandes evitan cortes en sistemas cargados.
audio_buffer_frames_count = { $count } muestras
signal_path = Ruta de la señal
signal_path_bit_perfect = Bit-perfect
signal_path_lossless = Sin pérdida
signal_path_processed = Procesada
signal_path_source = Fuente
signal_path_resampler = Remuestreador
signal_path_dsp = DSP y volumen
signal_path_output = Salida de hardware
signal_path_bypassed = Omitido
output_mode_shared = Mezclador compartido
output_mode_wasapi_exclusive = WASAPI exclusivo
output_mode_coreaudio_hog = CoreAudio en modo Hog
output_mode_alsa_hardware = ALSA directo al hardware
eq_mode_graphic = Gráfico (10 bandas)
eq_mode_parametric = Paramétrico (20 bandas)
eq_import_apo = Importar APO
eq_export_apo = Exportar APO
eq_apo_imported = Perfil de Equalizer APO importado: { $name }
eq_apo_imported_partly = Perfil de Equalizer APO importado: { $name }. Líneas no compatibles omitidas: { $count }
eq_apo_exported = Perfil de Equalizer APO exportado
eq_apo_read_failed = No se pudo leer el archivo APO: { $error }
eq_apo_write_failed = No se pudo escribir el archivo APO: { $error }
eq_apo_no_filters = Este archivo no tiene líneas de preamplificación ni de filtros de Equalizer APO.
eq_auto_preamp = Preamplificación automática
eq_limiter = Limitador de salida
eq_bass = Graves
eq_treble = Agudos
eq_response_graph = Respuesta en frecuencia
eq_clip_warning = Riesgo de saturación ({ $db } dB)
eq_peak_level = Pico { $db } dB
eq_parametric_bands = Bandas paramétricas
eq_add_band = Añadir banda
eq_filter_peak = Pico
eq_filter_low_shelf = Estante bajo
eq_filter_high_shelf = Estante alto
eq_filter_low_pass = Paso bajo
eq_filter_high_pass = Paso alto
eq_filter_notch = Muesca
eq_filter_band_pass = Paso banda
eq_filter_all_pass = Paso todo
eq_profiles = Perfiles
eq_profile_none = Ninguno
eq_save_profile = Guardar perfil
eq_profile_numbered = Perfil { $number }
eq_rename_profile = Cambiar el nombre del perfil
eq_profile_name_required = El nombre del perfil es obligatorio
eq_profile_name_taken = Ya hay un perfil llamado { $name }.
eq_delete_profile = Eliminar perfil
eq_current_device = Salida actual
eq_device_rule_for = Perfil automático para { $device }
eq_device_rule_fallback = Perfil alternativo para otros dispositivos
eq_device_rule_plays = Esta salida usa el perfil { $name }. Los cambios en la curva se guardan en él.

spatialize_stereo = Espacializar estéreo (macOS)
spatialize_stereo_description = Permite que el Centro de control active «Espacializar estéreo» en los AirPods y auriculares compatibles. No disponible en modo exclusivo ni con un dispositivo de salida concreto elegido.

show_file_in_folder = Mostrar archivo en la carpeta
appears_on = Aparece en
album_artist = Artista del álbum
track_total = Total de pistas
disc_total = Total de discos
release_date = Fecha de lanzamiento
composer = Compositor
publisher = Editorial
isrc = ISRC
comment = Comentario
keep_file_dates = Conservar la fecha de modificación del archivo
keep_file_dates_description = Mantener la fecha de modificación original del archivo de audio al guardar etiquetas.

random_order = Orden aleatorio
reshuffle = Volver a mezclar
dropped_tracks_queued =
    { $count ->
        [one] { $count } pista añadida a la cola
       *[other] { $count } pistas añadidas a la cola
    }
dropped_files_skipped = No se pudieron añadir: { $count }
dropped_nothing_found = No hay nada que reproducir en lo que soltaste

artwork = Portada
view_full_cover = Ver portada a tamaño completo
theme_link_applied = Tema { $name } aplicado
interface_player_bar_style = Estilo de la barra del reproductor
interface_player_bar_style_description = Fija la barra del reproductor al borde de la ventana o déjala flotar.
interface_player_bar_style_docked = Fija
interface_player_bar_style_island = Flotante
interface_player_transparent_bar = Barra del reproductor transparente
interface_player_transparent_bar_description = Usa un fondo más claro y translúcido en la barra del reproductor para que se vea la portada.
interface_sheet_controls_policy = Controles en pantalla completa
interface_sheet_controls_policy_description = Elige si los controles del reproductor en pantalla completa se ven siempre, aparecen al pasar el cursor o quedan ocultos.
interface_sheet_controls_always_shown = Mostrar siempre
interface_sheet_controls_always_hidden = Ocultar siempre

block_ai_music = Bloquear música generada por IA
block_ai_music_description = Omitir automáticamente en colas y radios las pistas marcadas como generadas por IA.
yes = Sí
automatic = Automático
offline_availability = Disponibilidad sin conexión
downloaded = Descargada
cached = En caché
song_credits = Artistas acreditados
in_playlists = En listas de reproducción
start_track_radio = Iniciar radio de la pista
copy_kopuz_link = Copiar enlace de Kopuz

removed_from_queue_many = Se quitaron { $count } pistas de la cola
interface_window_backdrop = Fondo de la ventana
interface_window_backdrop_description = Qué tan transparente es la ventana y si se desenfoca el escritorio que hay detrás.
window_backdrop_opaque = Opaco
window_backdrop_blurred = Desenfocado
window_backdrop_transparent = Transparente
interface_window_corners = Window corners
interface_window_corners_description = Corner rounding for client-decorated windows
window_corners_default = Default
window_corners_rounded = Rounded
window_corners_square = Square
interface_traffic_lights = Botones de la ventana
interface_traffic_lights_description = El estilo de los botones de ventana que dibuja Kopuz.
traffic_lights_macos = Estilo macOS
interface_frame_cap = Límite de fotogramas
interface_frame_cap_description = El máximo de fotogramas por segundo de las animaciones y los fondos animados.
frame_cap_unlimited = Sin límite
interface_battery_saver = Ahorro de batería
interface_battery_saver_description = Menos animaciones mientras Kopuz está en segundo plano o en pausa.
interface_compact_folding = Encabezados que se reducen
interface_compact_folding_description = Reduce los encabezados de álbumes, artistas y listas al desplazarte.
customize_panels = Personalizar la barra superior
customize_panels_description = Reordena la navegación, la búsqueda, las fuentes y los controles de la barra superior.
panel_slot_navigation = Navegación
panel_slot_controls = Controles

service_summary_plex = Música de tu propio servidor Plex
plex_url_placeholder = http://192.168.1.10:32400
plex_paste_token = Pegar un X-Plex-Token en su lugar
plex_token_required = Introduce tu X-Plex-Token o inicia sesión en el navegador.
eq_device_rule_default = This rule covers every output the system default can switch to. For a rule of its own, pick the device under Output device.
listenbrainz_token_refused = ListenBrainz refused your token, so your listens are being kept here. Paste a new token in Settings.
file_dialog_failed = Couldn't open the file dialog: { $error }
add_source_sign_in_refused = The source did not accept that sign-in. Check it and try again.
opened_nothing_found = Nothing to play in what was opened
discord_presence_preview_public = The album line only shows with a cover Discord can reach, and the artist photo only when a public one is found.
metadata_batch_warning = Fields left empty keep their tags. Writes directly to the files. No undo.
