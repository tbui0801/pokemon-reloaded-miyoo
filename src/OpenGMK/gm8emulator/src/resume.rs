//! Leaving and coming back at the same place, for the Miyoo.
//!
//! The state of the game is taken between two frames. The game also waits inside its scripts (every
//! dialogue does), and what a running script was doing cannot be stored, so a snapshot is kept in
//! memory from just before each frame that a button press could have made block. Leaving during such
//! a wait stores that one: the dialogue starts again.
//!
//! Stored are the things this game changes while it runs. It uses no surfaces, data structures,
//! 3D or external libraries, so those are left out.

use crate::{
    asset::{Background, Sprite},
    game::{draw, particle, Game, RoomState},
    gml::{self, rand::Random, Value},
    instance::DummyFieldHolder,
    math::Real,
    miyoo,
    render::{atlas::AtlasRef, DynamicImage, RendererState},
    types::{Colour, ID},
};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, HashSet},
    fs,
    io::{Read, Write},
    path::Path,
    rc::Rc,
    time::{Duration, Instant},
};

const FILE: &str = "data/resume.bin";
/// The state that was loaded last. It is moved here first, so a bad one cannot stop the game twice.
const USED: &str = "data/resume-used.bin";
const MAGIC: &[u8; 8] = b"RLDRES02";

/// How the assets were before the game changed any.
struct Boot {
    fields: usize,
    stock: i32,
    sprites: Vec<Option<(i32, i32)>>,
    backgrounds: usize,
    parents: Vec<Option<i32>>,
    persistent: Vec<Option<bool>>,
    /// Differs between builds and games, whose states do not fit each other.
    identity: u64,
}

/// Sprites, backgrounds and images made while the game runs. They change rarely.
struct Extra {
    print: Vec<(u32, u32, i32, i32, i32)>,
    assets: Vec<u8>,
    images: Vec<DynamicImage>,
}

/// Copies of the parts of the game. They are only encoded when the state is written.
struct Snapshot {
    fields: usize,
    room: RoomState,
    stored_rooms: Vec<RoomState>,
    globals: DummyFieldHolder,
    globalvars: crate::types::FastSet<usize>,
    particles: particle::Manager,
    rand: Random,
    renderer: RendererState,
    misc: Misc,
    extra: Rc<Extra>,
    taken: Instant,
}

/// What a script did to an event of an object.
#[derive(Clone, Default, Serialize, Deserialize)]
pub struct ChangedEvent {
    /// The code it came with was removed.
    pub cleared: bool,
    pub added: Vec<Vec<u8>>,
}

#[derive(Default)]
pub struct Resume {
    /// Many events are being changed: the lists made from them are made once, at the end.
    pub restoring: bool,
    boot: Option<Boot>,
    last: Option<Snapshot>,
    /// Scripts are running, so the state cannot be taken right now.
    pub in_frame: bool,
    /// What `sound_replace` loaded: file, kind, preload.
    pub sound_files: BTreeMap<i32, (String, i32, bool)>,
    /// Event code changed with `object_event_add`, or removed.
    pub events: BTreeMap<(i32, i32, i32), ChangedEvent>,
    snapshots: u32,
    total_ms: f64,
    worst_ms: f64,
}

#[derive(Serialize, Deserialize)]
struct Misc {
    last_instance_id: ID,
    last_tile_id: ID,
    view_current: usize,
    background_colour: Colour,
    game_start: bool,
    auto_draw: bool,
    draw_font_id: ID,
    draw_colour: Colour,
    draw_alpha: Real,
    draw_halign: draw::Halign,
    draw_valign: draw::Valign,
    transition_kind: i32,
    transition_steps: i32,
    cursor_sprite: i32,
    cursor_sprite_frame: u32,
    score: i32,
    lives: i32,
    health: Real,
    keyboard_string: gml::String,
    width: u32,
    height: u32,
    sound_files: BTreeMap<i32, (String, i32, bool)>,
    looping: Vec<i32>,
    volumes: Vec<(i32, u32)>,
    volume: u32,
    parents: Vec<(i32, i32)>,
    persistent: Vec<(i32, bool)>,
    events: BTreeMap<(i32, i32, i32), ChangedEvent>,
}

type Core = (
    Vec<Box<[u8]>>,
    RoomState,
    Vec<RoomState>,
    DummyFieldHolder,
    crate::types::FastSet<usize>,
    particle::Manager,
    Random,
    RendererState,
    Misc,
);
type ChangedAssets = (Vec<(u32, Option<Box<Sprite>>)>, Vec<(u32, Option<Box<Background>>)>);

fn hash(state: u64, data: &[u8]) -> u64 {
    data.iter().fold(state, |h, b| (h ^ u64::from(*b)).wrapping_mul(0x100_0000_01B3))
}

/// Removes the state for the next start, because the game went on after it.
pub fn forget() {
    let _ = fs::remove_file(FILE);
}

/// Remembers how things are before the first room is loaded. Must run before any script.
pub fn boot(game: &mut Game) {
    let assets = &game.assets;
    let mut identity = 0xCBF2_9CE4_8422_2325;
    for field in game.compiler.fields_from(0) {
        identity = hash(hash(identity, field), &[0]);
    }
    let fields = game.compiler.fields_from(0).len();
    let stock = game.renderer.stock_images();
    for n in [stock as usize, assets.sprites.len(), assets.scripts.len(), assets.objects.len(), game.game_id as usize] {
        identity = hash(identity, &(n as u64).to_le_bytes());
    }
    identity = hash(identity, env!("CARGO_PKG_VERSION").as_bytes());
    game.resume.boot = Some(Boot {
        fields,
        stock,
        sprites: assets.sprites.iter().map(|s| s.as_ref().map(|s| (s.origin_x, s.origin_y))).collect(),
        backgrounds: assets.backgrounds.len(),
        parents: assets.objects.iter().map(|o| o.as_ref().map(|o| o.parent_index)).collect(),
        persistent: assets.rooms.iter().map(|r| r.as_ref().map(|r| r.persistent)).collect(),
        identity,
    });
}

fn changed_sprites<'a>(game: &'a Game, boot: &'a Boot) -> impl Iterator<Item = (u32, &'a Option<Box<Sprite>>)> + 'a {
    game.assets.sprites.iter().enumerate().filter_map(move |(i, sprite)| {
        let changed = match (sprite, boot.sprites.get(i)) {
            (Some(s), Some(Some(origin))) => {
                *origin != (s.origin_x, s.origin_y) || s.frames.iter().any(|f| f.atlas_ref.0 >= boot.stock)
            },
            (None, Some(None)) => false,
            _ => true,
        };
        changed.then_some((i as u32, sprite))
    })
}

fn changed_backgrounds<'a>(game: &'a Game, boot: &'a Boot) -> impl Iterator<Item = (u32, &'a Option<Box<Background>>)> + 'a {
    game.assets.backgrounds.iter().enumerate().filter_map(move |(i, background)| {
        let made = background.as_ref().and_then(|b| b.atlas_ref).is_some_and(|AtlasRef(r)| r >= boot.stock);
        (i >= boot.backgrounds || made).then_some((i as u32, background))
    })
}

fn take_extra(game: &Game, boot: &Boot, last: Option<&Rc<Extra>>) -> bincode::Result<Rc<Extra>> {
    let mut print = Vec::new();
    for (i, sprite) in changed_sprites(game, boot) {
        match sprite {
            Some(s) => {
                print.push((i, s.frames.len() as u32, s.frames.first().map_or(-1, |f| f.atlas_ref.0), s.origin_x, s.origin_y))
            },
            None => print.push((i, u32::MAX, 0, 0, 0)),
        }
    }
    for (i, background) in changed_backgrounds(game, boot) {
        print.push((i, u32::MAX - 1, background.as_ref().and_then(|b| b.atlas_ref).map_or(-1, |r| r.0), 0, 0));
    }
    let images = game.renderer.dynamic_images();
    if let Some(last) = last {
        if last.print == print
            && last.images.len() == images.len()
            && last.images.iter().zip(&images).all(|(a, b)| a.id == b.id && Rc::ptr_eq(&a.image, &b.image))
        {
            return Ok(last.clone())
        }
    }
    let sprites: Vec<_> = changed_sprites(game, boot).collect();
    let backgrounds: Vec<_> = changed_backgrounds(game, boot).collect();
    let assets = bincode::serialize(&(sprites, backgrounds))?;
    Ok(Rc::new(Extra { print, assets, images }))
}

fn take(game: &mut Game) {
    let Some(boot) = game.resume.boot.take() else { return };
    let start = Instant::now();
    let result = (|| -> bincode::Result<Snapshot> {
        let extra = take_extra(game, &boot, game.resume.last.as_ref().map(|s| &s.extra))?;
        let objects = game.assets.objects.iter().zip(&boot.parents).enumerate();
        let rooms = game.assets.rooms.iter().zip(&boot.persistent).enumerate();
        let misc = Misc {
            last_instance_id: game.last_instance_id,
            last_tile_id: game.last_tile_id,
            view_current: game.view_current,
            background_colour: game.background_colour,
            game_start: game.game_start,
            auto_draw: game.auto_draw,
            draw_font_id: game.draw_font_id,
            draw_colour: game.draw_colour,
            draw_alpha: game.draw_alpha,
            draw_halign: game.draw_halign,
            draw_valign: game.draw_valign,
            transition_kind: game.transition_kind,
            transition_steps: game.transition_steps,
            cursor_sprite: game.cursor_sprite,
            cursor_sprite_frame: game.cursor_sprite_frame,
            score: game.score,
            lives: game.lives,
            health: game.health,
            keyboard_string: game.keyboard_string.clone(),
            width: game.unscaled_width,
            height: game.unscaled_height,
            sound_files: game.resume.sound_files.clone(),
            looping: game.audio.looping(),
            volumes: (0i32..)
                .zip(&game.assets.sounds)
                .filter_map(|(i, s)| Some((i, s.as_ref()?.handle.volume_bits()?)))
                .collect(),
            volume: game.audio.global_volume_bits(),
            parents: objects
                .filter_map(|(i, (o, was))| o.as_ref().map(|o| o.parent_index).filter(|p| Some(*p) != *was).map(|p| (i as i32, p)))
                .collect(),
            persistent: rooms
                .filter_map(|(i, (r, was))| r.as_ref().map(|r| r.persistent).filter(|p| Some(*p) != *was).map(|p| (i as i32, p)))
                .collect(),
            events: game.resume.events.clone(),
        };
        let mut renderer = game.renderer.state();
        renderer.texture_rects = Vec::new();
        Ok(Snapshot {
            fields: game.compiler.fields_from(boot.fields).len(),
            room: game.room.clone(),
            stored_rooms: game.stored_rooms.clone(),
            globals: game.globals.clone(),
            globalvars: game.globalvars.clone(),
            particles: game.particles.clone(),
            rand: game.rand.clone(),
            renderer,
            misc,
            extra,
            taken: start,
        })
    })();
    game.resume.boot = Some(boot);
    match result {
        Ok(snapshot) => {
            let images = snapshot.extra.images.len();
            game.resume.last = Some(snapshot);
            let ms = start.elapsed().as_secs_f64() * 1000.0;
            game.resume.snapshots += 1;
            game.resume.total_ms += ms;
            game.resume.worst_ms = game.resume.worst_ms.max(ms);
            if game.resume.snapshots == 20 {
                let (mean, worst) = (game.resume.total_ms / 20.0, game.resume.worst_ms);
                eprintln!("[resume] 20 snapshots: {:.1} ms each, {:.1} at most, {} images", mean, worst, images);
                (game.resume.snapshots, game.resume.total_ms, game.resume.worst_ms) = (0, 0.0, 0.0);
            }
        },
        Err(e) => eprintln!("[resume] could not take the state: {}", e),
    }
}

fn write(game: &Game) -> std::io::Result<()> {
    let (Some(boot), Some(snapshot)) = (&game.resume.boot, &game.resume.last) else {
        return Err(std::io::Error::other("no state yet"))
    };
    let start = Instant::now();
    let temporary = format!("{}.new", FILE);
    let mut out = std::io::BufWriter::new(fs::File::create(&temporary)?);
    out.write_all(MAGIC)?;
    out.write_all(&boot.identity.to_le_bytes())?;
    let mut size = 0;
    let mut chunk = |raw: &[u8]| -> std::io::Result<()> {
        let mut packed = Vec::new();
        lzzzz::lz4::compress_to_vec(raw, &mut packed, lzzzz::lz4::ACC_LEVEL_DEFAULT).map_err(|e| std::io::Error::other(e.to_string()))?;
        out.write_all(&(raw.len() as u32).to_le_bytes())?;
        out.write_all(&(packed.len() as u32).to_le_bytes())?;
        out.write_all(&hash(0, &packed).to_le_bytes())?;
        out.write_all(&packed)?;
        size += packed.len();
        Ok(())
    };
    let s = snapshot;
    // The same layout as `Core`. Names are only ever added, so the first ones are those of the snapshot.
    let core = bincode::serialize(&(
        &game.compiler.fields_from(boot.fields)[..s.fields],
        &s.room,
        &s.stored_rooms,
        &s.globals,
        &s.globalvars,
        &s.particles,
        &s.rand,
        &s.renderer,
        &s.misc,
    ))
    .map_err(|e| std::io::Error::other(e.to_string()))?;
    chunk(&core)?;
    chunk(&snapshot.extra.assets)?;
    chunk(&(snapshot.extra.images.len() as u32).to_le_bytes())?;
    for image in &snapshot.extra.images {
        chunk(&game.renderer.encode_image(image))?;
    }
    out.flush()?;
    out.get_ref().sync_all()?;
    drop(out);
    fs::rename(&temporary, FILE)?;
    eprintln!(
        "[resume] wrote {} KB in {} ms, state is {} ms old",
        size / 1024,
        start.elapsed().as_millis(),
        snapshot.taken.elapsed().as_millis()
    );
    Ok(())
}

fn store(game: &Game, leave: bool) {
    if let Err(e) = write(game) {
        eprintln!("[resume] could not write the state: {}", e);
    }
    miyoo::stored(leave);
}

/// Between two frames: takes the state when it is time to, and leaves if asked to.
pub fn between_frames(game: &mut Game) {
    if let Some((_, leave)) = miyoo::store_request() {
        take(game);
        store(game, leave);
        return
    }
    let age = game.resume.last.as_ref().map(|s| s.taken);
    let pressed = miyoo::last_press();
    let due = age.map_or(true, |t| {
        t.elapsed() > Duration::from_millis(1000) || (pressed > Some(t) && t.elapsed() > Duration::from_millis(150))
    });
    if due {
        take(game);
    }
}

/// While a script waits. A frame that is merely busy gets the chance to end first.
pub fn while_waiting(game: &Game) {
    if game.resume.in_frame {
        if let Some((_, leave)) = miyoo::store_request().filter(|(since, _)| since.elapsed() > Duration::from_millis(300)) {
            store(game, leave);
        }
    }
}

fn read(boot: &Boot) -> Result<(Core, ChangedAssets, Vec<Vec<u8>>), Box<dyn std::error::Error>> {
    fs::rename(FILE, USED)?;
    let mut data = Vec::new();
    fs::File::open(Path::new(USED))?.read_to_end(&mut data)?;
    let mut rest = data.as_slice();
    let mut bytes = |n: usize| -> Result<&[u8], &'static str> {
        if rest.len() < n {
            return Err("the file is cut off")
        }
        let (a, b) = rest.split_at(n);
        rest = b;
        Ok(a)
    };
    if bytes(8)? != MAGIC || bytes(8)? != boot.identity.to_le_bytes() {
        return Err("it was made by another version".into())
    }
    let mut chunk = || -> Result<Vec<u8>, Box<dyn std::error::Error>> {
        let raw = u32::from_le_bytes(bytes(4)?.try_into()?) as usize;
        let packed = u32::from_le_bytes(bytes(4)?.try_into()?) as usize;
        let sum = u64::from_le_bytes(bytes(8)?.try_into()?);
        let packed = bytes(packed)?;
        if hash(0, packed) != sum || raw > 64 << 20 {
            return Err("the file is damaged".into())
        }
        let mut out = vec![0; raw];
        lzzzz::lz4::decompress(packed, &mut out)?;
        Ok(out)
    };
    let core = bincode::deserialize(&chunk()?)?;
    let assets = bincode::deserialize(&chunk()?)?;
    let images = u32::from_le_bytes(chunk()?.as_slice().try_into()?);
    let images = (0..images).map(|_| chunk()).collect::<Result<_, _>>()?;
    Ok((core, assets, images))
}

/// Puts the stored state back, in place of loading the first room. False if there is none to use.
pub fn restore(game: &mut Game) -> bool {
    if !Path::new(FILE).is_file() {
        return false
    }
    let start = Instant::now();
    let Some(boot) = &game.resume.boot else { return false };
    let (core, (sprites, backgrounds), images) = match read(boot) {
        Ok(state) => state,
        Err(e) => {
            eprintln!("[resume] state not used: {}", e);
            return false
        },
    };
    let read_ms = start.elapsed().as_millis();
    let (fields, room, stored_rooms, globals, globalvars, particles, rand, renderer, misc) = core;
    for image in &images {
        game.renderer.restore_image(image);
    }
    for (i, sprite) in sprites {
        let i = i as usize;
        if i >= game.assets.sprites.len() {
            game.assets.sprites.resize_with(i + 1, || None);
        }
        if let Some(s) = &sprite {
            for frame in &s.frames {
                game.renderer.set_sprite_origin(frame.atlas_ref, s.origin_x as f32, s.origin_y as f32);
            }
        }
        game.assets.sprites[i] = sprite;
    }
    for (i, background) in backgrounds {
        let i = i as usize;
        if i >= game.assets.backgrounds.len() {
            game.assets.backgrounds.resize_with(i + 1, || None);
        }
        game.assets.backgrounds[i] = background;
    }
    game.compiler.add_fields(fields);
    game.room = room;
    game.stored_rooms = stored_rooms;
    game.globals = globals;
    game.globalvars = globalvars;
    game.particles = particles;
    game.rand = rand;
    game.last_instance_id = misc.last_instance_id;
    game.last_tile_id = misc.last_tile_id;
    game.view_current = misc.view_current;
    game.background_colour = misc.background_colour;
    game.game_start = misc.game_start;
    game.auto_draw = misc.auto_draw;
    game.draw_font_id = misc.draw_font_id;
    game.draw_colour = misc.draw_colour;
    game.draw_alpha = misc.draw_alpha;
    game.draw_halign = misc.draw_halign;
    game.draw_valign = misc.draw_valign;
    game.transition_kind = misc.transition_kind;
    game.transition_steps = misc.transition_steps;
    game.cursor_sprite = misc.cursor_sprite;
    game.cursor_sprite_frame = misc.cursor_sprite_frame;
    game.score = misc.score;
    game.lives = misc.lives;
    game.health = misc.health;
    game.keyboard_string = misc.keyboard_string;
    game.scene_change = None;
    game.resize_window(misc.width, misc.height);
    game.renderer.set_state(&renderer);

    let warn = |what: &str, result: gml::Result<Value>| {
        if let Err(e) = result {
            eprintln!("[resume] {}: {}", what, e);
        }
    };
    game.resume.restoring = true;
    for (object, parent) in misc.parents {
        warn("parent", game.object_set_parent(&[object.into(), parent.into()]));
    }
    for ((object, kind, number), event) in misc.events {
        let key = [Value::from(object), kind.into(), number.into()];
        if event.cleared {
            warn("event", game.object_event_clear(&key));
        }
        for code in event.added {
            let [a, b, c] = key.clone();
            warn("event", game.object_event_add(&[a, b, c, Value::Str(code.as_slice().into())]));
        }
    }
    game.resume.restoring = false;
    game.refresh_event_holders();
    for (room, persistent) in misc.persistent {
        if let Some(Some(room)) = game.assets.rooms.get_mut(room as usize) {
            room.persistent = persistent;
        }
    }
    let sounds = Instant::now();
    for (sound, (file, kind, preload)) in misc.sound_files {
        // The title music takes seconds to decode, and the title screen loads it again itself.
        if file.contains("Music_Intro") && !misc.looping.contains(&sound) {
            continue
        }
        warn("sound", game.sound_replace(&[sound.into(), Value::Str(file.as_str().into()), kind.into(), preload.into()]));
    }
    game.audio.set_global_volume_bits(misc.volume);
    for (sound, volume) in misc.volumes {
        if let Some(Some(sound)) = game.assets.sounds.get(sound as usize) {
            sound.handle.set_volume_bits(volume);
        }
    }
    for sound in misc.looping {
        warn("music", game.sound_loop(&[sound.into()]));
    }
    eprintln!(
        "[resume] back in room {} after {} ms (reading {}, sounds {})",
        game.room.id,
        start.elapsed().as_millis(),
        read_ms,
        sounds.elapsed().as_millis()
    );
    true
}
