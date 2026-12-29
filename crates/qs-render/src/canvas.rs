//! Ergonomic Direct2D 1.3 vector, text, gradient, and bitmap drawing context (`DrawCtx`),
//! plus [`draw_chrome_frame`] implementing all theme container shapes and flared `Popout` bubbles.

use crate::fonts::{FontRegistry, FontWeight, TextAlign, TextMetrics, TextWrap};
use crate::{
    CornerShape, FrameChrome, Point, PopoutFlair, PopoutSide, Rect, Result, TrimStyle,
};
use qs_core::color::Rgba;
use std::mem::ManuallyDrop;
use windows::Win32::Graphics::Direct2D::Common::{
    D2D_RECT_F, D2D_SIZE_F, D2D1_BEZIER_SEGMENT, D2D1_COLOR_F, D2D1_FIGURE_BEGIN_FILLED,
    D2D1_FIGURE_BEGIN_HOLLOW, D2D1_FIGURE_END_CLOSED, D2D1_FIGURE_END_OPEN, D2D1_GRADIENT_STOP,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1_ANTIALIAS_MODE_PER_PRIMITIVE, D2D1_ARC_SEGMENT, D2D1_ARC_SIZE_LARGE, D2D1_ARC_SIZE_SMALL,
    D2D1_BRUSH_PROPERTIES, D2D1_CAP_STYLE_ROUND, D2D1_DASH_STYLE_SOLID,
    D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT, D2D1_ELLIPSE, D2D1_EXTEND_MODE_CLAMP,
    D2D1_GAMMA_2_2, D2D1_INTERPOLATION_MODE_LINEAR, D2D1_LAYER_OPTIONS1_NONE,
    D2D1_LAYER_PARAMETERS1, D2D1_LINE_JOIN_ROUND, D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES,
    D2D1_RADIAL_GRADIENT_BRUSH_PROPERTIES, D2D1_ROUNDED_RECT, D2D1_STROKE_STYLE_PROPERTIES,
    D2D1_SWEEP_DIRECTION_CLOCKWISE, D2D1_SWEEP_DIRECTION_COUNTER_CLOCKWISE, ID2D1Bitmap1,
    ID2D1Brush, ID2D1DeviceContext, ID2D1Factory, ID2D1Factory1, ID2D1Geometry,
    ID2D1PathGeometry, ID2D1RenderTarget, ID2D1SolidColorBrush, ID2D1StrokeStyle,
};

macro_rules! v2 {
    ($x:expr, $y:expr) => {{
        let mut pt = D2D1_ELLIPSE::default().point;
        pt.X = $x;
        pt.Y = $y;
        pt
    }};
}

macro_rules! mat3x2_id {
    () => {{
        let mut m = D2D1_BRUSH_PROPERTIES::default().transform;
        m.M11 = 1.0;
        m.M22 = 1.0;
        m
    }};
}

#[inline]
fn to_d2d_color(c: Rgba) -> D2D1_COLOR_F {
    D2D1_COLOR_F {
        r: c.r,
        g: c.g,
        b: c.b,
        a: c.a,
    }
}

#[inline]
fn to_d2d_rect(r: Rect) -> D2D_RECT_F {
    D2D_RECT_F {
        left: r.x,
        top: r.y,
        right: r.right(),
        bottom: r.bottom(),
    }
}

#[derive(Debug, Clone, Copy)]
enum ClipEntry {
    AxisAligned,
    Layer,
}

/// Immediate-mode ergonomic Direct2D drawing wrapper active between `begin_d2d` and `end_d2d`.
pub struct DrawCtx {
    ctx: ID2D1DeviceContext,
    factory: ID2D1Factory1,
    brush: ID2D1SolidColorBrush,
    round_stroke: ID2D1StrokeStyle,
    clip_stack: Vec<ClipEntry>,
    base_offset: std::cell::Cell<Point>,
}

impl DrawCtx {
    pub(crate) fn new(ctx: ID2D1DeviceContext, factory: ID2D1Factory1) -> Result<Self> {
        let initial = to_d2d_color(Rgba::WHITE);
        let brush = unsafe { ctx.CreateSolidColorBrush(&initial, None)? };
        let stroke_props = D2D1_STROKE_STYLE_PROPERTIES {
            startCap: D2D1_CAP_STYLE_ROUND,
            endCap: D2D1_CAP_STYLE_ROUND,
            dashCap: D2D1_CAP_STYLE_ROUND,
            lineJoin: D2D1_LINE_JOIN_ROUND,
            miterLimit: 4.0,
            dashStyle: D2D1_DASH_STYLE_SOLID,
            dashOffset: 0.0,
        };
        let round_stroke =
            unsafe { ID2D1Factory::CreateStrokeStyle(&factory, &stroke_props, None)? };
        Ok(Self {
            ctx,
            factory,
            brush,
            round_stroke,
            clip_stack: Vec::new(),
            base_offset: std::cell::Cell::new(Point::ZERO),
        })
    }

    pub fn raw(&self) -> &ID2D1DeviceContext {
        &self.ctx
    }

    pub fn factory(&self) -> &ID2D1Factory1 {
        &self.factory
    }

    /// Rotates subsequent drawing around `center` by `angle_deg` degrees clockwise,
    /// preserving any base translation set via `set_translation`.
    pub fn set_rotation(&self, center: Point, angle_deg: f32) {
        let rad = angle_deg.to_radians();
        let (s, c) = rad.sin_cos();
        let base = self.base_offset.get();
        let mut m = mat3x2_id!();
        m.M11 = c;
        m.M12 = s;
        m.M21 = -s;
        m.M22 = c;
        m.M31 = center.x - center.x * c + center.y * s + base.x;
        m.M32 = center.y - center.x * s - center.y * c + base.y;
        unsafe { self.ctx.SetTransform(&m) };
    }

    /// Translates subsequent drawing by `offset` pixels and sets it as the base transform.
    pub fn set_translation(&self, offset: Point) {
        self.base_offset.set(offset);
        let mut m = mat3x2_id!();
        m.M31 = offset.x;
        m.M32 = offset.y;
        unsafe { self.ctx.SetTransform(&m) };
    }

    /// Clears any base translation and resets the active Direct2D transform to identity.
    pub fn clear_translation(&self) {
        self.base_offset.set(Point::ZERO);
        let m = mat3x2_id!();
        unsafe { self.ctx.SetTransform(&m) };
    }

    /// Resets rotation/scale back to the base translation (`Point::ZERO` by default).
    pub fn reset_transform(&self) {
        let base = self.base_offset.get();
        let mut m = mat3x2_id!();
        m.M31 = base.x;
        m.M32 = base.y;
        unsafe { self.ctx.SetTransform(&m) };
    }

    fn set_brush(&self, color: Rgba) {
        let c = to_d2d_color(color);
        unsafe { self.brush.SetColor(&c) };
    }

    pub fn clear(&self, color: Rgba) {
        let c = to_d2d_color(color);
        unsafe { self.ctx.Clear(Some(&c)) };
    }

    pub fn fill_rect(&self, rect: Rect, color: Rgba) {
        if rect.w <= 0.0 || rect.h <= 0.0 || color.a <= 0.0 {
            return;
        }
        self.set_brush(color);
        let r = to_d2d_rect(rect);
        unsafe { self.ctx.FillRectangle(&r, &self.brush) };
    }

    pub fn stroke_rect(&self, rect: Rect, color: Rgba, stroke_width: f32) {
        if rect.w <= 0.0 || rect.h <= 0.0 || color.a <= 0.0 || stroke_width <= 0.0 {
            return;
        }
        self.set_brush(color);
        let r = to_d2d_rect(rect);
        unsafe {
            self.ctx
                .DrawRectangle(&r, &self.brush, stroke_width, None)
        };
    }

    pub fn fill_rounded_rect(&self, rect: Rect, rx: f32, ry: f32, color: Rgba) {
        if rect.w <= 0.0 || rect.h <= 0.0 || color.a <= 0.0 {
            return;
        }
        self.set_brush(color);
        let rr = D2D1_ROUNDED_RECT {
            rect: to_d2d_rect(rect),
            radiusX: rx.clamp(0.0, rect.w * 0.5),
            radiusY: ry.clamp(0.0, rect.h * 0.5),
        };
        unsafe { self.ctx.FillRoundedRectangle(&rr, &self.brush) };
    }

    pub fn stroke_rounded_rect(
        &self,
        rect: Rect,
        rx: f32,
        ry: f32,
        color: Rgba,
        stroke_width: f32,
    ) {
        if rect.w <= 0.0 || rect.h <= 0.0 || color.a <= 0.0 || stroke_width <= 0.0 {
            return;
        }
        self.set_brush(color);
        let rr = D2D1_ROUNDED_RECT {
            rect: to_d2d_rect(rect),
            radiusX: rx.clamp(0.0, rect.w * 0.5),
            radiusY: ry.clamp(0.0, rect.h * 0.5),
        };
        unsafe {
            self.ctx
                .DrawRoundedRectangle(&rr, &self.brush, stroke_width, None)
        };
    }

    pub fn fill_chamfered_rect(&self, rect: Rect, chamfer: f32, color: Rgba) {
        if color.a <= 0.0 {
            return;
        }
        let pts = chamfered_rect_points(rect, chamfer);
        self.fill_polygon(&pts, color);
    }

    pub fn stroke_chamfered_rect(
        &self,
        rect: Rect,
        chamfer: f32,
        color: Rgba,
        stroke_width: f32,
    ) {
        if color.a <= 0.0 || stroke_width <= 0.0 {
            return;
        }
        let pts = chamfered_rect_points(rect, chamfer);
        self.stroke_polygon(&pts, color, stroke_width, true);
    }

    pub fn fill_stepped_rect(&self, rect: Rect, step: f32, color: Rgba) {
        if color.a <= 0.0 {
            return;
        }
        let pts = stepped_rect_points(rect, step);
        self.fill_polygon(&pts, color);
    }

    pub fn stroke_stepped_rect(&self, rect: Rect, step: f32, color: Rgba, stroke_width: f32) {
        if color.a <= 0.0 || stroke_width <= 0.0 {
            return;
        }
        let pts = stepped_rect_points(rect, step);
        self.stroke_polygon(&pts, color, stroke_width, true);
    }

    pub fn fill_polygon(&self, points: &[Point], color: Rgba) {
        if points.len() < 3 || color.a <= 0.0 {
            return;
        }
        if let Ok(path) = self.build_polygon_geometry(points, true, true) {
            self.fill_geometry(&path, color);
        }
    }

    pub fn stroke_polygon(
        &self,
        points: &[Point],
        color: Rgba,
        stroke_width: f32,
        closed: bool,
    ) {
        if points.len() < 2 || color.a <= 0.0 || stroke_width <= 0.0 {
            return;
        }
        if let Ok(path) = self.build_polygon_geometry(points, false, closed) {
            self.stroke_geometry(&path, color, stroke_width, false);
        }
    }

    pub fn draw_line(&self, p0: Point, p1: Point, color: Rgba, stroke_width: f32) {
        if color.a <= 0.0 || stroke_width <= 0.0 {
            return;
        }
        self.set_brush(color);
        unsafe {
            self.ctx.DrawLine(
                v2!(p0.x, p0.y),
                v2!(p1.x, p1.y),
                &self.brush,
                stroke_width,
                Some(&self.round_stroke),
            );
        }
    }

    /// Draws a filled circle centered at `center`.
    pub fn draw_circle(&self, center: Point, radius: f32, color: Rgba) {
        if radius <= 0.0 || color.a <= 0.0 {
            return;
        }
        self.set_brush(color);
        let e = D2D1_ELLIPSE {
            point: v2!(center.x, center.y),
            radiusX: radius,
            radiusY: radius,
        };
        unsafe { self.ctx.FillEllipse(&e, &self.brush) };
    }

    pub fn stroke_circle(&self, center: Point, radius: f32, color: Rgba, stroke_width: f32) {
        if radius <= 0.0 || color.a <= 0.0 || stroke_width <= 0.0 {
            return;
        }
        self.set_brush(color);
        let e = D2D1_ELLIPSE {
            point: v2!(center.x, center.y),
            radiusX: radius,
            radiusY: radius,
        };
        unsafe {
            self.ctx
                .DrawEllipse(&e, &self.brush, stroke_width, None)
        };
    }

    /// Draws an elliptical arc starting at `start_deg` (0° = +X, clockwise in screen space)
    /// spanning `sweep_deg`.
    #[allow(clippy::too_many_arguments)]
    pub fn draw_arc(
        &self,
        center: Point,
        rx: f32,
        ry: f32,
        start_deg: f32,
        sweep_deg: f32,
        color: Rgba,
        stroke_width: f32,
    ) {
        if rx <= 0.0 || ry <= 0.0 || color.a <= 0.0 || stroke_width <= 0.0 || sweep_deg.abs() < 0.01 {
            return;
        }
        if sweep_deg.abs() >= 359.9 {
            self.set_brush(color);
            let e = D2D1_ELLIPSE {
                point: v2!(center.x, center.y),
                radiusX: rx,
                radiusY: ry,
            };
            unsafe {
                self.ctx
                    .DrawEllipse(&e, &self.brush, stroke_width, Some(&self.round_stroke))
            };
            return;
        }

        let start_rad = start_deg.to_radians();
        let end_rad = (start_deg + sweep_deg).to_radians();
        let p0 = v2!(center.x + rx * start_rad.cos(), center.y + ry * start_rad.sin());
        let p1 = v2!(center.x + rx * end_rad.cos(), center.y + ry * end_rad.sin());

        let Ok(path) = (unsafe { self.factory.CreatePathGeometry() }) else {
            return;
        };
        let Ok(sink) = (unsafe { path.Open() }) else {
            return;
        };
        let seg = D2D1_ARC_SEGMENT {
            point: p1,
            size: D2D_SIZE_F {
                width: rx,
                height: ry,
            },
            rotationAngle: 0.0,
            sweepDirection: if sweep_deg >= 0.0 {
                D2D1_SWEEP_DIRECTION_CLOCKWISE
            } else {
                D2D1_SWEEP_DIRECTION_COUNTER_CLOCKWISE
            },
            arcSize: if sweep_deg.abs() > 180.0 {
                D2D1_ARC_SIZE_LARGE
            } else {
                D2D1_ARC_SIZE_SMALL
            },
        };
        unsafe {
            sink.BeginFigure(p0, D2D1_FIGURE_BEGIN_HOLLOW);
            sink.AddArc(&seg);
            sink.EndFigure(D2D1_FIGURE_END_OPEN);
            if sink.Close().is_ok() {
                self.stroke_geometry(&path, color, stroke_width, true);
            }
        }
    }

    pub fn draw_bezier(
        &self,
        p0: Point,
        p1: Point,
        p2: Point,
        p3: Point,
        color: Rgba,
        stroke_width: f32,
    ) {
        if color.a <= 0.0 || stroke_width <= 0.0 {
            return;
        }
        let Ok(path) = (unsafe { self.factory.CreatePathGeometry() }) else {
            return;
        };
        let Ok(sink) = (unsafe { path.Open() }) else {
            return;
        };
        let seg = D2D1_BEZIER_SEGMENT {
            point1: v2!(p1.x, p1.y),
            point2: v2!(p2.x, p2.y),
            point3: v2!(p3.x, p3.y),
        };
        unsafe {
            sink.BeginFigure(v2!(p0.x, p0.y), D2D1_FIGURE_BEGIN_HOLLOW);
            sink.AddBezier(&seg);
            sink.EndFigure(D2D1_FIGURE_END_OPEN);
            if sink.Close().is_ok() {
                self.stroke_geometry(&path, color, stroke_width, true);
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn draw_text(
        &self,
        fonts: &mut FontRegistry,
        text: &str,
        rect: Rect,
        family: &str,
        size: f32,
        weight: FontWeight,
        italic: bool,
        align: TextAlign,
        wrap: TextWrap,
        color: Rgba,
    ) -> Result<()> {
        if text.is_empty() || color.a <= 0.0 || rect.w <= 0.0 || rect.h <= 0.0 {
            return Ok(());
        }
        let layout = fonts.create_text_layout(
            text, family, size, weight, italic, rect.w, rect.h, align, wrap,
        )?;
        self.set_brush(color);
        unsafe {
            self.ctx.DrawTextLayout(
                v2!(rect.x, rect.y),
                &layout,
                &self.brush,
                D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT,
            );
        }
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    pub fn measure_text(
        &self,
        fonts: &mut FontRegistry,
        text: &str,
        family: &str,
        size: f32,
        weight: FontWeight,
        italic: bool,
        max_w: f32,
        max_h: f32,
        wrap: TextWrap,
    ) -> Result<TextMetrics> {
        fonts.measure_text(text, family, size, weight, italic, max_w, max_h, wrap)
    }

    /// Renders a Material Symbols ligature name if `Material Symbols Rounded` is installed,
    /// or automatically translates common names to `Segoe MDL2 Assets` PUA glyphs.
    pub fn draw_icon(
        &self,
        fonts: &mut FontRegistry,
        icon: &str,
        rect: Rect,
        size: f32,
        color: Rgba,
    ) -> Result<()> {
        if icon.is_empty() || color.a <= 0.0 {
            return Ok(());
        }
        let (family, glyph) = if fonts.material_symbols_available() {
            ("Material Symbols Rounded", icon.to_string())
        } else {
            ("Segoe MDL2 Assets", map_icon_to_mdl2(icon))
        };
        self.draw_text(
            fonts,
            &glyph,
            rect,
            family,
            size,
            FontWeight::Regular,
            false,
            TextAlign::Center,
            TextWrap::NoWrap,
            color,
        )
    }

    pub fn draw_bitmap(
        &self,
        bitmap: &ID2D1Bitmap1,
        dst: Rect,
        src: Option<Rect>,
        opacity: f32,
    ) {
        if dst.w <= 0.0 || dst.h <= 0.0 || opacity <= 0.0 {
            return;
        }
        let dst_r = to_d2d_rect(dst);
        let src_r = src.map(to_d2d_rect);
        unsafe {
            self.ctx.DrawBitmap(
                bitmap,
                Some(&dst_r),
                opacity.clamp(0.0, 1.0),
                D2D1_INTERPOLATION_MODE_LINEAR,
                src_r.as_ref().map(|r| r as *const _),
                None,
            );
        }
    }

    pub fn draw_linear_gradient(
        &self,
        rect: Rect,
        p0: Point,
        p1: Point,
        stops: &[(f32, Rgba)],
        radius: f32,
    ) -> Result<()> {
        if rect.w <= 0.0 || rect.h <= 0.0 || stops.is_empty() {
            return Ok(());
        }
        let d2d_stops: Vec<D2D1_GRADIENT_STOP> = stops
            .iter()
            .map(|(pos, col)| D2D1_GRADIENT_STOP {
                position: pos.clamp(0.0, 1.0),
                color: to_d2d_color(*col),
            })
            .collect();
        let stop_col = unsafe {
            ID2D1RenderTarget::CreateGradientStopCollection(
                &self.ctx,
                &d2d_stops,
                D2D1_GAMMA_2_2,
                D2D1_EXTEND_MODE_CLAMP,
            )?
        };
        let props = D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES {
            startPoint: v2!(p0.x, p0.y),
            endPoint: v2!(p1.x, p1.y),
        };
        let brush = unsafe { self.ctx.CreateLinearGradientBrush(&props, None, &stop_col)? };
        if radius > 0.0 {
            let rr = D2D1_ROUNDED_RECT {
                rect: to_d2d_rect(rect),
                radiusX: radius.min(rect.w * 0.5),
                radiusY: radius.min(rect.h * 0.5),
            };
            unsafe { self.ctx.FillRoundedRectangle(&rr, &brush) };
        } else {
            let r = to_d2d_rect(rect);
            unsafe { self.ctx.FillRectangle(&r, &brush) };
        }
        Ok(())
    }

    pub fn draw_radial_glow(
        &self,
        center: Point,
        rx: f32,
        ry: f32,
        inner_color: Rgba,
        outer_color: Rgba,
    ) -> Result<()> {
        if rx <= 0.0 || ry <= 0.0 {
            return Ok(());
        }
        let stops = [
            D2D1_GRADIENT_STOP {
                position: 0.0,
                color: to_d2d_color(inner_color),
            },
            D2D1_GRADIENT_STOP {
                position: 1.0,
                color: to_d2d_color(outer_color),
            },
        ];
        let stop_col = unsafe {
            ID2D1RenderTarget::CreateGradientStopCollection(
                &self.ctx,
                &stops,
                D2D1_GAMMA_2_2,
                D2D1_EXTEND_MODE_CLAMP,
            )?
        };
        let props = D2D1_RADIAL_GRADIENT_BRUSH_PROPERTIES {
            center: v2!(center.x, center.y),
            gradientOriginOffset: v2!(0.0, 0.0),
            radiusX: rx,
            radiusY: ry,
        };
        let brush = unsafe { self.ctx.CreateRadialGradientBrush(&props, None, &stop_col)? };
        let ellipse = D2D1_ELLIPSE {
            point: v2!(center.x, center.y),
            radiusX: rx,
            radiusY: ry,
        };
        unsafe { self.ctx.FillEllipse(&ellipse, &brush) };
        Ok(())
    }

    pub fn push_clip(&mut self, rect: Rect) {
        let r = to_d2d_rect(rect);
        unsafe {
            self.ctx
                .PushAxisAlignedClip(&r, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
        }
        self.clip_stack.push(ClipEntry::AxisAligned);
    }

    pub fn push_rounded_clip(&mut self, rect: Rect, rx: f32, ry: f32) -> Result<()> {
        let rr = D2D1_ROUNDED_RECT {
            rect: to_d2d_rect(rect),
            radiusX: rx.clamp(0.0, rect.w * 0.5),
            radiusY: ry.clamp(0.0, rect.h * 0.5),
        };
        let geom: ID2D1Geometry = unsafe { self.factory.CreateRoundedRectangleGeometry(&rr)? }.into();
        let params = D2D1_LAYER_PARAMETERS1 {
            contentBounds: to_d2d_rect(rect),
            geometricMask: ManuallyDrop::new(Some(geom)),
            maskAntialiasMode: D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
            maskTransform: mat3x2_id!(),
            opacity: 1.0,
            opacityBrush: ManuallyDrop::new(None),
            layerOptions: D2D1_LAYER_OPTIONS1_NONE,
        };
        unsafe {
            self.ctx.PushLayer(&params, None);
        }
        // Release the ManuallyDrop geometricMask reference cleanly after PushLayer copies it.
        let mut params = params;
        unsafe { ManuallyDrop::drop(&mut params.geometricMask) };
        self.clip_stack.push(ClipEntry::Layer);
        Ok(())
    }

    pub fn pop_clip(&mut self) {
        match self.clip_stack.pop() {
            Some(ClipEntry::AxisAligned) => unsafe { self.ctx.PopAxisAlignedClip() },
            Some(ClipEntry::Layer) => unsafe { self.ctx.PopLayer() },
            None => {}
        }
    }

    pub fn fill_geometry<G: windows_core::Param<ID2D1Geometry>>(&self, geom: G, color: Rgba) {
        if color.a <= 0.0 {
            return;
        }
        self.set_brush(color);
        let brush_ref: &ID2D1Brush = &self.brush;
        unsafe {
            self.ctx.FillGeometry(geom, brush_ref, None);
        }
    }

    pub fn stroke_geometry<G: windows_core::Param<ID2D1Geometry>>(
        &self,
        geom: G,
        color: Rgba,
        stroke_width: f32,
        round_caps: bool,
    ) {
        if color.a <= 0.0 || stroke_width <= 0.0 {
            return;
        }
        self.set_brush(color);
        let style = if round_caps {
            Some(&self.round_stroke)
        } else {
            None
        };
        unsafe {
            self.ctx
                .DrawGeometry(geom, &self.brush, stroke_width, style);
        }
    }

    fn build_polygon_geometry(
        &self,
        points: &[Point],
        filled: bool,
        closed: bool,
    ) -> Result<ID2D1PathGeometry> {
        let path = unsafe { self.factory.CreatePathGeometry()? };
        let sink = unsafe { path.Open()? };
        let begin = if filled {
            D2D1_FIGURE_BEGIN_FILLED
        } else {
            D2D1_FIGURE_BEGIN_HOLLOW
        };
        let end = if closed {
            D2D1_FIGURE_END_CLOSED
        } else {
            D2D1_FIGURE_END_OPEN
        };
        let d2d_pts: Vec<_> = points.iter().map(|p| v2!(p.x, p.y)).collect();
        unsafe {
            sink.BeginFigure(d2d_pts[0], begin);
            if d2d_pts.len() > 1 {
                sink.AddLines(&d2d_pts[1..]);
            }
            sink.EndFigure(end);
            sink.Close()?;
        }
        Ok(path.into())
    }
}

impl Drop for DrawCtx {
    fn drop(&mut self) {
        while !self.clip_stack.is_empty() {
            self.pop_clip();
        }
    }
}

/// Renders any theme container chrome (`CornerShape` + `TrimStyle`) and optional flared edge
/// `Popout` bubble onto `ctx`.
pub fn draw_chrome_frame(ctx: &DrawCtx, rect: Rect, chrome: &FrameChrome) -> Result<()> {
    if rect.w <= 1.0 || rect.h <= 1.0 || chrome.opacity <= 0.0 {
        return Ok(());
    }
    let alpha = chrome.opacity.clamp(0.0, 1.0);
    let fill = chrome.fill.with_alpha(alpha);
    let fill2 = chrome.fill_secondary.map(|c| c.with_alpha(alpha));
    let border = chrome.border.with_alpha(alpha);
    let accent = chrome.accent.with_alpha(alpha);
    let glow = chrome.glow.unwrap_or(chrome.accent).with_alpha(alpha);
    let bw = chrome.border_width.max(0.5);

    let popout = chrome.popout.or(match chrome.corner_shape {
        CornerShape::Flared { side, flare } => Some(PopoutFlair {
            side,
            flare_radius: flare as f32,
        }),
        _ => None,
    });

    // 1. Soft elevation shadow (non-popout).
    if chrome.shadow_alpha > 0.001 && popout.is_none() {
        let shadow_col = Rgba::new(0.0, 0.0, 0.0, chrome.shadow_alpha * 0.45 * alpha);
        let r_shadow = chrome.radius.min(rect.w * 0.5).min(rect.h * 0.5);
        let srect = rect.offset(0.0, 4.0);
        match chrome.corner_shape {
            CornerShape::Chamfered => ctx.fill_chamfered_rect(srect, chrome.chamfer, shadow_col),
            CornerShape::Stepped => ctx.fill_stepped_rect(srect, chrome.chamfer, shadow_col),
            CornerShape::PointedArch => {
                let sg = build_pointed_arch_geometry(ctx, srect, chrome.radius)?;
                ctx.fill_geometry(&sg, shadow_col);
            }
            CornerShape::Crenelated => {
                let pts = crenelated_rect_points(srect, (chrome.chamfer * 0.8).clamp(6.0, 14.0));
                ctx.fill_polygon(&pts, shadow_col);
            }
            CornerShape::Square => ctx.fill_rect(srect, shadow_col),
            CornerShape::Rounded | CornerShape::Flared { .. } => {
                ctx.fill_rounded_rect(srect, r_shadow, r_shadow, shadow_col);
            }
        }
    }

    // 2. Flared edge Popout bubble silhouette.
    if let Some(pf) = popout {
        let fill_geom = build_popout_geometry(ctx, rect, chrome.radius, pf, true)?;
        let stroke_geom = build_popout_geometry(ctx, rect, chrome.radius, pf, false)?;
        if chrome.trim == TrimStyle::Luminous {
            ctx.stroke_geometry(&stroke_geom, glow.with_alpha(0.18 * alpha), bw + 6.0, true);
            ctx.stroke_geometry(&stroke_geom, glow.with_alpha(0.35 * alpha), bw + 2.5, true);
        }
        ctx.fill_geometry(&fill_geom, fill);
        if chrome.trim != TrimStyle::None {
            ctx.stroke_geometry(&stroke_geom, border, bw, true);
        }
        return Ok(());
    }

    // 3. Luminous outer glow (Abyss) for standard containers.
    if chrome.trim == TrimStyle::Luminous {
        let halo_r = chrome.radius + 4.0;
        ctx.stroke_rounded_rect(rect.inset(-3.0, -3.0), halo_r, halo_r, glow.with_alpha(0.16 * alpha), 6.0);
        ctx.stroke_rounded_rect(rect.inset(-1.5, -1.5), chrome.radius + 1.5, chrome.radius + 1.5, glow.with_alpha(0.32 * alpha), 2.5);
    }

    match chrome.corner_shape {
        CornerShape::Rounded | CornerShape::Flared { .. } => {
            let r = chrome.radius.min(rect.w * 0.5).min(rect.h * 0.5);
            if let Some(c2) = fill2 {
                ctx.draw_linear_gradient(
                    rect,
                    Point::new(rect.x, rect.y),
                    Point::new(rect.x, rect.bottom()),
                    &[(0.0, fill), (1.0, c2)],
                    r,
                )?;
            } else {
                ctx.fill_rounded_rect(rect, r, r, fill);
            }
            if chrome.trim != TrimStyle::None {
                ctx.stroke_rounded_rect(rect, r, r, border, bw);
            }
        }
        CornerShape::Square => {
            if let Some(c2) = fill2 {
                ctx.draw_linear_gradient(
                    rect,
                    Point::new(rect.x, rect.y),
                    Point::new(rect.x, rect.bottom()),
                    &[(0.0, fill), (1.0, c2)],
                    0.0,
                )?;
            } else {
                ctx.fill_rect(rect, fill);
            }
            if chrome.trim != TrimStyle::None {
                ctx.stroke_rect(rect, border, bw);
            }
        }
        CornerShape::Chamfered => {
            ctx.fill_chamfered_rect(rect, chrome.chamfer, fill);
            if chrome.trim != TrimStyle::None {
                ctx.stroke_chamfered_rect(rect, chrome.chamfer, border, bw);
            }
        }
        CornerShape::Stepped => {
            ctx.fill_stepped_rect(rect, chrome.chamfer, fill);
            if chrome.trim != TrimStyle::None {
                ctx.stroke_stepped_rect(rect, chrome.chamfer, border, bw);
            }
        }
        CornerShape::PointedArch => {
            let geom = build_pointed_arch_geometry(ctx, rect, chrome.radius)?;
            ctx.fill_geometry(&geom, fill);
            if chrome.trim != TrimStyle::None {
                ctx.stroke_geometry(&geom, border, bw, true);
            }
        }
        CornerShape::Crenelated => {
            let pts = crenelated_rect_points(rect, (chrome.chamfer * 0.8).clamp(6.0, 14.0));
            ctx.fill_polygon(&pts, fill);
            if chrome.trim != TrimStyle::None {
                ctx.stroke_polygon(&pts, border, bw, true);
            }
        }
    }

    // 4. Theme trim ornaments.
    draw_trim_ornaments(ctx, rect, chrome, bw, border, accent, glow, alpha)
}

#[allow(clippy::too_many_arguments)]
fn draw_trim_ornaments(
    ctx: &DrawCtx,
    rect: Rect,
    chrome: &FrameChrome,
    bw: f32,
    border: Rgba,
    accent: Rgba,
    glow: Rgba,
    alpha: f32,
) -> Result<()> {
    let r = chrome.radius.min(rect.w * 0.5).min(rect.h * 0.5);
    match chrome.trim {
        TrimStyle::None | TrimStyle::Solid => {}
        TrimStyle::DoubleRule => {
            let inner = rect.inset(3.5, 3.5);
            ctx.stroke_rect(inner, border.with_alpha(0.75 * alpha), (bw * 0.75).max(1.0));
            // Broadsheet corner ticks
            let t = 6.0;
            for (cx, cy, sx, sy) in corners_with_signs(rect) {
                ctx.draw_line(
                    Point::new(cx, cy + sy * t),
                    Point::new(cx + sx * t, cy),
                    accent.with_alpha(0.7 * alpha),
                    1.0,
                );
            }
        }
        TrimStyle::Battlements => {
            // Siege iron corner studs & parapet highlight
            let inset = 6.0;
            for (cx, cy, sx, sy) in corners_with_signs(rect) {
                let stud = Point::new(cx + sx * inset, cy + sy * inset);
                ctx.draw_circle(stud, 2.6, accent);
                ctx.stroke_circle(stud, 2.6, border, 1.0);
            }
            if chrome.corner_shape != CornerShape::Crenelated {
                let step = 18.0;
                let mut x = rect.x + 10.0;
                while x + 8.0 < rect.right() - 10.0 {
                    ctx.fill_rect(Rect::new(x, rect.y - 3.0, 8.0, 3.0), border);
                    x += step;
                }
            }
        }
        TrimStyle::Thorns => {
            // Grimoire curved corner thorn spurs + rune diamonds
            let spur = 11.0;
            for (cx, cy, sx, sy) in corners_with_signs(rect) {
                ctx.draw_bezier(
                    Point::new(cx + sx * 14.0, cy),
                    Point::new(cx + sx * 2.0, cy + sy * 2.0),
                    Point::new(cx - sx * 4.0, cy - sy * 4.0),
                    Point::new(cx - sx * spur * 0.45, cy - sy * spur * 0.45),
                    accent,
                    1.4,
                );
                ctx.draw_bezier(
                    Point::new(cx, cy + sy * 14.0),
                    Point::new(cx + sx * 2.0, cy + sy * 2.0),
                    Point::new(cx - sx * 5.0, cy - sy * 1.0),
                    Point::new(cx - sx * spur * 0.6, cy - sy * 2.0),
                    border,
                    1.2,
                );
                draw_diamond(ctx, Point::new(cx + sx * 7.0, cy + sy * 7.0), 2.2, accent);
            }
        }
        TrimStyle::GothicArch => {
            // Cathedral inner lancet arch tracery & apex rose finial
            let inner = rect.inset(4.0, 4.0);
            if inner.w > 12.0 && inner.h > 12.0 {
                let arch = build_pointed_arch_geometry(ctx, inner, (r - 2.0).max(2.0))?;
                ctx.stroke_geometry(&arch, accent.with_alpha(0.65 * alpha), 1.0, true);
            }
            let apex = Point::new(rect.center().x, rect.y + 6.0);
            draw_diamond(ctx, apex, 3.5, accent);
        }
        TrimStyle::TempleZari => {
            // Devaloka ornate gold zari double filigree + lotus/kalash diamonds
            let inner = rect.inset(3.5, 3.5);
            ctx.stroke_rounded_rect(inner, (r - 2.0).max(0.0), (r - 2.0).max(0.0), accent, 1.1);
            let mid_top = Point::new(rect.center().x, rect.y + 3.5);
            let mid_bot = Point::new(rect.center().x, rect.bottom() - 3.5);
            draw_diamond(ctx, mid_top, 4.0, accent);
            draw_diamond(ctx, mid_bot, 4.0, accent);
            for (cx, cy, sx, sy) in corners_with_signs(rect) {
                draw_diamond(ctx, Point::new(cx + sx * 5.5, cy + sy * 5.5), 2.8, accent);
            }
        }
        TrimStyle::BrassRivets => {
            // Wasteland beveled steel inner seam + 4 brass corner rivets
            let inner = rect.inset(2.5, 2.5);
            ctx.stroke_chamfered_rect(
                inner,
                (chrome.chamfer - 2.0).max(2.0),
                border.with_alpha(0.45 * alpha),
                1.0,
            );
            let inset = (chrome.chamfer * 0.6).clamp(6.0, 12.0);
            for (cx, cy, sx, sy) in corners_with_signs(rect) {
                let p = Point::new(cx + sx * inset, cy + sy * inset);
                ctx.draw_circle(p, 3.4, Rgba::from_rgba_u8(20, 16, 12, 220).with_alpha(alpha));
                ctx.draw_circle(p, 2.6, accent);
                ctx.draw_circle(Point::new(p.x - 0.7, p.y - 0.7), 0.9, Rgba::WHITE.with_alpha(0.6 * alpha));
            }
        }
        TrimStyle::VernierTicks => {
            // Observatory graduated vernier tick scale along top & bottom bezels
            let tick_color = accent.with_alpha(0.72 * alpha);
            let mut x = rect.x + 12.0;
            let mut idx = 0u32;
            while x <= rect.right() - 12.0 {
                let len = if idx % 5 == 0 { 6.0 } else { 3.0 };
                ctx.draw_line(
                    Point::new(x, rect.y + 1.0),
                    Point::new(x, rect.y + 1.0 + len),
                    tick_color,
                    if idx % 5 == 0 { 1.3 } else { 0.9 },
                );
                ctx.draw_line(
                    Point::new(x, rect.bottom() - 1.0),
                    Point::new(x, rect.bottom() - 1.0 - len),
                    tick_color,
                    if idx % 5 == 0 { 1.3 } else { 0.9 },
                );
                x += 8.0;
                idx += 1;
            }
        }
        TrimStyle::Luminous => {
            // Abyss inner bioluminescent caustic rim
            let inner = rect.inset(2.0, 2.0);
            ctx.stroke_rounded_rect(
                inner,
                (r - 1.5).max(1.0),
                (r - 1.5).max(1.0),
                glow.with_alpha(0.65 * alpha),
                1.2,
            );
        }
        TrimStyle::BrushStroke => {
            // Sekiro sumi-e ink double pass + crimson hanko seal chop
            ctx.draw_bezier(
                Point::new(rect.x + 3.0, rect.y + 2.0),
                Point::new(rect.center().x, rect.y - 1.5),
                Point::new(rect.right() - 12.0, rect.y + 2.5),
                Point::new(rect.right() + 3.0, rect.y + 1.0),
                border,
                bw + 0.8,
            );
            ctx.draw_bezier(
                Point::new(rect.x - 2.0, rect.bottom() - 1.0),
                Point::new(rect.center().x, rect.bottom() + 1.5),
                Point::new(rect.right() - 14.0, rect.bottom() - 2.0),
                Point::new(rect.right() + 2.0, rect.bottom() - 1.0),
                border,
                bw + 0.6,
            );
            // Hanko red seal square at bottom-right
            let seal = Rect::new(rect.right() - 13.0, rect.bottom() - 13.0, 7.0, 7.0);
            ctx.fill_rect(seal, accent);
            ctx.stroke_rect(seal.inset(1.5, 1.5), Rgba::WHITE.with_alpha(0.55 * alpha), 0.7);
        }
        TrimStyle::HudBrackets => {
            // HUD / Mainframe glowing corner L-brackets & center reticle
            let arm = 10.0_f32.min(rect.w * 0.25).min(rect.h * 0.25);
            for (cx, cy, sx, sy) in corners_with_signs(rect) {
                let p_corner = Point::new(cx, cy);
                ctx.draw_line(Point::new(cx + sx * arm, cy), p_corner, accent, 2.0);
                ctx.draw_line(p_corner, Point::new(cx, cy + sy * arm), accent, 2.0);
            }
        }
        TrimStyle::DecoSunburst => {
            // Art Deco stepped pinstripe + fan rays at top corners
            ctx.stroke_stepped_rect(
                rect.inset(4.0, 4.0),
                (chrome.chamfer - 3.0).max(2.0),
                accent.with_alpha(0.75 * alpha),
                1.0,
            );
            let ray_col = accent.with_alpha(0.45 * alpha);
            for (cx, sx) in [(rect.x + 6.0, 1.0), (rect.right() - 6.0, -1.0)] {
                let origin = Point::new(cx, rect.y + 6.0);
                for deg in [15.0f32, 35.0, 55.0, 75.0] {
                    let rad = deg.to_radians();
                    ctx.draw_line(
                        origin,
                        Point::new(origin.x + sx * rad.cos() * 14.0, origin.y + rad.sin() * 14.0),
                        ray_col,
                        0.9,
                    );
                }
            }
        }
    }
    Ok(())
}

fn corners_with_signs(rect: Rect) -> [(f32, f32, f32, f32); 4] {
    [
        (rect.x, rect.y, 1.0, 1.0),
        (rect.right(), rect.y, -1.0, 1.0),
        (rect.right(), rect.bottom(), -1.0, -1.0),
        (rect.x, rect.bottom(), 1.0, -1.0),
    ]
}

fn draw_diamond(ctx: &DrawCtx, center: Point, r: f32, color: Rgba) {
    let pts = [
        Point::new(center.x, center.y - r),
        Point::new(center.x + r, center.y),
        Point::new(center.x, center.y + r),
        Point::new(center.x - r, center.y),
    ];
    ctx.fill_polygon(&pts, color);
}

fn chamfered_rect_points(rect: Rect, chamfer: f32) -> [Point; 8] {
    let c = chamfer.clamp(0.0, rect.w.min(rect.h) * 0.45);
    let (x0, y0, x1, y1) = (rect.x, rect.y, rect.right(), rect.bottom());
    [
        Point::new(x0 + c, y0),
        Point::new(x1 - c, y0),
        Point::new(x1, y0 + c),
        Point::new(x1, y1 - c),
        Point::new(x1 - c, y1),
        Point::new(x0 + c, y1),
        Point::new(x0, y1 - c),
        Point::new(x0, y0 + c),
    ]
}

fn stepped_rect_points(rect: Rect, step: f32) -> [Point; 20] {
    let s = step.clamp(2.0, rect.w.min(rect.h) * 0.35);
    let s1 = s * 0.45;
    let s2 = s * 0.9;
    let (x0, y0, x1, y1) = (rect.x, rect.y, rect.right(), rect.bottom());
    [
        Point::new(x0 + s2, y0),
        Point::new(x1 - s2, y0),
        Point::new(x1 - s2, y0 + s1),
        Point::new(x1 - s1, y0 + s1),
        Point::new(x1 - s1, y0 + s2),
        Point::new(x1, y0 + s2),
        Point::new(x1, y1 - s2),
        Point::new(x1 - s1, y1 - s2),
        Point::new(x1 - s1, y1 - s1),
        Point::new(x1 - s2, y1 - s1),
        Point::new(x1 - s2, y1),
        Point::new(x0 + s2, y1),
        Point::new(x0 + s2, y1 - s1),
        Point::new(x0 + s1, y1 - s1),
        Point::new(x0 + s1, y1 - s2),
        Point::new(x0, y1 - s2),
        Point::new(x0, y0 + s2),
        Point::new(x0 + s1, y0 + s2),
        Point::new(x0 + s1, y0 + s1),
        Point::new(x0 + s2, y0 + s1),
    ]
}

fn crenelated_rect_points(rect: Rect, tooth: f32) -> Vec<Point> {
    let t = tooth.clamp(4.0, rect.w * 0.2);
    let merlon_h = (t * 0.55).min(rect.h * 0.25);
    let mut pts = Vec::new();
    let (x0, y0, x1, y1) = (rect.x, rect.y, rect.right(), rect.bottom());
    let mut x = x0;
    let mut up = true;
    pts.push(Point::new(x0, y0));
    while x + t < x1 {
        let next_x = (x + t).min(x1);
        let cur_y = if up { y0 } else { y0 + merlon_h };
        pts.push(Point::new(x, cur_y));
        pts.push(Point::new(next_x, cur_y));
        x = next_x;
        up = !up;
    }
    pts.push(Point::new(x1, y0));
    pts.push(Point::new(x1, y1));
    pts.push(Point::new(x0, y1));
    pts
}

fn build_pointed_arch_geometry(
    ctx: &DrawCtx,
    rect: Rect,
    bottom_radius: f32,
) -> Result<ID2D1PathGeometry> {
    let path = unsafe { ctx.factory.CreatePathGeometry()? };
    let sink = unsafe { path.Open()? };
    let (x0, y0, x1, y1) = (rect.x, rect.y, rect.right(), rect.bottom());
    let mid_x = rect.center().x;
    let arch_h = (rect.h * 0.26).clamp(8.0, 42.0);
    let shoulder_y = y0 + arch_h;
    let br = bottom_radius.clamp(0.0, rect.w * 0.45).min(rect.h * 0.25);

    unsafe {
        sink.BeginFigure(v2!(x0, shoulder_y), D2D1_FIGURE_BEGIN_FILLED);
        // Left lancet curve to pointed apex
        sink.AddBezier(&D2D1_BEZIER_SEGMENT {
            point1: v2!(x0, y0 + arch_h * 0.35),
            point2: v2!(mid_x - rect.w * 0.18, y0 + arch_h * 0.12),
            point3: v2!(mid_x, y0),
        });
        // Right lancet curve down to right shoulder
        sink.AddBezier(&D2D1_BEZIER_SEGMENT {
            point1: v2!(mid_x + rect.w * 0.18, y0 + arch_h * 0.12),
            point2: v2!(x1, y0 + arch_h * 0.35),
            point3: v2!(x1, shoulder_y),
        });
        sink.AddLine(v2!(x1, y1 - br));
        if br > 0.5 {
            sink.AddArc(&D2D1_ARC_SEGMENT {
                point: v2!(x1 - br, y1),
                size: D2D_SIZE_F {
                    width: br,
                    height: br,
                },
                rotationAngle: 0.0,
                sweepDirection: D2D1_SWEEP_DIRECTION_CLOCKWISE,
                arcSize: D2D1_ARC_SIZE_SMALL,
            });
            sink.AddLine(v2!(x0 + br, y1));
            sink.AddArc(&D2D1_ARC_SEGMENT {
                point: v2!(x0, y1 - br),
                size: D2D_SIZE_F {
                    width: br,
                    height: br,
                },
                rotationAngle: 0.0,
                sweepDirection: D2D1_SWEEP_DIRECTION_CLOCKWISE,
                arcSize: D2D1_ARC_SIZE_SMALL,
            });
        } else {
            sink.AddLine(v2!(x1, y1));
            sink.AddLine(v2!(x0, y1));
        }
        sink.EndFigure(D2D1_FIGURE_END_CLOSED);
        sink.Close()?;
    }
    Ok(path.into())
}

/// Builds a closed fill or open stroke `ID2D1PathGeometry` for an edge-attached flared `Popout`
/// bubble with concave outward flares on the attached side and convex rounded corners opposite.
fn build_popout_geometry(
    ctx: &DrawCtx,
    rect: Rect,
    corner_radius: f32,
    flair: PopoutFlair,
    filled: bool,
) -> Result<ID2D1PathGeometry> {
    let path = unsafe { ctx.factory.CreatePathGeometry()? };
    let sink = unsafe { path.Open()? };
    let (x0, y0, x1, y1) = (rect.x, rect.y, rect.right(), rect.bottom());
    let r = corner_radius.clamp(0.0, rect.w.min(rect.h) * 0.45);
    let f = flair.flare_radius.clamp(0.0, rect.w.min(rect.h) * 0.45);

    let begin = if filled {
        D2D1_FIGURE_BEGIN_FILLED
    } else {
        D2D1_FIGURE_BEGIN_HOLLOW
    };
    let end = if filled {
        D2D1_FIGURE_END_CLOSED
    } else {
        D2D1_FIGURE_END_OPEN
    };

    let arc = |pt: (f32, f32), rad: f32, cw: bool| D2D1_ARC_SEGMENT {
        point: v2!(pt.0, pt.1),
        size: D2D_SIZE_F {
            width: rad,
            height: rad,
        },
        rotationAngle: 0.0,
        sweepDirection: if cw {
            D2D1_SWEEP_DIRECTION_CLOCKWISE
        } else {
            D2D1_SWEEP_DIRECTION_COUNTER_CLOCKWISE
        },
        arcSize: D2D1_ARC_SIZE_SMALL,
    };

    unsafe {
        match flair.side {
            PopoutSide::Top => {
                sink.BeginFigure(v2!(x0 - f, y0), begin);
                if f > 0.5 {
                    sink.AddArc(&arc((x0, y0 + f), f, true));
                }
                sink.AddLine(v2!(x0, y1 - r));
                if r > 0.5 {
                    sink.AddArc(&arc((x0 + r, y1), r, false));
                }
                sink.AddLine(v2!(x1 - r, y1));
                if r > 0.5 {
                    sink.AddArc(&arc((x1, y1 - r), r, false));
                }
                sink.AddLine(v2!(x1, y0 + f));
                if f > 0.5 {
                    sink.AddArc(&arc((x1 + f, y0), f, true));
                }
            }
            PopoutSide::Bottom => {
                sink.BeginFigure(v2!(x1 + f, y1), begin);
                if f > 0.5 {
                    sink.AddArc(&arc((x1, y1 - f), f, true));
                }
                sink.AddLine(v2!(x1, y0 + r));
                if r > 0.5 {
                    sink.AddArc(&arc((x1 - r, y0), r, false));
                }
                sink.AddLine(v2!(x0 + r, y0));
                if r > 0.5 {
                    sink.AddArc(&arc((x0, y0 + r), r, false));
                }
                sink.AddLine(v2!(x0, y1 - f));
                if f > 0.5 {
                    sink.AddArc(&arc((x0 - f, y1), f, true));
                }
            }
            PopoutSide::Left => {
                sink.BeginFigure(v2!(x0, y1 + f), begin);
                if f > 0.5 {
                    sink.AddArc(&arc((x0 + f, y1), f, true));
                }
                sink.AddLine(v2!(x1 - r, y1));
                if r > 0.5 {
                    sink.AddArc(&arc((x1, y1 - r), r, false));
                }
                sink.AddLine(v2!(x1, y0 + r));
                if r > 0.5 {
                    sink.AddArc(&arc((x1 - r, y0), r, false));
                }
                sink.AddLine(v2!(x0 + f, y0));
                if f > 0.5 {
                    sink.AddArc(&arc((x0, y0 - f), f, true));
                }
            }
            PopoutSide::Right => {
                sink.BeginFigure(v2!(x1, y0 - f), begin);
                if f > 0.5 {
                    sink.AddArc(&arc((x1 - f, y0), f, true));
                }
                sink.AddLine(v2!(x0 + r, y0));
                if r > 0.5 {
                    sink.AddArc(&arc((x0, y0 + r), r, false));
                }
                sink.AddLine(v2!(x0, y1 - r));
                if r > 0.5 {
                    sink.AddArc(&arc((x0 + r, y1), r, false));
                }
                sink.AddLine(v2!(x1 - f, y1));
                if f > 0.5 {
                    sink.AddArc(&arc((x1, y1 + f), f, true));
                }
            }
        }
        sink.EndFigure(end);
        sink.Close()?;
    }
    Ok(path.into())
}

/// Maps common Material Symbols ligature names to `Segoe MDL2 Assets` glyphs when the optional
/// Material Symbols Rounded variable font is not yet installed.
fn map_icon_to_mdl2(icon: &str) -> String {
    let ch = match icon.trim() {
        "home" => '\u{E80F}',
        "settings" | "tune" => '\u{E713}',
        "search" => '\u{E721}',
        "wifi" => '\u{E701}',
        "wifi_off" => '\u{F384}',
        "bluetooth" => '\u{E702}',
        "volume_up" | "volume_high" => '\u{E767}',
        "volume_down" => '\u{E993}',
        "volume_mute" | "volume_off" => '\u{E74F}',
        "battery_full" | "battery_charging_full" => '\u{E83F}',
        "memory" | "developer_board" => '\u{E950}',
        "thermostat" | "device_thermostat" => '\u{E9CA}',
        "notifications" => '\u{EA8F}',
        "notifications_off" => '\u{E7ED}',
        "calendar_today" | "event" => '\u{E787}',
        "schedule" | "access_time" => '\u{E823}',
        "music_note" | "audiotrack" => '\u{E8D6}',
        "play_arrow" => '\u{E768}',
        "pause" => '\u{E769}',
        "skip_next" => '\u{E893}',
        "skip_previous" => '\u{E892}',
        "lock" => '\u{E72E}',
        "lock_open" => '\u{E785}',
        "power_settings_new" => '\u{E7E8}',
        "restart_alt" | "refresh" => '\u{E72C}',
        "close" => '\u{E8BB}',
        "check" | "done" => '\u{E73E}',
        "add" => '\u{E710}',
        "remove" => '\u{E738}',
        "edit" | "edit_note" => '\u{E70F}',
        "delete" => '\u{E74D}',
        "dark_mode" | "bedtime" => '\u{E708}',
        "light_mode" | "wb_sunny" => '\u{E706}',
        "palette" => '\u{E790}',
        "wallpaper" | "image" => '\u{EB9F}',
        "folder" => '\u{E8B7}',
        "terminal" => '\u{E756}',
        "dashboard" | "widgets" => '\u{F246}',
        "monitor_heart" | "speed" => '\u{E9D9}',
        "chevron_left" => '\u{E76B}',
        "chevron_right" => '\u{E76C}',
        "expand_more" => '\u{E70D}',
        "expand_less" => '\u{E70E}',
        "vpn_lock" | "shield" => '\u{E72E}',
        "dns" | "public" => '\u{E774}',
        "download" => '\u{E896}',
        "upload" => '\u{E898}',
        "update" | "system_update" => '\u{E895}',
        "person" | "account_circle" => '\u{E77B}',
        "content_copy" => '\u{E8C8}',
        "content_paste" => '\u{E77F}',
        "screenshot" | "photo_camera" => '\u{E722}',
        "mic" => '\u{E720}',
        "mic_off" => '\u{EC54}',
        "brightness_high" => '\u{E706}',
        _ => return icon.to_string(),
    };
    ch.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::device::GpuContext;
    use crate::window::{LayerWindow, WindowConfig, WindowRole};

    #[test]
    fn draw_ctx_renders_all_primitives_and_all_chrome_styles() {
        let gpu = GpuContext::new().expect("GpuContext");
        let mut fonts = FontRegistry::new(gpu.dwrite_factory()).expect("FontRegistry");
        let mut cfg = WindowConfig::for_role(WindowRole::Overlay, "qs-canvas-smoke", 0, 0, 640, 480);
        cfg.visible = false;
        let win = LayerWindow::new(&gpu, cfg).expect("LayerWindow");

        {
            let mut ctx = win.begin_d2d().expect("begin_d2d");
            ctx.clear(Rgba::TRANSPARENT);
            ctx.fill_rect(Rect::new(0.0, 0.0, 640.0, 480.0), Rgba::from_rgba_u8(16, 16, 22, 240));
            ctx.draw_linear_gradient(
                Rect::new(10.0, 10.0, 200.0, 60.0),
                Point::new(10.0, 10.0),
                Point::new(210.0, 70.0),
                &[(0.0, Rgba::from_rgb_u8(80, 40, 160)), (1.0, Rgba::from_rgb_u8(20, 140, 180))],
                10.0,
            )
            .expect("linear gradient");
            ctx.draw_radial_glow(
                Point::new(320.0, 240.0),
                90.0,
                90.0,
                Rgba::from_rgba_u8(208, 188, 254, 180),
                Rgba::TRANSPARENT,
            )
            .expect("radial glow");

            ctx.push_clip(Rect::new(10.0, 10.0, 620.0, 460.0));
            ctx.push_rounded_clip(Rect::new(16.0, 16.0, 608.0, 448.0), 8.0, 8.0)
                .expect("rounded clip");

            ctx.draw_line(Point::new(20.0, 80.0), Point::new(200.0, 80.0), Rgba::WHITE, 2.0);
            ctx.draw_circle(Point::new(60.0, 120.0), 16.0, Rgba::from_rgb_u8(208, 188, 254));
            ctx.stroke_circle(Point::new(110.0, 120.0), 16.0, Rgba::WHITE, 2.0);
            ctx.draw_arc(Point::new(160.0, 120.0), 16.0, 16.0, -90.0, 240.0, Rgba::WHITE, 2.5);
            ctx.draw_bezier(
                Point::new(20.0, 160.0),
                Point::new(80.0, 130.0),
                Point::new(140.0, 190.0),
                Point::new(200.0, 160.0),
                Rgba::WHITE,
                2.0,
            );
            ctx.set_rotation(Point::new(110.0, 120.0), 15.0);
            ctx.stroke_rect(Rect::new(98.0, 108.0, 24.0, 24.0), Rgba::WHITE, 1.0);
            ctx.reset_transform();
            ctx.draw_text(
                &mut fonts,
                "Canvas Smoke Test",
                Rect::new(20.0, 190.0, 220.0, 32.0),
                "Segoe UI",
                14.0,
                FontWeight::SemiBold,
                false,
                TextAlign::CenterLeft,
                TextWrap::NoWrap,
                Rgba::WHITE,
            )
            .expect("draw_text");
            ctx.draw_icon(
                &mut fonts,
                "settings",
                Rect::new(250.0, 190.0, 28.0, 28.0),
                18.0,
                Rgba::WHITE,
            )
            .expect("draw_icon");

            let variants = [
                (CornerShape::Rounded, TrimStyle::Solid),
                (CornerShape::Chamfered, TrimStyle::HudBrackets),
                (CornerShape::Stepped, TrimStyle::DecoSunburst),
                (CornerShape::Square, TrimStyle::DoubleRule),
                (CornerShape::Crenelated, TrimStyle::Battlements),
                (CornerShape::Rounded, TrimStyle::Thorns),
                (CornerShape::PointedArch, TrimStyle::GothicArch),
                (CornerShape::Rounded, TrimStyle::TempleZari),
                (CornerShape::Chamfered, TrimStyle::BrassRivets),
                (CornerShape::Rounded, TrimStyle::VernierTicks),
                (CornerShape::Rounded, TrimStyle::Luminous),
                (CornerShape::Square, TrimStyle::BrushStroke),
            ];
            for (i, (shape, trim)) in variants.iter().enumerate() {
                let col = (i % 4) as f32;
                let row = (i / 4) as f32;
                let r = Rect::new(240.0 + col * 92.0, 20.0 + row * 72.0, 82.0, 60.0);
                let chrome = FrameChrome {
                    corner_shape: *shape,
                    trim: *trim,
                    ..Default::default()
                };
                draw_chrome_frame(&ctx, r, &chrome).expect("draw_chrome_frame");
            }

            for side in [
                PopoutSide::Top,
                PopoutSide::Bottom,
                PopoutSide::Left,
                PopoutSide::Right,
            ] {
                let pop = FrameChrome::popout(side, 12.0, 10.0);
                draw_chrome_frame(&ctx, Rect::new(40.0, 280.0, 140.0, 80.0), &pop)
                    .expect("popout chrome");
            }

            ctx.pop_clip();
            ctx.pop_clip();
        }
        win.end_d2d().expect("end_d2d");
        win.present(false).expect("present");
    }
}
