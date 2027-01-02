"""Add a shared song to the public library, or take one out. Run by .github/workflows/community.yml.

    python3 scripts/community_add.py approved|remove ISSUE EVENT.json

The package comes from a stranger: it is only read in memory, its contents are checked, and the
published file gets a name made here."""
import datetime, io, json, pathlib, re, subprocess, sys, urllib.request, zipfile

ROOT = pathlib.Path(__file__).resolve().parent.parent
CATALOG = ROOT / "community" / "catalog.json"
REPO = "https://github.com/JeremiahJenkies/HumbleBountyHunter"
LICENCES = {"CC0-1.0", "CC-BY-4.0", "CC-BY-SA-4.0", "CC-BY-NC-4.0", "CC-BY-NC-SA-4.0"}
LIMIT = 26 * 1024 * 1024
MAGIC = {
    "mp3": lambda b: b[:3] == b"ID3" or (b[0] == 0xFF and b[1] & 0xE0 == 0xE0),
    "flac": lambda b: b[:4] == b"fLaC" or b[:3] == b"ID3",
    "ogg": lambda b: b[:4] == b"OggS",
    "opus": lambda b: b[:4] == b"OggS",
    "m4a": lambda b: b[4:8] == b"ftyp",
    "wav": lambda b: b[:4] == b"RIFF" and b[8:12] == b"WAVE",
}


class Refused(Exception):
    pass


def attachment(body):
    links = set(re.findall(r"https://github\.com/user-attachments/files/\d+/[\w.%+-]+?\.zip\b", body or ""))
    if len(links) != 1:
        raise Refused(f"the form must hold exactly one package, found {len(links)}")
    return links.pop()


def text(v, most):
    v = " ".join("".join(c if c.isprintable() else " " for c in str(v or "")).split())
    return v[:most]


def read_package(data):
    """(details, extension, audio) of a package, or Refused."""
    if len(data) > LIMIT:
        raise Refused("the package is too big")
    try:
        z = zipfile.ZipFile(io.BytesIO(data))
        infos = z.infolist()
    except zipfile.BadZipFile:
        raise Refused("that isn't a package made by the app")
    if len(infos) != 2 or sum(i.file_size for i in infos) > LIMIT:
        raise Refused("the package must hold one song and its details")
    names = {i.filename for i in infos}
    songs = [n for n in names if re.fullmatch(r"song\.(mp3|flac|ogg|opus|m4a|wav)", n)]
    if "song.json" not in names or len(songs) != 1:
        raise Refused("the package must hold one song and its details")
    try:
        d = json.loads(z.read("song.json"))
    except ValueError:
        raise Refused("the details can't be read")
    audio, ext = z.read(songs[0]), songs[0].split(".")[1]
    if len(audio) < 1000 or not MAGIC[ext](audio):
        raise Refused(f"the song isn't really a {ext} file")
    title, artist = text(d.get("title"), 120), text(d.get("artist"), 120)
    if not title or not artist:
        raise Refused("title or artist is missing")
    if d.get("licence") not in LICENCES:
        raise Refused("the licence doesn't allow sharing")
    source = text(d.get("source"), 300)
    if source and not source.startswith("https://"):
        raise Refused("the source must be an https link")
    if d.get("rights") != "mine" and not source:
        raise Refused("someone else's song needs a link that shows its licence")
    secs = d.get("duration")
    out = {"title": title, "artist": artist, "genre": text(d.get("genre"), 40) or None, "licence": d["licence"], "source": source or None,
           "duration": float(secs) if isinstance(secs, (int, float)) and 0 <= secs < 36000 else 0.0}
    return out, ext, audio


def entry(number, details, ext, today):
    return {"id": str(number), **details, "url": f"{REPO}/releases/download/community/{number}.{ext}", "ext": ext, "added": today}


def load():
    return json.loads(CATALOG.read_text("utf-8"))


def store(songs):
    CATALOG.write_text(json.dumps({"songs": songs}, ensure_ascii=False, indent=2) + "\n", "utf-8")


def main(action, number, event):
    number = int(number)
    songs = load()["songs"]
    old = [s for s in songs if s["id"] == str(number)]
    rest = [s for s in songs if s["id"] != str(number)]
    if action == "remove":
        for s in old:
            subprocess.run(["gh", "release", "delete-asset", "community", f"{number}.{s['ext']}", "--yes"], check=True)
        store(rest)
        return
    body = json.loads(pathlib.Path(event).read_text("utf-8"))["issue"]["body"]
    with urllib.request.urlopen(attachment(body), timeout=60) as r:
        data = r.read(LIMIT + 1)
    details, ext, audio = read_package(data)
    f = pathlib.Path("/tmp") / f"{number}.{ext}"
    f.write_bytes(audio)
    subprocess.run(["gh", "release", "upload", "community", str(f), "--clobber"], check=True)
    store([entry(number, details, ext, datetime.date.today().isoformat())] + rest)


if __name__ == "__main__":
    try:
        main(*sys.argv[1:4])
    except Refused as e:
        sys.exit(f"::error::Not added: {e}")
