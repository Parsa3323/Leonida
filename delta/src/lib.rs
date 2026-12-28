//! Updates that only hold what changed between two releases.
//!
//! Nothing is compiled on the device. A delta is made once, from the files of
//! two releases, and turns the exact files of the old one into the exact files
//! of the new one. Checksums of both sides are in it, so anything else than
//! that is refused, and the whole update is downloaded instead.
//!
//! An APK is a zip: a small change in a program makes its packed form
//! different from there on. So a delta compares the unpacked contents, and
//! packs them again afterwards, exactly like the original was.

use flate2::{Compress, Compression, FlushCompress, Status};
use qbsdiff::Bspatch;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::io::{Error, Read, Result, Write};

/// How many bytes to copy, then how many to pack, at which level.
type Step = (u64, u64, u32);

const MAGIC: &[u8] = b"LEODELTA1";

/// What the old and the new release are made of.
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    /// One file, as it is.
    File,
    /// One zip, like an APK.
    Zip,
    /// Installed files, to a tar with the new ones.
    Files,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Header {
    pub kind: Kind,
    /// The installed files it starts from, in order, as paths with slashes.
    #[serde(default)]
    pub files: Vec<String>,
    old: String,
    new: String,
    pub new_len: u64,
    /// For a zip: how many bytes to copy, then how many to pack, at which level.
    #[serde(default)]
    pack: Vec<Step>,
}

fn bad(what: &str) -> Error {
    Error::other(what.to_string())
}

fn hex(d: impl AsRef<[u8]>) -> String {
    d.as_ref().iter().map(|b| format!("{b:02x}")).collect()
}

/// The header of a delta, and the rest of it.
pub fn open(delta: &[u8]) -> Result<(Header, &[u8])> {
    let rest = delta
        .strip_prefix(MAGIC)
        .ok_or_else(|| bad("Not a delta"))?;
    let (len, rest) = rest.split_at_checked(4).ok_or_else(|| bad("Cut short"))?;
    let len = u32::from_le_bytes(len.try_into().unwrap()) as usize;
    let (header, patch) = rest.split_at_checked(len).ok_or_else(|| bad("Cut short"))?;
    let mut text = String::new();
    flate2::read::ZlibDecoder::new(header)
        .take(16 << 20)
        .read_to_string(&mut text)?;
    Ok((serde_json::from_str(&text)?, patch))
}

/// Write the new release to `out`. `old` is the old one as [`plain`] or
/// [`joined`] gives it. On an error what's in `out` is no good.
pub fn apply(header: &Header, patch: &[u8], old: &[u8], out: impl Write) -> Result<()> {
    if hex(Sha256::digest(old)) != header.old {
        return Err(bad("This isn't the release the update starts from"));
    }
    let mut out = Packer {
        out,
        sum: Sha256::new(),
        written: 0,
        most: header.new_len,
        steps: header.pack.iter().copied().collect(),
        copy: 0,
        pack: 0,
        packer: None,
    };
    out.next();
    Bspatch::new(patch)?.apply(old, &mut out)?;
    if out.written != header.new_len || hex(out.sum.finalize()) != header.new {
        return Err(bad("The update didn't come out right"));
    }
    out.out.flush()
}

/// Copies and packs what goes through it, in turns.
struct Packer<W: Write> {
    out: W,
    sum: Sha256,
    written: u64,
    most: u64,
    steps: std::collections::VecDeque<Step>,
    copy: u64,
    pack: u64,
    packer: Option<Compress>,
}

impl<W: Write> Packer<W> {
    /// The next step, or copying until the end.
    fn next(&mut self) {
        match self.steps.pop_front() {
            Some((copy, pack, level)) => {
                (self.copy, self.pack) = (copy, pack);
                self.packer = Some(Compress::new(Compression::new(level), false));
            }
            None => (self.copy, self.packer) = (u64::MAX, None),
        }
    }

    fn put(&mut self, bytes: &[u8]) -> Result<()> {
        self.written += bytes.len() as u64;
        if self.written > self.most {
            return Err(bad("The update is longer than it says"));
        }
        self.sum.update(bytes);
        self.out.write_all(bytes)
    }
}

impl<W: Write> Write for Packer<W> {
    fn write(&mut self, all: &[u8]) -> Result<usize> {
        let mut buf = all;
        while !buf.is_empty() {
            if self.copy > 0 {
                let n = usize::try_from(self.copy).map_or(buf.len(), |c| c.min(buf.len()));
                self.put(&buf[..n])?;
                self.copy -= n as u64;
                buf = &buf[n..];
                continue;
            }
            let n = usize::try_from(self.pack).map_or(buf.len(), |c| c.min(buf.len()));
            self.pack -= n as u64;
            let last = self.pack == 0;
            let mut packer = self.packer.take().ok_or_else(|| bad("Nothing to pack"))?;
            deflate(&mut packer, &buf[..n], last, |b| self.put(b))?;
            buf = &buf[n..];
            if last {
                self.next();
            } else {
                self.packer = Some(packer);
            }
        }
        Ok(all.len())
    }

    fn flush(&mut self) -> Result<()> {
        self.out.flush()
    }
}

fn deflate(
    c: &mut Compress,
    mut input: &[u8],
    last: bool,
    mut put: impl FnMut(&[u8]) -> Result<()>,
) -> Result<()> {
    let mut buf = [0; 32 * 1024];
    let flush = if last {
        FlushCompress::Finish
    } else {
        FlushCompress::None
    };
    loop {
        let (read, wrote) = (c.total_in(), c.total_out());
        let status = c.compress(input, &mut buf, flush)?;
        input = &input[(c.total_in() - read) as usize..];
        let n = (c.total_out() - wrote) as usize;
        put(&buf[..n])?;
        if status == Status::StreamEnd || (!last && input.is_empty() && n < buf.len()) {
            return Ok(());
        }
    }
}

/// A packed file inside a zip: where, and how long it is unpacked.
struct Entry {
    start: usize,
    packed: usize,
    len: usize,
}

/// The packed files of a zip, in the order they're in.
fn entries(zip: &[u8]) -> Result<Vec<Entry>> {
    let short = || bad("Not a whole zip");
    let u16_at = |at: usize| {
        let b = zip.get(at..at + 2).ok_or_else(short)?;
        Ok::<_, Error>(u16::from_le_bytes(b.try_into().unwrap()) as usize)
    };
    let u32_at = |at: usize| {
        let b = zip.get(at..at + 4).ok_or_else(short)?;
        Ok::<_, Error>(u32::from_le_bytes(b.try_into().unwrap()) as usize)
    };
    let end = (0..zip.len().saturating_sub(21))
        .rev()
        .take(66_000)
        .find(|&i| zip[i..].starts_with(b"PK\x05\x06"))
        .ok_or_else(short)?;
    let mut at = u32_at(end + 16)?;
    let mut found = Vec::new();
    for _ in 0..u16_at(end + 10)? {
        if u32_at(at)? != 0x0201_4b50 {
            return Err(short());
        }
        if u16_at(at + 10)? == 8 {
            let local = u32_at(at + 42)?;
            let start = local + 30 + u16_at(local + 26)? + u16_at(local + 28)?;
            let (packed, len) = (u32_at(at + 20)?, u32_at(at + 24)?);
            zip.get(start..start + packed).ok_or_else(short)?;
            found.push(Entry { start, packed, len });
        }
        at += 46 + u16_at(at + 28)? + u16_at(at + 30)? + u16_at(at + 32)?;
    }
    found.sort_by_key(|e| e.start);
    if found
        .windows(2)
        .any(|w| w[0].start + w[0].packed > w[1].start)
    {
        return Err(short());
    }
    Ok(found)
}

fn unpack(zip: &[u8], e: &Entry, out: &mut impl Write) -> Result<()> {
    let from = flate2::read::DeflateDecoder::new(&zip[e.start..e.start + e.packed]);
    let n = std::io::copy(&mut from.take(e.len as u64 + 1), out)?;
    if n == e.len as u64 {
        Ok(())
    } else {
        Err(bad("A file in the zip has another length"))
    }
}

/// An installed zip with everything in it unpacked, for [`apply`].
pub fn plain(zip: &[u8], mut out: impl Write) -> Result<()> {
    let mut at = 0;
    for e in entries(zip)? {
        out.write_all(&zip[at..e.start])?;
        unpack(zip, &e, &mut out)?;
        at = e.start + e.packed;
    }
    out.write_all(&zip[at..])?;
    out.flush()
}

/// Installed files one after another, for [`apply`].
pub fn joined(dir: &std::path::Path, files: &[String]) -> Result<Vec<u8>> {
    let mut all = Vec::new();
    for f in files {
        // Only files inside of it.
        if f.split('/')
            .any(|p| p.is_empty() || p == ".." || p.contains(['\\', ':']))
        {
            return Err(bad("A file outside of Leonida's folder"));
        }
        std::fs::File::open(dir.join(f))?.read_to_end(&mut all)?;
    }
    Ok(all)
}

#[cfg(feature = "make")]
pub mod make {
    use super::*;
    use qbsdiff::{Bsdiff, ParallelScheme};

    /// A delta from `old`, as [`plain`] or [`joined`] gives it, to `new`.
    pub fn delta(kind: Kind, files: Vec<String>, old: &[u8], new: &[u8]) -> Result<Vec<u8>> {
        let (target, pack) = match kind {
            Kind::Zip => repackable(new)?,
            _ => (new.to_vec(), Vec::new()),
        };
        let header = Header {
            kind,
            files,
            old: hex(Sha256::digest(old)),
            new: hex(Sha256::digest(new)),
            new_len: new.len() as u64,
            pack,
        };
        let mut packed = flate2::write::ZlibEncoder::new(Vec::new(), Compression::best());
        packed.write_all(&serde_json::to_vec(&header)?)?;
        let packed = packed.finish()?;
        let mut out = MAGIC.to_vec();
        out.extend((packed.len() as u32).to_le_bytes());
        out.extend(packed);
        let mut patch = Vec::new();
        Bsdiff::new(old, &target)
            .parallel_scheme(ParallelScheme::Auto)
            .compare(std::io::Cursor::new(&mut patch))?;
        out.extend(patch);
        // Nothing goes out that doesn't work.
        let (header, patch) = open(&out)?;
        let mut made = Vec::with_capacity(new.len());
        apply(&header, patch, old, &mut made)?;
        if made != new {
            return Err(bad("The delta makes something else"));
        }
        Ok(out)
    }

    /// A zip with every file unpacked that can be packed again just like it
    /// was, and how. The others stay packed.
    fn repackable(zip: &[u8]) -> Result<(Vec<u8>, Vec<Step>)> {
        let (mut out, mut steps) = (Vec::new(), Vec::new());
        let (mut at, mut copy) = (0, 0);
        for e in entries(zip)? {
            let packed = &zip[e.start..e.start + e.packed];
            let mut bytes = Vec::with_capacity(e.len);
            unpack(zip, &e, &mut bytes)?;
            // An empty file has nothing to go through the packer.
            let level = [6, 9, 1, 5, 7, 8, 4, 3, 2]
                .into_iter()
                .filter(|_| !bytes.is_empty())
                .find(|&l| same(&bytes, packed, l));
            let before = &zip[at..e.start];
            out.extend(before);
            copy += before.len() as u64;
            if let Some(level) = level {
                out.extend(&bytes);
                steps.push((copy, bytes.len() as u64, level));
                copy = 0;
            } else {
                out.extend(packed);
                copy += packed.len() as u64;
            }
            at = e.start + e.packed;
        }
        out.extend(&zip[at..]);
        Ok((out, steps))
    }

    fn same(bytes: &[u8], packed: &[u8], level: u32) -> bool {
        let mut at = 0;
        let mut c = Compress::new(Compression::new(level), false);
        let whole = deflate(&mut c, bytes, true, |b| {
            // Stops at the first difference.
            if packed.get(at..at + b.len()) != Some(b) {
                return Err(bad("Different"));
            }
            at += b.len();
            Ok(())
        });
        whole.is_ok() && at == packed.len()
    }
}

#[cfg(all(test, feature = "make"))]
mod tests {
    use super::*;

    fn text(seed: u32, len: usize) -> Vec<u8> {
        let mut n = seed;
        std::iter::repeat_with(|| {
            n = n.wrapping_mul(1_103_515_245).wrapping_add(12345);
            b"leonida "[(n >> 16) as usize % 8]
        })
        .take(len)
        .collect()
    }

    /// A zip like Android's tools make, packed at `level`; 0 leaves it unpacked.
    fn zip(files: &[(&str, Vec<u8>, u32)]) -> Vec<u8> {
        let (mut out, mut dir) = (Vec::new(), Vec::new());
        for (name, bytes, level) in files {
            let mut data = Vec::new();
            if *level == 0 {
                data.clone_from(bytes);
            } else {
                let mut c = Compress::new(Compression::new(*level), false);
                deflate(&mut c, bytes, true, |b| {
                    data.extend(b);
                    Ok(())
                })
                .unwrap();
            }
            let at = out.len() as u32;
            let mut about = vec![20, 0, 0, 0, if *level == 0 { 0 } else { 8 }, 0];
            about.extend([0; 8]);
            about.extend((data.len() as u32).to_le_bytes());
            about.extend((bytes.len() as u32).to_le_bytes());
            about.extend((name.len() as u16).to_le_bytes());
            about.extend([0; 2]);
            out.extend(b"PK\x03\x04");
            out.extend(&about);
            out.extend(name.as_bytes());
            out.extend(data);
            dir.extend(b"PK\x01\x02\x14\x00");
            dir.extend(&about);
            dir.extend([0; 10]);
            dir.extend(at.to_le_bytes());
            dir.extend(name.as_bytes());
        }
        let (at, n) = (out.len() as u32, files.len() as u16);
        out.extend(&dir);
        out.extend(b"PK\x05\x06\0\0\0\0");
        out.extend(n.to_le_bytes());
        out.extend(n.to_le_bytes());
        out.extend((dir.len() as u32).to_le_bytes());
        out.extend(at.to_le_bytes());
        out.extend([0; 2]);
        out
    }

    #[test]
    fn a_zip_comes_out_the_same_and_small() {
        let big = text(1, 400_000);
        let mut changed = big.clone();
        changed.splice(1000..1010, *b"something else here");
        let old = zip(&[("a", big, 6), ("b", text(2, 5000), 0), ("empty", vec![], 6)]);
        let new = zip(&[
            ("a", changed, 9),
            ("b", text(2, 5000), 0),
            ("empty", vec![], 6),
        ]);
        let mut before = Vec::new();
        plain(&old, &mut before).unwrap();
        let d = make::delta(Kind::Zip, vec![], &before, &new).unwrap();
        assert!(d.len() < new.len() / 20, "{} of {}", d.len(), new.len());

        let (h, patch) = open(&d).unwrap();
        assert_eq!(h.kind, Kind::Zip);
        // Another release, a broken patch and a cut one are refused.
        assert!(apply(&h, patch, &new, Vec::new()).is_err());
        let mut broken = patch.to_vec();
        let middle = broken.len() / 2;
        broken[middle] ^= 1;
        assert!(apply(&h, &broken, &before, Vec::new()).is_err());
        assert!(open(&d[..12]).is_err());
        assert!(plain(&new[..new.len() - 30], Vec::new()).is_err());
    }

    #[test]
    fn stays_in_its_folder() {
        for f in ["../a", "a/../b", "/a", "c:/a", "a\\b", ""] {
            assert!(
                joined(std::path::Path::new("."), &[f.into()]).is_err(),
                "{f}"
            );
        }
    }
}
