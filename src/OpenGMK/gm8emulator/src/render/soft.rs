//! Software renderer for devices without a GPU (Miyoo Mini Plus).
#![allow(dead_code)]

use super::{
    atlas::{AtlasBuilder, AtlasRef},
    mat4mult, AtlasRect, BlendType, CrtSettings, DynamicImage, Fog, GbSettings, Light, PrimitiveBuilder, PrimitiveShape,
    PrimitiveType, RendererOptions, RendererTrait, SavedTexture, Scaling, Vertex, VertexBuffer,
};
use crate::{
    pack::{Pixels, Token},
    types::Colour,
};
use std::{any::Any, cell::Cell, f64::consts::PI, rc::Rc};

fn make_view_matrix(x: f64, y: f64, z: f64, w: f64, h: f64, angle: f64) -> [f32; 16] {
    // Note: sin is negated because it's the same as negating the angle, which is how GM8 does view angles
    let angle = angle.to_radians();
    let sin_angle = -angle.sin() as f32;
    let cos_angle = angle.cos() as f32;

    #[rustfmt::skip]
    let view_matrix: [f32; 16] = {
        // source rectangle's center coordinates aka -(x + w/2) and -(y + h/2)
        let scx = -((x as f32) + (w as f32 / 2.0));
        let scy = -((y as f32) + (h as f32 / 2.0));
        let scz = -z as f32;
        mat4mult(
            // Place camera at (scx, scy, scz)
            [
                1.0, 0.0, 0.0, 0.0,
                0.0, 1.0, 0.0, 0.0,
                0.0, 0.0, 1.0, 0.0,
                scx, scy, scz, 1.0,
            ],
            // Rotate to view_angle
            [
                cos_angle,  sin_angle, 0.0, 0.0,
                -sin_angle, cos_angle, 0.0, 0.0,
                0.0,        0.0,       1.0, 0.0,
                0.0,        0.0,       0.0, 1.0,
            ]
        )
    };

    view_matrix
}

fn split_colour(rgb: i32, alpha: f64) -> [f32; 4] {
    [
        ((rgb & 0xFF) as f32) / 255.0,
        (((rgb >> 8) & 0xFF) as f32) / 255.0,
        (((rgb >> 16) & 0xFF) as f32) / 255.0,
        alpha.max(0.0).min(1.0) as f32,
    ]
}

// TODO: probably put this in render.rs instead
impl VertexBuffer {
    pub fn swap_colour(&mut self, old: (i32, f64), new: (i32, f64)) {
        let old = split_colour(old.0, old.1);
        let new = split_colour(new.0, new.1);
        for vert in self.points.iter_mut().chain(&mut self.lines).chain(&mut self.tris) {
            if vert.blend == old {
                vert.blend = new;
            }
        }
    }
}

impl From<AtlasRect> for [f32; 4] {
    fn from(ar: AtlasRect) -> Self {
        [ar.x as f32, ar.y as f32, ar.w as f32, ar.h as f32]
    }
}

/// A builder to be used for building basic shapes.
struct ShapeBuilder {
    primitive: PrimitiveBuilder,
    outline: bool,
    depth: f32,
    alpha: f64,
}

impl ShapeBuilder {
    fn new(outline: bool, atlas_ref: AtlasRect, alpha: f64, depth: f32) -> Self {
        Self {
            primitive: PrimitiveBuilder::new(
                atlas_ref,
                if outline { PrimitiveType::LineStrip } else { PrimitiveType::TriFan },
                false,
            ),
            outline,
            depth,
            alpha,
        }
    }

    /// Shortcut for basic shapes.
    fn push_point(&mut self, x: f64, y: f64, colour: i32) -> &mut Self {
        self.primitive.push_vertex([x as f32, y as f32, self.depth], [0.0, 0.0], split_colour(colour, self.alpha), [
            0.0, 0.0, 0.0,
        ]);
        self
    }

    /// Should only be called once. This is only used for basic shapes, so it's fine for it to be *possible* to
    /// call it multiple times, as that makes things easier elsewhere.
    fn build(&mut self) -> &PrimitiveBuilder {
        if self.outline {
            let vertices = self.primitive.get_vertices();
            if vertices.len() > 2 {
                let vertex = vertices[0];
                self.primitive.push_vertex_raw(vertex);
            }
        }
        &self.primitive
    }
}

const IDENTITY: [f32; 16] = [1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0];

struct Image {
    w: i32,
    h: i32,
    px: Pixels,
}

enum Slot {
    Empty,
    /// Lives in the pack; `image` is filled while it is in use.
    Paged { token: Token, image: Option<Rc<Image>>, used: u64 },
    Owned(Rc<Image>),
}

struct Surface {
    w: i32,
    h: i32,
    px: Vec<u32>,
}

impl Surface {
    fn new(w: i32, h: i32) -> Self {
        Self { w, h, px: vec![0; (w.max(0) * h.max(0)) as usize] }
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Blend {
    Copy,
    Normal,
    Add,
    General(BlendType, BlendType),
}

/// The per-draw colour maths of the fragment shader, in 8.8 fixed point.
#[derive(Clone, Copy)]
struct Shade {
    r: u32,
    g: u32,
    b: u32,
    a: u32,
    fog: u32,
    /// How much of the fog colour replaces the pixel's, 0 to 256.
    fog_amount: u32,
}

impl Shade {
    fn new(c: [f32; 4], fog: (u32, u32)) -> Self {
        let f = |v: f32| (v * 256.0 + 0.5) as u32;
        Self { r: f(c[0]), g: f(c[1]), b: f(c[2]), a: f(c[3]), fog: fog.0, fog_amount: fog.1 }
    }

    fn is_identity(&self) -> bool {
        self.r == 256 && self.g == 256 && self.b == 256 && self.a == 256 && self.fog_amount == 0
    }

    /// The colours stay as they are.
    fn only_alpha(&self) -> bool {
        self.r == 256 && self.g == 256 && self.b == 256 && self.fog_amount == 0
    }

    #[inline(always)]
    fn apply(&self, p: u32) -> u32 {
        let a = ((p >> 24) * self.a) >> 8;
        let mut r = (((p >> 16) & 255) * self.r) >> 8;
        let mut g = (((p >> 8) & 255) * self.g) >> 8;
        let mut b = ((p & 255) * self.b) >> 8;
        if self.fog_amount != 0 {
            let (f, i) = (self.fog_amount, 256 - self.fog_amount);
            r = (r * i + ((self.fog >> 16) & 255) * f) >> 8;
            g = (g * i + ((self.fog >> 8) & 255) * f) >> 8;
            b = (b * i + (self.fog & 255) * f) >> 8;
        }
        (a << 24) | (r << 16) | (g << 8) | b
    }
}

fn blend_factor(t: BlendType, s: [u32; 4], d: [u32; 4], channel: usize) -> u32 {
    match t {
        BlendType::Zero => 0,
        BlendType::One => 255,
        BlendType::SrcColour => s[channel],
        BlendType::InvSrcColour => 255 - s[channel],
        BlendType::SrcAlpha => s[3],
        BlendType::InvSrcAlpha => 255 - s[3],
        BlendType::DestAlpha => d[3],
        BlendType::InvDestAlpha => 255 - d[3],
        BlendType::DestColour => d[channel],
        BlendType::InvDestColour => 255 - d[channel],
        BlendType::SrcAlphaSaturate => if channel == 3 { 255 } else { s[3].min(255 - d[3]) },
    }
}

#[inline(always)]
fn blend_normal(d: &mut u32, s: u32) {
    let a = s >> 24;
    if a == 255 {
        *d = s;
    } else if a != 0 {
        let a = a + (a >> 7);
        let i = 256 - a;
        let rb = (((s & 0xFF00FF) * a + (*d & 0xFF00FF) * i) >> 8) & 0xFF00FF;
        let g = (((s & 0xFF00) * a + (*d & 0xFF00) * i) >> 8) & 0xFF00;
        let alpha = ((s >> 24) * a + (*d >> 24) * i) >> 8;
        *d = (alpha << 24) | rb | g;
    }
}

/// The same as [`blend_normal`]: opaque and invisible pixels come out right without a test.
#[inline(always)]
fn blend_always(d: &mut u32, s: u32) {
    let a = s >> 24;
    let a = a + (a >> 7);
    let i = 256 - a;
    let rb = (((s & 0xFF00FF) * a + (*d & 0xFF00FF) * i) >> 8) & 0xFF00FF;
    let g = (((s & 0xFF00) * a + (*d & 0xFF00) * i) >> 8) & 0xFF00;
    let alpha = ((s >> 24) * a + (*d >> 24) * i) >> 8;
    *d = (alpha << 24) | rb | g;
}

#[inline(always)]
fn blend_add(d: &mut u32, s: u32) {
    let a = s >> 24;
    if a != 0 {
        let k = a + (a >> 7);
        let ch = |sh: u32| (((*d >> sh) & 255) + ((((s >> sh) & 255) * k) >> 8)).min(255) << sh;
        *d = ch(0) | ch(8) | ch(16) | ch(24);
    }
}

fn blend_general(d: &mut u32, s: u32, src: BlendType, dst: BlendType) {
    let split = |p: u32| [(p >> 16) & 255, (p >> 8) & 255, p & 255, p >> 24];
    let (sc, dc) = (split(s), split(*d));
    let mut out = [0; 4];
    for (c, o) in out.iter_mut().enumerate() {
        *o = ((sc[c] * blend_factor(src, sc, dc, c) + dc[c] * blend_factor(dst, sc, dc, c) + 127) / 255).min(255);
    }
    *d = (out[3] << 24) | (out[0] << 16) | (out[1] << 8) | out[2];
}

#[inline(always)]
fn put(d: &mut u32, s: u32, blend: Blend) {
    match blend {
        Blend::Copy => *d = s,
        Blend::Normal => blend_normal(d, s),
        Blend::Add => blend_add(d, s),
        Blend::General(a, b) => blend_general(d, s, a, b),
    }
}

/// Draws a row of a picture that is shown at its own size: one texel for each pixel, in order.
#[inline(always)]
fn span<T: Copy>(dst: &mut [u32], src: &[T], blend: Blend, colour: impl Fn(T) -> u32) {
    match blend {
        Blend::Copy => dst.iter_mut().zip(src).for_each(|(d, s)| *d = colour(*s)),
        Blend::Normal => {
            let (mut to, mut from) = (dst.chunks_exact_mut(8), src.chunks_exact(8));
            for (d, t) in (&mut to).zip(&mut from) {
                let s: [u32; 8] = std::array::from_fn(|i| colour(t[i]));
                blend_eight(d, s);
            }
            for (d, s) in to.into_remainder().iter_mut().zip(from.remainder()) {
                blend_normal(d, colour(*s));
            }
        },
        _ => dst.iter_mut().zip(src).for_each(|(d, s)| put(d, colour(*s), blend)),
    }
}

#[inline(always)]
fn blend_eight(d: &mut [u32], s: [u32; 8]) {
    let (any, all) = s.iter().fold((0, !0), |(any, all), s| (any | s, all & s));
    if all >> 24 == 255 {
        d.copy_from_slice(&s);
    } else if any >> 24 != 0 {
        for (d, s) in d.iter_mut().zip(s) {
            blend_always(d, s);
        }
    }
}

/// Draws one row. `u` walks the texture row in 16.16 fixed point.
#[inline(always)]
fn row(dst: &mut [u32], mut u: i32, du: i32, blend: Blend, texel: impl Fn(usize) -> u32) {
    macro_rules! go {
        ($f:expr) => {
            for d in dst {
                $f(d, texel((u >> 16) as usize));
                u = u.wrapping_add(du);
            }
        };
    }
    // A single texel over the whole row, as in the tints that cover the screen.
    let last = i64::from(u) + i64::from(du) * (dst.len() as i64 - 1).max(0);
    if matches!(blend, Blend::Normal) && last >> 16 == i64::from(u >> 16) {
        let s = texel((u >> 16) as usize);
        let a = s >> 24;
        let a = a + (a >> 7);
        let i = 256 - a;
        let (rb, g, alpha) = ((s & 0xFF00FF) * a, (s & 0xFF00) * a, (s >> 24) * a);
        for d in dst {
            let alpha = (alpha + (*d >> 24) * i) >> 8;
            *d = (alpha << 24)
                | (((rb + (*d & 0xFF00FF) * i) >> 8) & 0xFF00FF)
                | (((g + (*d & 0xFF00) * i) >> 8) & 0xFF00);
        }
        return
    }
    match blend {
        Blend::Copy => go!(|d: &mut u32, s| *d = s),
        // Eight at a time, without a test per pixel, so that the compiler can use NEON.
        Blend::Normal => {
            let mut groups = dst.chunks_exact_mut(8);
            for d in &mut groups {
                let mut s = [0u32; 8];
                for s in &mut s {
                    *s = texel((u >> 16) as usize);
                    u = u.wrapping_add(du);
                }
                blend_eight(d, s);
            }
            for d in groups.into_remainder() {
                blend_normal(d, texel((u >> 16) as usize));
                u = u.wrapping_add(du);
            }
        },
        Blend::Add => go!(blend_add),
        Blend::General(a, b) => go!(|d: &mut u32, s| blend_general(d, s, a, b)),
    }
}

/// One axis of a scaled blit.
struct Axis {
    start: i32,
    end: i32,
    tex: i32,
    step: i32,
}

/// Pixels whose centre is between `e0` and `e1`, clipped, and the texels (`t0` at `e0` to `t1` at
/// `e1`) they sample. Texel coordinates never leave `0..size`.
fn axis(e0: f64, e1: f64, t0: f64, t1: f64, size: i32, clip0: i32, clip1: i32) -> Option<Axis> {
    let (lo, hi) = if e0 <= e1 { (e0, e1) } else { (e1, e0) };
    let start = ((lo - 0.5).ceil() as i32).max(clip0);
    let end = ((hi - 0.5).ceil() as i32).min(clip1);
    if start >= end || size <= 0 {
        return None
    }
    let scale = (t1 - t0) / (e1 - e0);
    let at = |i: i32| t0 + (f64::from(i) + 0.5 - e0) * scale;
    let max = (i64::from(size) << 16) - 1;
    let fix = |t: f64| ((t * 65536.0) as i64).clamp(0, max);
    let (first, last) = (fix(at(start)), fix(at(end - 1)));
    let n = i64::from(end - start - 1);
    // Stepping between two in-range ends cannot leave the range.
    let step = if n > 0 { (last - first) / n } else { 0 };
    Some(Axis { start, end, tex: first as i32, step: step as i32 })
}

pub struct RendererImpl {
    slots: Vec<Slot>,
    rects: Vec<Option<AtlasRect>>,
    stock: usize,
    white: AtlasRect,
    clock: u64,
    cache_used: usize,
    cache_budget: usize,

    target: Surface,
    /// The surface being drawn to and the screen buffer set aside meanwhile.
    surface: Option<(usize, Surface)>,
    stored: Option<Surface>,
    /// Viewport and clip rectangle: x, y, w, h.
    viewport: (i32, i32, i32, i32),

    model: [f32; 16],
    view: [f32; 16],
    proj: [f32; 16],
    /// World to pixel: `px = a*x + b*y + c`, `py = d*x + e*y + f`.
    affine: [f64; 6],
    fog_value: (u32, u32),

    alpha_blending: bool,
    colour_blending: bool,
    blend_mode: (BlendType, BlendType),
    interpolate: bool,
    repeat: bool,
    fog: Option<Fog>,
    depth: f32,
    using_3d: bool,
    depth_test: bool,
    write_depth: bool,
    culling: bool,
    perspective: bool,
    gouraud: bool,
    lighting: bool,
    ambient: i32,
    lights: [(bool, Light); 8],
    zbuf_trashed: bool,
    circle_precision: i32,
    vsync: Cell<bool>,
    skip: bool,
    primitive_2d: PrimitiveBuilder,
    primitive_3d: PrimitiveBuilder,
}

fn rgba_to_argb(data: &[u8]) -> Vec<u32> {
    data.chunks_exact(4).map(|p| u32::from_be_bytes([p[3], p[0], p[1], p[2]])).collect()
}

fn push_rgba(out: &mut Vec<u8>, p: u32) {
    out.extend_from_slice(&[(p >> 16) as u8, (p >> 8) as u8, p as u8, (p >> 24) as u8]);
}

fn pack_colour(c: Colour, alpha: f64) -> u32 {
    let f = |v: f64| (v.clamp(0.0, 1.0) * 255.0 + 0.5) as u32;
    (f(alpha) << 24) | (f(c.r.into()) << 16) | (f(c.g.into()) << 8) | f(c.b.into())
}

impl RendererImpl {
    pub fn new(options: &RendererOptions, clear_colour: Colour) -> Result<Self, String> {
        let (w, h) = (options.size.0 as i32, options.size.1 as i32);
        let white = AtlasRect { atlas_id: 0, x: 0, y: 0, w: 1, h: 1, origin_x: 0.0, origin_y: 0.0 };
        let light = Light::Directional { direction: [0.0; 3], colour: 0 };
        let cache_budget = std::env::var("OPENGMK_IMAGE_CACHE_KB")
            .ok()
            .and_then(|v| v.parse::<usize>().ok())
            .unwrap_or(14 * 1024)
            * 1024;
        let mut out = Self {
            slots: Vec::new(),
            rects: Vec::new(),
            stock: 0,
            white,
            clock: 0,
            cache_used: 0,
            cache_budget,
            target: Surface::new(w, h),
            surface: None,
            stored: None,
            viewport: (0, 0, w, h),
            model: IDENTITY,
            view: IDENTITY,
            proj: IDENTITY,
            affine: [1.0, 0.0, 0.0, 0.0, 1.0, 0.0],
            fog_value: (0, 0),
            alpha_blending: true,
            colour_blending: true,
            blend_mode: (BlendType::SrcAlpha, BlendType::InvSrcAlpha),
            interpolate: options.interpolate_pixels,
            repeat: false,
            fog: None,
            depth: 0.0,
            using_3d: false,
            depth_test: false,
            write_depth: false,
            culling: false,
            perspective: false,
            gouraud: true,
            lighting: false,
            ambient: 0,
            lights: [(false, light); 8],
            zbuf_trashed: false,
            circle_precision: 24,
            vsync: Cell::new(options.vsync),
            skip: false,
            primitive_2d: PrimitiveBuilder::new(white, PrimitiveType::PointList, false),
            primitive_3d: PrimitiveBuilder::new(white, PrimitiveType::PointList, false),
        };
        out.setup_frame(clear_colour);
        Ok(out)
    }

    fn setup_frame(&mut self, clear_colour: Colour) {
        let (w, h) = (self.target.w, self.target.h);
        self.set_view(0, 0, w, h, 0.0, 0, 0, w, h);
        self.clear_view(clear_colour, 1.0);
    }

    /// The screen buffer, whether or not a surface is being drawn to.
    fn screen(&self) -> &Surface {
        self.surface.as_ref().map_or(&self.target, |s| &s.1)
    }

    fn index(&self, id: AtlasRef) -> Option<usize> {
        usize::try_from(id.0).ok().filter(|&i| matches!(self.rects.get(i), Some(Some(_))))
    }

    fn add(&mut self, image: Image) -> AtlasRef {
        let id = self.slots.len();
        self.rects.push(Some(AtlasRect {
            atlas_id: id as u32,
            x: 0,
            y: 0,
            w: image.w,
            h: image.h,
            origin_x: 0.0,
            origin_y: 0.0,
        }));
        self.slots.push(Slot::Owned(Rc::new(image)));
        AtlasRef(id as i32)
    }

    fn image(&mut self, id: usize) -> Option<Rc<Image>> {
        self.clock += 1;
        let clock = self.clock;
        let rect = (*self.rects.get(id)?)?;
        match self.slots.get_mut(id)? {
            Slot::Empty => return None,
            Slot::Owned(image) => return Some(image.clone()),
            Slot::Paged { image: Some(image), used, .. } => {
                *used = clock;
                return Some(image.clone())
            },
            Slot::Paged { .. } => (),
        }
        let loaded = self.fetch(id, &rect)?;
        self.cache_used += loaded.px.bytes();
        if self.cache_used > self.cache_budget {
            self.shrink_cache();
        }
        if let Slot::Paged { image, used, .. } = &mut self.slots[id] {
            *image = Some(loaded.clone());
            *used = clock;
        }
        Some(loaded)
    }

    /// Reads an image without keeping it in the cache.
    fn fetch(&self, id: usize, rect: &AtlasRect) -> Option<Rc<Image>> {
        match self.slots.get(id)? {
            Slot::Empty => None,
            Slot::Owned(image) | Slot::Paged { image: Some(image), .. } => Some(image.clone()),
            Slot::Paged { token, .. } => match token.load((rect.w * rect.h) as usize) {
                Ok(px) => Some(Rc::new(Image { w: rect.w, h: rect.h, px })),
                Err(e) => {
                    eprintln!("[render] could not read image {}: {}", id, e);
                    None
                },
            },
        }
    }

    fn shrink_cache(&mut self) {
        let mut loaded: Vec<(u64, usize, usize)> = self
            .slots
            .iter()
            .enumerate()
            .filter_map(|(i, s)| match s {
                Slot::Paged { image: Some(image), used, .. } => Some((*used, i, image.px.bytes())),
                _ => None,
            })
            .collect();
        loaded.sort_unstable();
        for (_, i, bytes) in loaded {
            if self.cache_used <= self.cache_budget / 4 * 3 {
                break
            }
            if let Slot::Paged { image, .. } = &mut self.slots[i] {
                *image = None;
            }
            self.cache_used -= bytes;
        }
    }

    fn update_matrix(&mut self) {
        let m = mat4mult(mat4mult(self.model, self.view), self.proj);
        let (vx, vy, vw, vh) = self.viewport;
        let (hw, hh) = (f64::from(vw) / 2.0, f64::from(vh) / 2.0);
        // The half pixel mirrors the offset the GL renderer adds to match Direct3D's pixel centres.
        self.affine = [
            f64::from(m[0]) * hw,
            f64::from(m[4]) * hw,
            (f64::from(m[12]) + 1.0) * hw + f64::from(vx) + 0.5,
            f64::from(m[1]) * -hh,
            f64::from(m[5]) * -hh,
            (1.0 - f64::from(m[13])) * hh + f64::from(vy) + 0.5,
        ];
        self.update_fog();
    }

    fn update_fog(&mut self) {
        self.fog_value = match &self.fog {
            None => (0, 0),
            Some(fog) => {
                let m = mat4mult(mat4mult(self.model, self.view), self.proj);
                let z = self.depth * m[10] + m[14];
                let clear = ((fog.end - z) / (fog.end - fog.begin)).clamp(0.0, 1.0);
                let clear = if clear.is_nan() { 0.0 } else { clear };
                let c = fog.colour as u32;
                (((c & 255) << 16) | (c & 0xFF00) | ((c >> 16) & 255), ((1.0 - clear) * 256.0) as u32)
            },
        };
    }

    fn blend(&self) -> Blend {
        match self.blend_mode {
            _ if !self.alpha_blending => Blend::Copy,
            (BlendType::SrcAlpha, BlendType::InvSrcAlpha) => Blend::Normal,
            (BlendType::SrcAlpha, BlendType::One) => Blend::Add,
            (BlendType::One, BlendType::Zero) => Blend::Copy,
            (s, d) => Blend::General(s, d),
        }
    }

    fn clip(&self) -> (i32, i32, i32, i32) {
        let (x, y, w, h) = self.viewport;
        (x.max(0), y.max(0), (x + w).min(self.target.w), (y + h).min(self.target.h))
    }

    fn axis_aligned(&self) -> bool {
        self.affine[1].abs() < 1e-6 && self.affine[3].abs() < 1e-6
    }

    fn blit(&mut self, image: &Image, x: [f64; 2], y: [f64; 2], u: [f64; 2], v: [f64; 2], shade: Shade) {
        if self.skip {
            return
        }
        let (cx0, cy0, cx1, cy1) = self.clip();
        let Some(h) = axis(x[0], x[1], u[0], u[1], image.w, cx0, cx1) else { return };
        let Some(v) = axis(y[0], y[1], v[0], v[1], image.h, cy0, cy1) else { return };
        let blend = self.blend();
        if shade.a == 0 && matches!(blend, Blend::Normal | Blend::Add) {
            return
        }
        let shaded;
        let palette = match &image.px {
            Pixels::Palette(p, _) if !shade.is_identity() => {
                let mut p = p.clone();
                p.iter_mut().for_each(|c| *c = shade.apply(*c));
                shaded = p;
                Some(&*shaded)
            },
            Pixels::Palette(p, _) => Some(&**p),
            Pixels::Argb(_) => None,
        };
        let stride = self.target.w as usize;
        let (iw, mut tv) = (image.w as usize, v.tex);
        for y in v.start..v.end {
            let line = (tv >> 16) as usize * iw;
            tv = tv.wrapping_add(v.step);
            let base = y as usize * stride;
            let dst = &mut self.target.px[base + h.start as usize..base + h.end as usize];
            let own_size = (h.step == 1 << 16).then(|| {
                let first = line + (h.tex >> 16) as usize;
                first..first + dst.len()
            });
            match (&image.px, palette) {
                (Pixels::Palette(_, idx), Some(pal)) if own_size.is_some() => {
                    span(dst, &idx[own_size.unwrap()], blend, |i| pal[i as usize]);
                },
                (Pixels::Argb(px), _) if own_size.is_some() => {
                    let line = &px[own_size.unwrap()];
                    if shade.is_identity() {
                        span(dst, line, blend, |p| p);
                    } else if shade.only_alpha() {
                        // Simple enough for NEON. The layers of light that cover the screen use this.
                        let a = shade.a;
                        span(dst, line, blend, |p| (p & 0xFF_FFFF) | ((p >> 24) * a >> 8) << 24);
                    } else {
                        span(dst, line, blend, |p| shade.apply(p));
                    }
                },
                (Pixels::Palette(_, idx), Some(pal)) => {
                    let line = &idx[line..line + iw];
                    row(dst, h.tex, h.step, blend, |i| pal[line[i] as usize]);
                },
                (Pixels::Argb(px), _) => {
                    let line = &px[line..line + iw];
                    if shade.is_identity() {
                        row(dst, h.tex, h.step, blend, |i| line[i]);
                    } else {
                        row(dst, h.tex, h.step, blend, |i| shade.apply(line[i]));
                    }
                },
                _ => (),
            }
        }
    }

    fn fill(&mut self, x1: f64, y1: f64, x2: f64, y2: f64, colour: [f32; 4]) {
        if self.skip {
            return
        }
        let [a, _, c, _, e, f] = self.affine;
        let (cx0, cy0, cx1, cy1) = self.clip();
        let Some(h) = axis(a * x1 + c, a * x2 + c, 0.0, 1.0, 1, cx0, cx1) else { return };
        let Some(v) = axis(e * y1 + f, e * y2 + f, 0.0, 1.0, 1, cy0, cy1) else { return };
        let p = Shade::new(colour, self.fog_value).apply(!0);
        let blend = self.blend();
        for y in v.start..v.end {
            let base = (y * self.target.w) as usize;
            let dst = &mut self.target.px[base + h.start as usize..base + h.end as usize];
            row(dst, 0, 0, blend, |_| p);
        }
    }

    fn push_primitive(&mut self, p: &PrimitiveBuilder) {
        self.draw_vertices(p.atlas_ref.atlas_id, p.get_shape(), p.get_vertices());
    }

    fn draw_vertices(&mut self, id: u32, shape: PrimitiveShape, vertices: &[Vertex]) {
        let Some(first) = vertices.first().filter(|_| !self.skip) else { return };
        // An x coordinate below zero marks a vertex without a texture.
        let image = if first.tex_coord[0] < 0.0 || first.tex_coord[0].is_nan() {
            None
        } else if self.surface.as_ref().is_some_and(|s| s.0 == id as usize) {
            return
        } else {
            match self.image(id as usize) {
                Some(image) => Some(image),
                None => return,
            }
        };
        match shape {
            PrimitiveShape::Point => vertices.iter().for_each(|v| self.point(v)),
            PrimitiveShape::Line => vertices.chunks_exact(2).for_each(|v| self.line(&v[0], &v[1])),
            PrimitiveShape::Triangle => {
                vertices.chunks_exact(3).for_each(|v| self.triangle(&v[0], &v[1], &v[2], image.as_deref()))
            },
        }
    }

    fn project(&self, v: &Vertex) -> (f32, f32) {
        let [a, b, c, d, e, f] = self.affine;
        let (x, y) = (f64::from(v.pos[0]), f64::from(v.pos[1]));
        ((a * x + b * y + c) as f32, (d * x + e * y + f) as f32)
    }

    fn plot(&mut self, x: i32, y: i32, colour: [f32; 4]) {
        let (x0, y0, x1, y1) = self.clip();
        if x >= x0 && x < x1 && y >= y0 && y < y1 {
            let p = Shade::new(colour, self.fog_value).apply(!0);
            let blend = self.blend();
            put(&mut self.target.px[(y * self.target.w + x) as usize], p, blend);
        }
    }

    fn point(&mut self, v: &Vertex) {
        let (x, y) = self.project(v);
        self.plot(x.floor() as i32, y.floor() as i32, v.blend);
    }

    fn line(&mut self, a: &Vertex, b: &Vertex) {
        let ((x0, y0), (x1, y1)) = (self.project(a), self.project(b));
        if !(x0.is_finite() && y0.is_finite() && x1.is_finite() && y1.is_finite()) {
            return
        }
        let (dx, dy) = (x1 - x0, y1 - y0);
        let steps = dx.abs().max(dy.abs()).round().clamp(1.0, 8192.0) as i32;
        for i in 0..steps {
            let t = i as f32 / steps as f32;
            let colour = std::array::from_fn(|c| a.blend[c] + (b.blend[c] - a.blend[c]) * t);
            self.plot((x0 + dx * t).floor() as i32, (y0 + dy * t).floor() as i32, colour);
        }
    }

    fn triangle(&mut self, a: &Vertex, b: &Vertex, c: &Vertex, image: Option<&Image>) {
        let p = [self.project(a), self.project(b), self.project(c)];
        let area = (p[1].0 - p[0].0) * (p[2].1 - p[0].1) - (p[2].0 - p[0].0) * (p[1].1 - p[0].1);
        if !area.is_finite() || area.abs() < 1e-6 {
            return
        }
        let (cx0, cy0, cx1, cy1) = self.clip();
        // u, v, r, g, b, a as planes over the screen: value = base + x * dx + y * dy.
        let attr = |v: &Vertex| {
            let col = if image.is_some() && !self.colour_blending { [1.0; 4] } else { v.blend };
            [v.tex_coord[0], v.tex_coord[1], col[0], col[1], col[2], col[3]]
        };
        let (va, vb, vc) = (attr(a), attr(b), attr(c));
        let flat = va[2..] == vb[2..] && vb[2..] == vc[2..];
        let mut planes = [[0f32; 3]; 6];
        for (i, plane) in planes.iter_mut().enumerate() {
            let (d1, d2) = (vb[i] - va[i], vc[i] - va[i]);
            let dx = (d1 * (p[2].1 - p[0].1) - d2 * (p[1].1 - p[0].1)) / area;
            let dy = (d2 * (p[1].0 - p[0].0) - d1 * (p[2].0 - p[0].0)) / area;
            *plane = [va[i] - dx * p[0].0 - dy * p[0].1, dx, dy];
        }
        let top = p.iter().map(|p| p.1).fold(f32::MAX, f32::min);
        let bottom = p.iter().map(|p| p.1).fold(f32::MIN, f32::max);
        let y0 = ((top - 0.5).ceil() as i32).max(cy0);
        let y1 = ((bottom - 0.5).ceil() as i32).min(cy1);
        let (blend, fog, repeat) = (self.blend(), self.fog_value, self.repeat);
        let flat_shade = Shade::new([va[2], va[3], va[4], va[5]], fog);
        let stride = self.target.w as usize;
        for y in y0..y1 {
            let fy = y as f32 + 0.5;
            let (mut lo, mut hi) = (f32::MAX, f32::MIN);
            for (s, e) in [(p[0], p[1]), (p[1], p[2]), (p[2], p[0])] {
                if (s.1 <= fy) != (e.1 <= fy) {
                    let x = s.0 + (e.0 - s.0) * ((fy - s.1) / (e.1 - s.1));
                    lo = lo.min(x);
                    hi = hi.max(x);
                }
            }
            if lo >= hi {
                continue
            }
            let x0 = ((lo - 0.5).ceil() as i32).max(cx0);
            let x1 = ((hi - 0.5).ceil() as i32).min(cx1);
            if x0 >= x1 {
                continue
            }
            let fx = x0 as f32 + 0.5;
            let mut at: [f32; 6] = std::array::from_fn(|i| planes[i][0] + planes[i][1] * fx + planes[i][2] * fy);
            let base = y as usize * stride;
            for d in &mut self.target.px[base + x0 as usize..base + x1 as usize] {
                let texel = match image {
                    None => !0,
                    Some(image) => {
                        let (mut u, mut v) = (at[0], at[1]);
                        if repeat {
                            u -= u.floor();
                            v -= v.floor();
                        }
                        let tx = ((u * image.w as f32) as i32).clamp(0, image.w - 1);
                        let ty = ((v * image.h as f32) as i32).clamp(0, image.h - 1);
                        image.px.get((ty * image.w + tx) as usize)
                    },
                };
                let shade = if flat {
                    flat_shade
                } else {
                    Shade::new([2, 3, 4, 5].map(|i: usize| at[i].clamp(0.0, 1.0)), fog)
                };
                put(d, shade.apply(texel), blend);
                for (v, plane) in at.iter_mut().zip(&planes) {
                    *v += plane[1];
                }
            }
        }
    }

    /// Copies a rectangle out as RGBA bytes; anything outside the source is transparent.
    fn read_rect(w: i32, h: i32, get: impl Fn(usize) -> u32, x: i32, y: i32, rw: i32, rh: i32) -> Box<[u8]> {
        let mut out = Vec::with_capacity((rw.max(0) * rh.max(0) * 4) as usize);
        for py in y..y + rh.max(0) {
            for px in x..x + rw.max(0) {
                let inside = px >= 0 && py >= 0 && px < w && py < h;
                push_rgba(&mut out, if inside { get((py * w + px) as usize) } else { 0 });
            }
        }
        out.into_boxed_slice()
    }
}

impl RendererTrait for RendererImpl {
    fn set_skip(&mut self, skip: bool) {
        self.skip = skip;
    }

    fn stock_images(&self) -> i32 {
        self.stock as i32
    }

    fn dynamic_images(&self) -> Vec<DynamicImage> {
        (self.stock..self.slots.len())
            .filter_map(|i| match (&self.slots[i], self.rects[i]) {
                (Slot::Owned(image), Some(rect)) => Some(DynamicImage { id: i as u32, rect, image: image.clone() }),
                _ => None,
            })
            .collect()
    }

    fn encode_image(&self, image: &DynamicImage) -> Vec<u8> {
        let Some(px) = image.image.downcast_ref::<Image>() else { return Vec::new() };
        let mut out = Vec::with_capacity(px.px.bytes() + 32);
        let r = &image.rect;
        for v in [image.id, px.w as u32, px.h as u32, r.origin_x.to_bits(), r.origin_y.to_bits()] {
            out.extend_from_slice(&v.to_le_bytes());
        }
        match &px.px {
            Pixels::Argb(p) => {
                out.push(0);
                out.extend(p.iter().flat_map(|p| p.to_le_bytes()));
            },
            Pixels::Palette(palette, index) => {
                out.push(1);
                out.extend(palette.iter().flat_map(|p| p.to_le_bytes()));
                out.extend_from_slice(index);
            },
        }
        out
    }

    fn restore_image(&mut self, data: &[u8]) {
        if data.len() < 21 {
            return
        }
        let word = |i: usize| u32::from_le_bytes([data[i], data[i + 1], data[i + 2], data[i + 3]]);
        let (id, w, h) = (word(0) as usize, word(4) as i32, word(8) as i32);
        let argb = |b: &[u8]| b.chunks_exact(4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]])).collect::<Vec<_>>();
        let (body, count) = (&data[21..], w as usize * h as usize);
        let px = if data[20] == 0 && body.len() == count * 4 {
            Pixels::Argb(argb(body))
        } else if data[20] == 1 && body.len() == count + 1024 {
            let mut palette = Box::new([0; 256]);
            palette.copy_from_slice(&argb(&body[..1024]));
            Pixels::Palette(palette, body[1024..].to_vec())
        } else {
            return
        };
        if id < self.stock {
            return
        }
        while self.slots.len() <= id {
            self.slots.push(Slot::Empty);
            self.rects.push(None);
        }
        self.slots[id] = Slot::Owned(Rc::new(Image { w, h, px }));
        let (origin_x, origin_y) = (f32::from_bits(word(12)), f32::from_bits(word(16)));
        self.rects[id] = Some(AtlasRect { atlas_id: id as u32, x: 0, y: 0, w, h, origin_x, origin_y });
    }

    fn as_any(&self) -> &dyn Any {
        self
    }

    fn max_texture_size(&self) -> u32 {
        8192
    }

    fn push_atlases(&mut self, atl: AtlasBuilder) -> Result<(), String> {
        let (_, textures) = atl.into_inner();
        for (rect, data) in textures {
            self.slots.push(match Token::parse(&data) {
                Some(token) => Slot::Paged { token, image: None, used: 0 },
                None => {
                    let argb = data.chunks_exact(4).map(|p| u32::from_le_bytes([p[0], p[1], p[2], p[3]])).collect();
                    Slot::Owned(Rc::new(Image { w: rect.w, h: rect.h, px: Pixels::compact(argb) }))
                },
            });
            self.rects.push(Some(rect));
        }
        self.white = AtlasRect { atlas_id: self.slots.len() as u32, ..self.white };
        self.add(Image { w: 1, h: 1, px: Pixels::Argb(vec![!0]) });
        self.stock = self.slots.len();
        self.reset_primitive_2d(PrimitiveType::PointList, None);
        self.reset_primitive_3d(PrimitiveType::PointList, None);
        Ok(())
    }

    fn upload_sprite(&mut self, data: Box<[u8]>, w: i32, h: i32, ox: i32, oy: i32) -> Result<AtlasRef, String> {
        if data.len() < (w.max(0) * h.max(0) * 4) as usize || w <= 0 || h <= 0 {
            return Err(format!("bad image size {}x{}", w, h))
        }
        let id = self.add(Image { w, h, px: Pixels::compact(rgba_to_argb(&data)) });
        self.set_sprite_origin(id, ox as f32, oy as f32);
        Ok(id)
    }

    fn duplicate_sprite(&mut self, id: AtlasRef) -> Result<AtlasRef, String> {
        let Some(i) = self.index(id) else { return Ok(AtlasRef(-1)) };
        let rect = self.rects[i].unwrap();
        let Some(image) = self.fetch(i, &rect) else { return Ok(AtlasRef(-1)) };
        // Images are only ever replaced, never written in place, so the copy can share the pixels.
        let new = self.slots.len();
        self.slots.push(Slot::Owned(image));
        self.rects.push(Some(AtlasRect { atlas_id: new as u32, ..rect }));
        Ok(AtlasRef(new as i32))
    }

    fn delete_sprite(&mut self, id: AtlasRef) {
        if let Some(i) = self.index(id) {
            if i >= self.stock {
                self.rects[i] = None;
                self.slots[i] = Slot::Empty;
                // Ids are handed out in order, so only trailing ones can be reused.
                while self.slots.len() > self.stock && self.rects.last().is_some_and(|r| r.is_none()) {
                    self.rects.pop();
                    self.slots.pop();
                }
            }
        }
    }

    fn resize_framebuffer(&mut self, width: u32, height: u32, store: bool) {
        let screen = self.surface.as_mut().map_or(&mut self.target, |s| &mut s.1);
        let mut new = Surface::new(width as i32, height as i32);
        let w = new.w.min(screen.w) as usize;
        for y in 0..new.h.min(screen.h) as usize {
            let (d, s) = (y * new.w as usize, y * screen.w as usize);
            new.px[d..d + w].copy_from_slice(&screen.px[s..s + w]);
        }
        let old = std::mem::replace(screen, new);
        if store {
            self.stored = Some(old);
        }
    }

    fn set_vsync(&self, vsync: bool) {
        self.vsync.set(vsync);
    }

    fn get_vsync(&self) -> bool {
        self.vsync.get()
    }

    fn wait_vsync(&self) {}

    // The picture is only drawn once per game step here, so there is nothing to interpolate.
    fn set_draw_offset(&mut self, _x: f64, _y: f64) {}

    fn set_interp_amount(&mut self, _amount: f32) {}

    fn get_rect(&self, id: AtlasRef) -> Option<&AtlasRect> {
        usize::try_from(id.0).ok().and_then(|i| self.rects.get(i)).and_then(|r| r.as_ref())
    }

    fn set_sprite_origin(&mut self, id: AtlasRef, origin_x: f32, origin_y: f32) {
        if let Some(rect) = self.index(id).and_then(|i| self.rects[i].as_mut()) {
            rect.origin_x = origin_x / rect.w as f32;
            rect.origin_y = origin_y / rect.h as f32;
        }
    }

    fn draw_sprite_general(
        &mut self,
        texture: AtlasRef,
        part_x: f64,
        part_y: f64,
        part_w: f64,
        part_h: f64,
        x: f64,
        y: f64,
        xscale: f64,
        yscale: f64,
        angle: f64,
        col1: i32,
        col2: i32,
        col3: i32,
        col4: i32,
        alpha: f64,
        use_origin: bool,
    ) {
        let Some(rect) = self.get_rect(texture).copied() else { return };
        self.repeat = false;
        let (width, height) = (xscale * part_w, yscale * part_h);
        let (left, top) = if use_origin {
            (-width * f64::from(rect.origin_x) - 0.5, -height * f64::from(rect.origin_y) - 0.5)
        } else {
            (-0.5, -0.5)
        };
        let (right, bottom) = (left + width, top + height);
        // A negative part size mirrors the same texels instead of reading outside of them.
        let span = |p: f64, s: f64| if s < 0.0 { [p - s, p] } else { [p, p + s] };
        let (u, v) = (span(part_x, part_w), span(part_y, part_h));
        let same = col1 == col2 && col2 == col3 && col3 == col4;

        if same && angle % 360.0 == 0.0 && self.axis_aligned() {
            let [a, _, c, _, e, f] = self.affine;
            let px = [a * (x + left) + c, a * (x + right) + c];
            let py = [e * (y + top) + f, e * (y + bottom) + f];
            let (x0, y0, x1, y1) = self.clip();
            let outside = |p: [f64; 2], lo: i32, hi: i32| {
                !(p[0].max(p[1]) >= f64::from(lo) && p[0].min(p[1]) <= f64::from(hi))
            };
            if outside(px, x0, x1) || outside(py, y0, y1) {
                return
            }
            let id = rect.atlas_id as usize;
            if self.surface.as_ref().is_some_and(|s| s.0 == id) {
                return
            }
            let Some(image) = self.image(id) else { return };
            let colour = if self.colour_blending { split_colour(col1, alpha) } else { [1.0; 4] };
            let shade = Shade::new(colour, self.fog_value);
            self.blit(&image, px, py, u, v, shade);
            return
        }

        let angle = -angle.to_radians();
        let (sin, cos) = angle.sin_cos();
        let depth = self.depth;
        let rotate = |dx: f64, dy: f64| [(x + dx * cos - dy * sin) as f32, (y + dy * cos + dx * sin) as f32, depth];
        let u = u.map(|u| (u / f64::from(rect.w)) as f32);
        let v = v.map(|v| (v / f64::from(rect.h)) as f32);
        let mut p = PrimitiveBuilder::new(rect, PrimitiveType::TriFan, true);
        p.push_vertex(rotate(left, top), [u[0], v[0]], split_colour(col1, alpha), [0.0; 3])
            .push_vertex(rotate(right, top), [u[1], v[0]], split_colour(col2, alpha), [0.0; 3])
            .push_vertex(rotate(right, bottom), [u[1], v[1]], split_colour(col3, alpha), [0.0; 3])
            .push_vertex(rotate(left, bottom), [u[0], v[1]], split_colour(col4, alpha), [0.0; 3]);
        self.push_primitive(&p);
    }

    fn draw_sprite_pos(
        &mut self,
        texture: AtlasRef,
        x1: f64,
        y1: f64,
        x2: f64,
        y2: f64,
        x3: f64,
        y3: f64,
        x4: f64,
        y4: f64,
        alpha: f64,
    ) {
        let Some(rect) = self.get_rect(texture).copied() else { return };
        self.repeat = false;
        let (depth, white) = (self.depth, split_colour(0xFFFFFF, alpha));
        let at = |x: f64, y: f64| [(x - 0.5) as f32, (y - 0.5) as f32, depth];
        let mut p = PrimitiveBuilder::new(rect, PrimitiveType::TriFan, true);
        p.push_vertex(at(x1, y1), [0.0, 0.0], white, [0.0; 3])
            .push_vertex(at(x2, y2), [1.0, 0.0], white, [0.0; 3])
            .push_vertex(at(x3, y3), [1.0, 1.0], white, [0.0; 3])
            .push_vertex(at(x4, y4), [0.0, 1.0], white, [0.0; 3]);
        self.push_primitive(&p);
    }

    fn draw_rectangle(&mut self, x1: f64, y1: f64, x2: f64, y2: f64, colour: i32, alpha: f64) {
        self.draw_rectangle_gradient(x1, y1, x2, y2, colour, colour, colour, colour, alpha, false);
    }

    fn draw_rectangle_outline(&mut self, x1: f64, y1: f64, x2: f64, y2: f64, colour: i32, alpha: f64) {
        self.draw_rectangle_gradient(x1, y1, x2, y2, colour, colour, colour, colour, alpha, true);
    }

    fn draw_rectangle_gradient(
        &mut self,
        x1: f64,
        y1: f64,
        x2: f64,
        y2: f64,
        c1: i32,
        c2: i32,
        c3: i32,
        c4: i32,
        alpha: f64,
        outline: bool,
    ) {
        let (x1, x2) = if x2 < x1 { (x2, x1) } else { (x1, x2) };
        let (y1, y2) = if y2 < y1 { (y2, y1) } else { (y1, y2) };
        let x2 = if x2 == x2.floor() { x2 + 0.01 } else { x2 };
        let y2 = if y2 == y2.floor() { y2 + 0.01 } else { y2 };
        if !outline && c1 == c2 && c2 == c3 && c3 == c4 && self.axis_aligned() {
            self.fill(x1, y1, x2, y2, split_colour(c1, alpha));
            return
        }
        let mut b = ShapeBuilder::new(outline, self.white, alpha, self.depth);
        b.push_point(x1, y1, c1).push_point(x2, y1, c2).push_point(x2, y2, c3).push_point(x1, y2, c4);
        self.push_primitive(b.build());
    }

    fn draw_point(&mut self, x: f64, y: f64, colour: i32, alpha: f64) {
        let [a, b, c, d, e, f] = self.affine;
        let (px, py) = (a * x + b * y + c, d * x + e * y + f);
        self.plot(px.floor() as i32, py.floor() as i32, split_colour(colour, alpha));
    }

    fn draw_line(&mut self, x1: f64, y1: f64, x2: f64, y2: f64, width: Option<f64>, c1: i32, c2: i32, alpha: f64) {
        let mut b = ShapeBuilder::new(width.is_none(), self.white, alpha, self.depth);
        if let Some(width) = width {
            let length = (x2 - x1).hypot(y2 - y1);
            if length == 0.0 {
                return
            }
            let wx = (y2 - y1) * (width / 2.0) / length;
            let wy = (x2 - x1) * (width / 2.0) / length;
            b.push_point(x1 - wx, y1 + wy, c1)
                .push_point(x1 + wx, y1 - wy, c1)
                .push_point(x2 + wx, y2 - wy, c2)
                .push_point(x2 - wx, y2 + wy, c2);
        } else {
            b.push_point(x1, y1, c1).push_point(x2, y2, c2);
        }
        self.push_primitive(b.build());
    }

    fn draw_triangle(
        &mut self,
        x1: f64,
        y1: f64,
        x2: f64,
        y2: f64,
        x3: f64,
        y3: f64,
        c1: i32,
        c2: i32,
        c3: i32,
        alpha: f64,
        outline: bool,
    ) {
        let mut b = ShapeBuilder::new(outline, self.white, alpha, self.depth);
        b.push_point(x1, y1, c1).push_point(x2, y2, c2).push_point(x3, y3, c3);
        self.push_primitive(b.build());
    }

    fn draw_ellipse(&mut self, x: f64, y: f64, rad_x: f64, rad_y: f64, c1: i32, c2: i32, alpha: f64, outline: bool) {
        let mut b = ShapeBuilder::new(outline, self.white, alpha, self.depth);
        if !outline {
            b.push_point(x, y, c1);
        }
        for i in 0..=self.circle_precision {
            let angle = f64::from(i) * 2.0 * PI / f64::from(self.circle_precision);
            b.push_point(x + rad_x * angle.cos(), y + rad_y * angle.sin(), c2);
        }
        self.push_primitive(b.build());
    }

    fn draw_roundrect(&mut self, x1: f64, y1: f64, x2: f64, y2: f64, c1: i32, c2: i32, alpha: f64, outline: bool) {
        let x2 = if x2 == x2.floor() { x2 + 0.01 } else { x2 };
        let y2 = if y2 == y2.floor() { y2 + 0.01 } else { y2 };
        let (xc, yc) = ((x1 + x2) / 2.0, (y1 + y2) / 2.0);
        let (width, height) = ((x2 - x1).abs(), (y2 - y1).abs());
        let (rx, ry) = (width.min(10.0) / 2.0, height.min(10.0) / 2.0);
        let (hw, hh) = ((width / 2.0 - rx).max(0.0), (height / 2.0 - ry).max(0.0));
        let mut b = ShapeBuilder::new(outline, self.white, alpha, self.depth);
        if !outline {
            b.push_point(xc, yc, c1);
        }
        let quarter = self.circle_precision / 4;
        for quad in 0..4 {
            let cx = xc + if quad == 0 || quad == 3 { hw } else { -hw };
            let cy = yc + if quad < 2 { hh } else { -hh };
            for i in quarter * quad..=quarter * (quad + 1) {
                let angle = f64::from(i) * 2.0 * PI / f64::from(self.circle_precision);
                b.push_point(cx + rx * angle.cos(), cy + ry * angle.sin(), c2);
            }
        }
        b.push_point(xc + hw + rx, yc + hh, c2);
        self.push_primitive(b.build());
    }

    fn set_circle_precision(&mut self, prec: i32) {
        self.circle_precision = (prec.clamp(4, 64) >> 2) << 2;
    }

    fn get_circle_precision(&self) -> i32 {
        self.circle_precision
    }

    fn reset_primitive_2d(&mut self, ptype: PrimitiveType, atlas_ref: Option<AtlasRef>) {
        let rect = atlas_ref.and_then(|r| self.get_rect(r).copied());
        self.primitive_2d = PrimitiveBuilder::new(rect.unwrap_or(self.white), ptype, rect.is_some());
    }

    fn vertex_2d(&mut self, x: f64, y: f64, xtex: f64, ytex: f64, col: i32, alpha: f64) {
        let pos = [x as f32, y as f32, self.depth];
        self.primitive_2d.push_vertex(pos, [xtex as f32, ytex as f32], split_colour(col, alpha), [0.0; 3]);
    }

    fn draw_primitive_2d(&mut self) {
        let p = self.primitive_2d.clone();
        self.push_primitive(&p);
    }

    fn get_primitive_2d(&self) -> PrimitiveBuilder {
        self.primitive_2d.clone()
    }

    fn set_primitive_2d(&mut self, prim: PrimitiveBuilder) {
        self.primitive_2d = prim;
    }

    fn reset_primitive_3d(&mut self, ptype: PrimitiveType, atlas_ref: Option<AtlasRef>) {
        let rect = atlas_ref.and_then(|r| self.get_rect(r).copied());
        self.primitive_3d = PrimitiveBuilder::new(rect.unwrap_or(self.white), ptype, rect.is_some());
    }

    fn vertex_3d(
        &mut self,
        x: f64,
        y: f64,
        z: f64,
        nx: f64,
        ny: f64,
        nz: f64,
        xtex: f64,
        ytex: f64,
        col: i32,
        alpha: f64,
    ) {
        self.primitive_3d.push_vertex(
            [x as f32, y as f32, z as f32],
            [xtex as f32, ytex as f32],
            split_colour(col, alpha),
            [nx as f32, ny as f32, nz as f32],
        );
    }

    fn draw_primitive_3d(&mut self) {
        let p = self.primitive_3d.clone();
        self.push_primitive(&p);
    }

    fn get_primitive_3d(&self) -> PrimitiveBuilder {
        self.primitive_3d.clone()
    }

    fn set_primitive_3d(&mut self, prim: PrimitiveBuilder) {
        self.primitive_3d = prim;
    }

    fn extend_buffers(&self, buf: &mut VertexBuffer) {
        let verts = self.primitive_3d.get_vertices();
        match self.primitive_3d.get_shape() {
            PrimitiveShape::Point => buf.points.extend_from_slice(verts),
            PrimitiveShape::Line => buf.lines.extend_from_slice(&verts[..verts.len() / 2 * 2]),
            PrimitiveShape::Triangle => buf.tris.extend_from_slice(&verts[..verts.len() / 3 * 3]),
        }
    }

    fn draw_buffers(&mut self, atlas_ref: Option<AtlasRef>, buf: &VertexBuffer) {
        let id = atlas_ref.and_then(|r| self.get_rect(r).copied()).unwrap_or(self.white).atlas_id;
        self.draw_vertices(id, PrimitiveShape::Point, &buf.points);
        self.draw_vertices(id, PrimitiveShape::Line, &buf.lines);
        self.draw_vertices(id, PrimitiveShape::Triangle, &buf.tris);
    }

    fn set_view_matrix(&mut self, view: [f32; 16]) {
        self.view = view;
        self.update_matrix();
    }

    fn set_viewproj_matrix(&mut self, view: [f32; 16], proj: [f32; 16]) {
        self.view = view;
        self.proj = proj;
        self.update_matrix();
    }

    fn get_model_matrix(&self) -> [f32; 16] {
        self.model
    }

    fn set_model_matrix(&mut self, model: [f32; 16]) {
        self.model = model;
        self.update_matrix();
    }

    fn mult_model_matrix(&mut self, model: [f32; 16]) {
        self.set_model_matrix(mat4mult(self.model, model));
    }

    fn set_projection_ortho(&mut self, x: f64, y: f64, w: f64, h: f64, angle: f64) {
        let mut proj = IDENTITY;
        proj[0] = 2.0 / w as f32;
        proj[5] = -2.0 / h as f32;
        proj[10] = 1.0 / 31999.0;
        proj[14] = -1.0 / 31999.0;
        self.set_viewproj_matrix(make_view_matrix(x, y, -16000.0, w, h, angle), proj);
    }

    /// There is no 3D here: the view is shown flat, which is where a z of 0 would land anyway.
    fn set_projection_perspective(&mut self, x: f64, y: f64, w: f64, h: f64, angle: f64) {
        self.set_projection_ortho(x, y, w, h, angle);
    }

    fn set_view(
        &mut self,
        src_x: i32,
        src_y: i32,
        src_w: i32,
        src_h: i32,
        src_angle: f64,
        port_x: i32,
        port_y: i32,
        port_w: i32,
        port_h: i32,
    ) {
        // As in Direct3D 8, the viewport cannot be changed while drawing to a surface.
        if self.surface.is_none() && port_x >= 0 && port_y >= 0 && port_w >= 0 && port_h >= 0 {
            self.viewport = (port_x, port_y, port_w, port_h);
        }
        self.set_projection_ortho(src_x.into(), src_y.into(), src_w.into(), src_h.into(), src_angle);
    }

    fn flush_queue(&mut self) {}

    fn present(&mut self, window_width: u32, window_height: u32, scaling: Scaling) {
        if self.skip {
            return crate::miyoo::skipped()
        }
        let screen = self.screen();
        crate::miyoo::present(&screen.px, screen.w, screen.h, window_width, window_height, scaling);
    }

    fn present_surface(&mut self, surface: AtlasRef, window_width: u32, window_height: u32) {
        let Some(i) = self.index(surface) else { return };
        let rect = self.rects[i].unwrap();
        if self.surface.as_ref().is_some_and(|s| s.0 == i) {
            let t = &self.target;
            crate::miyoo::present(&t.px, t.w, t.h, window_width, window_height, Scaling::Full);
        } else if let Some(image) = self.fetch(i, &rect) {
            let px: Vec<u32> = (0..(image.w * image.h) as usize).map(|i| image.px.get(i)).collect();
            crate::miyoo::present(&px, image.w, image.h, window_width, window_height, Scaling::Full);
        }
    }

    fn draw_stored(&mut self, x: i32, y: i32, w: u32, h: u32) {
        let Some(stored) = self.stored.take() else { return };
        let screen = self.surface.as_mut().map_or(&mut self.target, |s| &mut s.1);
        let e = |a: i32, n: u32| (f64::from(a), f64::from(a) + f64::from(n));
        let ((x0, x1), (y0, y1)) = (e(x, w), e(y, h));
        if let (Some(ax), Some(ay)) = (
            axis(x0, x1, 0.0, stored.w.into(), stored.w, 0, screen.w),
            axis(y0, y1, 0.0, stored.h.into(), stored.h, 0, screen.h),
        ) {
            for (n, y) in (ay.start..ay.end).enumerate() {
                let line = ((ay.tex + ay.step * n as i32) >> 16) as usize * stored.w as usize;
                let base = (y * screen.w) as usize;
                let dst = &mut screen.px[base + ax.start as usize..base + ax.end as usize];
                row(dst, ax.tex, ax.step, Blend::Copy, |i| stored.px[line + i]);
            }
        }
        self.stored = Some(stored);
    }

    fn stored_size(&self) -> (u32, u32) {
        let s = self.stored.as_ref().unwrap_or_else(|| self.screen());
        (s.w as u32, s.h as u32)
    }

    fn finish(&mut self, window_width: u32, window_height: u32, clear_colour: Colour) {
        self.present(window_width, window_height, Scaling::Fixed(1.0));
        self.setup_frame(clear_colour);
    }

    fn dump_sprite_part(&self, id: AtlasRef, x: i32, y: i32, w: i32, h: i32) -> Box<[u8]> {
        let Some(i) = self.index(id) else { return Box::new([]) };
        if self.surface.as_ref().is_some_and(|s| s.0 == i) {
            let t = &self.target;
            return Self::read_rect(t.w, t.h, |i| t.px[i], x, y, w, h)
        }
        match self.fetch(i, &self.rects[i].unwrap()) {
            Some(image) => Self::read_rect(image.w, image.h, |i| image.px.get(i), x, y, w, h),
            None => Box::new([]),
        }
    }

    fn get_pixels(&self, x: i32, y: i32, w: i32, h: i32) -> Box<[u8]> {
        let s = self.screen();
        Self::read_rect(s.w, s.h, |i| s.px[i], x, y, w, h)
    }

    fn stored_pixels(&self) -> Box<[u8]> {
        let s = self.stored.as_ref().unwrap_or_else(|| self.screen());
        Self::read_rect(s.w, s.h, |i| s.px[i], 0, 0, s.w, s.h)
    }

    fn stored_zbuffer(&self) -> Box<[f32]> {
        let (w, h) = self.stored_size();
        vec![1.0; (w * h) as usize].into_boxed_slice()
    }

    fn set_stored(&mut self, rgba: Box<[u8]>, _zbuf: Box<[f32]>, fb_w: u32, fb_h: u32) {
        self.stored = Some(Surface { w: fb_w as i32, h: fb_h as i32, px: rgba_to_argb(&rgba) });
    }

    // Only TAS savestates use these two, and those are not available on this device.
    fn dump_dynamic_textures(&self) -> Vec<Option<SavedTexture>> {
        Vec::new()
    }

    fn upload_dynamic_textures(&mut self, _textures: &[Option<SavedTexture>]) {}

    fn create_sprite_colour(&mut self, w: i32, h: i32, col: Colour) -> Result<AtlasRef, String> {
        let px = Pixels::Argb(vec![pack_colour(col, 1.0); (w.max(0) * h.max(0)) as usize]);
        Ok(self.add(Image { w, h, px }))
    }

    fn create_surface(&mut self, w: i32, h: i32, _has_zbuffer: bool) -> Result<AtlasRef, String> {
        if w <= 0 || h <= 0 || w > 8192 || h > 8192 {
            return Err(format!("bad surface size {}x{}", w, h))
        }
        Ok(self.add(Image { w, h, px: Pixels::Argb(vec![0; (w * h) as usize]) }))
    }

    fn set_target(&mut self, id: AtlasRef) {
        let Some(i) = self.index(id) else { return };
        self.restore_screen();
        let rect = self.rects[i].unwrap();
        let Some(image) = self.fetch(i, &rect) else { return };
        // Taking the slot's own reference away lets the pixels move instead of being copied.
        self.slots[i] = Slot::Empty;
        let (w, h) = (image.w, image.h);
        let px = match Rc::try_unwrap(image).map(|i| i.px).unwrap_or_else(|shared| shared.px.clone()) {
            Pixels::Argb(px) => px,
            palette => (0..(w * h) as usize).map(|i| palette.get(i)).collect(),
        };
        let screen = std::mem::replace(&mut self.target, Surface { w, h, px });
        self.surface = Some((i, screen));
        self.viewport = (0, 0, w, h);
        self.set_view(0, 0, w, h, 0.0, 0, 0, w, h);
    }

    fn reset_target(&mut self) {
        self.restore_screen();
        let (w, h) = (self.target.w, self.target.h);
        self.set_view(0, 0, w, h, 0.0, 0, 0, w, h);
    }

    fn copy_surface(
        &mut self,
        dest: AtlasRef,
        dest_x: i32,
        dest_y: i32,
        src: AtlasRef,
        src_x: i32,
        src_y: i32,
        width: i32,
        height: i32,
    ) {
        let (Some(s), Some(d)) = (self.index(src), self.index(dest)) else { return };
        let data = self.dump_sprite_part(src, src_x, src_y, width, height);
        let from = self.rects[s].unwrap();
        let to = self.rects[d].unwrap();
        let mut write = |out: &mut [u32]| {
            for y in 0..height {
                for x in 0..width {
                    let (sx, sy, dx, dy) = (src_x + x, src_y + y, dest_x + x, dest_y + y);
                    let valid = sx >= 0 && sy >= 0 && sx < from.w && sy < from.h;
                    if valid && dx >= 0 && dy >= 0 && dx < to.w && dy < to.h {
                        let i = ((y * width + x) * 4) as usize;
                        out[(dy * to.w + dx) as usize] =
                            u32::from_be_bytes([data[i + 3], data[i], data[i + 1], data[i + 2]]);
                    }
                }
            }
        };
        if self.surface.as_ref().is_some_and(|t| t.0 == d) {
            write(&mut self.target.px);
        } else if let Some(image) = self.fetch(d, &to) {
            let mut px: Vec<u32> = (0..(image.w * image.h) as usize).map(|i| image.px.get(i)).collect();
            write(&mut px);
            self.slots[d] = Slot::Owned(Rc::new(Image { w: to.w, h: to.h, px: Pixels::Argb(px) }));
        }
    }

    fn set_zbuf_trashed(&mut self, trashed: bool) {
        self.zbuf_trashed = trashed;
    }

    fn get_zbuf_trashed(&self) -> bool {
        self.zbuf_trashed
    }

    fn get_texture_id(&mut self, atl_ref: AtlasRef) -> i32 {
        atl_ref.0
    }

    fn get_texture_from_id(&self, id: i32) -> Option<AtlasRef> {
        self.index(AtlasRef(id)).map(|_| AtlasRef(id))
    }

    fn get_texture_rects(&self) -> Vec<Option<AtlasRect>> {
        self.rects[self.stock..].to_vec()
    }

    fn set_texture_rects(&mut self, _rects: &[Option<AtlasRect>]) {}

    fn get_alpha_blending(&self) -> bool {
        self.alpha_blending
    }

    fn set_alpha_blending(&mut self, alphablend: bool) {
        self.alpha_blending = alphablend;
    }

    fn get_colour_blending(&self) -> bool {
        self.colour_blending
    }

    fn set_colour_blending(&mut self, modulate: bool) {
        self.colour_blending = modulate;
    }

    fn get_blend_mode(&self) -> (BlendType, BlendType) {
        self.blend_mode
    }

    fn set_blend_mode(&mut self, src: BlendType, dst: BlendType) {
        self.blend_mode = (src, dst);
    }

    fn get_pixel_interpolation(&self) -> bool {
        self.interpolate
    }

    fn set_pixel_interpolation(&mut self, lerping: bool) {
        self.interpolate = lerping;
    }

    fn get_texture_repeat(&self) -> bool {
        self.repeat
    }

    fn set_texture_repeat(&mut self, repeat: bool) {
        self.repeat = repeat;
    }

    fn clear_view(&mut self, colour: Colour, alpha: f64) {
        let p = pack_colour(colour, alpha);
        let (x0, y0, x1, y1) = self.clip();
        if x0 < x1 && !self.skip {
            for y in y0..y1 {
                let base = (y * self.target.w) as usize;
                self.target.px[base + x0 as usize..base + x1 as usize].fill(p);
            }
        }
    }

    fn clear_view_no_zbuf(&mut self, colour: Colour, alpha: f64) {
        self.clear_view(colour, alpha);
    }

    fn clear_zbuf(&mut self) {}

    fn get_3d(&self) -> bool {
        self.using_3d
    }

    fn set_3d(&mut self, use_3d: bool) {
        self.using_3d = use_3d;
        self.set_depth_test(use_3d);
        self.set_perspective(use_3d);
    }

    fn get_depth(&self) -> f32 {
        self.depth
    }

    fn set_depth(&mut self, depth: f32) {
        self.depth = if self.using_3d { depth.clamp(-16000.0, 16000.0) } else { 0.0 };
        if self.fog.is_some() {
            self.update_fog();
        }
    }

    fn get_depth_test(&self) -> bool {
        self.depth_test
    }

    fn set_depth_test(&mut self, depth_test: bool) {
        self.depth_test = depth_test && self.using_3d;
    }

    fn get_write_depth(&self) -> bool {
        self.write_depth
    }

    fn set_write_depth(&mut self, write_depth: bool) {
        self.write_depth = write_depth;
    }

    fn get_culling(&self) -> bool {
        self.culling
    }

    fn set_culling(&mut self, culling: bool) {
        self.culling = culling;
    }

    fn get_perspective(&self) -> bool {
        self.perspective
    }

    fn set_perspective(&mut self, perspective: bool) {
        self.perspective = perspective;
    }

    fn get_fog(&self) -> Option<Fog> {
        self.fog.clone()
    }

    fn set_fog(&mut self, fog: Option<Fog>) {
        self.fog = fog;
        self.update_fog();
    }

    fn get_gouraud(&self) -> bool {
        self.gouraud
    }

    fn set_gouraud(&mut self, gouraud: bool) {
        self.gouraud = gouraud;
    }

    fn get_lighting_enabled(&self) -> bool {
        self.lighting
    }

    fn set_lighting_enabled(&mut self, enabled: bool) {
        self.lighting = enabled;
    }

    fn get_ambient_colour(&self) -> i32 {
        self.ambient
    }

    fn set_ambient_colour(&mut self, colour: i32) {
        self.ambient = colour;
    }

    fn get_lights(&self) -> [(bool, Light); 8] {
        self.lights
    }

    fn set_lights(&mut self, lights: [(bool, Light); 8]) {
        self.lights = lights;
    }

    fn set_light_enabled(&mut self, id: usize, enabled: bool) {
        self.lights[id].0 = enabled;
    }

    fn set_light(&mut self, id: usize, light: Light) {
        self.lights[id].1 = light;
    }

    fn set_crt(&mut self, _settings: Option<CrtSettings>) {}

    fn set_gb(&mut self, _settings: Option<GbSettings>) {}
}

impl RendererImpl {
    /// Puts the surface being drawn to back in its slot and makes the screen the target again.
    fn restore_screen(&mut self) {
        if let Some((i, screen)) = self.surface.take() {
            let done = std::mem::replace(&mut self.target, screen);
            if matches!(self.rects.get(i), Some(Some(_))) {
                self.slots[i] = Slot::Owned(Rc::new(Image { w: done.w, h: done.h, px: Pixels::Argb(done.px) }));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The quick ways of drawing a row give the same pixels as blending one by one.
    #[test]
    fn rows_match_single_pixels() {
        let mut seed = 1u32;
        let mut random = move || {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            seed ^ (seed >> 13)
        };
        for round in 0..4000 {
            let n = (random() % 40) as usize + 1;
            let mut pick = || match random() % 4 {
                0 => random() & 0xFF_FFFF,
                1 => random() | 0xFF00_0000,
                _ => random(),
            };
            let src: Vec<u32> = (0..n).map(|_| if round % 3 == 0 { pick() | 0xFF00_0000 } else { pick() }).collect();
            let old: Vec<u32> = (0..n).map(|_| pick()).collect();
            for blend in [Blend::Copy, Blend::Normal, Blend::Add] {
                let expect = |at: &dyn Fn(usize) -> usize| -> Vec<u32> {
                    let mut out = old.clone();
                    out.iter_mut().enumerate().for_each(|(i, d)| put(d, src[at(i)], blend));
                    out
                };
                let mut out = old.clone();
                span(&mut out, &src, blend, |p| p);
                assert_eq!(out, expect(&|i| i));
                let shade = Shade { r: 256, g: 256, b: 256, a: round % 257, fog: 0, fog_amount: 0 };
                let (mut quick, mut slow) = (old.clone(), old.clone());
                span(&mut quick, &src, blend, |p| (p & 0xFF_FFFF) | ((p >> 24) * shade.a >> 8) << 24);
                slow.iter_mut().zip(&src).for_each(|(d, s)| put(d, shade.apply(*s), blend));
                assert_eq!(quick, slow);
                for step in [1 << 16, 1 << 15, 100, 0] {
                    let mut out = old.clone();
                    row(&mut out, 0, step, blend, |i| src[i]);
                    assert_eq!(out, expect(&|i| i * step as usize >> 16));
                }
            }
        }
    }
}
