language-name = Español
is_rtl = false

settings = Ajustes
settings_layout = Navegación de ajustes
settings_layout_cd = CD
settings_layout_sidebar = Barra lateral
settings_layout_topbar = Barra superior
theme_editor = Editar tema
appearance = Apariencia
language = Idioma
library = Biblioteca
playlists = Listas de reproducción
album = Álbum
release_single = Sencillo
release_ep = EP
release_audiobook = Audiolibro
artist = Artista
home = Inicio
search = Buscar
favorites = Favoritos
radio = Radio
discover = Descubrir
logs = Registros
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
sign_in_method = Método de acceso
sign_in_with_browser = Iniciar sesión con un navegador
sign_in_anonymously = Continuar sin iniciar sesión
sign_in_browser = Navegador
sign_in_browser_auto = Predeterminado del sistema
yt_anonymous_help = El modo anónimo permite explorar y reproducir música pública, pero no ofrece biblioteca, canciones favoritas ni Descubrir.
soundcloud_sign_in_help = Se abre una ventana del navegador para iniciar sesión. Kopuz solo conserva la sesión resultante.
player_settings = Configuración del reproductor
discord_presence = Presencia de Discord
connectivity = Conectividad
integration_connect = Conectar con { $name }
integration_connected = { $name } conectado
integration_connecting = Conectando…
integration_browser_title = Usar un navegador con sesión iniciada
integration_browser_profile = { $name } ({ $browser })
integration_browser_none = No se encontraron perfiles de navegador. Pega tu token arriba en su lugar.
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
show_quality_column = Mostrar calidad de audio
titlebar_mode = Barra de título
titlebar_custom = Personalizado (dibujado por la app)
titlebar_system = Decoraciones del sistema
titlebar_off = Sin barra de título
volume = Volumen
source = Fuente
sources = Fuentes
manage_sources = Gestionar fuentes
source_on_this_device = En este dispositivo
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
downloading_progress = Descargando { $done } / { $total }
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
all_albums = Todos los álbumes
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
        [one] Se añadió { $count } pista a { $playlist }
       *[other] Se añadieron { $count } pistas a { $playlist }
    }
playlist_already_holds = { $playlist } ya contiene estas pistas
playlist_track_count =
    { $count ->
        [one] { $count } pista
       *[other] { $count } pistas
    }
playlist_folder_count =
    { $count ->
        [one] { $count } lista de reproducción
       *[other] { $count } listas de reproducción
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
sponsored = patrocinado
copy = Copiar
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
nextcloud_help = Indica la dirección de tu Nextcloud e inicia sesión con una contraseña de aplicación. Podrás elegir las carpetas de música tras conectarte.
apple_music_storefront = Tienda
apple_music_language = Idioma
apple_music_paste_token = Pegar un media-user-token en su lugar
apple_music_token = Token de usuario multimedia
spotify_client_id = ID de cliente
spotify_client_id_help = Crea una aplicación de Spotify con el URI de redirección http://127.0.0.1:8898/callback y pega aquí su ID de cliente. La reproducción requiere Premium. https://developer.spotify.com/dashboard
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
playlist_folder_missing = Esta carpeta ya no existe.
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
refreshing_everything = Leyendo todo de nuevo
refresh = Actualizar
most_played_tracks = Tus pistas más reproducidas.
no_more_songs = No hay más canciones en cola
server_playlist = Playlist del servidor
folder_playlists = Playlists de carpetas
folder_playlist = Carpeta
featured_album = Álbum destacado
minimize = Minimizar
restore_window = Restaurar ventana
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
default_light = Claro predeterminado
amoled_black = Negro AMOLED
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
downloader_status_failed = Fallido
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
settings_group_streaming = Transmisión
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
reset_section = Restablecer { $section }
reset_section_confirm = ¿Devolver todos los ajustes de { $section } a sus valores predeterminados?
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

metadata_read_failed = No se pudieron cargar los metadatos de la pista
metadata = Metadatos
auto_fetch_covers = Obtener portadas automáticamente
prefer_local_lyrics = Preferir letras locales (.lrc / incrustadas, sin recurso en línea)
romanize_lyrics = Romanizar letras
prefer_word_synced_lyrics = Buscar letras sincronizadas palabra por palabra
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
discover_more_failed = No se pudieron cargar más resultados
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
bit_depth_bits = { $bits } bits
sample_rate_khz = { $khz } kHz
duration_hours_minutes = { $hours } h { $minutes } min
duration_minutes = { $minutes } min
bit_depth = Profundidad de bits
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
spotify_soloist_key = Clave de API de Spotify Soloist
spotify_soloist_help = Opcional. Introduce una clave personal y Kopuz descargará Soloist de Spotify si hace falta. Déjalo vacío para usar Soloist en ejecución o el navegador. https://developer.spotify.com/dashboard/soloist
spotify_library_step = 1. Conecta tu biblioteca
spotify_player_step = 2. Configura la reproducción
spotify_player = Reproductor de Spotify
spotify_player_auto = Automático (preferir Soloist)
spotify_browser_only = Solo navegador
spotify_pairing_title = Esperando el emparejamiento con Spotify
spotify_pairing = Abre Spotify en la misma red y elige Kopuz en la lista de dispositivos. Tu canción empezará automáticamente.
spotify_connect_device = Dispositivo de reproducción de Spotify
spotify_connect_device_other = Otro dispositivo
spotify_connect_device_this = Esta aplicación
external_play_on = Reproducir en
external_this_app = kopuz (esta aplicación)
prefer_active_device = Dispositivo de reproducción
prefer_active_device_help = Si ya suena música en otro dispositivo, toma el control en vez de iniciar la reproducción aquí.
settings_managed_notice = Algunos ajustes vienen de un archivo de ajustes que la aplicación no puede escribir (de solo lectura o gestionado por Nix/hjem) y no se pueden cambiar aquí.
setting_managed_by_system = Gestionado por la configuración del sistema
settings_dropin_notice = Algunos ajustes están definidos por archivos adicionales y no se pueden cambiar aquí.
settings_env_notice = Algunos ajustes están definidos por variables de entorno KOPUZ_CONFIG_* y no se pueden cambiar aquí.
setting_locked_by_file = Definido por { $path }
setting_locked_by_dropin = Definido por el archivo adicional { $path }
setting_locked_by_env = Definido por { $var }

settings_interface = Interfaz
interface_general = General
interface_motion = Movimiento
interface_motion_description = Cuánto se anima la interfaz.
interface_motion_full = Completo
interface_motion_reduced = Reducido
interface_motion_off = Desactivado
interface_accent = Acento de la portada
interface_accent_description = Tiñe el reproductor con el color de la portada actual.
interface_accent_on = En todas partes
interface_accent_sheet = Solo en reproducción
interface_accent_off = Desactivado
interface_scale = Tamaño de la interfaz
interface_scale_description = Escala el texto y los controles en toda la app.

choose = Elegir
daemon_unreachable = No se pudo conectar con el servicio de Kopuz
download_offline = Descargar sin Conexión
go_to_album = Ir al Álbum
go_to_artist = Ir al Artista
new_playlist_name = Nombre de la nueva playlist
playlist_name_required = El nombre de la playlist es obligatorio
remove_download = Quitar Descarga
settings_connectivity = Conectividad
settings_customization = Apariencia
settings_general = General
settings_library = Biblioteca
settings_metadata = Metadatos
settings_offline = Descargas sin conexión
settings_player = Reproductor
settings_tools = Herramientas
share = Compartir
share_copied = Enlace copiado
share_no_page = No se encontró una página para esta pista
share_no_album_page = No se encontró una página para este álbum
link_unknown = No se puede abrir este enlace
explicit = Explícito

first_run_title = Te damos la bienvenida a Kopuz
first_run_subtitle = Indica a Kopuz dónde está tu música y él se encarga del resto.
first_run_step_source = Fuente
first_run_step_connect = Conectar
first_run_step_scan = Analizar
first_run_server = Servidor multimedia
first_run_server_detail = Jellyfin, Subsonic, Navidrome o Nextcloud
first_run_streaming = Servicio de streaming
first_run_streaming_detail = YouTube Music, SoundCloud, Apple Music o Spotify
first_run_scan = Analizar mi biblioteca
first_run_server_title = Elige un servidor multimedia
first_run_server_hint = Elige un servicio y Kopuz te pedirá lo que necesite.
first_run_streaming_title = Elige un servicio de streaming
first_run_streaming_hint = Al iniciar sesión se abre tu navegador; Kopuz nunca ve tu contraseña.
first_run_services_failed = No se pudieron cargar los servicios
first_run_no_services = No hay servicios disponibles
first_run_sync_title = Creando tu biblioteca
first_run_sync_hint = Esto se ejecuta en segundo plano. Las pistas aparecen a medida que se encuentran.
first_run_waiting_sign_in = Esperando a que termines de iniciar sesión…
first_run_progress = { $current } de { $total }
first_run_go_to_library = Ir a la biblioteca
first_run_back = Atrás
first_run_skip = Omitir por ahora

play_pause = Reproducir/Pausar
next_track = Pista siguiente
previous_track = Pista anterior
seek_forward = Avanzar
seek_backward = Retroceder
volume_up = Subir volumen
volume_down = Bajar volumen
toggle_mute = Silenciar
toggle_fullscreen = Reproductor en pantalla completa
command_palette = Paleta de comandos
go_back = Atrás
go_forward = Adelante
keyboard_shortcuts = Atajos de teclado

settings_search = Buscar en ajustes
settings_unavailable = Los ajustes no están disponibles
settings_unavailable_hint = Kopuz aún no ha leído la configuración del servicio en segundo plano.
setting_saved = Guardado
secret_saved = guardado ••••
waiting_for_browser = Esperando a tu navegador…
signed_in = Sesión iniciada
metadata_number_invalid = Introduce un número, o déjalo vacío para borrar la etiqueta.
metadata_batch_keep = Sin cambios
metadata_batch_partial = Se guardaron { $saved } de { $total } pistas y después: { $error }
metadata_batch_count =
    { $count ->
        [one] Editando { $count } pista
       *[other] Editando { $count } pistas
    }
interface_font_load_failed = No se pudo cargar la fuente personalizada. Comprueba que el archivo sea una fuente OpenType o TrueType legible.
interface_font = Fuente de la interfaz
interface_font_missing = { $font } no está instalada aquí, así que se usa la fuente del tema.
interface_font_description = La familia tipográfica con la que se dibuja la interfaz.
interface_font_placeholder = Predeterminada del tema
theme_description = La paleta de colores con la que se dibuja toda la app.
auto_check_updates_description = Busca una nueva versión de Kopuz al iniciar.
minimize_to_tray_description = Al cerrar la ventana, Kopuz sigue ejecutándose en la bandeja.
back_behavior_description = Qué hace el botón atrás a mitad de una pista.
cover_art_background_description = Usa la portada actual como fondo de la ventana.
cover_art_background_off = Desactivado
cover_art_background_cover = Portada
cover_art_background_blurred = Desenfocado
custom_background_description = Una imagen para usar en lugar del fondo de portada.
custom_font_description = Un archivo de fuente con el que cargar y dibujar la interfaz.
reduce_animations_description = Reduce las transiciones y el movimiento en toda la app.
show_source_toggle_description = Coloca el selector de fuente en el marco de la ventana.
show_row_images_description = Dibuja miniaturas de portada en las listas de pistas y álbumes.
download_quality_description = La tasa de bits con la que se guardan las descargas, cuando la fuente ofrece opciones.
prefer_local_lyrics_description = Usa solo archivos .lrc y letras incrustadas; nunca consulta un servicio de letras.
romanize_lyrics_description = Muestra una transcripción en alfabeto latino bajo las líneas de letra en otras escrituras, como coreano, kana japonés, chino o cirílico.
prefer_word_synced_lyrics_description = Pide a cada proveedor de letras la sincronización palabra por palabra y vuelve a comprobar las letras guardadas sin ella. Usa más solicitudes de red.
lyrics_offset_description = Desplaza la letra respecto al audio, en milisegundos.
lyrics_offset_auto_description = Desplaza según la latencia de salida medida del motor, actualmente { $latency } ms.
crossfade_description = Superpone el final de una pista con el inicio de la siguiente.
smart_crossfade = Fundido inteligente
smart_crossfade_description = Reproduce las pistas de un álbum sin fundido y empieza a fundir donde termina la música y no tras su silencio.
volume_scroll_step_description = Cuánto se mueve el volumen con un desplazamiento sobre su control.
channel_mode_description = Reasigna los canales de salida, para un solo altavoz o unos auriculares averiados.
device_change_behavior_description = Qué hace la reproducción cuando cambia el dispositivo de salida de audio.
sample_rate_mode_description = Remuestrea a la frecuencia del sistema, o sigue la de cada pista.
equalizer_description = Una curva de ganancia aplicada a todo lo que suena.
enable_tracing_description = Escribe un rastreo de rendimiento para diagnosticar lentitud.
language_auto = Predeterminado del sistema

interface_nav = Navegación
interface_nav_position = Barra de navegación
interface_nav_position_description = Dónde se colocan los destinos.
interface_nav_position_top = A lo ancho, arriba
interface_nav_position_left = En vertical, a la izquierda
interface_nav_start = Abrir en
interface_nav_start_description = El destino que muestra la app al iniciarse.
interface_panel = Panel de listas de reproducción
interface_panel_shown = Mostrar el panel
interface_panel_shown_description = Una columna con tus listas de reproducción y carpetas, a la izquierda del contenido.
interface_panel_width = Ancho del panel
interface_panel_width_description = Cuánto se abre el panel de ancho; arrastrar su borde también lo ajusta.
toggle_playlists_panel = Panel de listas de reproducción

palette_placeholder = Busca, o escribe > para comandos
palette_mode_commands = Comandos
palette_mode_artists = Artistas
palette_mode_albums = Álbumes
palette_mode_playlists = Listas de reproducción
palette_current_track = Pista actual · { $title }
palette_recent_commands = Recientes
palette_recent_searches = Búsquedas recientes
palette_commands = Comandos
palette_navigate = Ir a
palette_empty = Escribe para buscar, o > @ # : para acotar
palette_hint_move = Mover
palette_hint_open = Abrir
palette_hint_actions = Acciones
palette_hint_close = Cerrar
interface_palette = Paleta de comandos
palette_history = Recordar comandos y búsquedas recientes
palette_history_description = Una paleta vacía ofrece lo último que se usó.
palette_recents = Cuántos recordar
palette_recents_description = Pasado este número, se olvida el más antiguo.
palette_recents_count = { $count }
palette_current_track_first = Acciones de la pista actual primero
palette_current_track_first_description = Mientras suena algo, sus propios verbos encabezan la lista.

downloads = Descargas
notifications = Notificaciones
activity_idle = Nada en ejecución
downloads_idle = Aún no hay descargas
notifications_empty = Aún no hay notificaciones
stop = Detener
stopping = Deteniendo…
starting = Iniciando…
clear = Borrar
retry_failed = Reintentar fallidas
retry_now = Reintentar ahora
view = Vista
undo = Deshacer
quit = Salir
menu_hide = Ocultar { $app }
menu_hide_others = Ocultar otros
menu_show_all = Mostrar todo
menu_services = Servicios
menu_quit = Salir de { $app }
menu_window = Ventana
menu_zoom = Zoom
menu_toggle_full_screen = Alternar pantalla completa
redo = Rehacer
cut = Cortar
paste = Pegar
scanning_library = Analizando la biblioteca…
network_offline_banner = Sin conexión a internet — se cambió al modo sin conexión
network_online_banner = De nuevo en línea — se cambió al modo servidor
keep_server_mode = Mantener el modo servidor
tray_show_hide = Mostrar / Ocultar Kopuz
tray_quit = Salir de Kopuz
tray_unavailable_title = Icono de bandeja no disponible
tray_unavailable_message = Bandeja del sistema no disponible: no se encontró la biblioteca appindicator. Instala libayatana-appindicator (Debian/Ubuntu/Arch) o libappindicator-gtk3 (Fedora). Al cerrar la ventana se saldrá de la aplicación en lugar de minimizarla a la bandeja.
reconnecting_attempt = Reconectando… (intento { $attempt })
downloads_summary = { $done } descargadas, { $failed } fallidas
job_scan = Análisis de la biblioteca
job_library_sync = Sincronización de la biblioteca
job_favorites_sync = Sincronización de favoritos
job_playlist_sync = Sincronización de listas de reproducción
job_download = Descargando pistas
job_url_download = Descarga por URL
job_audio_rip = Extracción de disco
job = Tarea en segundo plano
job_finished = Se completó { $job }
job_failed = { $job } falló
job_scheduled = Programada
job_done = Terminado
job_stopped = Detenida
removed_from_queue = Se quitó «{ $title }» de la cola
queue_replaced = Cola reemplazada
unfavorited_count = Se quitó { $count } de favoritos
track_removed_from_playlist = Se quitó de la lista de reproducción
interface_notifications = Notificaciones
interface_notifications_errors = Avisos de error
interface_notifications_errors_description = Los errores interrumpen con un aviso. Siempre aparecen en el centro de notificaciones.
interface_notifications_job_description = Muestra un aviso cuando esto termina, o solo lo lista en el centro de notificaciones.

now_playing = En reproducción
pause = Pausar
playing_from = Reproduciendo desde
queue_history = Historial
queue_now = En reproducción
queue_next_up = A continuación
clear_upcoming = Borrar lo que sigue
cleared_upcoming = Se quitaron { $count } de la cola
shuffle_upcoming = Mezclar lo que sigue
save_queue_as_playlist = Guardar cola como lista de reproducción
related = Relacionado
related_soon = Las pistas relacionadas aún no están aquí
playback_extras = Reproducción
sleep_timer = Temporizador de apagado
playback_speed = Velocidad de reproducción
interface_player = Barra del reproductor
interface_player_cover = Tamaño de portada
interface_player_cover_description = Qué tan grande se dibuja la portada en la barra.
interface_player_cover_small = Pequeña
interface_player_cover_medium = Mediana
interface_player_cover_large = Grande
interface_player_cover_extra_large = Extragrande
interface_sheet_cover_description = Qué tan grande se dibuja la portada en la hoja de reproducción.
interface_player_size = Tamaño de la barra del reproductor
interface_player_shuffle = Mostrar aleatorio
interface_player_repeat = Mostrar repetición
interface_player_volume = Mostrar volumen
interface_player_queue = Mostrar el botón de cola
interface_player_lyrics = Mostrar el botón de letra
interface_player_favorite = Mostrar el botón de favoritos
interface_player_quality = Mostrar calidad de audio
interface_player_quality_description = El formato de la pista, la profundidad de bits y la frecuencia de muestreo junto a ella en la barra, y sus estadísticas completas en En reproducción.
interface_player_mini_frameless = Ocultar la barra de título del mini reproductor
interface_player_mini_frameless_description = Arrastra el mini reproductor por su borde superior en su lugar.
interface_player_mini_hides_main = Minimizar Kopuz mientras el mini reproductor está abierto
interface_player_mini_hides_main_description = La ventana principal vuelve cuando se cierra el mini reproductor. En Wayland, haz clic en ella en la barra de tareas para recuperarla.
interface_sheet = En reproducción
interface_sheet_tab = Se abre en
interface_sheet_tab_description = La pestaña que muestra primero la hoja de reproducción.
interface_sheet_side = Lado del panel
interface_sheet_side_description = En qué lado de la hoja se colocan la cola y la letra.
interface_sheet_side_left = Izquierda
interface_sheet_side_right = Derecha
interface_queue_style = Estilo de cola
interface_queue_style_description = Secciones pliega lo que ya se reprodujo y vuelve arriba con cada canción nueva. Clásico es una sola lista que mantiene a la vista la canción en reproducción, como la antigua barra derecha.
interface_queue_style_sections = Secciones
interface_queue_style_classic = Clásico
interface_sheet_backdrop = Fondo
interface_sheet_backdrop_description = Lo que hay detrás de la hoja.
interface_sheet_backdrop_artwork = La portada
interface_sheet_backdrop_palette = Color de la portada
interface_sheet_backdrop_solid = Nada

discover_search_hint = Buscar en todo
discover_clear_search = Borrar búsqueda
discover_results_for = Resultados para "{ $query }"
discover_no_results_hint = Prueba con menos palabras, o cambia de fuente y busca de nuevo.
discover_show_less = Mostrar menos
discover_genre_count =
    { $count ->
        [one] { $count } género
       *[other] { $count } géneros
    }
discover_read_failed = No se pudo cargar tu biblioteca: { $error }
palette_all_results = Todos los resultados de "{ $query }" en Descubrir
palette_suggestions = Sugerencias

library_count =
    { $count ->
        [one] { $count } elemento
       *[other] { $count } elementos
    }
library_filter_placeholder = Filtrar la biblioteca…
library_chip_downloaded = Descargado
library_chip_years = Años
library_chip_folder = Carpeta
library_chip_any = Cualquiera
library_group_by = Agrupar por
library_group_none = Ninguno
library_group_unknown = Desconocido
library_columns = Columnas
library_column_plays = Reproducciones
library_column_format = Formato
library_column_rating = Valoración
rate_stars =
    { $count ->
        [one] Valorar con { $count } estrella
       *[other] Valorar con { $count } estrellas
    }
clear_rating = Borrar valoración
library_column_quality = Calidad
library_density = Altura de fila
library_density_description = Cuánto espacio recibe cada fila.
library_density_compact = Compacta
library_density_comfortable = Cómoda
library_tile_size = Tamaño de mosaico
library_tile_size_description = Qué tan grandes se dibujan los mosaicos de una cuadrícula.
library_tile_small = Pequeño
library_tile_medium = Mediano
library_tile_large = Grande
library_default_view = Las cuadrículas se abren como
library_default_view_description = Si los álbumes, artistas y listas empiezan como mosaicos o como filas.
library_artist_tracks =
    { $count ->
        [one] { $count } pista
       *[other] { $count } pistas
    }
library_selected = { $count } seleccionados
library_whole_selection = Todo lo que coincide
settings_read_failed = No se pudo cargar esta sección
library_read_failed = No se pudo leer la biblioteca
library_no_matches = Nada coincide con esos filtros
library_no_matches_detail = Quita un filtro o cambia lo que escribiste.
library_empty_signed_out = Inicia sesión para ver esta biblioteca
library_sign_in = Iniciar sesión
library_empty_no_folder = Aún no hay carpeta de música
library_empty_no_folder_detail = Indica a Kopuz una carpeta y analizará lo que contiene.
library_add_folder = Agregar una carpeta de música
library_empty_not_synced = Aún no hay nada aquí
library_empty_not_synced_detail = Trae la biblioteca del servidor para llenarla.
interface_library = Biblioteca
playlist_empty = Esta lista de reproducción está vacía
playlist_empty_detail = Agrega pistas desde cualquier parte de la biblioteca.

home_continue = Continuar
home_queue_left = Quedan { $count }
recently_played = Reproducido recientemente

shortcuts_playback = Reproducción
shortcuts_queue = Cola
shortcuts_app = Aplicación
shortcuts_editor_hint = Elige un atajo para cambiarlo y luego pulsa las teclas que quieras. Escape cancela.
shortcuts_recording = Pulsa una tecla…
shortcuts_unbound = Sin asignar
shortcuts_conflict = { $key } ya está asignada a { $command }.
theme_unsaved_title = Cambios del tema sin guardar
theme_unsaved_body = Cambiar de tema ahora descarta los colores que modificaste.
discard_changes = Descartar

downloader_add_url = Añadir una URL…
downloader_url_title = Descargar desde una URL
downloader_history = Descargas por URL

home_plays =
    { $count ->
        [one] { $count } reproducción
       *[other] { $count } reproducciones
    }

interface_ambient = Luz ambiental
interface_ambient_description = Deja que la portada actual proyecte su color por toda la ventana.
interface_ambient_glow = Resplandor
interface_ambient_off = Desactivada
interface_ambient_full = Toda la ventana

daemon_older = El servicio en segundo plano es más antiguo que esta app. Actualízalo o reinícialo.
daemon_newer = Kopuz se actualizó mientras estaba abierto. Reinícialo para terminar de actualizar.

sign_in_with_webview = Iniciar sesión en Kopuz
webview_sign_in_help = El inicio de sesión se abre dentro de Kopuz. Cierra la ventana de inicio de sesión para cancelar.

settings_group_playback = Reproducción
settings_group_services = Servicios
settings_group_theme = Tema
settings_group_background = Fondo
settings_group_interface = Interfaz
settings_group_output = Salida
settings_group_loudness = Volumen
browse = Explorar

clippsly_help = Crea una contraseña de aplicación en clippsly.app e inicia sesión con tu usuario de Clippsly y esa contraseña. Tu cuenta de Clippsly determina el límite de almacenamiento.
cloud_storage_usage = Almacenamiento en la nube: { $used } de { $total } usados
upload_music = Subir música
uploading_music = Subiendo { $name }…
music_uploaded =
    { $count ->
        [one] Se subió { $count } archivo.
       *[other] Se subieron { $count } archivos.
    }
music_upload_too_large = Los archivos de audio no pueden superar los 500 MiB.
upload_tags_hint = El título, el artista, el género y la portada salen de las etiquetas de cada archivo. Un archivo puede ocupar hasta 500 MiB.
upload_drop_hint = Suelta archivos de audio aquí
upload_choose_files = Elegir archivos
upload_album_from_tags = De las etiquetas de cada archivo
upload_album_new = Álbum nuevo…
upload_album_artist_hint = De las etiquetas del primer archivo
upload_album_too_large = Un álbum no puede superar los 500 MiB en una subida.
upload_done = Subido
upload_start =
    { $count ->
        [one] Subir { $count } archivo
       *[other] Subir { $count } archivos
    }
cloud_storage_loading = Cargando el uso de almacenamiento…

smb_url_placeholder = smb://nas/Music
smb_help = Conéctate a un recurso compartido o subcarpeta SMB 2/3 e inicia sesión con tu cuenta del NAS. Las cuentas de dominio pueden usar DOMAIN\username. Los archivos se leen sin montar el recurso.
invalid_smb_url = Introduce smb://host/share o smb://host/share/folder sin credenciales en la URL.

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

sync_interval = Sincronizar y volver a analizar cada
sync_interval_never = Nunca
sync_interval_minutes = { $count } min
sync_interval_hours = { $count } h
sync_interval_days = { $count } d

error_setting_locked = Un archivo de configuración gestionado fija este ajuste. No se puede cambiar aquí.
error_connect_not_offered = Esta integración no admite esa forma de conexión.
error_api_key_missing = Configura primero la clave y el secreto de la API.
error_sign_in_not_started = El servicio no inició el proceso de acceso. Comprueba la clave de la API y tu conexión.
error_browser_not_opened = No se pudo abrir un navegador para iniciar sesión.
error_sign_in_timed_out = No se aprobó el inicio de sesión a tiempo.
error_browser_profile_gone = Ese perfil del navegador ya no existe.
error_browser_cookies_unreadable = No se pudieron leer las cookies de ese perfil del navegador.
error_browser_open = Cierra el navegador y vuelve a intentarlo. Mientras está abierto bloquea las cookies.
error_browser_profile_signed_out = Ese perfil del navegador no tiene una sesión iniciada en el servicio. Iníciala allí o pega tu token.
error_browser_profile_no_token = El servicio no mostró ningún token para ese perfil. Pégalo aquí.
error_integration_unreachable = No se pudo contactar con el servicio. Comprueba tu conexión.
error_credential_rejected = El servicio no acepta ese token. Pega el tuyo.
error_default_source_undeletable = No se puede eliminar la fuente de carpetas predeterminada.
error_empty_source_folder = La carpeta de origen no puede estar vacía.
error_code_invalid_input = No se acepta: { $detail }
error_code_not_found = Ya no está disponible.
error_code_conflict = Ya está en uso o en curso: { $detail }
error_code_source_auth_expired = La fuente rechazó el inicio de sesión. Vuelve a iniciarla en Ajustes.
error_code_source_unreachable = No se pudo contactar con la fuente. Comprueba tu conexión.
error_code_unsupported = No se admite aquí: { $detail }
error_code_internal = Algo salió mal: { $detail }
error_code_source_challenged = La fuente quiere comprobar que no eres un robot. Espera unos minutos y vuelve a intentarlo.
error_code_source_refused = La fuente rechazó la solicitud. Es un problema del servicio y suele resolverse solo.
error_code_item_unavailable = La fuente no puede reproducir este contenido. Es posible que se haya retirado, sea privado o esté bloqueado en tu región.
copy_image = Copiar imagen
save_image = Guardar imagen…
image_copied = Imagen copiada
image_saved = Imagen guardada
image_copy_failed = No se pudo copiar la imagen: { $error }
image_save_failed = No se pudo guardar la imagen: { $error }
for_you = Para ti
service_summary_folders = Archivos de música de este ordenador o de una unidad montada
service_summary_jellyfin = Música de tu servidor Jellyfin
service_summary_subsonic = Navidrome, Airsonic o tu propio servidor Subsonic
service_summary_custom = Cualquier otro servidor con API compatible con Subsonic en la dirección indicada
service_summary_ytmusic = YouTube Music con cuenta gratuita o Premium, o sin iniciar sesión
service_summary_soundcloud = Pistas, listas de reproducción y Me gusta de tu cuenta de SoundCloud
service_summary_applemusic = Catálogo de Apple Music y tu biblioteca. La reproducción requiere suscripción
service_summary_spotify = Tu biblioteca de Spotify con reproducción mediante Soloist en el escritorio o Spotify Connect
service_summary_nextcloud = Archivos de música de tu Nextcloud
service_summary_clippsly = Música que subes a Clippsly y escuchas desde la nube
service_summary_smb = Archivos de música de un recurso compartido SMB que se leen sin montarlo
onboarding_welcome_blurb = Kopuz reproduce la música de este ordenador, de tu propio servidor y de tus servicios de streaming, todo en un solo lugar.
onboarding_desktop_library_note = Si usas la app de escritorio de Kopuz, tu biblioteca ya está aquí
onboarding_privacy_title = Privacidad
onboarding_privacy_discord = La presencia de Discord muestra en tu perfil de Discord la canción que estás escuchando.
onboarding_privacy_updates = La comprobación de actualizaciones pregunta a GitHub por la versión más reciente de Kopuz al iniciar la app.
onboarding_privacy_watch_history = El historial de reproducciones de YouTube añade las canciones que reproduces aquí a tu historial de YouTube, lo que influye en sus recomendaciones.
onboarding_fill_failed = No se pudo llenar la biblioteca. Puedes sincronizar de nuevo desde Ajustes, Fuentes.
onboarding_ready_summary =
    { $tracks ->
        [one] { $tracks } pista
       *[other] { $tracks } pistas
    }, { $albums ->
        [one] { $albums } álbum
       *[other] { $albums } álbumes
    }
onboarding_start_listening = Empezar a escuchar
onboarding_run_again = Volver a configurar
onboarding_probe_found =
    { $count ->
        [one] Se encontró { $count } pista
       *[other] Se encontraron { $count } pistas
    }
onboarding_probe_empty = No se encontró música en esta carpeta
onboarding_probe_unreachable = No se puede acceder a { $url }
onboarding_step = Paso { $current } de { $total }
edit_url = Editar URL
continue = Continuar
onboarding_group_local = En este ordenador
tips_title = Algunas cosas que conviene saber
tips_search = busca en todo y ejecuta comandos
tips_now_playing = Haz clic en la portada de la barra del reproductor para abrir En reproducción
tips_source_switcher = Cambia entre tus fuentes desde el menú de la barra superior
daemon_down_title = Kopuz necesita su servicio en segundo plano
daemon_not_answering = Ya hay un servicio de Kopuz en ejecución, pero no responde. Ciérralo y vuelve a intentarlo.
retry = Reintentar
connectivity_check_urls = Comprobaciones de conectividad
connectivity_check_urls_description = Direcciones que se consultan cuando una fuente deja de responder, para distinguir una conexión caída de un servidor caído. Déjalo vacío para omitir la comprobación.
error_network_down = Estás sin conexión. Hasta que se restablezca, solo podrás reproducir música del ordenador o de la red local.
offline_mode = Modo sin conexión
offline_mode_on = El modo sin conexión está activado. Solo se reproducen las descargas y las canciones en caché.
offline_mode_off = El modo sin conexión está desactivado.
offline_mark = Sin conexión
cached_mark = En caché
offline_cache = Caché sin conexión
offline_cache_enabled = Guardar las canciones que reproduces para escucharlas sin conexión
offline_cache_max_size = Tamaño máximo
offline_cache_used = { $used } de { $max } usados
offline_cache_clear = Borrar caché
offline_cache_description = Las canciones que transmites desde internet se guardan en este ordenador para que suenen sin conexión, y la siguiente se descarga por adelantado. Cuando la caché se llena, se eliminan primero las canciones reproducidas hace más tiempo. Las descargas se guardan aparte y nunca se eliminan. Si lo desactivas, se conserva lo que ya está en caché.
back_online_switch_to = De nuevo en línea, ¿cambiar a { $source }?
onboarding_offline_cache = Guardar las canciones que reproduces para escucharlas sin conexión (hasta { $size })
error_offline_mode = El modo sin conexión está activado y no hay ninguna copia de esta canción descargada ni en caché.
offline_mode_description = Solo se reproducen las descargas y las canciones en caché, y nada llega a internet hasta que lo desactives.
offline_mode_turn_off = Desactivar modo sin conexión
network_moved_offline = Sin conexión a internet. Se cambió a { $source }, que funciona sin ella.
back_online = De nuevo en línea.
back_online_still_offline = De nuevo en línea. El modo sin conexión sigue activado hasta que lo desactives.
source_needs_internet = Necesita internet
discover_your_mixes = Tus mezclas
discover_never_played = Sin reproducir
discover_forgotten_favorites = Favoritos olvidados
plugins = Complementos
plugins_description = Plugins add sources to Kopuz. Official ones ship with it and update with it. Community ones come from the marketplace: they run sandboxed, reach only the hosts they list, and install or remove with one click.
plugins_installed = Instalados
plugins_marketplace = Tienda
plugins_marketplace_unreachable = No se pudo conectar con la tienda: { $error }
plugins_marketplace_empty = La tienda aún no tiene complementos de la comunidad que ofrecer.
plugin_official = Oficial
plugin_native = En Kopuz
plugin_community = Comunidad
plugin_system = Sistema
plugin_reads_folders = Lee los archivos de las carpetas que elijas para sus fuentes. Instálalo solo si confías en él.
plugin_by = de { $author }
plugin_reaches = Accede a { $hosts }
plugin_update_reaches = La actualización también accede a { $hosts }
plugin_your_server = tu servidor
plugin_install = Instalar
plugin_update = Actualizar
plugin_remove = Quitar
plugin_working = Trabajando…
plugin_integration = Integración
plugin_integration_hint = Añade una integración en lugar de una fuente. Actívala en Conectividad.
plugin_set_up = Configurar
plugin_controls_playback = Puede reproducir, pausar, saltar y cambiar lo que hay en cola. Instálalo solo si confías en él.
plugin_reads_library = Puede ver tu biblioteca, listas de reproducción y favoritos. Instálalo solo si confías en él.
plugin_reads_audio = Puede leer el audio de tus pistas. Instálalo solo si confías en él.
plugin_keeps_storage = Guarda datos propios. Instálalo solo si confías en él.
plugin_tab_empty = Aquí no hay nada para esta pista
library_empty_offline = Aún no hay nada disponible sin conexión
library_empty_offline_detail = Descarga canciones, o reprodúcelas mientras estás en línea, para conservarlas y escucharlas sin conexión.

# Audio CDs
cd_rip_flac = Extraer a FLAC
cd_rip_help = Guarda todas las pistas como archivos FLAC sin pérdida. La reproducción se detiene durante la extracción. Los archivos existentes se conservan. Requiere ffmpeg.
cd_output_directory = Carpeta de salida (ruta absoluta en el ordenador que ejecuta Kopuz)
cd_rip_finished = Extracción terminada. Puedes añadir la carpeta de salida a una biblioteca local.
cd_rip_cancelled = Extracción cancelada. Se conservaron las pistas completadas.

removable_found = Se encontraron medios extraíbles
removable_listen_help = ¿Cambiar a este disco y empezar a escuchar? Sigue disponible mientras esté insertado. Al retirarlo volverás a tu fuente anterior con la reproducción detenida.
removable_later = Ahora no
removable_listen = Escuchar
removable_temporary = Temporal, hasta expulsar
discord_presence_upload_cover = Subir portadas que Discord no puede ver
discord_presence_upload_cover_help = Cuando MusicBrainz o iTunes no encuentran la portada de una canción, se usa la suya (incrustada en el archivo local, o la de tu servidor Subsonic): se reduce y se sube a Litterbox (o Uguu) por un día para que Discord la muestre. La imagen sale de tu equipo.
discord_presence_listen_button = Mostrar el botón «Escuchar en Kopuz»
discord_presence_listen_button_help = Si la canción procede de una fuente de acceso público como YouTube Music, tu tarjeta de Discord muestra un botón para escucharla desde el punto actual y seguir con tu cola. Los amigos que no tengan Kopuz irán a la página de descarga.
listen_link_playing = Reproduciendo la canción compartida
listen_link_invalid = Ese enlace de Kopuz está roto o es de una versión más reciente
listen_link_no_source = Ese enlace se reproduce desde una fuente que no has añadido
listen_link_failed = No se pudo reproducir la canción compartida
import_playlist = Importar lista de reproducción M3U
playlist_imported = Canciones importadas: { $matched }.
playlist_imported_partly = Canciones importadas: { $matched }. Fuera de tu biblioteca: { $missing }.
listen_address = Servir la API en una dirección TCP
listen_address_description = Una dirección <ip>:<port> desde la que kopuzctl y otros clientes pueden acceder a Kopuz sin el socket local. Cualquiera que pueda acceder a ella puede controlar la reproducción, así que mantenla en 127.0.0.1 salvo que confíes en tu red. Surte efecto tras reiniciar.
output_device = Dispositivo de salida
output_device_description = Dónde reproduce Kopuz. Un dispositivo elegido aquí se mantiene cuando cambia el predeterminado del sistema.
output_device_missing = { $device } (no conectado)
output_device_system_default = Predeterminado del sistema
output_route_playing_on = Reproduciendo en { $device }
output_airplay_picker_failed = No se pudo abrir la lista de altavoces AirPlay. Se mantuvo la salida de audio.
output_target_lost = El altavoz dejó de responder, así que la reproducción volvió a este ordenador.
output_target_lost_paused = El altavoz dejó de responder. La reproducción volvió a este ordenador y está en pausa.
output_target_lost_stopped = El altavoz dejó de responder y la reproducción se detuvo.
output_target_refused = El altavoz no aceptó el audio, así que la reproducción se quedó donde estaba.
exclusive_output = Modo exclusivo
exclusive_output_description = Reserva en exclusiva el dispositivo de hardware de la tarjeta elegida, sin mezcla, a la frecuencia de muestreo de cada pista. Mientras tanto nada más puede reproducir en ella; con PipeWire, libera antes la tarjeta con pw-reserve.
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
playlist_exported = Canciones guardadas en el archivo de la lista: { $count }.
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
integration_controls = Controles del complemento
hub_account = Cuenta de Kopuz
hub_public_title = Servidor central de Kopuz
hub_public_description = Inicia sesión con tu correo y contraseña para sincronizar favoritos, recuentos de reproducción y ajustes entre tus dispositivos. El control remoto es opcional. El servidor central no admite Jam, subidas de música ni intercambio de archivos. No lo uses para compartir material protegido por derechos de autor.
hub_public_key_missing = Crea una clave de cifrado en tu primer dispositivo. Introduce el código de recuperación en los demás para restaurar las fuentes, los temas, la disposición y los complementos de la tienda. Inicia sesión en cada servicio de música por separado.
hub_account_description = Inicia sesión para sincronizar tu biblioteca, controlar la reproducción entre dispositivos y unirte a sesiones Jam.
hub_server_url = URL del servidor central
hub_server_url_description = Usa el servidor central de Kopuzer predeterminado o apunta a tu propia instancia autoalojada.
hub_sync_enabled = Sincronizar la biblioteca entre dispositivos
hub_remote_control_enabled = Permitir control remoto
hub_email = Correo electrónico
hub_display_name = Nombre para mostrar
hub_sign_in = Iniciar sesión
hub_create_account = Crear cuenta
hub_sign_out = Cerrar sesión
hub_signing_in = Iniciando sesión…
hub_continue_with = Continuar con { $provider }
hub_linked_accounts = Cuentas vinculadas
hub_linked_existing_account = Vinculada a tu cuenta de Kopuz existente.
hub_devices = Dispositivos
hub_this_device = Este dispositivo
hub_revoke_device = Revocar
hub_passkeys = Llaves de acceso
hub_no_passkeys = No hay llaves de acceso registradas
hub_no_devices = No hay dispositivos registrados
hub_switch_to_register = ¿Necesitas una cuenta? Crea una
hub_switch_to_login = ¿Ya tienes una cuenta? Inicia sesión

hub_jam = Jam
hub_jam_description = Escucha junto a tus amigos en sincronía entre distintas fuentes de música.
hub_jam_start = Iniciar Jam
hub_jam_join = Unirse a Jam
hub_jam_leave = Salir de Jam
hub_jam_invite_code = Código o enlace de invitación
hub_jam_copy_invite = Copiar enlace de invitación
hub_jam_invite_copied = Enlace de invitación a Jam copiado
hub_jam_members = Oyentes
hub_jam_queue = Cola de Jam
hub_jam_add_current = Añadir la pista actual

hub_sync_now = Sincronizar ahora
hub_sync_status_synced = Sincronizado
hub_sync_status_syncing = Sincronizando…
hub_sync_status_pending = Pendientes: { $count }
hub_sync_status_off = Sincronización desactivada

hub_key_title = Clave de cifrado
hub_key_missing = La sincronización y el control remoto siguen desactivados en este dispositivo hasta que tenga la clave de cifrado de tu cuenta. Crea una en tu primer dispositivo, o introduce el código de recuperación de un dispositivo que la tenga.
hub_key_create = Crear clave nueva
hub_key_import = Usar código de recuperación
hub_key_code_placeholder = Código de recuperación
hub_key_fingerprint = Clave { $fingerprint }
hub_key_show = Mostrar código de recuperación
hub_key_hide = Ocultar código de recuperación
hub_key_code_hint = Guarda este código en un lugar seguro. Cualquiera que lo tenga puede leer tus datos sincronizados, y el servidor central no puede recuperarlo por ti.
hub_key_copy = Copiar
hub_key_copied = Código de recuperación copiado
hub_key_needed = Se necesita una clave de cifrado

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
no_artists_found = Aún no hay artistas en tu biblioteca
playlist_tracks_unavailable = Estas canciones todavía no están en tu biblioteca
playlist_tracks_unavailable_detail = Aparecerán cuando la biblioteca se haya sincronizado.
playlist_folder_empty = Esta carpeta está vacía
playlist_folder_empty_detail = Mueve aquí una lista de reproducción desde su menú.
radio_no_stations = No hay emisoras disponibles en este momento
radio_showing_top = Las { $count } mejores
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
sign_out = Cerrar sesión
source_use = Usar esta fuente
system_language = Predeterminado del sistema
welcome_title = Te damos la bienvenida a Kopuz
source_state_auth_expired = Sesión caducada
source_state_offline = Inaccesible
source_state_checking = Comprobando…
source_state_online = En línea
change_cover = Cambiar portada
refresh_artist_image = Actualizar imagen del artista
refresh_discover = Actualizar Descubrir
genres = Géneros
folders = Carpetas
import_playlist_csv = Importar lista de reproducción CSV
listening_top_tracks = Pistas más escuchadas
jam_host = Anfitrión
jam_error = Jam no está conectado
jam_name = Nombre de la sesión
jam_seed_queue = Empezar desde la cola actual
jam_policy_shared_queue = Cola compartida
jam_policy_everyone = Todos controlan
jam_policy_host_only = Solo el anfitrión
source_tools = Gestionar
source_validate = Comprobar estado
daemon_version = Versión del servicio
daemon_uptime = Tiempo en ejecución
protocol_revision = Revisión del protocolo
integration_disconnect = Desconectar
offline_quality_original = Original
rating = Valoración
radio_registries = Registros de radio
radio_registry_found = Emisoras encontradas: { $count }.
nothing_playing = Nada en reproducción
theme = Tema
skip = Omitir
ui_style_material = Material You
ui_style_material_description = Las formas y el movimiento de Android con colores de tu teléfono o de la portada del álbum.
phone_colors = Colores del teléfono
album_colors = Colores del álbum
ui_style_kopuz = Kopuz
ui_style_kopuz_description = Los temas de la app de escritorio, con esquinas más planas y un movimiento más sereno.
theme_mode_system = Sistema

# Android playback and lyrics
share_card = Compartir tarjeta de letra
share_card_failed = No se pudo compartir esta tarjeta de letra.
lyric_translate = Traducir letra
lyric_translation_download = ¿Traducir a { $language } en este dispositivo con Google ML Kit? Puede que se descarguen paquetes de idioma con tu conexión actual.
lyric_translation_failed = No se pudo traducir esta letra. Comprueba el idioma y tu conexión.
lyric_edit_hint = Se guarda solo en este teléfono. Usa texto sin formato o empieza cada línea con [mm:ss.xxx]. Borra y guarda para usar la original.
video_unavailable = Vídeo no disponible. La reproducción de audio puede continuar.
video_pip = Imagen en imagen
system_output = Salida de audio de Android
system_output_unavailable = Android no pudo abrir el selector de salida.
identify_song = Identificar una canción
identify_install = Instala la búsqueda de canciones de Google o Shazam para identificar música.
skip_sponsors = Omitir segmentos patrocinados
skip_sponsors_hint = Pide a SponsorBlock los segmentos coincidentes usando parte de un hash del ID del vídeo de YouTube. SponsorBlock puede ver tu dirección IP.
hide_generated = Ocultar música etiquetada como generada por IA
hide_generated_hint = Filtra Inicio y Búsqueda con etiquetas como «AI cover» y «made with Suno». Algunas coincidencias pueden ser incorrectas.
motion_artwork = Bucles de vídeo de álbum
motion_artwork_hint = Elige un vídeo en bucle y sin sonido para un álbum desde el menú del reproductor. Las demás portadas se quedan quietas.
canvas_add = Elegir vídeo de portada
canvas_remove = Quitar vídeo de portada

# Qt desktop
qt_add = Agregar { $name }
qt_album_load = No se pudo cargar el álbum
qt_missing = Puede que se haya eliminado de la biblioteca o de la fuente.
qt_days_hours = { $days } d { $hours } h
qt_error = Se produjo un error
qt_artist_load = No se pudo cargar el artista
qt_mix = Mezcla
qt_copied = Copiado
qt_open_link = Abrir enlace de Kopuz
qt_switch_source = Cambiar fuente
qt_tags = Los campos vacíos conservan las etiquetas. La escritura en los archivos es irreversible.
qt_images = Imágenes
qt_files = Mostrar en el gestor de archivos
qt_toggle_lyrics = Mostrar u ocultar la letra en el escritorio
qt_invite = Código de invitación: { $code }
qt_ok = Aceptar
qt_created = Se creó { $name }
qt_refreshing = Actualizando { $name }
qt_remove_from = Quitar de { $name }
qt_sonic = Ruta sonora desde { $name } hasta aquí
qt_sleep = Pausar después de esta canción
qt_from_file = Desde archivo (M3U o CSV)
qt_all_files = Todos los archivos
qt_read = No se puede leer { $path }
qt_imported = Playlist importada
qt_deleted = Se eliminó { $name }
qt_following = Ahora sigues a { $name }
qt_unfollowed = Ya no sigues a { $name }
qt_searching = Buscando una imagen…
qt_changed = Imagen cambiada
qt_removed = Imagen eliminada
qt_collapse = Contraer navegación
qt_expand = Expandir navegación
qt_playlist_load = No se pudo cargar la playlist
qt_dial = Acceso rápido
qt_local = Solo local
qt_theme_source = Origen del tema
qt_themes = Temas de Kopuz
qt_desktop = Usar colores y fuentes del escritorio.
qt_setup = Revisa las opciones iniciales.
qt_status = { $label }: { $value }
qt_rescan = Busca canciones nuevas, modificadas o eliminadas.
qt_tray = Al cerrar la ventana, la música sigue sonando en la bandeja del sistema.
qt_player_size = Tamaño de la vista de reproducción
qt_zoom = Ajusta el tamaño de la portada, el título y la letra con Ctrl+= y Ctrl+-.
qt_hypr = Solo en Hyprland
qt_ipc = Estos ajustes usan IPC de Hyprland y se ocultan en otros entornos.
qt_rounding = Usar las esquinas de Hyprland
qt_radius = Aplicar el radio de las ventanas ({ $radius } px) al recargar.
qt_accent = Usar el color del borde como acento
qt_border = El primer color de general:col.active_border ({ $color }) sustituye al de la portada.
qt_no_border = No hay colores legibles en general:col.active_border.
qt_lyrics = Letra en el escritorio
qt_overlay = Hyprland fija la línea incluso al recargar. Los clics pasan a través de ella.
qt_synced = Mostrar letra sincronizada
qt_workspaces = Mostrar la línea actual en cada espacio de trabajo.
qt_shortcuts = Atajos globales
qt_bind = Copia una línea y asígnale una tecla en Hyprland para activarla.
qt_enable = Activar atajos globales
qt_list = Con Kopuz en ejecución, consulta hyprctl globalshortcuts.
qt_copy_all = Copiar todo
qt_colors = Colores del escritorio
qt_write = Guardar cambios en { $path } (colors.json, colors.css, hyprland.conf, hyprland.lua).
qt_share = Compartir colores de Kopuz
qt_export = Exportar colores del tema y de la portada para Waybar, Hyprlock y Hyprland.
qt_hyprland = Hyprland
qt_hyprlock = Hyprlock
qt_waybar = Waybar
qt_queue_width = Ancho de la cola
qt_lyrics_width = Ancho de la letra
qt_mode = Modo
qt_no_settings = No hay ajustes coincidentes
qt_seconds = { $seconds } s
qt_additional = ¿Permitir acceso adicional a { $name }?
qt_switched = Se cambió a { $name }
qt_current = Reproduciendo desde aquí
qt_account = Cambiar cuenta
qt_free = { $size } libres
qt_remove = ¿Quitar «{ $name }»?
qt_classic = Barra superior, paneles planos y colores del tema.
qt_material = Material 3 Expressive
qt_expressive = Barra lateral, paneles redondeados y colores de la portada.
qt_lists = Listas
qt_focus = Reproducir la canción enfocada
qt_menu = Abrir menú
qt_range = Seleccionar un intervalo
qt_extend = Agregar a la selección
qt_reset = Restablecer todo
qt_no_colors = No se encontraron colores en { $path }
qt_json = JSON no válido en { $path }
qt_fonts = Fuentes
qt_video = Falta el identificador de vídeo
qt_selection = Selección no válida
qt_upload = Carga no válida
qt_method = Método del servicio desconocido: { $method }
qt_stream = La transmisión terminó sin respuesta
qt_cache = No hay directorio de caché
qt_apple = Apple
qt_google = Google
qt_facebook = Facebook
qt_json_format = JSON
qt_png_format = PNG

## macOS

mac_add_a_source = Añadir una fuente
mac_add_and_sign_in = Añadir e iniciar sesión
mac_add_current_song_to_favorites = Añadir canción actual a favoritos
mac_add_folders_to_this_source_in_settings = Añade carpetas a esta fuente en Ajustes.
mac_add_to_jam = Añadir a Jam
mac_added_to_the_jam = Se añadió a Jam
mac_address = Dirección
mac_advanced = Avanzado
mac_airplay_and_sound_settings = Ajustes de AirPlay y sonido
mac_album_artwork = Portada del álbum
mac_album_gain = Ganancia del álbum
mac_album_gain_for_albums_track_gain_otherwise = Ganancia del álbum para álbumes y de pista para el resto
mac_all_folders = Todas las carpetas
mac_allow = Permitir
mac_allow_these_permissions_for_arg1_question = ¿Conceder estos permisos a { $v1 }?
mac_always_go_back = Retroceder siempre
mac_artwork = Portada
mac_autoplay = Reproducción automática
mac_channels = Canales
mac_check_for_updates_automatically = Buscar actualizaciones automáticamente
mac_check_now = Comprobar ahora
mac_clear_up_next = Vaciar A continuación
mac_connected = Conectado
mac_connecting = Conectando
mac_control = Control
mac_controls_playback = Controla la reproducción
mac_copy_link = Copiar enlace
mac_delete_named_arg1_question = ¿Eliminar «{ $v1 }»?
mac_don_t_add_what_you_play = No añadas las reproducciones a tu historial del servicio.
mac_edit_info = Editar información
mac_end_of_song = Fin de la canción
mac_everyone_controls_playback = Todos controlan la reproducción
mac_exclusive_access = Acceso exclusivo
mac_fetch_missing_artwork_automatically = Obtener portadas que faltan automáticamente
mac_follow_the_system = Seguir al sistema
mac_gain_for_untagged_songs = Ganancia para canciones sin etiquetas
mac_host_controls_playback_everyone_adds_songs = El anfitrión controla la reproducción y todos añaden canciones
mac_import_link = Importar enlace
mac_import_playlist = Importar lista de reproducción
mac_integrations = Integraciones
mac_its_library_goes_with_it_music = También se eliminará su biblioteca. Los archivos de música del disco y las cuentas del servicio no cambiarán.
mac_keep_playing_similar_music_when_the_queue_ends = Sigue reproduciendo música similar al terminar la cola.
mac_keeps_its_own_data = Guarda sus propios datos
mac_kopuz_asks_github_for_the_latest_release = Kopuz consulta la última versión en GitHub.
mac_level_songs_from_streaming_services_by = Iguala el volumen percibido de las canciones en streaming incluso sin etiquetas.
mac_listening = Escucha
mac_loading = Cargando
mac_locked = Bloqueado
mac_match_each_track = Ajustar a cada pista
mac_moving_a_band_switches_the_preset_to_custom = Al mover una banda, el preajuste cambia a Personalizado.
mac_network = Red
mac_new_playlist = Nueva lista de reproducción
mac_next_song = Canción siguiente
mac_no_genres = No hay géneros
mac_no_music_folders = No hay carpetas de música
mac_no_source = Sin fuente
mac_normalize_streamed_music = Normalizar música en streaming
mac_not_connected = Sin conectar
mac_not_sandboxed = Sin aislamiento
mac_nothing_queued = Cola vacía
mac_only_the_host_controls_anything = Solo el anfitrión tiene el control
mac_optional = Opcional
mac_overlap_the_end_of_one_song = Superpone el final de una canción al comienzo de la siguiente.
mac_pause_listening_history = Pausar el historial de escucha
mac_play_or_pause = Reproducir o pausar
mac_playback_when_signed_in = Reproducción con sesión iniciada
mac_playback_when_signed_out = Reproducción sin iniciar sesión
mac_position = Posición
mac_previous_button = Botón Anterior
mac_previous_song = Canción anterior
mac_public_spotify_playlist_or_album_link = Enlace público a una lista de reproducción o álbum de Spotify
mac_reach_the_server = Conectar con el servidor
mac_reads_audio = Lee audio
mac_reads_music_folders = Lee carpetas de música
mac_reads_your_library = Lee tu biblioteca
mac_reload_a_theme_file_when_it_changes = Vuelve a cargar el archivo de tema cuando cambia.
mac_remote_access = Acceso remoto
mac_remove_current_song_from_favorites = Quitar canción actual de favoritos
mac_remove_the_selected_source = Quitar fuente seleccionada
mac_rename = Renombrar
mac_repeat = Repetir
mac_rescan = Volver a analizar
mac_rewind_then_go_back = Volver al principio y luego retroceder
mac_run = Ejecutar
mac_save_audio_to = Guardar audio en
mac_service = Servicio
mac_session = Sesión
mac_setup = Configuración
mac_show_lyrics = Mostrar letra
mac_show_up_next = Mostrar A continuación
mac_shuffle_up_next = Ordenar al azar las canciones siguientes
mac_signed_out = Sesión cerrada
mac_skip_explicit_songs = Omitir canciones explícitas
mac_skip_the_fade_inside_an_album_and_over_silence = Evita el fundido dentro de un álbum y en los silencios.
mac_sound = Sonido
mac_start_station = Iniciar emisora
mac_start_station_from_current_song = Iniciar emisora desde la canción actual
mac_status = Estado
mac_storage = Almacenamiento
mac_swap_left_and_right = Intercambiar izquierda y derecha
mac_sync_with_the_server = Sincronizar con el servidor
mac_take_the_device_for_kopuz_alone = Reserva el dispositivo para Kopuz para que no se mezcle ningún otro sonido.
mac_the_internet_is_unreachable_kopuz_plays = No hay acceso a internet. Mientras tanto, Kopuz reproducirá la música disponible sin conexión.
mac_timing = Sincronización temporal
mac_track_gain = Ganancia de pista
mac_transitions = Transiciones
mac_up_to_date = Al día
mac_updates = Actualizaciones
mac_website = Sitio web
mac_when_the_output_device_changes = Al cambiar el dispositivo de salida
mac_work_offline = Trabajar sin conexión
mac_you_ll_hear_less_like_this = Oirás menos música como esta
