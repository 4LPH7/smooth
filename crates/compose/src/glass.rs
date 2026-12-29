//! A piece of glass: backdrop, tint, rim, shadow and content that all follow one shape.
//!
//! The shape is five numbers in one property set. Springs run on those numbers inside the
//! compositor, and everything else is an expression of them, so no part can lag behind another.
use crate::effect::{prop_names, Effect};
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

        Ok(GlassStyle { backdrop, scale, grain, _grain_layer: grain_layer, shadow, shadow_reach: reach, shadow_drop: (way.0 * drop, way.1 * drop) })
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

/// Build an animatable `GaussianBlur` brush sampling in-window content behind a visual.
/// Returns `(brush, supports_animatable_blur)`.
pub fn make_backdrop_blur(c: &Compositor, sigma: f32) -> Result<(CompositionEffectBrush, bool)> {
    let src = CompositionEffectSourceParameter::Create(h!("below"))?;
    let fx = Effect::blur_named("Blur", src.cast::<IGraphicsEffectSource>()?, sigma);
    let props = prop_names(&["Blur.BlurAmount"]);
    let (brush, anim) = match c.CreateEffectFactoryWithProperties(&fx, &props).and_then(|f| f.CreateBrush()) {
        Ok(b) => (b, true),
        Err(_) => {
            let src2 = CompositionEffectSourceParameter::Create(h!("below"))?;
            let fx2 = Effect::blur(src2.cast::<IGraphicsEffectSource>()?, sigma);
            (c.CreateEffectFactory(&fx2)?.CreateBrush()?, false)
        }
    };
    brush.SetSourceParameter(h!("below"), &c.CreateBackdropBrush()?)?;
    Ok((brush, anim))
}

/// HostBackdrop already supplies live blur. Keep the additional focus blur
/// limited to the moving part of the panel during a transition.
fn make_live_backdrop(c: &Compositor, p: &Palette) -> Result<CompositionBrush> {
    let behind = c.CreateHostBackdropBrush()?;
    let sat = if p.dark { 1.72 } else { 1.48 };
    let contrast = if p.dark { 0.09 } else { 0.06 };
    let exposure = if p.dark { 0.04 } else { 0.05 };
    let chained = (|| -> Result<CompositionEffectBrush> {
        let src = CompositionEffectSourceParameter::Create(h!("behind"))?;
        let s = Effect::saturation(src.cast::<IGraphicsEffectSource>()?, sat);
        let k = Effect::contrast(s.cast()?, contrast, false);
        let e = Effect::exposure(k.cast()?, exposure);
        c.CreateEffectFactory(&e)?.CreateBrush()
    })();
    let brush = match chained {
        Ok(b) => b,
        Err(_) => {
            let src = CompositionEffectSourceParameter::Create(h!("behind"))?;
            let fx = Effect::saturation(src.cast::<IGraphicsEffectSource>()?, if p.dark { 1.55 } else { 1.35 });
            c.CreateEffectFactory(&fx)?.CreateBrush()?
        }
    };
    brush.SetSourceParameter(h!("behind"), &behind)?;
    brush.cast()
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
        (top.alpha(top.a + 0.40 * (1.0 - top.a)), base.alpha(base.a + 0.35 * (1.0 - base.a)))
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
    /// Dynamic cursor-reactive radial optical glint tracking the hovered pointer.
    glint: SpriteVisual,
    glint_brush: CompositionRadialGradientBrush,
    glint_on: Cell<bool>,
    /// Continuity angled specular light sweep triggered when Pill morphs to/from Home.
    sheen: SpriteVisual,
    sheen_brush: CompositionLinearGradientBrush,
    shadow: SpriteVisual,
    /// Inner 1px inset chromatic dispersion bevel ring.
    bevel: ShapeVisual,
    /// Outer 1px diagonal 4-stop specular catchlight rim.
    rim: ShapeVisual,
    /// Clipped to the shape; its origin is the overlay's origin.
    pub content: ContainerVisual,
    /// Parked progressive-blur dissolve veil above content; active only during transitions.
    veil: SpriteVisual,
    veil_host: ContainerVisual,
    sweep_until: Cell<Option<Instant>>,
    scale: Cell<f32>,
    /// Not clipped; its origin is the overlay's origin too.
    pub above: ContainerVisual,
    anchor: Cell<(f32, f32)>,
    values: RefCell<[Animated; 5]>,
    visible: Cell<bool>,
    pressed: Cell<bool>,
    bare: Cell<bool>,
    lifted: Cell<(f32, f32)>,
    fade_until: Cell<Option<Instant>>,
    solid_mode: Cell<bool>,
    /// Blurs what other glass of the same window shows underneath.
    frost: RefCell<Option<SpriteVisual>>,
}

const NAMES: [&HSTRING; 5] = [h!("px"), h!("py"), h!("w"), h!("h"), h!("r")];

impl Glass {
    pub fn new(gfx: &Rc<Gfx>, overlay: (f32, f32)) -> Result<Glass> {
        let c = &gfx.compositor;
        let props = c.CreatePropertySet()?;
        for n in NAMES.iter().chain(&[h!("ax"), h!("ay"), h!("focus")]) {
            props.InsertScalar(n, 0.0)?;
        }
        props.InsertVector2(h!("pointer"), Vector2::default())?;
        props.InsertVector2(h!("hostSize"), Vector2::default())?;
        props.InsertVector2(h!("hostOrigin"), Vector2::default())?;
        props.InsertScalar(h!("sample"), 0.0)?;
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

        let (backdrop, tint, dome, grain, glint, sheen) =
            (c.CreateSpriteVisual()?, c.CreateSpriteVisual()?, c.CreateSpriteVisual()?, c.CreateSpriteVisual()?, c.CreateSpriteVisual()?, c.CreateSpriteVisual()?);
        let veil = c.CreateSpriteVisual()?;
        veil.SetBrush(&c.CreateColorBrushWithColor(windows::UI::Color { A: 1, R: 255, G: 255, B: 255 })?)?;
        veil.SetOpacity(0.0)?;
        for v in [&backdrop, &tint, &veil, &dome, &grain, &glint, &sheen] {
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

        let sheen_brush = c.CreateLinearGradientBrush()?;
        sheen.SetBrush(&sheen_brush)?;
        sheen.SetOpacity(0.0)?;
        sheen.SetIsVisible(false)?;

        let content = c.CreateContainerVisual()?;
        body.Children()?.InsertAtTop(&content)?;

        let veil_host = c.CreateContainerVisual()?;
        veil_host.StartAnimation(h!("Offset"), &pos3)?;
        veil_host.StartAnimation(h!("Size"), &size)?;
        veil_host.SetIsVisible(false)?;
        body.Children()?.InsertAtTop(&veil_host)?;

        let above = c.CreateContainerVisual()?;

        // Inner curved bevel + whisper chromatic prism dispersion ring (1.0px inset kissing outer rim).
        let bevel = c.CreateShapeVisual()?;
        bevel.SetSize(Vector2 { X: overlay.0, Y: overlay.1 })?;
        let inner_line = c.CreateRoundedRectangleGeometry()?;
        inner_line.StartAnimation(h!("Offset"), &expr(h!("Vector2(g.px - g.w * g.ax + 1.0, g.py - g.h * g.ay + 1.0)"))?)?;
        inner_line.StartAnimation(h!("Size"), &expr(h!("Vector2(Max(g.w - 2, 0), Max(g.h - 2, 0))"))?)?;
        inner_line.StartAnimation(h!("CornerRadius"), &expr(h!("Vector2(Max(Min(g.r, Min(g.w, g.h) / 2) - 1.0, 0), Max(Min(g.r, Min(g.w, g.h) / 2) - 1.0, 0))"))?)?;
        let inner_shape = c.CreateSpriteShapeWithGeometry(&inner_line)?;
        inner_shape.SetStrokeThickness(0.9)?;
        bevel.Shapes()?.Append(&inner_shape)?;

        // Outer crisp diagonal specular catchlight rim (0.5px inset).
        let rim = c.CreateShapeVisual()?;
        rim.SetSize(Vector2 { X: overlay.0, Y: overlay.1 })?;
        let line = c.CreateRoundedRectangleGeometry()?;
        line.StartAnimation(h!("Offset"), &expr(h!("Vector2(g.px - g.w * g.ax + 0.5, g.py - g.h * g.ay + 0.5)"))?)?;
        line.StartAnimation(h!("Size"), &expr(h!("Vector2(Max(g.w - 1, 0), Max(g.h - 1, 0))"))?)?;
        line.StartAnimation(h!("CornerRadius"), &expr(h!("Vector2(Max(Min(g.r, Min(g.w, g.h) / 2) - 0.5, 0), Max(Min(g.r, Min(g.w, g.h) / 2) - 0.5, 0))"))?)?;
        let shape = c.CreateSpriteShapeWithGeometry(&line)?;
        shape.SetStrokeThickness(1.0)?;
        rim.Shapes()?.Append(&shape)?;

        let kids = root.Children()?;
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
            glint,
            glint_brush,
            glint_on: Cell::new(false),
            sheen,
            sheen_brush,
            shadow,
            bevel,
            rim,
            content,
            veil,
            veil_host,
            sweep_until: Cell::new(None),
            scale: Cell::new(1.0),
            above,
            anchor: Cell::new((0.0, 0.0)),
            values: RefCell::new([Animated::new(0.0); 5]),
            visible: Cell::new(false),
            pressed: Cell::new(false),
            bare: Cell::new(false),
            lifted: Cell::new((0.0, 0.0)),
            fade_until: Cell::new(None),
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

    /// Windows rejects transforms on backdrop brushes. Sample four narrow GPU
    /// surfaces before drawing tint or content, then refract only the perimeter.
    fn refract(&self, style: &GlassStyle) -> Result<()> {
        let c = &self.gfx.compositor;
        let children = self.lens.Children()?;
        let depth = (20.0 * style.scale).round();
        let live = matches!(style.backdrop, Backdrop::Live);
        if live {
            // DWM caches a surface when only the window behind it changes. A
            // subpixel change refreshes just the edge strips without CPU polling.
            let a = c.CreateScalarKeyFrameAnimation()?;
            a.InsertKeyFrame(0.0, 0.0)?;
            a.InsertKeyFrameWithEasingFunction(1.0, 0.005, &c.CreateStepEasingFunctionWithStepCount(2)?)?;
            a.SetDuration(span(Duration::from_millis(67)))?;
            a.SetIterationBehavior(AnimationIterationBehavior::Forever)?;
            self.props.StartAnimation(h!("sample"), &a)?;
        }
        for (vertical, far) in [(false, false), (false, true), (true, false), (true, true)] {
            let axis = |along, across| if vertical { Vector2 { X: across, Y: along } } else { Vector2 { X: along, Y: across } };
            let sample = c.CreateVisualSurface()?;
            sample.SetSourceVisual(&self.backdrop)?;
            let size = if vertical { format!("Vector2({depth}, g.h)") } else { format!("Vector2(g.w, {depth})") };
            sample.StartAnimation(h!("SourceSize"), &self.expr(&HSTRING::from(size))?)?;
            let origin =
                if live { "Vector2(g.px - g.w * g.ax + g.sample, g.py - g.h * g.ay + g.sample) - Vector2(host.Offset.X, host.Offset.Y)" } else { "Vector2(g.px - g.w * g.ax, g.py - g.h * g.ay)" };
            let offset = match (vertical, far) {
                (true, true) => format!("{origin} + Vector2(g.w - {depth}, 0)"),
                (false, true) => format!("{origin} + Vector2(0, g.h - {depth})"),
                _ => origin.to_owned(),
            };
            let source = self.expr(&HSTRING::from(offset))?;
            source.SetReferenceParameter(h!("host"), &self.backdrop)?;
            sample.StartAnimation(h!("SourceOffset"), &source)?;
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
        self.solid_mode.set(is_solid);
        match &s.backdrop {
            Backdrop::Live => match make_live_backdrop(c, p) {
                Ok(b) => self.backdrop.SetBrush(&b)?,
                Err(_) => self.backdrop.SetBrush(&c.CreateColorBrushWithColor(ui_color(p.solid))?)?,
            },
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
            self.backdrop.SetSize(self.rim.Size()?)?;
        } else {
            self.backdrop.StartAnimation(h!("Offset"), &expr(h!("g.hostSize.X > 0 ? Vector3(g.hostOrigin.X, g.hostOrigin.Y, 0) : Vector3(g.px - g.w * g.ax, g.py - g.h * g.ay, 0)"))?)?;
            self.backdrop.StartAnimation(h!("Size"), &expr(h!("g.hostSize.X > 0 ? g.hostSize : Vector2(g.w, g.h)"))?)?;
        }

        self.lens.Children()?.RemoveAll()?;
        self.props.StopAnimation(h!("sample"))?;
        if !is_solid && self.frost.borrow().is_none() && self.refract(s).is_err() {
            self.lens.Children()?.RemoveAll()?;
            self.props.StopAnimation(h!("sample"))?;
        }
        // Refined dual-stop Liquid Glass body tint preserving strong contrast while breathing hue.
        let tint = c.CreateLinearGradientBrush()?;
        tint.SetStartPoint(Vector2 { X: 0.0, Y: 0.0 })?;
        tint.SetEndPoint(Vector2 { X: 0.0, Y: 1.0 })?;
        let (t0, t1) = if is_solid { (p.solid, p.solid) } else { body_tint(p) };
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
        self.dome.SetIsVisible(!is_solid)?;

        // Fine micro-frost grain kills 8-bit wallpaper gradient banding.
        self.grain.SetBrush(&s.grain)?;
        self.grain.SetOpacity(if is_solid {
            0.0
        } else if p.dark {
            0.54
        } else {
            0.40
        })?;
        self.grain.SetIsVisible(!is_solid)?;

        // Dynamic cursor-reactive specular sheen stops.
        let gstops = self.glint_brush.ColorStops()?;
        gstops.Clear()?;
        self.scale.set(s.scale);
        self.glint_brush.SetEllipseRadius(Vector2 { X: 112.0 * s.scale, Y: 76.0 * s.scale })?;
        self.glint_off(Duration::ZERO)?;
        self.glint.SetIsVisible(!is_solid)?;
        let peak = if p.dark { 0.25 } else { 0.48 };
        for (at, k) in [(0.0, 1.0), (0.35, 0.52), (0.72, 0.14), (1.0, 0.0)] {
            gstops.Append(&c.CreateColorGradientStopWithOffsetAndColor(at, ui_color(Color::WHITE.alpha(peak * k)))?)?;
        }

        // Continuity angled specular sheen sweep stops.
        let sstops = self.sheen_brush.ColorStops()?;
        sstops.Clear()?;
        let sheen_a = if p.dark { 0.105 } else { 0.24 };
        for (at, a) in [(0.0, 0.0), (0.30, sheen_a * 0.32), (0.5, sheen_a), (0.70, sheen_a * 0.32), (1.0, 0.0)] {
            sstops.Append(&c.CreateColorGradientStopWithOffsetAndColor(at, ui_color(Color::WHITE.alpha(a)))?)?;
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

        self.park_sweep()?;
        self.veil_host.Children()?.RemoveAll()?;

        let Some(shadow) = &s.shadow else { return self.shadow.SetBrush(None::<&CompositionBrush>) };
        self.shadow.SetBrush(shadow)?;
        let (r, (dx, dy)) = (s.shadow_reach, s.shadow_drop);
        self.shadow.StartAnimation(h!("Offset"), &expr(&HSTRING::from(format!("Vector3(g.px - g.w * g.ax - {}, g.py - g.h * g.ay - {}, 0)", r - dx, r - dy)))?)?;
        self.shadow.StartAnimation(h!("Size"), &expr(&HSTRING::from(format!("Vector2(g.w + {}, g.h + {})", r * 2.0, r * 2.0)))?)
    }

    pub fn resize_overlay(&self, w: f32, h: f32) -> Result<()> {
        let s = Vector2 { X: w, Y: h };
        self.rim.SetSize(s)?;
        self.bevel.SetSize(s)?;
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

    fn park_sweep(&self) -> Result<()> {
        self.sweep_until.set(None);
        self.sheen.SetIsVisible(false)?;
        self.veil_host.SetIsVisible(false)
    }

    /// The two focus masks and the reflection share one moving front. Coordinates are
    /// relative to the *current* glass height, measured from the taskbar edge (g.ay).
    fn ensure_veil(&self) -> Result<()> {
        let kids = self.veil_host.Children()?;
        if kids.Count()? != 0 {
            return Ok(());
        }
        let c = &self.gfx.compositor;
        let track = |brush: &CompositionLinearGradientBrush, x: f32, near: f32, far: f32| -> Result<()> {
            let point = |x: f32, offset: f32| self.expr(&HSTRING::from(format!("Vector2({x}, g.ay + (1 - 2 * g.ay) * (g.focus + ({offset})))")));
            brush.StartAnimation(h!("StartPoint"), &point(0.5 - x, near)?)?;
            brush.StartAnimation(h!("EndPoint"), &point(0.5 + x, far)?)
        };
        track(&self.sheen_brush, 0.035, -0.26, 0.26)?;
        let band = |sigma: f32, near: f32, far: f32| -> Result<SpriteVisual> {
            let src = CompositionEffectSourceParameter::Create(h!("below"))?;
            let fx = Effect::blur(src.cast()?, sigma * self.scale.get());
            let blur = c.CreateEffectFactory(&fx)?.CreateBrush()?;
            blur.SetSourceParameter(h!("below"), &c.CreateBackdropBrush()?)?;
            let mask = c.CreateLinearGradientBrush()?;
            // Size the backdrop itself to the moving band. Leave three sigma
            // of source pixels beyond the transparent stop for Gaussian taps.
            let guard = (3.0 * sigma * self.scale.get()).ceil() + 1.0;
            let clear = format!("Max(0, Min(g.h - 1, Floor((g.focus + ({near})) * g.h - {guard})))");
            let offset = format!("((1 - g.ay) * {clear})");
            mask.SetMappingMode(CompositionMappingMode::Absolute)?;
            let point = |t: f32| self.expr(&HSTRING::from(format!("Vector2(0, (g.ay + (1 - 2 * g.ay) * (g.focus + ({t}))) * g.h - {offset})")));
            mask.StartAnimation(h!("StartPoint"), &point(near)?)?;
            mask.StartAnimation(h!("EndPoint"), &point(far)?)?;
            for (at, alpha) in [(0.0, 0.0), (0.25, 0.12), (0.75, 0.88), (1.0, 1.0)] {
                mask.ColorStops()?.Append(&c.CreateColorGradientStopWithOffsetAndColor(at, ui_color(Color::WHITE.alpha(alpha)))?)?;
            }
            let mb = c.CreateMaskBrush()?;
            mb.SetSource(&blur)?;
            mb.SetMask(&mask)?;
            let sp = c.CreateSpriteVisual()?;
            sp.StartAnimation(h!("Size"), &self.expr(&HSTRING::from(format!("Vector2(g.w, g.h - {clear})")))?)?;
            sp.StartAnimation(h!("Offset"), &self.expr(&HSTRING::from(format!("Vector3(0, {offset}, 0)")))?)?;
            sp.SetBrush(&mb)?;
            Ok(sp)
        };
        // The deeper blur recedes first, leaving a soft shoulder before text resolves.
        let soft = band(3.5, -0.28, 0.14)?;
        let deep = band(9.0, -0.04, 0.40)?;
        kids.InsertAtTop(&soft)?;
        kids.InsertAtTop(&deep)
    }

    pub fn sweep(&self, open: bool, time: Duration) -> Result<()> {
        if self.solid_mode.get() || time.is_zero() {
            return self.park_sweep();
        }
        self.ensure_veil()?;
        let c = &self.gfx.compositor;
        let curve = c.CreateCubicBezierEasingFunction(Vector2 { X: 0.26, Y: 0.10 }, Vector2 { X: 0.47, Y: 0.90 })?;
        let focus = c.CreateScalarKeyFrameAnimation()?;
        let (start, end) = if open { (-0.06, 1.30) } else { (1.30, -0.06) };
        // When the user reverses direction, let Composition start from its current value.
        let reversing = self.sweep_until.get().is_some_and(|t| Instant::now() < t);
        if !reversing {
            focus.InsertKeyFrame(0.0, start)?;
        }
        focus.InsertKeyFrameWithEasingFunction(1.0, end, &curve)?;
        focus.SetDuration(span(time))?;
        self.props.StartAnimation(h!("focus"), &focus)?;

        // Clear both layers before parking them, even if the UI thread is busy.
        let opacity = |visual: &Visual, peak: f32, at: f32| -> Result<()> {
            let a = c.CreateScalarKeyFrameAnimation()?;
            if !reversing {
                a.InsertKeyFrame(0.0, 0.0)?;
            }
            a.InsertKeyFrame(at, peak)?;
            a.InsertKeyFrameWithEasingFunction(1.0, 0.0, &curve)?;
            a.SetDuration(span(time))?;
            visual.StartAnimation(h!("Opacity"), &a)?;
            visual.SetIsVisible(true)
        };
        opacity(&self.sheen.cast()?, if open { 1.0 } else { 0.65 }, 0.35)?;
        opacity(&self.veil_host.cast()?, if open { 0.98 } else { 0.82 }, if open { 0.40 } else { 0.48 })?;
        self.sweep_until.set(Some(Instant::now() + time + Duration::from_millis(24)));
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

    /// Let the rounded clip reveal full-resolution text. Tying opacity to the
    /// aperture also keeps a reversal in sync without rescaling a whole page.
    pub fn reveal_content(&self, v: &ContainerVisual) -> Result<()> {
        v.StartAnimation(h!("Opacity"), &self.expr(h!("Clamp((g.w / this.Target.Size.X - 0.28) * 1.85, 0, 1)"))?)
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

    /// Request the live desktop once at the complete reveal bounds. Only the
    /// rounded clip and the refracting edge samples need to follow the spring.
    pub fn hold_backdrop(&self, seed: Rect) -> Result<()> {
        let r = self.target().rect;
        let x = r.x.min(seed.x).floor() - 1.0;
        let y = r.y.min(seed.y).floor() - 1.0;
        self.props.InsertVector2(h!("hostOrigin"), Vector2 { X: x, Y: y })?;
        self.props.InsertVector2(h!("hostSize"), Vector2 { X: r.right().max(seed.right()).ceil() - x + 1.0, Y: r.bottom().max(seed.bottom()).ceil() - y + 1.0 })
    }

    /// Head for a shape. `None` jumps there.
    pub fn move_to(&self, s: Shape, spring: Option<Spring>) -> Result<()> {
        let now = Instant::now();
        let target = self.numbers(s);
        let mut vals = self.values.borrow_mut();
        if vals.iter().zip(target).any(|(a, t)| a.target() != t) {
            self.props.InsertVector2(h!("hostSize"), Vector2::default())?;
        }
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
        self.show_over(Duration::ZERO)
    }
    pub fn show_over(&self, time: Duration) -> Result<()> {
        self.visible.set(true);
        self.fade_until.set(None);
        self.root.SetIsVisible(true)?;
        fade(&self.root, None, 1.0, time, Duration::ZERO)?;
        scale(&self.root, None, 1.0, None, Duration::ZERO)
    }
    pub fn hide(&self) -> Result<()> {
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
        let parts: [Visual; 7] = [self.lens.cast()?, self.dome.cast()?, self.grain.cast()?, self.shadow.cast()?, self.backdrop.cast()?, self.tint.cast()?, self.rim.cast()?];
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
        self.show()?;
        if time.is_zero() {
            return Ok(());
        }
        self.root.SetCenterPoint(Vector3 { X: from.0, Y: from.1, Z: 0.0 })?;
        fade(&self.root, Some(0.0), 1.0, time, Duration::ZERO)?;
        zoom(&self.root, Some(0.965), 1.0, time)
    }
    /// Keep the lens visible until it has folded back into its source.
    pub fn collapse(&self, time: Duration) -> Result<()> {
        self.fade_away(time, time / 2)
    }
    pub fn pop_out(&self, time: Duration) -> Result<()> {
        self.fade_away(time, Duration::ZERO)
    }
    fn fade_away(&self, time: Duration, delay: Duration) -> Result<()> {
        if time.is_zero() || !self.visible() {
            return self.hide();
        }
        if delay.is_zero() {
            zoom(&self.root, None, 0.98, time)?;
        }
        self.visible.set(false);
        self.fade_until.set(Some(Instant::now() + time));
        fade(&self.root, None, 0.0, time - delay, delay)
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
    /// Finish a `pop_out`, and park temporary sweep visuals once settled. Returns when to call again.
    pub fn tick(&self, now: Instant) -> Result<Option<Instant>> {
        if self.sweep_until.get().is_some_and(|t| now >= t) {
            self.park_sweep()?;
        }
        if self.fade_until.get().is_some_and(|t| now >= t) {
            self.hide()?;
        }
        Ok(self.fade_until.get().into_iter().chain(self.sweep_until.get()).min())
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
    tween_by(ease, &v, h!("Opacity"), from, to, time, delay)
}

pub fn tween(v: &Visual, property: &HSTRING, from: Option<f32>, to: f32, time: Duration, delay: Duration) -> Result<()> {
    tween_by(ease, v, property, from, to, time, delay)
}
fn tween_by(ease: impl Fn(&Compositor) -> Result<CubicBezierEasingFunction>, v: &Visual, property: &HSTRING, from: Option<f32>, to: f32, time: Duration, delay: Duration) -> Result<()> {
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
    v.StartAnimation(property, &a)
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

/// Crisp start, smooth settle without a sluggish tail.
pub fn ease(c: &Compositor) -> Result<CubicBezierEasingFunction> {
    c.CreateCubicBezierEasingFunction(Vector2 { X: 0.22, Y: 1.0 }, Vector2 { X: 0.36, Y: 1.0 })
}

#[test]
fn focus_can_reverse_and_park_on_the_windows_compositor() -> Result<()> {
    use windows::Win32::System::WinRT::*;
    let options = DispatcherQueueOptions { dwSize: size_of::<DispatcherQueueOptions>() as u32, threadType: DQTYPE_THREAD_CURRENT, apartmentType: DQTAT_COM_STA };
    let _queue = unsafe { CreateDispatcherQueueController(options)? };
    let gfx = Gfx::new()?;
    let glass = Glass::new(&gfx, (1920., 1080.))?;
    let palette = Palette::new(true, rgb(0x548eff), 0.75);
    glass.style(&GlassStyle::new(&gfx, Backdrop::Live, 1.25, (1.0, 1.0), (0.0, 1.0))?, &palette)?;
    assert_eq!(glass.lens.Children()?.Count()?, 8);
    let motion = smooth_motion::Motion::default();
    for edge in [1., 0.] {
        glass.set_anchor(0.5, edge)?;
        glass.move_to(Shape { rect: rect(240., 80., 570., 840.), radius: 26. }, None)?;
        glass.hold_backdrop(rect(480., 920., 32., 32.))?;
        glass.glint_at(480., 100., motion.content_in())?;
        for open in [true, false, true] {
            glass.sweep(open, motion.home(open))?;
            assert_eq!(glass.veil_host.Children()?.Count()?, 2);
            assert!(glass.veil_host.IsVisible()? && glass.sheen.IsVisible()?);
        }
        assert!(glass.tick(Instant::now() + Duration::from_secs(1))?.is_none());
        assert!(!glass.veil_host.IsVisible()? && !glass.sheen.IsVisible()?);
    }
    glass.sweep(false, motion.home(false))?;
    glass.style(&GlassStyle::new(&gfx, Backdrop::Solid, 1.25, (1.0, 1.0), (0.0, 1.0))?, &palette)?;
    assert_eq!(glass.lens.Children()?.Count()?, 0);
    glass.sweep(true, motion.home(true))?;
    assert!(!glass.glint.IsVisible()? && !glass.veil_host.IsVisible()? && !glass.sheen.IsVisible()?);
    assert!(glass.tick(Instant::now())?.is_none());
    Ok(())
}
