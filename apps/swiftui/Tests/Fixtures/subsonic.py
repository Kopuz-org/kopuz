"""Loopback Subsonic source for the private kopuzd integration tests."""

import json
import sys
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
from urllib.parse import parse_qs, urlsplit


root = Path(sys.argv[1])
audio = (root / "silence.wav").read_bytes()
artist = {"id": "a1", "name": "Alba Rivers"}
album = {"id": "b1", "name": "Coast", "artist": artist["name"], "artistId": artist["id"], "genre": "Jazz"}
songs = [
    {
        "id": f"s{i}", "title": f"Wave {i}", "albumId": album["id"], "album": album["name"],
        "artistId": artist["id"], "artist": artist["name"], "duration": 1, "track": i,
        "playCount": 4 if i == 1 else 0, "suffix": "wav", "contentType": "audio/wav",
    }
    for i in range(1, 13)
]
playlists = [{"id": "p1", "name": "Morning"}, {"id": "p2", "name": "Evening"}]
starred = {"s1"}


def response(method, params):
    item = params.get("id", [""])[0]
    if method in ("star", "unstar"):
        (starred.add if method == "star" else starred.discard)(item)
    if method == "getPlaylist":
        playlist = next(p for p in playlists if p["id"] == item)
        return {"playlist": dict(playlist, entry=songs[:6] if item == "p1" else songs[6:])}
    if method == "getSong":
        return {"song": next(s for s in songs if s["id"] == item)}
    return {
        "ping": {},
        "getOpenSubsonicExtensions": {"openSubsonicExtensions": []},
        "getArtists": {"artists": {"index": [{"name": "A", "artist": [artist]}]}},
        "getArtist": {"artist": dict(artist, album=[album])},
        "getAlbumList2": {"albumList2": {"album": [album]}},
        "getAlbum": {"album": dict(album, song=songs)},
        "search3": {"searchResult3": {"song": songs if not int(params.get("songOffset", [0])[0]) else []}},
        "getPlaylists": {"playlists": {"playlist": playlists}},
        "getStarred2": {"starred2": {"song": [s for s in songs if s["id"] in starred]}},
        "getSimilarSongs": {"similarSongs": {"song": [s for s in songs if s["id"] != item]}},
        "getGenres": {"genres": {"genre": [{"value": "Jazz", "songCount": len(songs), "albumCount": 1}]}},
        "getSongsByGenre": {"songsByGenre": {"song": songs}},
        "getPlayQueue": {"playQueue": {"entry": []}},
        "star": {}, "unstar": {}, "scrobble": {},
    }.get(method)


class Handler(BaseHTTPRequestHandler):
    def log_message(self, *args):
        pass

    def do_GET(self):
        url = urlsplit(self.path)
        method = url.path.split("/")[-1].removesuffix(".view")
        with (root / "requests").open("a") as log:
            print(method, file=log)
        if method == "getSimilarSongs" and (root / "fail-mix").exists():
            self.send_error(503)
            return
        if method in ("stream", "download"):
            body, content_type = audio, "audio/wav"
        else:
            result = response(method, parse_qs(url.query))
            if result is None:
                self.send_error(404)
                return
            envelope = dict(result, status="ok", version="1.16.1", type="subsonic")
            body = json.dumps({"subsonic-response": envelope}).encode()
            content_type = "application/json"
        self.send_response(200)
        self.send_header("Content-Type", content_type)
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)


ThreadingHTTPServer.request_queue_size = 32
with ThreadingHTTPServer(("127.0.0.1", 0), Handler) as server:
    address = root / "address"
    address.write_text(f"http://127.0.0.1:{server.server_port}")
    address.rename(root / "url")
    server.serve_forever()
