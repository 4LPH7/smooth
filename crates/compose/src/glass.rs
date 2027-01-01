//! A piece of glass: backdrop, tint, rim, shadow and content that all follow one shape.
//!
//! The shape is five numbers in one property set. Springs run on those numbers inside the
//! compositor, and everything else is an expression of them, so no part can lag behind another.
use crate::effect::Effect;
use crate::gfx::{Gfx, Layer};
use smooth_motion::{Animated, Spring};
use smooth_shapes::color::{rgb, Color, Palette};
use smooth_shapes::{rect, Rect};
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::{Duration, Instant};
use windows::core::*;
use windows::Foundation::{IReference, PropertyValue, TimeSpan};
use windows::Graphics::Effects::IGraphicsEffectSource;
use windows::UI::Composition::*;
use windows_numerics::{Vector2, Vector3};

pub fn ui_color(c: Color) -> windows::UI::Color {
    let q = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
    windows::UI::Color { A: q(c.a), R: q(c.r), G: q(c.g), B: q(c.b) }
}
pub fn single(v: f32) -> Result<IReference<f32>> {
    PropertyValue::CreateSingle(v)?.cast()
}
pub fn span(d: Duration) -> TimeSpan {
    TimeSpan { Duration: (d.as_nanos() / 100) as i64 }
}

/// How the glass is made; shared by all pieces on one screen.
#[derive(Clone)]
pub enum Backdrop {
    /// What is behind the window, blurred live by the compositor.
    Live,
    /// The wallpaper, blurred once. Placed at the origin of the overlay.
    Wallpaper(CompositionBrush),
    Solid,
}

pub struct GlassStyle {
    pub backdrop: Backdrop,
    pub from_bottom: bool,
    pub frosted: bool,
    scale: f32,
    pub grain: CompositionSurfaceBrush,
    _grain_layer: Layer,
    /// None at all, if nobody wants one.
    shadow: Option<CompositionNineGridBrush>,
    shadow_reach: f32,
    /// How far it falls, and which way.
    shadow_drop: (f32, f32),
}

impl GlassStyle {
    /// `round`: 1 for a shadow of round corners, 0 for one of square ones. `way`: where it falls, `(0, 1)` is down.
    pub fn new(gfx: &Rc<Gfx>, backdrop: Backdrop, scale: f32, (strength, round): (f32, f32), way: (f32, f32)) -> Result<GlassStyle> {
        let (reach, corner) = ((34.0 * scale).round(), (22.0 * scale * round).round());
        let make = || -> Result<CompositionNineGridBrush> {
            let inset = reach + corner;
            let n = (inset * 2.0) as u32 + 2;
            let px = shadow_pixels(n, reach, corner, strength);
            let layer = gfx.layer()?;
            layer.paint(n as f32, n as f32, 1.0, |p| p.raw(n, n, &px))?;
            layer.stretch()?;
            let nine = gfx.compositor.CreateNineGridBrush()?;
            nine.SetInsets(inset)?;
            nine.SetSource(layer.brush())?;
            Ok(nine)
        };
        let shadow = if strength > 0.0 { Some(make()?) } else { None };
        let drop = (reach * 0.18).round();
        const GRAIN: u32 = 384;
        let grain_px = grain_pixels(GRAIN);
        let grain_layer = gfx.layer()?;
        grain_layer.paint(GRAIN as f32, GRAIN as f32, 1.0, |p| p.raw(GRAIN, GRAIN, &grain_px))?;
        let grain = grain_layer.brush().clone();
        grain.SetStretch(CompositionStretch::UniformToFill)?;

        Ok(GlassStyle { backdrop, from_bottom: false, frosted: true, scale, grain, _grain_layer: grain_layer, shadow, shadow_reach: reach, shadow_drop: (way.0 * drop, way.1 * drop) })
    }
}

fn shadow_pixels(n: u32, reach: f32, corner: f32, strength: f32) -> Vec<u8> {
    let half = n as f32 / 2.0;
    let edge = half - reach;
    let mut out = Vec::with_capacity((n * n * 4) as usize);
    for y in 0..n {
        for x in 0..n {
            let (px, py) = ((x as f32 + 0.5 - half).abs(), (y as f32 + 0.5 - half).abs());
            let (qx, qy) = (px - edge + corner, py - edge + corner);
            let d = qx.max(0.0).hypot(qy.max(0.0)) + qx.max(qy).min(0.0) - corner;
            // A wide soft ambient float plus a crisp tight optical contact shadow.
            let soft = (1.0 - (d / reach).clamp(0.0, 1.0)).powi(3) * 0.19;
            let tight = (1.0 - (d / (reach * 0.23)).clamp(0.0, 1.0)).powi(2) * 0.14;
            let a = ((soft + tight) * strength).clamp(0.0, 1.0);
            out.extend_from_slice(&[0, 0, 0, (a * 255.0).round() as u8]);
        }
    }
    out
}

/// Deterministic fine monochrome micro-frost noise (premultiplied BGRA) at low alpha so glass
/// stays silky and free of 8-bit gradient banding without dirtying text.
fn grain_pixels(n: u32) -> Vec<u8> {
    let mut out = Vec::with_capacity((n * n * 4) as usize);
    for y in 0..n {
        for x in 0..n {
            let mut h = x.wrapping_mul(0x9E37_79B9) ^ y.wrapping_mul(0x85EB_CA6B);
            h ^= h >> 16;
            h = h.wrapping_mul(0x7FEB_352D);
            h ^= h >> 15;
            let lum = if (h & 1) == 0 { 255u8 } else { 0u8 };
            let a = ((h >> 8) & 0x07) as u8;
            let pm = ((lum as u16 * a as u16) / 255) as u8;
            out.extend_from_slice(&[pm, pm, pm, a]);
        }
    }
    out
}

/// Build the inner frost brush for glass floating over other glass in the same window.
fn make_frost_brush(c: &Compositor, p: &Palette, sigma: f32) -> Result<CompositionEffectBrush> {
    let sat = if p.dark { 1.28 } else { 1.18 };
    let brush = (|| -> Result<CompositionEffectBrush> {
        let src = CompositionEffectSourceParameter::Create(h!("below"))?;
        let blurred = Effect::blur(src.cast::<IGraphicsEffectSource>()?, sigma);
        let fx = Effect::saturation(blurred.cast()?, sat);
        c.CreateEffectFactory(&fx)?.CreateBrush()
    })()
    .or_else(|_| {
        let src = CompositionEffectSourceParameter::Create(h!("below"))?;
        c.CreateEffectFactory(&Effect::blur(src.cast::<IGraphicsEffectSource>()?, sigma))?.CreateBrush()
    })?;
    brush.SetSourceParameter(h!("below"), &c.CreateBackdropBrush()?)?;
    Ok(brush)
}

/// Where a piece of glass is, in physical pixels of its overlay. `ax`/`ay` say which point of it
/// stays put while it grows: `(0.5, 1.0)` is the middle of the bottom edge.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shape {
    pub rect: Rect,
    pub radius: f32,
}

/// Keep white desktops from washing out light text. Leave room for the tint slider.
pub fn body_tint(p: &Palette) -> (Color, Color) {
    let (top, base) = p.tint;
    if p.dark {
        (top.alpha(top.a + 0.48 * (1.0 - top.a)), base.alpha(base.a + 0.43 * (1.0 - base.a)))
    } else {
        (top.alpha((top.a - 0.04).max(0.55)), base.alpha((base.a - 0.03).clamp(0.60, 0.96)))
    }
}

/// Concentrate reflected light near the lip, away from labels in the middle.
pub fn reflections(p: &Palette) -> [(f32, Color); 7] {
    let white = Color::WHITE;
    let bounce = p.accent.mix(white, 0.75);
    let (lip, shoulder, body, shade, base) = if p.dark { (0.14, 0.055, 0.022, 0.055, 0.085) } else { (0.54, 0.26, 0.09, 0.038, 0.32) };
    [
        (0.0, white.alpha(lip)),
        (0.05, white.alpha(shoulder)),
        (0.19, white.alpha(body)),
        (0.43, white.alpha(0.0)),
        (0.74, Color::BLACK.alpha(0.0)),
        (0.94, Color::BLACK.alpha(shade)),
        (1.0, bounce.alpha(base)),
    ]
}

pub struct Glass {
    gfx: Rc<Gfx>,
    pub root: ContainerVisual,
    props: CompositionPropertySet,
    backdrop: SpriteVisual,
    lens: ContainerVisual,
    tint: SpriteVisual,
    /// Curved upper dome sheen and whisper bottom bounce reflection.
    dome: SpriteVisual,
    /// Subtle micro-frost grain eliminating gradient banding on live/wallpaper glass.
    grain: SpriteVisual,
    grain_alpha: Cell<f32>,
    /// Dynamic cursor-reactive radial optical glint tracking the hovered pointer.
    glint: SpriteVisual,
    glint_brush: CompositionRadialGradientBrush,
    glint_on: Cell<bool>,
    shadow: SpriteVisual,
    /// Inner 1px inset chromatic dispersion bevel ring.
    bevel: ShapeVisual,
    /// Outer 1px diagonal 4-stop specular catchlight rim.
    rim: ShapeVisual,
    /// Clipped to the shape; its origin is the overlay's origin.
    pub content: ContainerVisual,
    /// Briefly invalidate a stale host backdrop after an overlapping panel closes.
    veil: SpriteVisual,
    /// Not clipped; its origin is the overlay's origin too.
    pub above: ContainerVisual,
    anchor: Cell<(f32, f32)>,
    values: RefCell<[Animated; 5]>,
    visible: Cell<bool>,
    pressed: Cell<bool>,
    bare: Cell<bool>,
    lifted: Cell<(f32, f32)>,
    fade_until: Cell<Option<Instant>>,
    scene: ContainerVisual,
    live: Cell<bool>,
    from_bottom: Cell<bool>,
    reveal: RefCell<Option<Sweep>>,
    // One detached effect graph. Its source is cleared whenever the sweep stops.
    sweep_layers: RefCell<Option<SweepLayers>>,
    solid_mode: Cell<bool>,
    /// Blurs what other glass of the same window shows underneath.
    frost: RefCell<Option<SpriteVisual>>,
}

const NAMES: [&HSTRING; 5] = [h!("px"), h!("py"), h!("w"), h!("h"), h!("r")];

impl Glass {
    pub fn new(gfx: &Rc<Gfx>, overlay: (f32, f32)) -> Result<Glass> {
        let c = &gfx.compositor;
        let props = c.CreatePropertySet()?;
        for n in NAMES.iter().chain(&[h!("ax"), h!("ay")]) {
            props.InsertScalar(n, 0.0)?;
        }
        props.InsertVector2(h!("pointer"), Vector2::default())?;
        let expr = |e: &HSTRING| -> Result<ExpressionAnimation> {
            let x = c.CreateExpressionAnimationWithExpression(e)?;
            x.SetReferenceParameter(h!("g"), &props)?;
            Ok(x)
        };
        const POS: &str = "Vector2(g.px - g.w * g.ax, g.py - g.h * g.ay)";
        let pos2 = expr(&HSTRING::from(POS))?;
        let pos3 = expr(&HSTRING::from("Vector3(g.px - g.w * g.ax, g.py - g.h * g.ay, 0)"))?;
        let size = expr(h!("Vector2(g.w, g.h)"))?;
        let radius = expr(h!("Vector2(Min(g.r, Min(g.w, g.h) / 2), Min(g.r, Min(g.w, g.h) / 2))"))?;

        let geo = c.CreateRoundedRectangleGeometry()?;
        geo.StartAnimation(h!("Offset"), &pos2)?;
        geo.StartAnimation(h!("Size"), &size)?;
        geo.StartAnimation(h!("CornerRadius"), &radius)?;

        let root = c.CreateContainerVisual()?;
        let shadow = c.CreateSpriteVisual()?;
        let body = c.CreateContainerVisual()?;
        body.SetSize(Vector2 { X: overlay.0, Y: overlay.1 })?;
        body.SetClip(&c.CreateGeometricClipWithGeometry(&geo)?)?;

        let (backdrop, tint, dome, grain, glint) = (c.CreateSpriteVisual()?, c.CreateSpriteVisual()?, c.CreateSpriteVisual()?, c.CreateSpriteVisual()?, c.CreateSpriteVisual()?);
        let veil = c.CreateSpriteVisual()?;
        veil.SetBrush(&c.CreateColorBrushWithColor(windows::UI::Color { A: 1, R: 255, G: 255, B: 255 })?)?;
        veil.SetOpacity(0.0)?;
        for v in [&backdrop, &tint, &veil, &dome, &grain, &glint] {
            v.StartAnimation(h!("Offset"), &pos3)?;
            v.StartAnimation(h!("Size"), &size)?;
            body.Children()?.InsertAtTop(v)?;
        }
        let lens = c.CreateContainerVisual()?;
        lens.StartAnimation(h!("Offset"), &pos3)?;
        lens.StartAnimation(h!("Size"), &size)?;
        // Refract the background, then tint the entire rounded body in one pass.
        // Untinted edge strips look like a white rectangle on bright desktops.
        body.Children()?.InsertAbove(&lens, &backdrop)?;

        let glint_brush = c.CreateRadialGradientBrush()?;
        glint_brush.SetMappingMode(CompositionMappingMode::Absolute)?;
        glint_brush.StartAnimation(h!("EllipseCenter"), &expr(h!("g.pointer - Vector2(g.px - g.w * g.ax, g.py - g.h * g.ay)"))?)?;
        // The lens catches the pointer at its two lips. Only a little light reaches the face.
        let edges = c.CreateLinearGradientBrush()?;
        edges.SetEndPoint(Vector2 { X: 0.0, Y: 1.0 })?;
        for (at, a) in [(0.0, 1.0), (0.055, 0.45), (0.25, 0.18), (0.75, 0.13), (0.95, 0.28), (1.0, 0.68)] {
            edges.ColorStops()?.Append(&c.CreateColorGradientStopWithOffsetAndColor(at, ui_color(Color::WHITE.alpha(a)))?)?;
        }
        let reflection = c.CreateMaskBrush()?;
        reflection.SetSource(&glint_brush)?;
        reflection.SetMask(&edges)?;
        glint.SetBrush(&reflection)?;
        glint.SetOpacity(0.0)?;

        let content = c.CreateContainerVisual()?;
        body.Children()?.InsertAtTop(&content)?;

        let above = c.CreateContainerVisual()?;

        // Both strokes follow the panel in local coordinates. Allow one physical
        // pixel around it for antialiasing the high-contrast two-pixel stroke.
        let bevel = c.CreateShapeVisual()?;
        let rim = c.CreateShapeVisual()?;
        let border_pos = expr(h!("Vector3(g.px - g.w * g.ax - 1, g.py - g.h * g.ay - 1, 0)"))?;
        let border_size = expr(h!("Vector2(g.w + 2, g.h + 2)"))?;
        for v in [&bevel, &rim] {
            v.StartAnimation(h!("Offset"), &border_pos)?;
            v.StartAnimation(h!("Size"), &border_size)?;
        }

        let inner_line = c.CreateRoundedRectangleGeometry()?;
        inner_line.SetOffset(Vector2 { X: 2., Y: 2. })?;
        inner_line.StartAnimation(h!("Size"), &expr(h!("Vector2(Max(g.w - 2, 0), Max(g.h - 2, 0))"))?)?;
        inner_line.StartAnimation(h!("CornerRadius"), &expr(h!("Vector2(Max(Min(g.r, Min(g.w, g.h) / 2) - 1.0, 0), Max(Min(g.r, Min(g.w, g.h) / 2) - 1.0, 0))"))?)?;
        let inner_shape = c.CreateSpriteShapeWithGeometry(&inner_line)?;
        inner_shape.SetStrokeThickness(0.9)?;
        bevel.Shapes()?.Append(&inner_shape)?;

        // Outer crisp diagonal specular catchlight rim (0.5px inset).
        let line = c.CreateRoundedRectangleGeometry()?;
        line.SetOffset(Vector2 { X: 1.5, Y: 1.5 })?;
        line.StartAnimation(h!("Size"), &expr(h!("Vector2(Max(g.w - 1, 0), Max(g.h - 1, 0))"))?)?;
        line.StartAnimation(h!("CornerRadius"), &expr(h!("Vector2(Max(Min(g.r, Min(g.w, g.h) / 2) - 0.5, 0), Max(Min(g.r, Min(g.w, g.h) / 2) - 0.5, 0))"))?)?;
        let shape = c.CreateSpriteShapeWithGeometry(&line)?;
        shape.SetStrokeThickness(1.0)?;
        rim.Shapes()?.Append(&shape)?;

        let scene = c.CreateContainerVisual()?;
        root.Children()?.InsertAtTop(&scene)?;
        let kids = scene.Children()?;
        kids.InsertAtTop(&shadow)?;
        kids.InsertAtTop(&body)?;
        kids.InsertAtTop(&bevel)?;
        kids.InsertAtTop(&rim)?;
        kids.InsertAtTop(&above)?;
        root.SetIsVisible(false)?;
        Ok(Glass {
            gfx: gfx.clone(),
            root,
            props,
            backdrop,
            lens,
            tint,
            dome,
            grain,
            grain_alpha: Cell::new(0.0),
            glint,
            glint_brush,
            glint_on: Cell::new(false),
            shadow,
            bevel,
            rim,
            content,
            veil,
            above,
            anchor: Cell::new((0.0, 0.0)),
            values: RefCell::new([Animated::new(0.0); 5]),
            visible: Cell::new(false),
            pressed: Cell::new(false),
            bare: Cell::new(false),
            lifted: Cell::new((0.0, 0.0)),
            fade_until: Cell::new(None),
            scene,
            live: Cell::new(false),
            from_bottom: Cell::default(),
            reveal: RefCell::new(None),
            sweep_layers: RefCell::new(None),
            solid_mode: Cell::new(false),
            frost: RefCell::new(None),
        })
    }

    /// For glass that lies on other glass. The live backdrop only knows what is behind the window, so
    /// without this the text underneath would shine through. Call it before `style`.
    pub fn over(&self) -> Result<()> {
        let v = self.gfx.compositor.CreateSpriteVisual()?;
        v.StartAnimation(h!("Offset"), &self.expr(h!("Vector3(g.px - g.w * g.ax, g.py - g.h * g.ay, 0)"))?)?;
        v.StartAnimation(h!("Size"), &self.expr(h!("Vector2(g.w, g.h)"))?)?;
        self.backdrop.Parent()?.Children()?.InsertAbove(&v, &self.backdrop)?;
        self.frost.replace(Some(v));
        Ok(())
    }
    /// A formula in which `g` is the shape.
    fn expr(&self, e: &HSTRING) -> Result<ExpressionAnimation> {
        let x = self.gfx.compositor.CreateExpressionAnimationWithExpression(e)?;
        x.SetReferenceParameter(h!("g"), &self.props)?;
        Ok(x)
    }

    /// The wallpaper is stable. Sampling a live host here would require an
    /// endless redraw loop even while every panel is at rest.
    fn refract(&self, style: &GlassStyle) -> Result<()> {
        let c = &self.gfx.compositor;
        let children = self.lens.Children()?;
        let depth = (20.0 * style.scale).round();
        for (vertical, far) in [(false, false), (false, true), (true, false), (true, true)] {
            let axis = |along, across| if vertical { Vector2 { X: across, Y: along } } else { Vector2 { X: along, Y: across } };
            let sample = c.CreateVisualSurface()?;
            sample.SetSourceVisual(&self.backdrop)?;
            let size = if vertical { format!("Vector2({depth}, g.h)") } else { format!("Vector2(g.w, {depth})") };
            sample.StartAnimation(h!("SourceSize"), &self.expr(&HSTRING::from(size))?)?;
            let origin = "Vector2(g.px - g.w * g.ax, g.py - g.h * g.ay)";
            let offset = match (vertical, far) {
                (true, true) => format!("{origin} + Vector2(g.w - {depth}, 0)"),
                (false, true) => format!("{origin} + Vector2(0, g.h - {depth})"),
                _ => origin.to_owned(),
            };
            sample.StartAnimation(h!("SourceOffset"), &self.expr(&HSTRING::from(offset))?)?;
            let side = if far { 1.0 } else { 0.0 };
            let anchor = axis(0., side);
            // Two slopes approximate the lens profile, a magnifying shoulder and
            // a rolled lip. At 25% of depth both rays sample 40% into the glass.
            for (slope, intercept, stops) in
                [(1.5, -0.35, [(0.0, 0.0), (0.18, 0.0), (0.29, 0.72), (0.48, 0.60), (0.70, 0.0)]), (-0.5, 0.45, [(0.0, 0.85), (0.08, 0.76), (0.18, 0.64), (0.25, 0.48), (0.32, 0.0)])]
            {
                let image = c.CreateSurfaceBrushWithSurface(&sample)?;
                image.SetStretch(CompositionStretch::Fill)?;
                // Skip the fully transparent tail. Compensate for Fill so each
                // remaining pixel samples exactly the same backdrop coordinate.
                let width = (depth * stops[4].0).ceil();
                let ratio = depth / width;
                image.SetScale(axis(1.0, slope * ratio))?;
                image.SetOffset(axis(0.0, if far { width - depth * (slope + intercept) } else { depth * intercept }))?;
                let mask = c.CreateLinearGradientBrush()?;
                mask.SetStartPoint(anchor)?;
                mask.SetEndPoint(axis(0., side + (1. - 2. * side) * ratio))?;
                for (at, alpha) in stops {
                    mask.ColorStops()?.Append(&c.CreateColorGradientStopWithOffsetAndColor(at, ui_color(Color::WHITE.alpha(alpha)))?)?;
                }
                let lens = c.CreateMaskBrush()?;
                lens.SetSource(&image)?;
                lens.SetMask(&mask)?;
                let strip = c.CreateSpriteVisual()?;
                strip.SetBrush(&lens)?;
                strip.SetSize(axis(0., width))?;
                strip.SetRelativeSizeAdjustment(axis(1., 0.))?;
                strip.SetAnchorPoint(anchor)?;
                strip.SetRelativeOffsetAdjustment(Vector3 { X: anchor.X, Y: anchor.Y, Z: 0.0 })?;
                children.InsertAtTop(&strip)?;
            }
        }
        Ok(())
    }

    pub fn style(&self, s: &GlassStyle, p: &Palette) -> Result<()> {
        let c = &self.gfx.compositor;
        let is_solid = matches!(s.backdrop, Backdrop::Solid);
        self.finish_reveal()?;
        self.sweep_layers.take();
        self.live.set(matches!(s.backdrop, Backdrop::Live));
        self.solid_mode.set(is_solid);
        self.from_bottom.set(s.from_bottom);
        match &s.backdrop {
            Backdrop::Live => {
                if let Ok(behind) = c.CreateHostBackdropBrush() {
                    // Raw blur washes colours out; put some life back.
                    let src = CompositionEffectSourceParameter::Create(h!("behind"))?;
                    let fx = Effect::saturation(src.cast::<IGraphicsEffectSource>()?, if p.dark { 1.55 } else { 1.35 });
                    let brush = c.CreateEffectFactory(&fx)?.CreateBrush()?;
                    brush.SetSourceParameter(h!("behind"), &behind)?;
                    self.backdrop.SetBrush(&brush)?;
                } else {
                    self.backdrop.SetBrush(&c.CreateColorBrushWithColor(ui_color(p.solid))?)?;
                }
            }
            Backdrop::Wallpaper(b) => self.backdrop.SetBrush(b)?,
            Backdrop::Solid => self.backdrop.SetBrush(&c.CreateColorBrushWithColor(ui_color(p.solid))?)?,
        }
        if let Some(f) = &*self.frost.borrow() {
            let frosted = !is_solid;
            if frosted {
                let brush = make_frost_brush(c, p, s.shadow_reach * 0.56)?;
                f.SetBrush(&brush)?;
            }
            f.SetIsVisible(frosted)?;
        }
        // The wallpaper is drawn as if the sprite were the whole screen.
        let expr = |e: &HSTRING| self.expr(e);
        if let Backdrop::Wallpaper(_) = s.backdrop {
            self.backdrop.StopAnimation(h!("Offset"))?;
            self.backdrop.StopAnimation(h!("Size"))?;
            self.backdrop.SetOffset(Vector3::default())?;
            self.backdrop.SetSize(self.content.Parent()?.cast::<Visual>()?.Size()?)?;
        } else {
            self.backdrop.StartAnimation(h!("Offset"), &expr(h!("Vector3(g.px - g.w * g.ax, g.py - g.h * g.ay, 0)"))?)?;
            self.backdrop.StartAnimation(h!("Size"), &expr(h!("Vector2(g.w, g.h)"))?)?;
        }
        self.lens.Children()?.RemoveAll()?;
        if matches!(s.backdrop, Backdrop::Wallpaper(_)) && self.frost.borrow().is_none() && self.refract(s).is_err() {
            self.lens.Children()?.RemoveAll()?;
        }
        let tint = c.CreateLinearGradientBrush()?;
        tint.SetStartPoint(Vector2 { X: 0.0, Y: 0.0 })?;
        tint.SetEndPoint(Vector2 { X: 0.0, Y: 1.0 })?;
        let (t0, t1) = if is_solid {
            (p.solid, p.solid)
        } else if s.frosted {
            body_tint(p)
        } else {
            p.tint
        };
        tint.ColorStops()?.Append(&c.CreateColorGradientStopWithOffsetAndColor(0.0, ui_color(t0))?)?;
        tint.ColorStops()?.Append(&c.CreateColorGradientStopWithOffsetAndColor(1.0, ui_color(t1))?)?;
        self.tint.SetBrush(&tint)?;

        // Curved upper meniscus dome gloss + subtle bottom internal caustic bounce.
        let dome = c.CreateLinearGradientBrush()?;
        dome.SetStartPoint(Vector2 { X: 0.0, Y: 0.0 })?;
        dome.SetEndPoint(Vector2 { X: 0.0, Y: 1.0 })?;
        for (at, col) in reflections(p) {
            dome.ColorStops()?.Append(&c.CreateColorGradientStopWithOffsetAndColor(at, ui_color(col))?)?;
        }
        self.dome.SetBrush(&dome)?;
        self.dome.SetIsVisible(!is_solid && s.frosted)?;

        // Fine micro-frost grain kills 8-bit wallpaper gradient banding.
        self.grain.SetBrush(&s.grain)?;
        let alpha = if p.dark { 0.54 } else { 0.40 };
        self.grain_alpha.set(alpha);
        self.grain.SetOpacity(if self.bare.get() { 0.0 } else { alpha })?;
        self.grain.SetIsVisible(!is_solid && s.frosted)?;

        // Dynamic cursor-reactive specular sheen stops.
        let gstops = self.glint_brush.ColorStops()?;
        gstops.Clear()?;
        self.glint_brush.SetEllipseRadius(Vector2 { X: 112.0 * s.scale, Y: 76.0 * s.scale })?;
        self.glint_off(Duration::ZERO)?;
        self.glint.SetIsVisible(!is_solid)?;
        let peak = if p.dark { 0.25 } else { 0.48 };
        for (at, k) in [(0.0, 1.0), (0.35, 0.52), (0.72, 0.14), (1.0, 0.0)] {
            gstops.Append(&c.CreateColorGradientStopWithOffsetAndColor(at, ui_color(Color::WHITE.alpha(peak * k)))?)?;
        }

        // Inner bevel: whisper-soft optical thickness + Snell's law chromatic dispersion kiss.
        let bevel = c.CreateLinearGradientBrush()?;
        bevel.SetStartPoint(Vector2 { X: 0.0, Y: 0.0 })?;
        bevel.SetEndPoint(Vector2 { X: 1.0, Y: 1.0 })?;
        let (cool, warm) = (rgb(0xa8dcff), p.accent.mix(rgb(0xffd0e0), 0.45));
        let (ba0, ba1) = if is_solid {
            (0.0, 0.0)
        } else if p.dark {
            (0.09, 0.065)
        } else {
            (0.20, 0.14)
        };
        bevel.ColorStops()?.Append(&c.CreateColorGradientStopWithOffsetAndColor(0.0, ui_color(cool.alpha(ba0)))?)?;
        bevel.ColorStops()?.Append(&c.CreateColorGradientStopWithOffsetAndColor(0.32, ui_color(Color::WHITE.alpha(0.0)))?)?;
        bevel.ColorStops()?.Append(&c.CreateColorGradientStopWithOffsetAndColor(0.68, ui_color(Color::WHITE.alpha(0.0)))?)?;
        bevel.ColorStops()?.Append(&c.CreateColorGradientStopWithOffsetAndColor(1.0, ui_color(warm.alpha(ba1)))?)?;
        self.bevel.Shapes()?.GetAt(0)?.cast::<CompositionSpriteShape>()?.SetStrokeBrush(&bevel)?;
        self.bevel.SetIsVisible(!is_solid)?;

        // Outer diagonal 4-stop specular catchlight rim (top-left peak + bottom-right bounce).
        let rim = c.CreateLinearGradientBrush()?;
        rim.SetStartPoint(Vector2 { X: 0.0, Y: 0.0 })?;
        rim.SetEndPoint(Vector2 { X: 1.0, Y: 1.0 })?;
        if let Some(edge) = p.edge {
            let line = self.rim.Shapes()?.GetAt(0)?.cast::<CompositionSpriteShape>()?;
            line.SetStrokeBrush(&c.CreateColorBrushWithColor(ui_color(edge))?)?;
            line.SetStrokeThickness(2.)?;
            return self.shadow.SetBrush(None::<&CompositionBrush>);
        }
        let rim_stops: &[(f32, f32)] = if is_solid {
            &[(0.0, p.rim.0.a * 1.15), (0.5, p.rim.0.a * 0.65), (1.0, p.rim.1.a * 0.85)]
        } else if p.dark {
            &[(0.0, 0.40), (0.26, 0.11), (0.72, 0.08), (1.0, 0.24)]
        } else {
            &[(0.0, 0.96), (0.28, 0.36), (0.70, 0.28), (1.0, 0.72)]
        };
        for (at, a) in rim_stops {
            rim.ColorStops()?.Append(&c.CreateColorGradientStopWithOffsetAndColor(*at, ui_color(Color::WHITE.alpha(*a)))?)?;
        }
        let line = self.rim.Shapes()?.GetAt(0)?.cast::<CompositionSpriteShape>()?;
        line.SetStrokeBrush(&rim)?;
        line.SetStrokeThickness(1.)?;

        let Some(shadow) = &s.shadow else { return self.shadow.SetBrush(None::<&CompositionBrush>) };
        self.shadow.SetBrush(shadow)?;
        let (r, (dx, dy)) = (s.shadow_reach, s.shadow_drop);
        self.shadow.StartAnimation(h!("Offset"), &expr(&HSTRING::from(format!("Vector3(g.px - g.w * g.ax - {}, g.py - g.h * g.ay - {}, 0)", r - dx, r - dy)))?)?;
        self.shadow.StartAnimation(h!("Size"), &expr(&HSTRING::from(format!("Vector2(g.w + {}, g.h + {})", r * 2.0, r * 2.0)))?)
    }

    pub fn resize_overlay(&self, w: f32, h: f32) -> Result<()> {
        let s = Vector2 { X: w, Y: h };
        self.content.Parent()?.cast::<Visual>()?.SetSize(s)
    }

    /// Keep the light in overlay pixels while the glass underneath it moves.
    pub fn glint_at(&self, x: f32, y: f32, time: Duration) -> Result<()> {
        if self.solid_mode.get() || time.is_zero() {
            return self.glint_off(Duration::ZERO);
        }
        self.props.InsertVector2(h!("pointer"), Vector2 { X: x, Y: y })?;
        if !self.glint_on.replace(true) {
            fade(&self.glint, None, 1.0, time, Duration::ZERO)?;
        }
        Ok(())
    }
    /// Fade the cursor-reactive radial optical glint away when the pointer leaves.
    pub fn glint_off(&self, time: Duration) -> Result<()> {
        if self.glint_on.replace(false) {
            fade(&self.glint, None, 0.0, time, Duration::ZERO)?;
        }
        Ok(())
    }

    /// Tie content of size `w`×`h` to the resting point: while the glass grows from its bottom
    /// edge the content stays on that edge and is only uncovered.
    pub fn pin(&self, v: &ContainerVisual, w: f32, h: f32) -> Result<()> {
        v.SetSize(Vector2 { X: w, Y: h })?;
        let x = self.gfx.compositor.CreateExpressionAnimationWithExpression(&HSTRING::from(format!("Vector3(g.px - {w} * g.ax, g.py - {h} * g.ay, 0)")))?;
        x.SetReferenceParameter(h!("g"), &self.props)?;
        v.StartAnimation(h!("Offset"), &x)
    }

    fn numbers(&self, s: Shape) -> [f32; 5] {
        let (ax, ay) = self.anchor.get();
        [s.rect.x + s.rect.w * ax, s.rect.y + s.rect.h * ay, s.rect.w, s.rect.h, s.radius]
    }

    /// Change the resting point without moving anything.
    pub fn set_anchor(&self, ax: f32, ay: f32) -> Result<()> {
        if self.anchor.get() == (ax, ay) {
            return Ok(());
        }
        let now = Instant::now();
        let shape = self.shape(now);
        self.anchor.set((ax, ay));
        self.props.InsertScalar(h!("ax"), ax)?;
        self.props.InsertScalar(h!("ay"), ay)?;
        self.move_to(shape, None)
    }

    /// Head for a shape. `None` jumps there.
    pub fn move_to(&self, s: Shape, spring: Option<Spring>) -> Result<()> {
        let now = Instant::now();
        if self.reveal.borrow().is_some() && self.target().rect != s.rect {
            self.finish_reveal()?;
        }
        let target = self.numbers(s);
        let mut vals = self.values.borrow_mut();
        for (i, a) in vals.iter_mut().enumerate() {
            if a.target() == target[i] && (spring.is_some() || a.settled(now)) {
                continue;
            }
            drive(&self.gfx.compositor, &self.props, NAMES[i], a, target[i], spring, now)?;
        }
        Ok(())
    }
    /// Put what has arrived where it belongs once more. A spring that runs while the screen is off can get
    /// stuck on its way, and nothing tells.
    pub fn settle(&self) -> Result<()> {
        let now = Instant::now();
        for (a, name) in self.values.borrow_mut().iter_mut().zip(NAMES) {
            if a.settled(now) {
                let to = a.target();
                drive(&self.gfx.compositor, &self.props, name, a, to, None, now)?;
            }
        }
        Ok(())
    }
    /// Where it is on screen right now.
    pub fn shape(&self, now: Instant) -> Shape {
        let v = self.values.borrow();
        let [px, py, w, h, r] = [0, 1, 2, 3, 4].map(|i| v[i].value(now));
        let (ax, ay) = self.anchor.get();
        Shape { rect: rect(px - w * ax, py - h * ay, w, h), radius: r }
    }
    pub fn target(&self) -> Shape {
        let v = self.values.borrow();
        let [px, py, w, h, r] = [0, 1, 2, 3, 4].map(|i| v[i].target());
        let (ax, ay) = self.anchor.get();
        Shape { rect: rect(px - w * ax, py - h * ay, w, h), radius: r }
    }
    /// How long until nothing of it is more than a pixel from where it belongs.
    pub fn left(&self, now: Instant) -> Duration {
        self.values.borrow().iter().map(|v| v.left(now, 1.0)).max().unwrap_or_default()
    }
    pub fn settled(&self, now: Instant) -> bool {
        self.values.borrow().iter().all(|v| v.settled(now))
    }
    pub fn visible(&self) -> bool {
        self.visible.get()
    }
    pub fn show(&self) -> Result<()> {
        self.finish_reveal()?;
        self.visible.set(true);
        self.fade_until.set(None);
        self.root.SetIsVisible(true)?;
        fade(&self.root, None, 1.0, Duration::ZERO, Duration::ZERO)?;
        scale(&self.root, None, 1.0, None, Duration::ZERO)
    }
    pub fn hide(&self) -> Result<()> {
        self.finish_reveal()?;
        self.visible.set(false);
        self.fade_until.set(None);
        self.root.SetIsVisible(false)
    }
    /// Have all of it drawn again for a moment. Windows keeps the blur it has until something in front of
    /// it changes, even one that was made while other glass was open.
    pub fn freshen(&self) -> Result<()> {
        fade(&self.veil, Some(1.0), 0.0, Duration::from_millis(1500), Duration::ZERO)
    }
    /// Only what is in it can be seen, because it lies on glass that is there for several.
    pub fn bare(&self, on: bool, time: Duration) -> Result<()> {
        if self.bare.replace(on) == on {
            return Ok(());
        }
        fade(&self.grain, None, if on { 0.0 } else { self.grain_alpha.get() }, time, Duration::ZERO)?;
        let parts: [Visual; 7] = [self.lens.cast()?, self.dome.cast()?, self.bevel.cast()?, self.shadow.cast()?, self.backdrop.cast()?, self.tint.cast()?, self.rim.cast()?];
        parts.iter().try_for_each(|v| fade(v, None, if on { 0.0 } else { 1.0 }, time, Duration::ZERO))
    }
    /// It ends where windows begin, so it throws no shadow on them.
    pub fn flat(&self) -> Result<()> {
        self.shadow.SetIsVisible(false)
    }
    /// Give way a little under the finger.
    pub fn press(&self, down: bool, on: Option<Spring>) -> Result<()> {
        if self.pressed.replace(down) == down {
            return Ok(());
        }
        let r = self.target().rect;
        self.root.SetCenterPoint(Vector3 { X: r.cx(), Y: r.cy(), Z: 0.0 })?;
        scale(&self.root, None, if down { 0.955 } else { 1.0 }, on, Duration::ZERO)
    }
    /// Rise towards the pointer by so many pixels; none to lie down again.
    pub fn lift(&self, by: (f32, f32), on: Option<Spring>) -> Result<()> {
        let was = self.lifted.replace(by);
        if was.0 != by.0 {
            go(&self.root, h!("Offset.X"), None, by.0, on, Duration::ZERO)?;
        }
        if was.1 != by.1 {
            go(&self.root, h!("Offset.Y"), None, by.1, on, Duration::ZERO)?;
        }
        Ok(())
    }
    /// The point that stays while the glass grows, for expressions about it.
    pub(crate) fn rest(&self, v: &Visual) -> Result<()> {
        let x = self.gfx.compositor.CreateExpressionAnimationWithExpression(h!("Vector3(g.px, g.py, 0)"))?;
        x.SetReferenceParameter(h!("g"), &self.props)?;
        v.StartAnimation(h!("CenterPoint"), &x)
    }
    pub fn anchor(&self) -> (f32, f32) {
        self.anchor.get()
    }
    /// Fade and scale in from the point nearest its owner.
    pub fn pop_in(&self, from: (f32, f32), time: Duration) -> Result<()> {
        if time.is_zero() {
            return self.show();
        }
        // A reopened panel inherits the compositor's current opacity and scale.
        let start = (!self.leaving()).then_some(0.93);
        self.root.SetCenterPoint(Vector3 { X: from.0, Y: from.1, Z: 0.0 })?;
        self.fade_in(time)?;
        zoom(&self.root, start, 1.0, time)
    }
    pub fn pop_out(&self, time: Duration) -> Result<()> {
        if time.is_zero() || !self.visible() {
            return self.hide();
        }
        self.fade_out(time)?;
        zoom(&self.root, None, 0.96, time)
    }
    /// A fixed panel behind a moving band of frost. Only the sweep position
    /// changes each frame, and the compositor owns that animation.
    pub fn reveal(&self, opening: bool, k: f32, time: Duration) -> Result<()> {
        if time.is_zero() {
            return if opening { self.show() } else { self.hide() };
        }
        let now = Instant::now();
        let from = self.reveal.borrow().as_ref().map_or(if opening { 0. } else { 1. }, |s| s.phase(now));
        let to = if opening { 1. } else { 0. };
        let duration = time.mul_f32((to - from).abs().sqrt());
        if duration < Duration::from_millis(1) {
            return if opening { self.show() } else { self.hide() };
        }
        if self.solid_mode.get() || self.sweep(from, to, now, duration, k).is_err() {
            self.finish_reveal()?;
            let fade = time.mul_f32(140. / 380.);
            return if opening { self.fade_in(fade) } else { self.fade_out(fade) };
        }
        self.visible.set(opening);
        self.fade_until.set(self.reveal.borrow().as_ref().filter(|_| !opening).map(|s| s.now + s.duration));
        self.root.SetIsVisible(true)
    }

    fn prepare_sweep(&self, k: f32) -> Result<SweepLayers> {
        let c = &self.gfx.compositor;
        let shape = self.target();
        let generation = self.gfx.generation();
        if let Some(saved) = self.sweep_layers.take().filter(|v| v.shape == shape && v.scale == k && v.generation == generation) {
            return Ok(saved);
        }
        let r = shape.rect;
        let pad = (44. * k).ceil();
        let bounds = rect(r.x - pad, r.y - pad, r.w + 2. * pad, r.h + 2. * pad);
        let size = Vector2 { X: bounds.w, Y: bounds.h };
        let pos = Vector3 { X: bounds.x, Y: bounds.y, Z: 0. };
        let depth = r.h * 0.42;
        // Clear the shadow as well before handing back to the live panel.
        let travel = r.h + depth + pad;
        let up = self.from_bottom.get();
        // Mirror the moving masks and the displacement, never the page.
        let direction = if up { -1. } else { 1. };
        let origin = if up { r.h } else { -depth };
        let gradient_axis = |brush: &CompositionLinearGradientBrush, length: f32| -> Result<()> {
            brush.SetStartPoint(Vector2 { X: 0., Y: if up { length } else { 0. } })?;
            brush.SetEndPoint(Vector2 { X: 0., Y: if up { 0. } else { length } })
        };
        let front = |offset: f32| -> Result<ExpressionAnimation> {
            let e = self.expr(h!("g.phase * travel + base"))?;
            e.SetScalarParameter(h!("travel"), direction * travel)?;
            e.SetScalarParameter(h!("base"), offset + origin)?;
            Ok(e)
        };
        let mask = |brush: CompositionBrush, origin: f32, clear: bool| -> Result<CompositionMaskBrush> {
            let gradient = c.CreateLinearGradientBrush()?;
            gradient.SetMappingMode(CompositionMappingMode::Absolute)?;
            gradient_axis(&gradient, depth)?;
            for (at, alpha) in if clear { [(0.12, 1.), (0.25, 0.90), (0.35, 0.45), (0.46, 0.04), (0.55, 0.)] } else { [(0.60, 1.), (0.70, 0.88), (0.81, 0.50), (0.92, 0.1), (1., 0.)] } {
                gradient.ColorStops()?.Append(&c.CreateColorGradientStopWithOffsetAndColor(at, ui_color(Color::WHITE.alpha(alpha)))?)?;
            }
            gradient.StartAnimation(h!("Offset.Y"), &front(origin)?)?;
            let m = c.CreateMaskBrush()?;
            m.SetSource(&brush)?;
            m.SetMask(&gradient)?;
            Ok(m)
        };

        // A host backdrop needs to remain in the window. Only sample the
        // foreground through the visual surface, never the desktop.
        let layers = c.CreateContainerVisual()?;
        if self.live.get() {
            let live = c.CreateSpriteVisual()?;
            live.SetSize(Vector2 { X: r.w, Y: r.h })?;
            live.SetOffset(Vector3 { X: r.x, Y: r.y, Z: 0. })?;
            live.SetBrush(&mask(self.backdrop.Brush()?, 0., false)?)?;
            let geo = c.CreateRoundedRectangleGeometry()?;
            let radius = shape.radius;
            geo.SetSize(live.Size()?)?;
            geo.SetCornerRadius(Vector2 { X: radius, Y: radius })?;
            live.SetClip(&c.CreateGeometricClipWithGeometry(&geo)?)?;
            layers.Children()?.InsertAtTop(&live)?;
        }
        let image = c.CreateVisualSurface()?;
        image.SetSourceOffset(Vector2 { X: pos.X, Y: pos.Y })?;
        image.SetSourceSize(size)?;
        let pane = c.CreateSpriteVisual()?;
        pane.SetSize(size)?;
        pane.SetOffset(pos)?;
        let sharp = c.CreateSurfaceBrushWithSurface(&image)?;
        pane.SetBrush(&mask(sharp.cast()?, pad, true)?)?;
        layers.Children()?.InsertAtTop(&pane)?;

        // Short overlapping strips approximate the cubic blur ramp. Sample
        // the same stationary page in each, shifting only the lifted edge.
        let band = c.CreateContainerVisual()?;
        band.SetOffset(Vector3 { X: r.x, Y: 0., Z: 0. })?;
        band.StartAnimation(h!("Offset.Y"), &front(r.y)?)?;
        let clip = c.CreateContainerVisual()?;
        clip.SetClip(&self.content.Parent()?.Clip()?)?;
        clip.Children()?.InsertAtTop(&band)?;
        layers.Children()?.InsertAtTop(&clip)?;
        for (start, peak, end) in [(0.08, 0.32, 0.55), (0.32, 0.55, 0.80), (0.55, 0.80, 1.)] {
            let sample = c.CreateSurfaceBrushWithSurface(&image)?;
            sample.SetStretch(CompositionStretch::None)?;
            sample.SetHorizontalAlignmentRatio(0.)?;
            sample.SetVerticalAlignmentRatio(0.)?;
            sample.SetOffset(Vector2 { X: -pad, Y: 0. })?;
            let offset =
                self.expr(h!("base - travel * g.phase - height * 0.38 * (0.35 * ((g.phase * span - lag) * cosine * 5.1 / (5.1 - (g.phase * span - lag) * sine) - (g.phase * span - lag)) + rim)"))?;
            offset.SetScalarParameter(h!("span"), travel / r.h)?;
            offset.SetScalarParameter(h!("lag"), 0.42 * (1. - peak))?;
            let angle = 1.15_f32 * peak;
            offset.SetScalarParameter(h!("sine"), angle.sin())?;
            offset.SetScalarParameter(h!("cosine"), angle.cos())?;
            offset.SetScalarParameter(h!("rim"), 0.008 * (peak * std::f32::consts::PI).sin())?;
            let y = depth * if up { 1. - end } else { start };
            offset.SetScalarParameter(h!("height"), direction * r.h)?;
            offset.SetScalarParameter(h!("base"), -origin - y - pad)?;
            offset.SetScalarParameter(h!("travel"), direction * travel)?;
            sample.StartAnimation(h!("Offset.Y"), &offset)?;
            let sigma = 72. * k * peak * peak * peak;
            let src = CompositionEffectSourceParameter::Create(h!("page"))?;
            let blur = c.CreateEffectFactory(&Effect::blur(src.cast()?, sigma))?.CreateBrush()?;
            blur.SetSourceParameter(h!("page"), &sample)?;
            let gradient = c.CreateLinearGradientBrush()?;
            gradient_axis(&gradient, 1.)?;
            for (at, alpha) in [(0., 0.), ((peak - start) / (end - start), if end == 1. { 0.55 } else { 1. }), (1., 0.)] {
                gradient.ColorStops()?.Append(&c.CreateColorGradientStopWithOffsetAndColor(at, ui_color(Color::WHITE.alpha(alpha)))?)?;
            }
            let m = c.CreateMaskBrush()?;
            m.SetSource(&blur)?;
            m.SetMask(&gradient)?;
            let strip = c.CreateSpriteVisual()?;
            strip.SetSize(Vector2 { X: r.w, Y: depth * (end - start) })?;
            strip.SetOffset(Vector3 { X: 0., Y: y, Z: 0. })?;
            strip.SetBrush(&m)?;
            band.Children()?.InsertAtTop(&strip)?;
        }
        let sheen = c.CreateLinearGradientBrush()?;
        gradient_axis(&sheen, 1.)?;
        for (at, col) in [
            (0., Color::WHITE.alpha(0.)),
            (0.23, Color::WHITE.alpha(0.)),
            (0.50, Color::WHITE.alpha(0.10)),
            (0.68, Color::WHITE.alpha(0.)),
            (0.78, Color::BLACK.alpha(0.09)),
            (1., Color::BLACK.alpha(0.)),
        ] {
            sheen.ColorStops()?.Append(&c.CreateColorGradientStopWithOffsetAndColor(at, ui_color(col))?)?;
        }
        let light = c.CreateSpriteVisual()?;
        light.SetSize(Vector2 { X: r.w, Y: depth })?;
        light.SetBrush(&sheen)?;
        band.Children()?.InsertAtTop(&light)?;

        Ok(SweepLayers { visual: layers, image, shape, scale: k, generation })
    }

    fn sweep(&self, from: f32, to: f32, now: Instant, duration: Duration, k: f32) -> Result<()> {
        let c = &self.gfx.compositor;
        if self.reveal.borrow().is_none() {
            self.props.InsertScalar(h!("phase"), from)?;
            let layers = self.prepare_sweep(k)?;
            self.root.SetScale(Vector3 { X: 1., Y: 1., Z: 1. })?;
            self.root.SetOpacity(1.)?;
            let visual = layers.visual.clone();
            layers.image.SetSourceVisual(&self.scene)?;
            self.reveal.replace(Some(Sweep { layers, from, to, now, duration }));
            self.root.Children()?.InsertAtTop(&visual)?;
            self.root.Children()?.Remove(&self.scene)?;
            if self.live.get() {
                self.backdrop.SetIsVisible(false)?;
            }
        }
        let a = c.CreateScalarKeyFrameAnimation()?;
        let linear = c.CreateLinearEasingFunction()?;
        for i in 0..=32 {
            let t = i as f32 / 32.;
            a.InsertKeyFrameWithEasingFunction(t, phase_at(from, to, t), &linear)?;
        }
        a.SetDuration(span(duration))?;
        self.props.StartAnimation(h!("phase"), &a)?;
        if let Some(s) = self.reveal.borrow_mut().as_mut() {
            // Compiling the first blur graph must not consume the animation.
            (s.from, s.to, s.now, s.duration) = (from, to, Instant::now(), duration);
        }
        Ok(())
    }

    fn finish_reveal(&self) -> Result<()> {
        if let Some(s) = self.reveal.take() {
            let children = self.root.Children()?;
            if self.scene.Parent().is_err() {
                children.InsertAtTop(&self.scene)?;
            }
            self.backdrop.SetIsVisible(true)?;
            if s.layers.visual.Parent().is_ok() {
                children.Remove(&s.layers.visual)?;
            }
            self.props.StopAnimation(h!("phase"))?;
            if s.layers.image.SetSourceVisual(None::<&Visual>).is_ok() {
                self.sweep_layers.replace(Some(s.layers));
            }
        }
        Ok(())
    }
    /// Appear in place. On its way out it turns around where it is.
    pub fn fade_in(&self, time: Duration) -> Result<()> {
        let from = (!self.leaving()).then_some(0.0);
        self.visible.set(true);
        self.fade_until.set(None);
        self.root.SetIsVisible(true)?;
        fade(&self.root, from, 1.0, time, Duration::ZERO)
    }
    pub fn fade_out(&self, time: Duration) -> Result<()> {
        self.visible.set(false);
        self.fade_until.set(Some(Instant::now() + time));
        fade(&self.root, None, 0.0, time, Duration::ZERO)
    }
    /// On its way out, but still to be seen.
    pub fn leaving(&self) -> bool {
        self.fade_until.get().is_some()
    }
    /// Finish a `pop_out`. Returns when to call again.
    pub fn tick(&self, now: Instant) -> Result<Option<Instant>> {
        let reveal = self.reveal.borrow().as_ref().map(|s| s.now + s.duration);
        if reveal.is_some_and(|until| now >= until) {
            self.finish_reveal()?;
        }
        match self.fade_until.get() {
            Some(t) if now >= t => self.hide().map(|_| None),
            other => Ok(other.into_iter().chain(reveal.filter(|until| *until > now)).min()),
        }
    }
}

/// Run one number on a spring in the compositor, starting from where it is and how fast it moves.
pub fn drive(c: &Compositor, props: &CompositionPropertySet, name: &HSTRING, a: &mut Animated, target: f32, spring: Option<Spring>, now: Instant) -> Result<()> {
    let from = a.value(now);
    let v = a.go(now, target, spring);
    match spring {
        Some(s) if !a.settled(now) => {
            let x = c.CreateSpringScalarAnimation()?;
            x.SetDampingRatio(s.zeta)?;
            x.SetPeriod(span(s.period()))?;
            x.SetInitialValue(&single(from)?)?;
            x.SetInitialVelocity(v)?;
            x.SetFinalValue(&single(target)?)?;
            props.StartAnimation(name, &x)
        }
        _ => {
            props.InsertScalar(name, target)?;
            put(props, name, target)
        }
    }
}

pub fn fade(v: &impl Interface, from: Option<f32>, to: f32, time: Duration, delay: Duration) -> Result<()> {
    fade_by(ease, v, from, to, time, delay)
}
/// Stays in sight for most of the time, for what should be seen leaving.
pub fn fade_late(v: &impl Interface, to: f32, time: Duration, delay: Duration) -> Result<()> {
    fade_by(|c| c.CreateCubicBezierEasingFunction(Vector2 { X: 0.4, Y: 0.0 }, Vector2 { X: 0.85, Y: 1.0 }), v, None, to, time, delay)
}
fn fade_by(ease: impl Fn(&Compositor) -> Result<CubicBezierEasingFunction>, v: &impl Interface, from: Option<f32>, to: f32, time: Duration, delay: Duration) -> Result<()> {
    let v: Visual = v.cast()?;
    if time.is_zero() {
        v.SetOpacity(to)?;
        return put(&v, h!("Opacity"), to);
    }
    let c = v.Compositor()?;
    let a = c.CreateScalarKeyFrameAnimation()?;
    if let Some(f) = from {
        a.InsertKeyFrame(0.0, f)?;
    }
    a.InsertKeyFrameWithEasingFunction(1.0, to, &ease(&c)?)?;
    a.SetDuration(span(time))?;
    if !delay.is_zero() {
        a.SetDelayTime(span(delay))?;
        a.SetDelayBehavior(AnimationDelayBehavior::SetInitialValueBeforeDelay)?;
    }
    v.StartAnimation(h!("Opacity"), &a)
}

/// Both sides of a visual's size, each animated on its own: other movements touch only one of them.
const SIDES: [&HSTRING; 2] = [h!("Scale.X"), h!("Scale.Y")];

pub fn zoom(v: &impl Interface, from: Option<f32>, to: f32, time: Duration) -> Result<()> {
    let v: Visual = v.cast()?;
    let c = v.Compositor()?;
    let a = c.CreateScalarKeyFrameAnimation()?;
    if let Some(f) = from {
        a.InsertKeyFrame(0.0, f)?;
    }
    a.InsertKeyFrameWithEasingFunction(1.0, to, &ease(&c)?)?;
    a.SetDuration(span(time.max(Duration::from_millis(1))))?;
    SIDES.iter().try_for_each(|n| v.StartAnimation(n, &a))
}

/// Set one number of something that may be moving, at once. An animation surely takes the place of
/// the one before. A value set after stopping that one can get lost, because the compositor skips
/// what it believes to be there already and does not know where the animation has got to.
pub fn put(o: &impl Interface, name: &HSTRING, v: f32) -> Result<()> {
    let o: CompositionObject = o.cast()?;
    let a = o.Compositor()?.CreateScalarKeyFrameAnimation()?;
    a.InsertKeyFrame(0.0, v)?;
    a.InsertKeyFrame(1.0, v)?;
    a.SetDuration(span(Duration::from_millis(1)))?;
    o.StartAnimation(name, &a)
}

/// Send one number of something to a value: on a spring that starts from where it is, as fast as it
/// moves, or from `from`; without a spring at once. It sets out `after` a while.
pub fn go(o: &impl Interface, name: &HSTRING, from: Option<f32>, to: f32, on: Option<Spring>, after: Duration) -> Result<()> {
    go_at(o, name, from, to, on, after, None)
}
/// The same with a speed of its own to set out with.
pub fn go_at(o: &impl Interface, name: &HSTRING, from: Option<f32>, to: f32, on: Option<Spring>, after: Duration, speed: Option<f32>) -> Result<()> {
    let o: CompositionObject = o.cast()?;
    let c = o.Compositor()?;
    // A spring without a way to go would not even start, and leave everything as it is.
    let Some(s) = on.filter(|_| from != Some(to)) else {
        return put(&o, name, to);
    };
    let a = c.CreateSpringScalarAnimation()?;
    a.SetDampingRatio(s.zeta)?;
    a.SetPeriod(span(s.period()))?;
    a.SetFinalValue(&single(to)?)?;
    if let Some(f) = from {
        a.SetInitialValue(&single(f)?)?;
    }
    if let Some(v) = speed {
        a.SetInitialVelocity(v)?;
    }
    if !after.is_zero() {
        a.SetDelayTime(span(after))?;
        a.SetDelayBehavior(AnimationDelayBehavior::SetInitialValueBeforeDelay)?;
    }
    o.StartAnimation(name, &a)
}
pub fn scale(v: &impl Interface, from: Option<f32>, to: f32, on: Option<Spring>, after: Duration) -> Result<()> {
    SIDES.iter().try_for_each(|n| go(v, n, from, to, on, after))
}

/// Quick start, long soft landing.
pub fn ease(c: &Compositor) -> Result<CubicBezierEasingFunction> {
    c.CreateCubicBezierEasingFunction(Vector2 { X: 0.16, Y: 1.0 }, Vector2 { X: 0.3, Y: 1.0 })
}

struct SweepLayers {
    visual: ContainerVisual,
    image: CompositionVisualSurface,
    shape: Shape,
    scale: f32,
    generation: u64,
}

struct Sweep {
    layers: SweepLayers,
    from: f32,
    to: f32,
    now: Instant,
    duration: Duration,
}

impl Sweep {
    fn phase(&self, now: Instant) -> f32 {
        phase_at(self.from, self.to, (now.saturating_duration_since(self.now).as_secs_f32() / self.duration.as_secs_f32()).min(1.))
    }
}

// Normalized critical damping, identical to the interactive preview.
fn phase_at(from: f32, to: f32, t: f32) -> f32 {
    let f = |x: f32| 1. - (1. + x) * (-x).exp();
    from + (to - from) * (f(t * 6.5) / f(6.5))
}

#[test]
fn sweep_lands_and_reverses_without_jumping() {
    for (from, to) in [(0., 1.), (1., 0.), (0.42, 1.), (0.85, 0.)] {
        let mut previous = from;
        for i in 0..=100 {
            let phase = phase_at(from, to, i as f32 / 100.);
            assert!((phase - previous) * (to - from) >= 0.);
            assert_eq!(phase_at(phase, from, 0.), phase);
            previous = phase;
        }
        assert_eq!(previous, to);
    }
}

#[test]
fn live_panel_reopens_without_a_stale_hide_or_continuous_sampling() -> Result<()> {
    use windows::Win32::System::WinRT::*;
    let options = DispatcherQueueOptions { dwSize: size_of::<DispatcherQueueOptions>() as u32, threadType: DQTYPE_THREAD_CURRENT, apartmentType: DQTAT_COM_STA };
    let _queue = unsafe { CreateDispatcherQueueController(options)? };
    let gfx = Gfx::new()?;
    let glass = Glass::new(&gfx, (1920., 1080.))?;
    let palette = Palette::new(true, rgb(0x548eff), 0.75);
    glass.style(&GlassStyle::new(&gfx, Backdrop::Live, 1.25, (1.0, 1.0), (0.0, 1.0))?, &palette)?;
    assert_eq!(glass.lens.Children()?.Count()?, 0);
    let motion = smooth_motion::Motion::default();
    let time = motion.popover();
    glass.move_to(Shape { rect: rect(240., 80., 570., 840.), radius: 26. }, None)?;
    let origin = (525., 920.);
    glass.pop_in(origin, time)?;
    glass.pop_out(time)?;
    assert!(glass.leaving());
    glass.pop_in(origin, time)?;
    assert!(glass.tick(Instant::now() + Duration::from_secs(1))?.is_none());
    assert!(glass.visible() && glass.root.IsVisible()?);
    glass.pop_out(Duration::ZERO)?;
    assert!(!glass.root.IsVisible()?);
    let time = motion.reveal(true);
    for _ in 0..60 {
        glass.reveal(true, 1.25, time)?;
        assert!(glass.reveal.borrow().is_some());
        assert!(glass.scene.Parent().is_err() && !glass.backdrop.IsVisible()?);
        glass.reveal.borrow_mut().as_mut().unwrap().now -= time / 4;
        glass.reveal(false, 1.25, motion.reveal(false))?;
        assert!(glass.leaving() && glass.reveal.borrow().as_ref().unwrap().from > 0.4);
        glass.reveal(true, 1.25, time)?;
        let later = Instant::now() + Duration::from_secs(1);
        assert!(glass.tick(later)?.is_none());
        assert!(glass.reveal.borrow().is_none() && glass.scene.Parent().is_ok() && glass.backdrop.IsVisible()?);
        assert!(glass.visible() && glass.root.IsVisible()?);
        let image = glass.sweep_layers.borrow().as_ref().unwrap().image.clone();
        assert!(image.SourceVisual().is_err());
        glass.reveal(false, 1.25, motion.reveal(false))?;
        assert_eq!(glass.reveal.borrow().as_ref().unwrap().layers.image, image);
        glass.tick(later)?;
        assert!(!glass.root.IsVisible()?);
        assert_eq!(glass.root.Children()?.Count()?, 1);
        assert!(image.SourceVisual().is_err());
    }
    glass.reveal(true, 1.25, Duration::ZERO)?;
    assert!(glass.reveal.borrow().is_none());
    assert!(glass.visible() && !glass.leaving());
    // Local border bounds must never become the wallpaper's sampling bounds.
    glass.resize_overlay(2560., 1440.)?;
    let wallpaper = gfx.compositor.CreateColorBrush()?.cast()?;
    glass.style(&GlassStyle::new(&gfx, Backdrop::Wallpaper(wallpaper), 1.25, (1.0, 1.0), (0.0, 1.0))?, &palette)?;
    assert_eq!(glass.backdrop.Size()?, Vector2 { X: 2560., Y: 1440. });
    glass.reveal(true, 1.25, time)?;
    assert!(glass.reveal.borrow().is_some() && glass.backdrop.IsVisible()?);
    glass.move_to(Shape { rect: rect(310., 80., 590., 810.), radius: 26. }, None)?;
    assert!(glass.reveal.borrow().is_none() && glass.scene.Parent().is_ok());
    glass.style(&GlassStyle::new(&gfx, Backdrop::Solid, 1.25, (1.0, 1.0), (0.0, 1.0))?, &palette)?;
    glass.reveal(true, 1.25, time)?;
    assert!(glass.reveal.borrow().is_none());
    assert!(!glass.glint.IsVisible()?);
    Ok(())
}
