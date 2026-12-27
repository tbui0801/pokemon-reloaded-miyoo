//! Pre-processed game data for devices that cannot hold the unpacked `.exe` in memory.
//!
//! Layout: magic, offset of the structure section, image blobs, then the structure section (a zlib
//! stream with every asset in GM's own serialisation). In the structure, pixel data is replaced by
//! a 13-byte token that says where the image's blob is. Real pixel data is always a multiple of
//! four bytes long, so the two cannot be confused.

use byteorder::{ReadBytesExt, WriteBytesExt, LE};
use gm8exe::{asset::*, GameAssets, GameVersion};
use std::{
    collections::HashMap,
    fs::File,
    io::{self, BufReader, BufWriter, Read, Seek, SeekFrom, Write},
    path::Path,
    sync::OnceLock,
};

const MAGIC: &[u8; 8] = b"RLDPAK02";
pub const TOKEN_LEN: usize = 13;
const KIND_ARGB: u8 = 0;
const KIND_PALETTE: u8 = 1;
/// A room: the length of its serialised form, then that form compressed.
const KIND_ROOM: u8 = 2;

type Fail = Box<dyn std::error::Error>;

/// Pixels as `0xAARRGGBB`, or as indices into a palette of such colours.
#[derive(Clone)]
pub enum Pixels {
    Argb(Vec<u32>),
    Palette(Box<[u32; 256]>, Vec<u8>),
}

impl Pixels {
    pub fn bytes(&self) -> usize {
        match self {
            Self::Argb(p) => p.len() * 4,
            Self::Palette(_, i) => i.len() + 1024,
        }
    }

    pub fn get(&self, i: usize) -> u32 {
        match self {
            Self::Argb(p) => p[i],
            Self::Palette(pal, idx) => pal[idx[i] as usize],
        }
    }

    /// Picks the palette form whenever the image has few enough colours for it.
    pub fn compact(mut argb: Vec<u32>) -> Self {
        for p in &mut argb {
            if *p >> 24 == 0 {
                *p = 0;
            }
        }
        if argb.len() < 512 {
            return Self::Argb(argb)
        }
        let mut palette = Box::new([0u32; 256]);
        let mut count = 0usize;
        // Open-addressed table of palette index + 1.
        let mut table = [0u16; 1024];
        let mut indices = Vec::with_capacity(argb.len());
        let mut last = (!argb[0], 0u8);
        for &p in &argb {
            if p != last.0 {
                let mut slot = (p.wrapping_mul(0x9E37_79B1) >> 22) as usize;
                loop {
                    match table[slot] {
                        0 if count == 256 => return Self::Argb(argb),
                        0 => {
                            palette[count] = p;
                            count += 1;
                            table[slot] = count as u16;
                            last = (p, (count - 1) as u8);
                            break
                        },
                        n if palette[n as usize - 1] == p => {
                            last = (p, (n - 1) as u8);
                            break
                        },
                        _ => slot = (slot + 1) & 1023,
                    }
                }
            }
            indices.push(last.1);
        }
        Self::Palette(palette, indices)
    }
}

/// Where an image lives in the pack.
#[derive(Clone, Copy)]
pub struct Token {
    kind: u8,
    offset: u64,
    len: u32,
}

impl Token {
    pub fn parse(data: &[u8]) -> Option<Self> {
        if data.len() != TOKEN_LEN {
            return None
        }
        Some(Self {
            kind: data[0],
            offset: u64::from_le_bytes(data[1..9].try_into().ok()?),
            len: u32::from_le_bytes(data[9..13].try_into().ok()?),
        })
    }

    fn to_bytes(self) -> Box<[u8]> {
        let mut out = vec![self.kind];
        out.extend_from_slice(&self.offset.to_le_bytes());
        out.extend_from_slice(&self.len.to_le_bytes());
        out.into_boxed_slice()
    }

    fn read(self) -> io::Result<Vec<u8>> {
        let file = PACK.get().ok_or_else(|| io::Error::other("no pack is open"))?;
        let mut packed = vec![0; self.len as usize];
        read_at(file, &mut packed, self.offset)?;
        Ok(packed)
    }

    /// Reads a whole room, tiles and instances included.
    pub fn load_room(self) -> Result<room::Room, Fail> {
        let packed = self.read()?;
        let (len, packed) = packed.split_at(4);
        let mut raw = vec![0; u32::from_le_bytes(len.try_into()?) as usize];
        lzzzz::lz4::decompress(packed, &mut raw)?;
        Ok(room::Room::deserialize_exe(raw.as_slice(), VERSION.get().copied().unwrap_or(GameVersion::GameMaker8_1), false)?)
    }

    /// Reads and unpacks the image from the pack that is currently open.
    pub fn load(self, pixel_count: usize) -> io::Result<Pixels> {
        let packed = self.read()?;
        let bad = |e: lzzzz::Error| io::Error::other(e.to_string());
        if self.kind == KIND_PALETTE {
            let mut raw = vec![0; 1024 + pixel_count];
            lzzzz::lz4::decompress(&packed, &mut raw).map_err(bad)?;
            let mut palette = Box::new([0u32; 256]);
            for (c, b) in palette.iter_mut().zip(raw.chunks_exact(4)) {
                *c = u32::from_le_bytes([b[0], b[1], b[2], b[3]]);
            }
            raw.drain(..1024);
            Ok(Pixels::Palette(palette, raw))
        } else {
            let mut raw = vec![0; pixel_count * 4];
            lzzzz::lz4::decompress(&packed, &mut raw).map_err(bad)?;
            Ok(Pixels::Argb(raw.chunks_exact(4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]])).collect()))
        }
    }
}

static PACK: OnceLock<File> = OnceLock::new();
static VERSION: OnceLock<GameVersion> = OnceLock::new();

#[cfg(unix)]
fn read_at(file: &File, buf: &mut [u8], offset: u64) -> io::Result<()> {
    std::os::unix::fs::FileExt::read_exact_at(file, buf, offset)
}

#[cfg(not(unix))]
fn read_at(file: &File, buf: &mut [u8], offset: u64) -> io::Result<()> {
    let mut file = file;
    file.seek(SeekFrom::Start(offset))?;
    file.read_exact(buf)
}

struct BlobWriter<W: Write> {
    out: W,
    offset: u64,
    seen: HashMap<Vec<u8>, Token>,
}

impl<W: Write> BlobWriter<W> {
    fn add(&mut self, bgra: &[u8]) -> Result<Box<[u8]>, Fail> {
        let argb = bgra.chunks_exact(4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]])).collect();
        let (kind, raw) = match Pixels::compact(argb) {
            Pixels::Argb(p) => (KIND_ARGB, p.iter().flat_map(|p| p.to_le_bytes()).collect::<Vec<u8>>()),
            Pixels::Palette(pal, idx) => {
                (KIND_PALETTE, pal.iter().flat_map(|p| p.to_le_bytes()).chain(idx).collect())
            },
        };
        let mut packed = Vec::new();
        lzzzz::lz4_hc::compress_to_vec(&raw, &mut packed, lzzzz::lz4_hc::CLEVEL_DEFAULT)?;
        self.store(kind, packed)
    }

    fn add_room(&mut self, raw: &[u8]) -> Result<Box<[u8]>, Fail> {
        let mut packed = (raw.len() as u32).to_le_bytes().to_vec();
        lzzzz::lz4_hc::compress_to_vec(raw, &mut packed, lzzzz::lz4_hc::CLEVEL_DEFAULT)?;
        self.store(KIND_ROOM, packed)
    }

    fn store(&mut self, kind: u8, packed: Vec<u8>) -> Result<Box<[u8]>, Fail> {
        if let Some(token) = self.seen.get(&packed).filter(|t| t.kind == kind) {
            return Ok(token.to_bytes())
        }
        self.out.write_all(&packed)?;
        let token = Token { kind, offset: self.offset, len: packed.len() as u32 };
        self.offset += packed.len() as u64;
        self.seen.insert(packed, token);
        Ok(token.to_bytes())
    }
}

const MISSING: u32 = u32::MAX;

/// Every asset is stored with its length, because the reader may leave trailing bytes unread.
fn write_list(out: &mut impl Write, list: &[Option<Vec<u8>>]) -> io::Result<()> {
    out.write_u32::<LE>(list.len() as u32)?;
    for item in list {
        out.write_u32::<LE>(item.as_ref().map_or(MISSING, |i| i.len() as u32))?;
        out.write_all(item.as_deref().unwrap_or_default())?;
    }
    Ok(())
}

fn serialise<T: Asset>(list: &[Option<Box<T>>], version: GameVersion) -> io::Result<Vec<Option<Vec<u8>>>> {
    list.iter()
        .map(|item| {
            item.as_ref()
                .map(|item| {
                    let mut out = Vec::new();
                    item.serialize_exe(&mut out, version).map(|()| out)
                })
                .transpose()
        })
        .collect()
}

fn read_list<T: Asset>(input: &mut impl Read, version: GameVersion) -> Result<Vec<Option<Box<T>>>, Fail> {
    (0..input.read_u32::<LE>()?)
        .map(|_| {
            let len = input.read_u32::<LE>()?;
            if len == MISSING {
                return Ok(None)
            }
            let mut data = (&mut *input).take(len.into());
            let item = T::deserialize_exe(&mut data, version, false)?;
            io::copy(&mut data, &mut io::sink())?;
            Ok(Some(Box::new(item)))
        })
        .collect()
}

/// Converts a parsed game into a pack.
fn write(mut assets: GameAssets, raw: &[Vec<Option<Vec<u8>>>], path: &Path) -> Result<(), Fail> {
    if !assets.extensions.is_empty() || !assets.included_files.is_empty() {
        return Err("games with extensions or included files are not supported by the pack format".into())
    }
    let mut out = BufWriter::new(File::create(path)?);
    out.write_all(MAGIC)?;
    out.write_u64::<LE>(0)?;
    let mut blobs = BlobWriter { out, offset: 16, seen: HashMap::new() };
    for frame in assets.sprites.iter_mut().flatten().flat_map(|s| s.frames.iter_mut()) {
        if frame.width != 0 && frame.height != 0 {
            frame.data = blobs.add(&frame.data)?;
        }
    }
    for background in assets.backgrounds.iter_mut().flatten() {
        if let Some(data) = &mut background.data {
            *data = blobs.add(data)?;
        }
    }
    let Some(rooms) = raw.last() else { return Err("no rooms".into()) };
    let rooms: Vec<Option<Vec<u8>>> = rooms
        .iter()
        .map(|r| r.as_ref().map(|r| blobs.add_room(r).map(|t| t.into_vec())).transpose())
        .collect::<Result<_, _>>()?;
    let structure = blobs.offset;
    let v = assets.version;
    let mut z = flate2::write::ZlibEncoder::new(blobs.out, flate2::Compression::best());
    z.write_u8(matches!(v, GameVersion::GameMaker8_1).into())?;
    bincode::serialize_into(
        &mut z,
        &(&assets.settings, &assets.help_dialog, &assets.constants, &assets.library_init_strings, &assets.room_order),
    )?;
    bincode::serialize_into(&mut z, &(assets.last_instance_id, assets.last_tile_id, assets.game_id, assets.guid))?;
    // Other assets keep their original bytes: GM's serialiser in gm8exe drops the newer fields.
    let [triggers, sounds, _, _, paths, scripts, fonts, timelines, objects, _] = raw else {
        return Err("unexpected number of asset lists".into())
    };
    write_list(&mut z, triggers)?;
    write_list(&mut z, sounds)?;
    write_list(&mut z, &serialise(&assets.sprites, v)?)?;
    write_list(&mut z, &serialise(&assets.backgrounds, v)?)?;
    for list in [paths, scripts, fonts, timelines, objects, &rooms] {
        write_list(&mut z, list)?;
    }
    let mut out = z.finish()?;
    out.seek(SeekFrom::Start(8))?;
    out.write_u64::<LE>(structure)?;
    out.flush()?;
    Ok(())
}

/// Where each room's full data is, by room index.
static ROOMS: OnceLock<Vec<Option<Token>>> = OnceLock::new();

pub fn room_token(id: usize) -> Option<Token> {
    ROOMS.get()?.get(id).copied().flatten()
}

/// The rooms of a game hold a million tiles and instances between them, so these come without
/// either: they are read again, with `Token::load_room`, when the player walks in.
fn read_rooms(input: &mut impl Read) -> Result<Vec<Option<Box<room::Room>>>, Fail> {
    let mut tokens = Vec::new();
    for _ in 0..input.read_u32::<LE>()? {
        let len = input.read_u32::<LE>()?;
        tokens.push(if len == MISSING {
            None
        } else {
            let mut data = vec![0; len as usize];
            input.read_exact(&mut data)?;
            Some(Token::parse(&data).ok_or("bad room entry")?)
        });
    }
    let rooms = tokens
        .iter()
        .map(|token| {
            token
                .map(|token| {
                    token.load_room().map(|mut room| {
                        room.tiles = Vec::new();
                        room.instances = Vec::new();
                        Box::new(room)
                    })
                })
                .transpose()
        })
        .collect::<Result<_, _>>()?;
    let _ = ROOMS.set(tokens);
    Ok(rooms)
}

/// Loads a pack and keeps it open so its images can be fetched on demand.
pub fn read(path: &Path) -> Result<GameAssets, Fail> {
    let mut file = File::open(path)?;
    let mut magic = [0; 8];
    file.read_exact(&mut magic)?;
    if &magic != MAGIC {
        return Err("not a Reloaded pack (or made by another version)".into())
    }
    let structure = file.read_u64::<LE>()?;
    file.seek(SeekFrom::Start(structure))?;
    let mut z = BufReader::with_capacity(1 << 16, flate2::read::ZlibDecoder::new(BufReader::with_capacity(1 << 16, file)));
    let version = if z.read_u8()? != 0 { GameVersion::GameMaker8_1 } else { GameVersion::GameMaker8_0 };
    let (settings, help_dialog, constants, library_init_strings, room_order) = bincode::deserialize_from(&mut z)?;
    let (last_instance_id, last_tile_id, game_id, guid) = bincode::deserialize_from(&mut z)?;
    let _ = PACK.set(File::open(path)?);
    let _ = VERSION.set(version);
    let assets = GameAssets {
        triggers: read_list(&mut z, version)?,
        sounds: read_list(&mut z, version)?,
        sprites: read_list(&mut z, version)?,
        backgrounds: read_list(&mut z, version)?,
        paths: read_list(&mut z, version)?,
        scripts: read_list(&mut z, version)?,
        fonts: read_list(&mut z, version)?,
        timelines: read_list(&mut z, version)?,
        objects: read_list(&mut z, version)?,
        rooms: read_rooms(&mut z)?,
        constants,
        extensions: Vec::new(),
        included_files: Vec::new(),
        version,
        dx_dll: Vec::new(),
        ico_file_raw: None,
        help_dialog,
        last_instance_id,
        last_tile_id,
        library_init_strings,
        room_order,
        settings,
        game_id,
        guid,
    };
    Ok(assets)
}

/// Command line entry: `pack GAME.exe OUT.pak`.
pub fn convert(exe: &Path, out: &Path) -> Result<(), Fail> {
    *gm8exe::reader::RAW_ASSETS.lock().unwrap() = Some(Vec::new());
    let assets = gm8exe::reader::from_exe(std::fs::read(exe)?, None::<fn(&str)>, false, true).map_err(|e| e.to_string())?;
    let raw = gm8exe::reader::RAW_ASSETS.lock().unwrap().take().unwrap_or_default();
    write(assets, &raw, out)
}
