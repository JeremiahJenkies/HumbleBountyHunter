//! A view of an audio file with its embedded pictures hidden. Decoders keep every tag they meet in
//! memory for as long as the song is open, and a cover can be 20 MB. Playback never needs it, so
//! pictures look like padding here. Only what is read changes: the file itself is never written.

use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom};

use symphonia::core::io::MediaSource;

pub(crate) struct Lean {
    file: File,
    len: u64,
    /// Start of the audio container (after a leading ID3 tag).
    base: u64,
    pos: u64,
    /// Bytes shown differently: file offset and replacement.
    patches: Vec<(u64, u8)>,
}

impl Lean {
    pub fn new(mut file: File) -> io::Result<Self> {
        let len = file.metadata()?.len();
        let (base, patches) = scan(&mut file, len).unwrap_or_default();
        file.seek(SeekFrom::Start(base))?;
        Ok(Self { file, len, base, pos: base, patches })
    }
}

fn at<const N: usize>(f: &mut File, pos: u64) -> io::Result<[u8; N]> {
    f.seek(SeekFrom::Start(pos))?;
    let mut b = [0u8; N];
    f.read_exact(&mut b)?;
    Ok(b)
}

fn scan(f: &mut File, len: u64) -> io::Result<(u64, Vec<(u64, u8)>)> {
    let mut base = 0u64;
    let mut patches = vec![];
    // One or more ID3v2 tags in front of the audio.
    while let Ok(h) = at::<10>(f, base) {
        if &h[..3] != b"ID3" || h[6..].iter().any(|b| b & 0x80 != 0) {
            break;
        }
        let size = h[6..].iter().fold(0u64, |a, b| (a << 7) | *b as u64);
        let end = base + 10 + size + if h[5] & 0x10 != 0 { 10 } else { 0 };
        if end >= len {
            break;
        }
        base = end;
    }
    let head = at::<8>(f, base)?;
    if &head[..4] == b"fLaC" {
        // Picture blocks (type 6) become padding (type 1).
        let mut p = base + 4;
        while p + 4 <= len {
            let h = at::<4>(f, p)?;
            if h[0] & 0x7f == 6 {
                patches.push((p, (h[0] & 0x80) | 1));
            }
            p += 4 + u32::from_be_bytes([0, h[1], h[2], h[3]]) as u64;
            if h[0] & 0x80 != 0 {
                break;
            }
        }
    } else if &head[4..8] == b"ftyp" {
        mp4_covers(f, base, len, 0, &mut patches)?;
    }
    Ok((base, patches))
}

/// Find `covr` atoms in moov/udta/meta/ilst and rename them to `free`.
fn mp4_covers(f: &mut File, mut p: u64, end: u64, depth: u8, out: &mut Vec<(u64, u8)>) -> io::Result<()> {
    while p + 8 <= end && depth < 6 {
        let h = at::<16>(f, p).or_else(|_| at::<8>(f, p).map(|b| { let mut x = [0; 16]; x[..8].copy_from_slice(&b); x }))?;
        let mut size = u32::from_be_bytes([h[0], h[1], h[2], h[3]]) as u64;
        let mut head = 8;
        if size == 1 {
            size = u64::from_be_bytes(h[8..16].try_into().unwrap());
            head = 16;
        } else if size == 0 {
            size = end - p;
        }
        if size < head || p + size > end {
            break;
        }
        match &h[4..8] {
            b"moov" | b"udta" | b"ilst" => mp4_covers(f, p + head, p + size, depth + 1, out)?,
            // `meta` has 4 bytes of version and flags before its children.
            b"meta" => mp4_covers(f, p + head + 4, p + size, depth + 1, out)?,
            b"covr" => out.extend(b"free".iter().enumerate().map(|(i, b)| (p + 4 + i as u64, *b))),
            _ => {}
        }
        p += size;
    }
    Ok(())
}

impl Read for Lean {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let n = self.file.read(buf)?;
        for (at, b) in &self.patches {
            if (self.pos..self.pos + n as u64).contains(at) {
                buf[(at - self.pos) as usize] = *b;
            }
        }
        self.pos += n as u64;
        Ok(n)
    }
}

impl Seek for Lean {
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        let to = match to {
            SeekFrom::Start(p) => SeekFrom::Start(p + self.base),
            other => other,
        };
        let p = self.file.seek(to)?;
        if p < self.base {
            self.file.seek(SeekFrom::Start(self.pos))?;
            return Err(io::ErrorKind::InvalidInput.into());
        }
        self.pos = p;
        Ok(p - self.base)
    }
}

impl MediaSource for Lean {
    fn is_seekable(&self) -> bool {
        true
    }
    fn byte_len(&self) -> Option<u64> {
        Some(self.len - self.base)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hides_flac_pictures_and_id3_tags_without_changing_anything_else() {
        let p = std::env::temp_dir().join(format!("hbh-lean-{}.flac", std::process::id()));
        let mut f = b"ID3\x04\0\0\0\0\0\x05hello".to_vec();
        f.extend(b"fLaC\x00\0\0\x02ab\x06\0\0\x03PIC\x81\0\0\x01zAUDIO");
        std::fs::write(&p, &f).unwrap();
        let mut l = Lean::new(File::open(&p).unwrap()).unwrap();
        let mut got = vec![];
        l.read_to_end(&mut got).unwrap();
        assert_eq!(got, b"fLaC\x00\0\0\x02ab\x01\0\0\x03PIC\x81\0\0\x01zAUDIO");
        assert_eq!(l.byte_len(), Some(got.len() as u64));
        // Reading one byte at a time and seeking give the same view.
        assert_eq!(l.seek(SeekFrom::Start(10)).unwrap(), 10);
        let mut b = [0u8; 1];
        l.read_exact(&mut b).unwrap();
        assert_eq!(b[0], 1);
        assert_eq!(std::fs::read(&p).unwrap(), f, "the file is untouched");
        let _ = std::fs::remove_file(&p);
    }
}
