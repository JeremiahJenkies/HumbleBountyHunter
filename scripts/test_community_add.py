"""python3 scripts/test_community_add.py [package made by the app]"""
import io, json, sys, unittest, zipfile
from community_add import Refused, attachment, entry, read_package

MP3 = b"ID3" + b"\0" * 2000
OK = {"title": "A", "artist": "B", "licence": "CC-BY-4.0", "rights": "mine", "duration": 12.5}


def pack(files):
    b = io.BytesIO()
    with zipfile.ZipFile(b, "w") as z:
        for n, d in files.items():
            z.writestr(n, d if isinstance(d, bytes) else json.dumps(d))
    return b.getvalue()


class T(unittest.TestCase):
    def no(self, files):
        with self.assertRaises(Refused):
            read_package(pack(files))

    def test_reads(self):
        d, ext, audio = read_package(pack({"song.json": {**OK, "title": "A\n`rm` <b>"}, "song.mp3": MP3}))
        self.assertEqual((d["title"], ext, audio), ("A `rm` <b>", "mp3", MP3))
        self.assertTrue(entry(7, d, ext, "2027-01-02")["url"].endswith("/community/7.mp3"))

    def test_refuses(self):
        self.no({"song.json": OK})
        self.no({"song.json": OK, "../song.mp3": MP3})
        self.no({"song.json": OK, "song.mp3": b"MZ" + MP3})
        self.no({"song.json": OK, "song.exe": MP3})
        self.no({"song.json": {**OK, "licence": "mine"}, "song.mp3": MP3})
        self.no({"song.json": {**OK, "rights": "allowed"}, "song.mp3": MP3})
        self.no({"song.json": {**OK, "source": "javascript:x"}, "song.mp3": MP3})
        with self.assertRaises(Refused):
            read_package(b"nope")

    def test_attachment(self):
        u = "https://github.com/user-attachments/files/123/B.-.A.zip"
        self.assertEqual(attachment(f"### Package\n[B - A.zip]({u})"), u)
        for bad in ["", f"{u} https://github.com/user-attachments/files/124/C.zip", "https://evil.example/files/1/a.zip"]:
            with self.assertRaises(Refused):
                attachment(bad)


if __name__ == "__main__":
    if len(sys.argv) > 1:
        d, ext, audio = read_package(open(sys.argv.pop(), "rb").read())
        print("app package:", d, ext, len(audio))
    unittest.main()
