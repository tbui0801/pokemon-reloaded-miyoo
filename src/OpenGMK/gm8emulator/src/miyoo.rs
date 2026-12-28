//! Miyoo Mini Plus platform layer: the panel, buttons and sound card through the device's SDL 1.2.
//!
//! One thread owns SDL. It scales and flips finished frames, which keeps that work off the core the
//! game runs on, and turns button events into the keys the game expects.

use crate::render::Scaling;
use font8x8::UnicodeFonts;
use ramen::{
    input::Key,
    platform::android::{self as events, InputEvent},
};
use std::{
    ffi::{c_char, c_int, c_void, CStr},
    sync::{
        atomic::{AtomicU32, Ordering},
        Condvar, Mutex, OnceLock,
    },
    time::{Duration, Instant},
};

pub const SCREEN_W: u32 = 640;
pub const SCREEN_H: u32 = 480;

/// Registers the screen. Must run before the game creates its window.
pub fn init() {
    // The window backend only checks that this is not null.
    events::set_native_window(std::ptr::NonNull::dangling().as_ptr(), SCREEN_W, SCREEN_H);
    scripted_input();
    if std::env::var_os("MIYOO_HEADLESS").is_none() {
        std::thread::Builder::new().name("screen".into()).spawn(screen_thread).unwrap();
    }
}

macro_rules! sdl {
    ($($name:ident: fn($($arg:ty),*) $(-> $ret:ty)?;)*) => {
        #[allow(non_snake_case)]
        struct Sdl { $($name: unsafe extern "C" fn($($arg),*) $(-> $ret)?,)* }

        impl Sdl {
            /// Loaded at run time, so the program still starts (and can be tested) without SDL.
            fn load() -> Option<Self> {
                unsafe {
                    let lib = libc::dlopen(c"libSDL-1.2.so.0".as_ptr(), libc::RTLD_NOW | libc::RTLD_GLOBAL);
                    if lib.is_null() {
                        eprintln!("[miyoo] no SDL: {}", CStr::from_ptr(libc::dlerror()).to_string_lossy());
                        return None
                    }
                    Some(Self { $($name: {
                        let f = libc::dlsym(lib, concat!(stringify!($name), "\0").as_ptr().cast());
                        if f.is_null() {
                            eprintln!("[miyoo] SDL has no {}", stringify!($name));
                            return None
                        }
                        std::mem::transmute::<*mut c_void, unsafe extern "C" fn($($arg),*) $(-> $ret)?>(f)
                    },)* })
                }
            }

            fn error(&self) -> String {
                unsafe { CStr::from_ptr((self.SDL_GetError)()).to_string_lossy().into_owned() }
            }
        }
    };
}

sdl! {
    SDL_InitSubSystem: fn(u32) -> c_int;
    SDL_SetVideoMode: fn(c_int, c_int, c_int, u32) -> *mut Surface;
    SDL_ShowCursor: fn(c_int) -> c_int;
    SDL_LockSurface: fn(*mut Surface) -> c_int;
    SDL_UnlockSurface: fn(*mut Surface);
    SDL_Flip: fn(*mut Surface) -> c_int;
    SDL_PollEvent: fn(*mut Event) -> c_int;
    SDL_OpenAudio: fn(*mut AudioSpec, *mut AudioSpec) -> c_int;
    SDL_PauseAudio: fn(c_int);
    SDL_GetError: fn() -> *const c_char;
}

fn sdl() -> Option<&'static Sdl> {
    static SDL: OnceLock<Option<Sdl>> = OnceLock::new();
    SDL.get_or_init(Sdl::load).as_ref()
}

const INIT_AUDIO: u32 = 0x10;
const INIT_VIDEO: u32 = 0x20;
const HWSURFACE_DOUBLEBUF: u32 = 0x4000_0001;

#[repr(C)]
struct Surface {
    flags: u32,
    format: *const c_void,
    w: c_int,
    h: c_int,
    pitch: u16,
    pixels: *mut u8,
}

/// `SDL_KeyboardEvent`, padded to more than the size of the whole `SDL_Event` union.
#[repr(C)]
struct Event {
    kind: u8,
    which: u8,
    state: u8,
    scancode: u8,
    _pad: [u8; 3],
    sym: c_int,
    _rest: [u32; 14],
}

#[repr(C)]
struct AudioSpec {
    freq: c_int,
    format: u16,
    channels: u8,
    silence: u8,
    samples: u16,
    padding: u16,
    size: u32,
    callback: unsafe extern "C" fn(*mut c_void, *mut u8, c_int),
    userdata: *mut c_void,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Pad { Up, Down, Left, Right, A, B, X, Y, L1, R1, L2, R2, Start, Select, Menu }

/// What the device's SDL reports for each button.
fn pad_button(sym: c_int) -> Option<Pad> {
    Some(match sym {
        273 => Pad::Up,
        274 => Pad::Down,
        275 => Pad::Right,
        276 => Pad::Left,
        32 => Pad::A,
        306 => Pad::B,
        304 => Pad::X,
        308 => Pad::Y,
        101 => Pad::L1,
        116 => Pad::R1,
        9 => Pad::L2,
        8 => Pad::R2,
        13 => Pad::Start,
        305 => Pad::Select,
        27 => Pad::Menu,
        _ => return None,
    })
}

/// The game's default key for each button, alone and with MENU held.
fn game_key(pad: Pad, menu: bool) -> Option<Key> {
    Some(match (pad, menu) {
        (Pad::Up, false) => Key::UpArrow,
        (Pad::Down, false) => Key::DownArrow,
        (Pad::Left, false) => Key::LeftArrow,
        (Pad::Right, false) => Key::RightArrow,
        (Pad::A, false) => Key::Z,
        (Pad::B, false) => Key::X,
        (Pad::X, false) => Key::C,
        (Pad::Y, false) => Key::V,
        (Pad::L1, false) => Key::S,
        (Pad::R1, false) => Key::B,
        (Pad::L2, false) => Key::M,
        (Pad::R2, false) => Key::O,
        (Pad::Start, false) => Key::Return,
        (Pad::Select, false) => Key::Space,
        // Field moves on the map, the six team members in battle.
        (Pad::Up, true) => Key::Alpha1,
        (Pad::Right, true) => Key::Alpha2,
        (Pad::Down, true) => Key::Alpha3,
        (Pad::Left, true) => Key::Alpha4,
        (Pad::L1, true) => Key::Alpha5,
        (Pad::R1, true) => Key::Alpha6,
        (Pad::L2, true) => Key::Alpha7,
        (Pad::R2, true) => Key::Alpha8,
        (Pad::A, true) => Key::A,
        (Pad::B, true) => Key::Escape,
        // Skips the long cutscenes.
        (Pad::X, true) => Key::D,
        (Pad::Y, true) => Key::E,
        (Pad::Start, true) => Key::F5,
        (Pad::Select, true) => Key::P,
        (Pad::Menu, _) => return None,
    })
}

const MENU_HOLD: Duration = Duration::from_millis(1500);
/// MENU released sooner than this, and not used as a modifier, asks for Game Switcher.
const MENU_TAP: Duration = Duration::from_millis(500);
/// How long the question for Game Switcher stays.
const ASK_TIME: Duration = Duration::from_secs(15);

/// Onion opens Game Switcher after the game if this file exists. Set by the Ports entry.
fn switcher_flag() -> Option<&'static str> {
    static FLAG: OnceLock<Option<String>> = OnceLock::new();
    FLAG.get_or_init(|| std::env::var("RELOADED_SWITCHER").ok().filter(|p| !p.is_empty())).as_deref()
}

/// When each part of a save was last written: the game itself, then its summary for the load menu.
static SAVED: Mutex<(Option<Instant>, Option<Instant>)> = Mutex::new((None, None));

/// Called after a file of a save slot has been written completely.
pub fn save_written(path: &std::path::Path) {
    let mut saved = SAVED.lock().unwrap();
    match path.extension().and_then(|e| e.to_str()) {
        Some("savc") => saved.0 = Some(Instant::now()),
        Some("nfo") => saved.1 = Some(Instant::now()),
        _ => (),
    }
}

/// Whether a save that began after `since` is on disk, summary included.
fn save_finished(since: Instant) -> bool {
    let (game, summary) = *SAVED.lock().unwrap();
    let Some(game) = game.filter(|t| *t > since) else { return false };
    match summary.filter(|t| *t >= game) {
        Some(summary) => summary.elapsed() > Duration::from_millis(500),
        None => game.elapsed() > Duration::from_secs(4),
    }
}

fn leave_to_switcher(flag: &str) -> ! {
    if let Err(e) = std::fs::write(flag, "") {
        eprintln!("[miyoo] {}: {}", flag, e);
    }
    unsafe { libc::sync() };
    std::process::exit(0)
}

#[derive(Default)]
struct Buttons {
    /// The key each held button pressed, to release that same key whatever has changed since.
    held: Vec<(Pad, Key)>,
    menu_since: Option<Instant>,
    /// Since when the question for Game Switcher is on the screen.
    asking: Option<Instant>,
    osk: Keyboard,
}

impl Buttons {
    fn event(&mut self, pad: Pad, down: bool) {
        if pad == Pad::Menu {
            let since = std::mem::replace(&mut self.menu_since, down.then(Instant::now));
            // A modifier's time is in the future, so it never counts as a tap.
            let tap = since.and_then(|t| Instant::now().checked_duration_since(t)).is_some_and(|d| d < MENU_TAP);
            if !down && tap {
                self.menu_tap();
            }
            return
        }
        if !down {
            self.held.retain(|&(p, key)| {
                if p == pad {
                    events::push_input(InputEvent::KeyUp { key });
                }
                p != pad
            });
            return
        }
        let menu = self.menu_since.is_some();
        if menu {
            // Used as a modifier, so holding it no longer quits.
            self.menu_since = Some(Instant::now() + Duration::from_secs(3600));
            self.ask(None);
        }
        if !menu && self.osk.open {
            self.osk.press(pad);
        } else if let Some(key) = game_key(pad, menu) {
            events::push_input(InputEvent::KeyDown { key, text: None });
            self.held.push((pad, key));
        }
    }

    fn ask(&mut self, since: Option<Instant>) {
        if self.asking.is_some() != since.is_some() {
            self.osk.dirty = true;
        }
        self.asking = since;
    }

    /// The first tap opens the game's own question about saving, the second leaves at once.
    fn menu_tap(&mut self) {
        let Some(flag) = switcher_flag() else { return };
        if self.asking.is_some() {
            eprintln!("[miyoo] MENU twice: Game Switcher without saving");
            leave_to_switcher(flag);
        }
        self.ask(Some(Instant::now()));
        if !self.osk.open {
            events::push_input(InputEvent::KeyDown { key: Key::F5, text: None });
            events::push_input(InputEvent::KeyUp { key: Key::F5 });
        }
    }

    fn tick(&mut self) {
        if let (Some(since), Some(flag)) = (self.asking, switcher_flag()) {
            if save_finished(since) {
                eprintln!("[miyoo] saved: Game Switcher");
                leave_to_switcher(flag);
            }
            // Once the save has begun, wait for its end.
            if since.elapsed() > ASK_TIME && !SAVED.lock().unwrap().0.is_some_and(|t| t > since) {
                self.ask(None);
            }
        }
        if self.menu_since.is_some_and(|t| Instant::now().checked_duration_since(t).is_some_and(|d| d > MENU_HOLD)) {
            eprintln!("[miyoo] MENU held: quitting");
            std::process::exit(0);
        }
        let open = crate::touch_controls::text_entry_open();
        if open != self.osk.open {
            for (_, key) in self.held.drain(..) {
                events::push_input(InputEvent::KeyUp { key });
            }
            self.osk = Keyboard { open, dirty: true, ..Default::default() };
        }
    }
}

const OSK_ROWS: [&str; 4] = ["1234567890-.", "qwertyuiop?!", "asdfghjklñ,'", "zxcvbnmáéíóú"];

/// Draws into a 640 pixel wide picture.
fn draw_char(out: &mut [u32], x: usize, y: usize, scale: usize, c: char, colour: u32) {
    let w = SCREEN_W as usize;
    let glyph = font8x8::BASIC_FONTS.get(c).or_else(|| font8x8::LATIN_FONTS.get(c)).unwrap_or([0; 8]);
    for (gy, bits) in glyph.iter().enumerate() {
        for gx in (0..8).filter(|gx| bits >> gx & 1 != 0) {
            for sy in 0..scale {
                let at = (y + gy * scale + sy) * w + x + gx * scale;
                out[at..at + scale].fill(colour);
            }
        }
    }
}

/// The question for Game Switcher, in the black bar under the picture.
fn draw_question(out: &mut [u32]) {
    const TOP: usize = 424;
    out[TOP * SCREEN_W as usize..].fill(0xFF10_1828);
    let lines = [("Save to open Game Switcher", 0xFFFF_D040), ("MENU again: leave without saving", 0xFFE0_E8F0)];
    for (n, (line, colour)) in lines.into_iter().enumerate() {
        for (i, c) in line.chars().enumerate() {
            draw_char(out, (SCREEN_W as usize - line.len() * 16) / 2 + i * 16, TOP + 8 + n * 24, 2, c, colour);
        }
    }
}

/// The on-screen keyboard, shown under the picture while the game asks for text.
#[derive(Default)]
struct Keyboard {
    open: bool,
    dirty: bool,
    shift: bool,
    row: usize,
    col: usize,
}

impl Keyboard {
    fn char_at(&self, row: usize, col: usize) -> char {
        let c = OSK_ROWS[row].chars().nth(col).unwrap();
        if self.shift { c.to_uppercase().next().unwrap() } else { c }
    }

    fn press(&mut self, pad: Pad) {
        let tap = |key, text| {
            events::push_input(InputEvent::KeyDown { key, text });
            events::push_input(InputEvent::KeyUp { key });
        };
        match pad {
            Pad::Up => self.row = (self.row + 3) % 4,
            Pad::Down => self.row = (self.row + 1) % 4,
            Pad::Left => self.col = (self.col + 11) % 12,
            Pad::Right => self.col = (self.col + 1) % 12,
            Pad::A => {
                let c = self.char_at(self.row, self.col);
                tap(char_key(c), Some(c));
            },
            Pad::X => tap(Key::Space, Some(' ')),
            Pad::B => tap(Key::Backspace, None),
            Pad::Y | Pad::L1 | Pad::R1 => self.shift = !self.shift,
            Pad::Start => tap(Key::Return, None),
            _ => return,
        }
        self.dirty = true;
    }

    /// Draws into the bottom 120 lines of the picture.
    fn draw(&self, out: &mut [u32]) {
        const TOP: usize = 360;
        let w = SCREEN_W as usize;
        out[TOP * w..].fill(0xFF10_1828);
        let mut text = |x, y, scale, c, colour| draw_char(out, x, y, scale, c, colour);
        for row in 0..4 {
            for col in 0..12 {
                let on = (row, col) == (self.row, self.col);
                let (x, y) = (56 + col * 45, TOP + 4 + row * 25);
                if on {
                    text(x - 20, y, 2, '>', 0xFFFF_D040);
                }
                text(x, y, 2, self.char_at(row, col), if on { 0xFFFF_D040 } else { 0xFFE0_E8F0 });
            }
        }
        let help = "A type  B delete  X space  Y shift  START accept";
        for (i, c) in help.chars().enumerate() {
            text(80 + i * 8, TOP + 107, 1, c, 0xFF90_A0B0);
        }
    }
}

fn char_key(c: char) -> Key {
    const LETTERS: [Key; 26] = [
        Key::A, Key::B, Key::C, Key::D, Key::E, Key::F, Key::G, Key::H, Key::I, Key::J, Key::K, Key::L, Key::M,
        Key::N, Key::O, Key::P, Key::Q, Key::R, Key::S, Key::T, Key::U, Key::V, Key::W, Key::X, Key::Y, Key::Z,
    ];
    const DIGITS: [Key; 10] = [
        Key::Alpha0, Key::Alpha1, Key::Alpha2, Key::Alpha3, Key::Alpha4, Key::Alpha5, Key::Alpha6, Key::Alpha7,
        Key::Alpha8, Key::Alpha9,
    ];
    match c {
        c if c.is_ascii_alphabetic() => LETTERS[usize::from(c.to_ascii_uppercase() as u8 - b'A')],
        c if c.is_ascii_digit() => DIGITS[usize::from(c as u8 - b'0')],
        // The character itself travels as text; the key only has to be one no dialog reacts to.
        _ => Key::Space,
    }
}

struct Frame {
    px: Vec<u32>,
    w: usize,
    h: usize,
    new: bool,
}

static NEXT: Mutex<Frame> = Mutex::new(Frame { px: Vec::new(), w: 0, h: 0, new: false });
static READY: Condvar = Condvar::new();

fn screen_thread() {
    let Some(sdl) = sdl() else { return };
    let screen = unsafe {
        if (sdl.SDL_InitSubSystem)(INIT_VIDEO) != 0 {
            eprintln!("[miyoo] video: {}", sdl.error());
            return
        }
        let s = (sdl.SDL_SetVideoMode)(SCREEN_W as _, SCREEN_H as _, 32, HWSURFACE_DOUBLEBUF);
        if s.is_null() {
            eprintln!("[miyoo] video mode: {}", sdl.error());
            return
        }
        (sdl.SDL_ShowCursor)(0);
        eprintln!("[miyoo] screen {}x{} pitch {} flags {:x}", (*s).w, (*s).h, (*s).pitch, (*s).flags);
        s
    };
    // The panel is mounted upside down.
    let rotate = std::env::var("RELOADED_ROTATE").map_or(true, |v| v != "0");
    let log_keys = std::env::var_os("RELOADED_KEYLOG").is_some();
    let mut buttons = Buttons::default();
    let mut frame = Frame { px: Vec::new(), w: 0, h: 0, new: false };
    let mut picture = vec![0xFF00_0000u32; (SCREEN_W * SCREEN_H) as usize];
    loop {
        let mut event = Event { kind: 0, which: 0, state: 0, scancode: 0, _pad: [0; 3], sym: 0, _rest: [0; 14] };
        while unsafe { (sdl.SDL_PollEvent)(&mut event) } != 0 {
            match event.kind {
                kind @ (2 | 3) => {
                    let pad = pad_button(event.sym);
                    if log_keys {
                        eprintln!("[miyoo] key {} {:?} {}", event.sym, pad, if kind == 2 { "down" } else { "up" });
                    }
                    if let Some(pad) = pad {
                        buttons.event(pad, kind == 2);
                    }
                },
                12 => events::push_input(InputEvent::CloseRequest),
                _ => (),
            }
        }
        buttons.tick();
        let new = {
            let mut next = NEXT.lock().unwrap();
            if !next.new {
                next = READY.wait_timeout(next, Duration::from_millis(8)).unwrap().0;
            }
            let new = next.new;
            if new {
                std::mem::swap(&mut *next, &mut frame);
                next.new = false;
            }
            new
        };
        let redraw = std::mem::take(&mut buttons.osk.dirty);
        if (new || redraw) && frame.w > 0 {
            compose(&frame, &mut picture, buttons.osk.open);
            if buttons.osk.open {
                buttons.osk.draw(&mut picture);
            }
            if buttons.asking.is_some() {
                draw_question(&mut picture);
            }
            unsafe { show(sdl, screen, &picture, rotate) };
        }
    }
}

/// Scales a frame to the largest size that fits, centred. With the keyboard open it goes to the top.
fn compose(frame: &Frame, out: &mut [u32], top: bool) {
    let (sw, sh) = (SCREEN_W as usize, if top { 360 } else { SCREEN_H as usize });
    let (w, h) = if frame.w * sh > frame.h * sw { (sw, frame.h * sw / frame.w) } else { (frame.w * sh / frame.h, sh) };
    let (x0, y0) = ((sw - w) / 2, (sh - h) / 2);
    out[..y0 * sw].fill(0xFF00_0000);
    out[(y0 + h) * sw..].fill(0xFF00_0000);
    let mut last = usize::MAX;
    for y in 0..h {
        let sy = y * frame.h / h;
        let at = (y0 + y) * sw;
        if sy == last {
            out.copy_within(at - sw..at, at);
            continue
        }
        last = sy;
        let src = &frame.px[sy * frame.w..][..frame.w];
        let line = &mut out[at..at + sw];
        line[..x0].fill(0xFF00_0000);
        line[x0 + w..].fill(0xFF00_0000);
        let line = &mut line[x0..x0 + w];
        if w == frame.w * 2 {
            for (d, s) in line.chunks_exact_mut(2).zip(src) {
                d.fill(s | 0xFF00_0000);
            }
        } else {
            for (x, d) in line.iter_mut().enumerate() {
                *d = src[x * frame.w / w] | 0xFF00_0000;
            }
        }
    }
}

unsafe fn show(sdl: &Sdl, screen: *mut Surface, picture: &[u32], rotate: bool) {
    (sdl.SDL_LockSurface)(screen);
    let (w, h) = (SCREEN_W as usize, SCREEN_H as usize);
    // A larger panel gets the picture in the middle.
    let (px, py) = (((*screen).w as usize - w) / 2, ((*screen).h as usize - h) / 2);
    for (y, line) in picture.chunks_exact(w).enumerate() {
        let row = py + if rotate { h - 1 - y } else { y };
        let out = (*screen).pixels.add(row * usize::from((*screen).pitch)).cast::<u32>().add(px);
        let out = std::slice::from_raw_parts_mut(out, w);
        if rotate {
            for (d, s) in out.iter_mut().zip(line.iter().rev()) {
                *d = *s;
            }
        } else {
            out.copy_from_slice(line);
        }
    }
    (sdl.SDL_UnlockSurface)(screen);
    (sdl.SDL_Flip)(screen);
}

fn key_by_name(name: &str) -> Option<Key> {
    Some(match name {
        "up" => Key::UpArrow,
        "down" => Key::DownArrow,
        "left" => Key::LeftArrow,
        "right" => Key::RightArrow,
        "enter" => Key::Return,
        "space" => Key::Space,
        "esc" => Key::Escape,
        "z" => Key::Z,
        "x" => Key::X,
        "c" => Key::C,
        "a" => Key::A,
        "s" => Key::S,
        "m" => Key::M,
        _ => return None,
    })
}

/// Test input: `MIYOO_KEYS=ms:key,ms:key,...` presses each key for 120 ms.
fn scripted_input() {
    let text = std::env::var("MIYOO_KEYS").unwrap_or_default();
    let keys: Vec<(u64, Key)> =
        text.split(',').filter_map(|e| e.split_once(':')).filter_map(|(t, k)| Some((t.parse().ok()?, key_by_name(k)?))).collect();
    if keys.is_empty() {
        return
    }
    std::thread::spawn(move || {
        let start = std::time::Instant::now();
        for (at, key) in keys {
            std::thread::sleep(std::time::Duration::from_millis(at).saturating_sub(start.elapsed()));
            events::push_input(InputEvent::KeyDown { key, text: None });
            std::thread::sleep(std::time::Duration::from_millis(120));
            events::push_input(InputEvent::KeyUp { key });
        }
    });
}

static FRAME: AtomicU32 = AtomicU32::new(0);

/// Hands a finished frame to the screen thread; if that is still busy, the older frame is dropped.
/// With `MIYOO_DUMP=dir:every` some frames are also written out as PPM files, for tests.
pub fn present(px: &[u32], w: i32, h: i32, _window_w: u32, _window_h: u32, _scaling: Scaling) {
    let n = FRAME.fetch_add(1, Ordering::Relaxed);
    stats(n);
    {
        let mut next = NEXT.lock().unwrap();
        next.px.clear();
        next.px.extend_from_slice(&px[..(w * h) as usize]);
        (next.w, next.h, next.new) = (w as usize, h as usize, true);
    }
    READY.notify_one();
    static DUMP: OnceLock<Option<(String, u32)>> = OnceLock::new();
    let dump = DUMP.get_or_init(|| {
        let v = std::env::var("MIYOO_DUMP").ok()?;
        let (dir, every) = v.rsplit_once(':')?;
        Some((dir.into(), every.parse::<u32>().ok()?.max(1)))
    });
    if let Some((dir, every)) = dump {
        if n % every == 0 {
            let mut out = format!("P6 {} {} 255\n", w, h).into_bytes();
            out.extend(px.iter().flat_map(|p| [(p >> 16) as u8, (p >> 8) as u8, *p as u8]));
            let _ = std::fs::write(format!("{}/{:05}.ppm", dir, n), out);
        }
    }
}

/// The card runs at 48 kHz whatever it is asked for, and the OS's own conversion crackles.
pub const SAMPLE_RATE: u32 = 48000;

struct Player {
    fill: Box<dyn FnMut(&mut [f32]) + Send>,
    buffer: Vec<f32>,
}

unsafe extern "C" fn audio_callback(player: *mut c_void, out: *mut u8, len: c_int) {
    let player = &mut *player.cast::<Player>();
    let out = std::slice::from_raw_parts_mut(out.cast::<i16>(), len as usize / 2);
    player.buffer.resize(out.len(), 0.0);
    (player.fill)(&mut player.buffer);
    for (d, s) in out.iter_mut().zip(&player.buffer) {
        *d = (s.clamp(-1.0, 1.0) * 32767.0) as i16;
    }
}

/// Runs `fill` for the rest of the program's life, asking for interleaved stereo.
pub fn start_audio(fill: impl FnMut(&mut [f32]) + Send + 'static) {
    let player = Box::into_raw(Box::new(Player { fill: Box::new(fill), buffer: Vec::new() }));
    if std::env::var_os("MIYOO_HEADLESS").is_none() {
        if let Some(sdl) = sdl() {
            let mut spec = AudioSpec {
                freq: SAMPLE_RATE as _,
                format: 0x8010,
                channels: 2,
                silence: 0,
                samples: 2048,
                padding: 0,
                size: 0,
                callback: audio_callback,
                userdata: player.cast(),
            };
            unsafe {
                // Without a second spec SDL converts, so the callback always gets what it asked for.
                if (sdl.SDL_InitSubSystem)(INIT_AUDIO) == 0 && (sdl.SDL_OpenAudio)(&mut spec, std::ptr::null_mut()) == 0 {
                    eprintln!("[miyoo] sound {} Hz, {} samples", spec.freq, spec.samples);
                    (sdl.SDL_PauseAudio)(0);
                    return
                }
            }
            eprintln!("[miyoo] no sound: {}", sdl.error());
        }
    }
    // No card: keep the mixer moving, because the game waits for some sounds to end.
    let mut player = unsafe { Box::from_raw(player) };
    std::thread::spawn(move || {
        let mut buffer = [0.0; 2048];
        let step = Duration::from_micros(1_000_000 * 1024 / u64::from(SAMPLE_RATE));
        loop {
            (player.fill)(&mut buffer);
            std::thread::sleep(step);
        }
    });
}

/// Test hook: `MIYOO_GML=ms:code|ms:code` runs the game's own script code, each that long after the last.
pub fn due_test_code() -> Option<String> {
    static QUEUE: OnceLock<Mutex<(Instant, std::collections::VecDeque<(u64, String)>)>> = OnceLock::new();
    let queue = QUEUE.get_or_init(|| {
        let text = std::env::var("MIYOO_GML").unwrap_or_default();
        let items = text.split('|').filter_map(|e| e.split_once(':')).filter_map(|(t, c)| Some((t.parse().ok()?, c.into())));
        Mutex::new((Instant::now(), items.collect()))
    });
    let mut queue = queue.lock().unwrap();
    let elapsed = queue.0.elapsed();
    if !queue.1.front().is_some_and(|(wait, _)| elapsed >= Duration::from_millis(*wait)) {
        return None
    }
    queue.0 = Instant::now();
    queue.1.pop_front().map(|(_, code)| code)
}

/// CPU time this thread has used.
fn cpu_time() -> Duration {
    let mut t = libc::timespec { tv_sec: 0, tv_nsec: 0 };
    unsafe { libc::clock_gettime(libc::CLOCK_THREAD_CPUTIME_ID, &mut t) };
    Duration::new(t.tv_sec as u64, t.tv_nsec as u32)
}

/// With `MIYOO_STATS=1`, logs heap use and time per frame every hundred frames.
fn stats(frame: u32) {
    static ON: OnceLock<bool> = OnceLock::new();
    static LAST: Mutex<Option<(Instant, Duration)>> = Mutex::new(None);
    if frame % 100 != 0 || !*ON.get_or_init(|| std::env::var_os("MIYOO_STATS").is_some()) {
        return
    }
    let info = unsafe { libc::mallinfo() };
    let now = (Instant::now(), cpu_time());
    let last = LAST.lock().unwrap().replace(now).unwrap_or(now);
    let (ms, cpu) = ((now.0 - last.0).as_secs_f64() * 10.0, (now.1 - last.1).as_secs_f64() * 10.0);
    // `uordblks` is what is allocated, `arena` + `hblkhd` is what was taken from the system.
    eprintln!(
        "[stats] frame {} {:.1} ms/frame, busy {:.1} heap {} KB system {} KB",
        frame,
        ms,
        cpu,
        (info.uordblks as u32 as usize + info.hblkhd as u32 as usize) / 1024,
        (info.arena as u32 as usize + info.hblkhd as u32 as usize) / 1024,
    );
}
