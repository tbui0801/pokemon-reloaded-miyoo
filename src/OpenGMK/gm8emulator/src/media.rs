//! The game's loose media files (sprites, cries, music) in one archive.
//!
//! There are over thirty thousand of them, most in a single folder. On the FAT32 card of a handheld
//! that wastes hundreds of megabytes and makes every lookup scan megabytes of directory.
//!
//! Layout: magic, u32 count, then `count` entries of (u64 path hash, u32 offset, u32 length) sorted by
//! hash, then the files. Paths are relative to the game's folder, lower case, with forward slashes.

use std::{
    fs::File,
    io::{self, Write},
    os::unix::fs::FileExt,
    path::{Path, PathBuf},
    sync::OnceLock,
};

const MAGIC: &[u8; 8] = b"RLDMED01";
const ENTRY: usize = 16;

struct Archive {
    file: File,
    root: String,
    index: Vec<(u64, u32, u32)>,
}

static ARCHIVE: OnceLock<Option<Archive>> = OnceLock::new();

fn normalise(path: &str) -> String {
    let path = path.replace('\\', "/").to_lowercase();
    path.split('/').filter(|p| !p.is_empty() && *p != ".").collect::<Vec<_>>().join("/")
}

fn hash(path: &str) -> u64 {
    path.bytes().fold(0xcbf2_9ce4_8422_2325, |h, b| (h ^ u64::from(b)).wrapping_mul(0x0000_0100_0000_01b3))
}

fn load(path: &Path) -> io::Result<Archive> {
    let file = File::open(path)?;
    let mut head = [0; 12];
    file.read_exact_at(&mut head, 0)?;
    if &head[..8] != MAGIC {
        return Err(io::Error::other("not a media archive"))
    }
    let count = u32::from_le_bytes(head[8..].try_into().unwrap()) as usize;
    let mut raw = vec![0; count * ENTRY];
    file.read_exact_at(&mut raw, 12)?;
    let u32_at = |e: &[u8], i: usize| u32::from_le_bytes(e[i..i + 4].try_into().unwrap());
    let index = raw
        .chunks_exact(ENTRY)
        .map(|e| (u64::from_le_bytes(e[..8].try_into().unwrap()), u32_at(e, 8), u32_at(e, 12)))
        .collect();
    let root = std::env::current_dir()?.to_string_lossy().into_owned();
    Ok(Archive { file, root: normalise(&root) + "/", index })
}

/// Opens the archive, if there is one. Everything still works from loose files without it.
pub fn open(path: &Path) {
    let archive = load(path).map_err(|e| eprintln!("[media] {}: {}", path.display(), e)).ok();
    if let Some(a) = &archive {
        eprintln!("[media] {} files", a.index.len());
    }
    let _ = ARCHIVE.set(archive);
}

fn find(path: &str) -> Option<(&'static Archive, u32, u32)> {
    let archive = ARCHIVE.get()?.as_ref()?;
    let path = normalise(path);
    let key = hash(path.strip_prefix(&archive.root).unwrap_or(&path));
    let at = archive.index.binary_search_by_key(&key, |e| e.0).ok()?;
    let (_, offset, len) = archive.index[at];
    Some((archive, offset, len))
}

pub fn exists(path: &str) -> bool {
    find(path).is_some()
}

/// Reads a file from the archive, or from disk if it is not in there.
pub fn read(path: &str) -> io::Result<Vec<u8>> {
    match find(path) {
        Some((archive, offset, len)) => {
            let mut data = vec![0; len as usize];
            archive.file.read_exact_at(&mut data, offset.into())?;
            Ok(data)
        },
        None => std::fs::read(path),
    }
}

/// Folders the game or the player writes to stay as they are.
const LOOSE: [&str; 4] = ["char_custom", "partidas", "equipos", "capturas"];

pub fn packable(relative: &str) -> bool {
    let path = normalise(relative);
    !path.split('/').any(|part| LOOSE.contains(&part))
        && ["gmspr", "gif", "png", "bmp", "wav", "mid", "mp3"].iter().any(|e| path.ends_with(&format!(".{e}")))
}

/// Packs the media files under `root/data` and reads every one back.
pub fn create(root: &Path, out: &Path) -> io::Result<usize> {
    fn walk(dir: &Path, files: &mut Vec<PathBuf>) -> io::Result<()> {
        for entry in std::fs::read_dir(dir)? {
            let path = entry?.path();
            if path.is_dir() { walk(&path, files)? } else { files.push(path) }
        }
        Ok(())
    }
    let mut files = Vec::new();
    walk(&root.join("data"), &mut files)?;
    files.sort();
    let mut entries = Vec::new();
    for file in files {
        let relative = file.strip_prefix(root).unwrap().to_string_lossy().into_owned();
        if packable(&relative) {
            entries.push((hash(&normalise(&relative)), std::fs::read(&file)?));
        }
    }
    let mut offset = 12 + entries.len() * ENTRY;
    let mut index: Vec<(u64, u32, u32)> = Vec::new();
    for (key, data) in &entries {
        index.push((*key, u32::try_from(offset).map_err(io::Error::other)?, data.len() as u32));
        offset += data.len();
    }
    index.sort();
    if index.windows(2).any(|w| w[0].0 == w[1].0) {
        return Err(io::Error::other("two paths share a hash"))
    }
    let mut file = io::BufWriter::new(File::create(out)?);
    file.write_all(MAGIC)?;
    file.write_all(&(entries.len() as u32).to_le_bytes())?;
    for (key, offset, len) in &index {
        file.write_all(&key.to_le_bytes())?;
        file.write_all(&offset.to_le_bytes())?;
        file.write_all(&len.to_le_bytes())?;
    }
    for (_, data) in &entries {
        file.write_all(data)?;
    }
    file.into_inner().map_err(|e| e.into_error())?.sync_all()?;

    let archive = load(out)?;
    for (key, data) in &entries {
        let at = archive.index.binary_search_by_key(key, |e| e.0).map_err(|_| io::Error::other("missing entry"))?;
        let mut back = vec![0; archive.index[at].2 as usize];
        archive.file.read_exact_at(&mut back, archive.index[at].1.into())?;
        if back != *data {
            return Err(io::Error::other("read back different data"))
        }
    }
    Ok(entries.len())
}
