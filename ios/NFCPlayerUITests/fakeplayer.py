# A stand-in NFCMP player for README screenshots: answers the same HTTP calls as the Rust
# firmware (setup mode, status, TVs, pairing, library, /write). No real devices are touched.
# --fresh starts in setup mode (password "right" joins); otherwise it starts set up.
import hashlib, json, os, sys, threading, time, urllib.parse, urllib.request
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

PORT = 8099
FRESH = "--fresh" in sys.argv
TMDB_KEY = os.environ.get("TMDB_KEY", "")

NETWORKS = [{"ssid": "Home Wi-Fi", "rssi": -48, "secure": True}, {"ssid": "Home Wi-Fi 5G", "rssi": -55, "secure": True},
            {"ssid": "Neighbor", "rssi": -78, "secure": True}, {"ssid": "Coffee Shop Guest", "rssi": -82, "secure": False}]
TVS = [{"kind": "roku", "name": "Bedroom Roku", "ip": "192.168.1.40"},
       {"kind": "googletv", "name": "Living Room TV", "ip": "192.168.1.60"}]
S = {"online": not FRESH, "wifi": {"state": "idle", "ssid": None, "ip": None, "error": None},
     "tv": None if FRESH else dict(TVS[1]), "paired": not FRESH, "pairing": False,
     "server": not FRESH, "write": {"state": "idle"}}


def tmdb(path):
    sep = "&" if "?" in path else "?"
    auth = {"Authorization": "Bearer " + TMDB_KEY} if len(TMDB_KEY) > 40 else {}
    url = f"https://api.themoviedb.org/3{path}" + ("" if auth else f"{sep}api_key={TMDB_KEY}")
    with urllib.request.urlopen(urllib.request.Request(url, headers=auth), timeout=15) as r:
        return json.load(r)


# The "Jellyfin library": a few real titles, with TMDB IDs and posters, found by name
LIBRARY = []
for kind, tid in [("movie", 109445), ("movie", 330457), ("movie", 354912), ("movie", 862), ("tv", 1399)]:
    try:
        d = tmdb(f"/{kind}/{tid}")
        LIBRARY.append({"id": hashlib.md5(str(tid).encode()).hexdigest(), "title": d.get("title") or d.get("name"),
                        "year": int((d.get("release_date") or d.get("first_air_date") or "0")[:4]),
                        "kind": kind, "tmdb": str(tid), "poster": "https://image.tmdb.org/t/p/w342" + d["poster_path"]})
    except Exception as e:
        print("TMDB:", e, file=sys.stderr)


def status():
    tv = S["tv"] or {}
    kind = tv.get("kind")
    paired = S["paired"] if kind == "googletv" else None
    return {"version": "0.4", "wifi": {"ssid": "Home Wi-Fi", "rssi": -52},
            "tv": {"kind": kind, "name": tv.get("name", "No TV chosen"), "ip": tv.get("ip"), "paired": paired,
                   "pairingReady": True, "pairing": S["pairing"],
                   "problem": "Not paired yet." if kind == "googletv" and not S["paired"] else None},
            "tvKinds": [{"id": "roku", "name": "Roku", "available": True}, {"id": "googletv", "name": "Google TV", "available": True},
                        {"id": "samsung", "name": "Samsung", "available": False}],
            "server": {"kind": "jellyfin" if S["server"] else None, "url": "http://192.168.1.10:8096" if S["server"] else None,
                       "user": "family" if S["server"] else None, "signedIn": S["server"], "problem": None}}


def join(ssid, password):
    time.sleep(3)
    if password == "right":
        S["wifi"] = {"state": "joined", "ssid": ssid, "ip": "192.168.1.77", "error": None}
        time.sleep(4)
        S["online"] = True
    else:
        S["wifi"] = {"state": "failed", "ssid": ssid, "ip": None, "error": f"The password for {ssid} didn't work. Check it and try again."}


def card_tapped(title):
    time.sleep(4)
    if S["write"].get("state") == "waiting":
        S["write"] = {"state": "written", "title": title}


class H(BaseHTTPRequestHandler):
    def log_message(self, *a):
        sys.stderr.write(f"{self.command} {self.path}\n")

    def reply(self, value, code=200, ctype="application/json"):
        body = (json.dumps(value) if ctype == "application/json" else value).encode()
        self.send_response(code)
        self.send_header("Content-Type", ctype)
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)

    def handle_any(self):
        path, _, query = self.path.partition("?")
        f = dict(urllib.parse.parse_qsl(query))
        if self.command == "POST":
            f.update(urllib.parse.parse_qsl(self.rfile.read(int(self.headers.get("Content-Length", "0"))).decode()))
        if path.startswith("/api/setup"):
            if S["online"]:
                return self.reply({}, 404)
            if path == "/api/setup":
                return self.reply({"setup": True, "version": "0.4", "networks": NETWORKS, "savedSsid": None})
            if self.command == "POST":
                S["wifi"] = {"state": "joining", "ssid": f.get("wifi_ssid"), "ip": None, "error": None}
                threading.Thread(target=join, args=(f.get("wifi_ssid"), f.get("wifi_password", "")), daemon=True).start()
            return self.reply(S["wifi"])
        if not S["online"]:
            return self.reply({}, 404)
        if path == "/":
            return self.reply("<h2>NFC Movie Player</h2>", ctype="text/html")
        if path == "/api/status":
            return self.reply(status())
        if path == "/api/tvs":
            time.sleep(3)
            return self.reply({"tvs": TVS})
        if path == "/api/tv":
            S["tv"] = {"kind": f["kind"], "ip": f.get("ip") or next(t["ip"] for t in TVS if t["kind"] == f["kind"]),
                       "name": f.get("name") or f.get("ip")}
            S["paired"] = False
            return self.reply(status())
        if path == "/api/tv/test":
            return self.reply({"ok": True})
        if path == "/api/pair/start":
            S["pairing"] = True
            return self.reply({"ok": True})
        if path == "/api/pair/finish":
            if f.get("code", "").upper() != "ABC123":
                return self.reply({"error": "That code didn't match. Check it on the TV."})
            S["paired"], S["pairing"] = True, False
            return self.reply({"ok": True})
        if path == "/api/pair/cancel":
            S["pairing"] = False
            return self.reply({"ok": True})
        if path == "/library":
            q = f.get("q", "").lower()
            items = [i for i in LIBRARY if q and q in i["title"].lower()] if S["server"] else []
            return self.reply({"server": "jellyfin" if S["server"] else None, "items": items})
        if path == "/write":
            if self.command == "POST":
                if f.get("cancel"):
                    S["write"] = {"state": "idle"}
                else:
                    title = dict(p.split("=", 1) for p in f.get("record", "").split(";") if "=" in p).get("t", "")
                    S["write"] = {"state": "waiting", "title": title}
                    threading.Thread(target=card_tapped, args=(title,), daemon=True).start()
            return self.reply(S["write"])
        self.reply({"error": "Not found"}, 404)

    do_GET = do_POST = handle_any


print(f"Fake player on :{PORT} ({'setup mode' if FRESH else 'set up'}), {len(LIBRARY)} library titles", file=sys.stderr)
ThreadingHTTPServer(("0.0.0.0", PORT), H).serve_forever()
