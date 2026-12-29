//! Shared UI toolkit (`UiCtx`, inputs, scroll, theme chrome mapping, buttons, sliders,
//! toggles, text fields, tabs, progress bars, spinners, themed meters, and gauges).

use qs_core::color::{Colors, Rgba};
use qs_render::{
    BitmapCache, CornerShape, DrawCtx, FontRegistry, FontWeight, FrameChrome, GpuContext, Point,
    PopoutFlair, PopoutSide, Rect, ShaderRegistry, TextAlign, TextWrap, TrimStyle,
};
use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F;
use windows::Win32::Graphics::Direct2D::D2D1_ANTIALIAS_MODE_PER_PRIMITIVE;

/// RAII Direct2D axis-aligned clip guard usable with `&DrawCtx`.
pub struct AxisClipGuard<'a> {
    draw: &'a DrawCtx,
}

impl<'a> AxisClipGuard<'a> {
    pub fn push(draw: &'a DrawCtx, rect: Rect) -> Self {
        let r = D2D_RECT_F {
            left: rect.x,
            top: rect.y,
            right: rect.right(),
            bottom: rect.bottom(),
        };
        unsafe {
            draw.raw()
                .PushAxisAlignedClip(&r, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
        }
        Self { draw }
    }
}

impl Drop for AxisClipGuard<'_> {
    fn drop(&mut self) {
        unsafe {
            self.draw.raw().PopAxisAlignedClip();
        }
    }
}
use qs_themes::{
    accent_of, strip_style, theme_for, DesktopThemeDef, StripShapeId, TrimKind, WidgetBarKind,
    WidgetStyleDef, ThemeId,
};

#[derive(Debug, Clone, Default)]
pub struct InputSnapshot {
    pub mouse_x: f32,
    pub mouse_y: f32,
    pub prev_mouse_x: f32,
    pub prev_mouse_y: f32,
    pub left_down: bool,
    pub left_pressed: bool,
    pub left_released: bool,
    pub right_pressed: bool,
    pub middle_pressed: bool,
    pub wheel_delta: f32,
    pub keys_pressed: Vec<u16>,
    pub chars_typed: Vec<char>,
    pub ctrl: bool,
    pub shift: bool,
    pub alt: bool,
    pub dt: f32,
    pub now_secs: f64,
    pub viewport_w: f32,
    pub viewport_h: f32,
}

impl InputSnapshot {
    pub fn mouse_pos(&self) -> Point {
        Point::new(self.mouse_x, self.mouse_y)
    }

    pub fn hovered(&self, rect: Rect) -> bool {
        rect.contains(self.mouse_pos())
    }

    pub fn clicked(&self, rect: Rect) -> bool {
        self.left_pressed && self.hovered(rect)
    }

    pub fn key_pressed(&self, vk: u16) -> bool {
        self.keys_pressed.contains(&vk)
    }
}

#[derive(Debug, Clone, Default)]
pub struct TextInputState {
    pub text: String,
    pub cursor: usize,
    pub masked: bool,
    pub placeholder: String,
}

impl TextInputState {
    pub fn with_placeholder(placeholder: impl Into<String>) -> Self {
        Self {
            placeholder: placeholder.into(),
            ..Default::default()
        }
    }

    pub fn set_text(&mut self, text: impl Into<String>) {
        self.text = text.into();
        self.cursor = self.text.len();
    }

    pub fn clear(&mut self) {
        self.text.clear();
        self.cursor = 0;
    }

    /// Processes keyboard events while focused. Returns `true` if `Enter` was pressed.
    pub fn handle_input(&mut self, input: &InputSnapshot) -> bool {
        let mut submitted = false;
        self.cursor = self.cursor.min(self.text.len());
        while !self.text.is_char_boundary(self.cursor) && self.cursor > 0 {
            self.cursor -= 1;
        }

        for &vk in &input.keys_pressed {
            match vk {
                0x0D => submitted = true, // VK_RETURN
                0x08 => {
                    // VK_BACK
                    if self.cursor > 0 {
                        let prev = prev_char_boundary(&self.text, self.cursor);
                        self.text.drain(prev..self.cursor);
                        self.cursor = prev;
                    }
                }
                0x2E => {
                    // VK_DELETE
                    if self.cursor < self.text.len() {
                        let next = next_char_boundary(&self.text, self.cursor);
                        self.text.drain(self.cursor..next);
                    }
                }
                0x25 => {
                    // VK_LEFT
                    if self.cursor > 0 {
                        self.cursor = prev_char_boundary(&self.text, self.cursor);
                    }
                }
                0x27 => {
                    // VK_RIGHT
                    if self.cursor < self.text.len() {
                        self.cursor = next_char_boundary(&self.text, self.cursor);
                    }
                }
                0x24 => self.cursor = 0,               // VK_HOME
                0x23 => self.cursor = self.text.len(), // VK_END
                _ => {}
            }
        }

        if input.ctrl {
            if input.key_pressed(b'V' as u16) {
                if let Ok(Some(clip)) = qs_sys::clipboard::read_text() {
                    let clean: String = clip.chars().filter(|c| *c != '\r' && *c != '\n').collect();
                    self.text.insert_str(self.cursor, &clean);
                    self.cursor += clean.len();
                }
            } else if input.key_pressed(b'C' as u16) {
                let _ = qs_sys::clipboard::write_text(&self.text);
            }
            return submitted;
        }

        for &ch in &input.chars_typed {
            if !ch.is_control() {
                self.text.insert(self.cursor, ch);
                self.cursor += ch.len_utf8();
            }
        }

        submitted
    }
}

fn prev_char_boundary(s: &str, mut idx: usize) -> usize {
    idx = idx.saturating_sub(1);
    while idx > 0 && !s.is_char_boundary(idx) {
        idx -= 1;
    }
    idx
}

fn next_char_boundary(s: &str, mut idx: usize) -> usize {
    idx = (idx + 1).min(s.len());
    while idx < s.len() && !s.is_char_boundary(idx) {
        idx += 1;
    }
    idx
}

#[derive(Debug, Clone, Default)]
pub struct ScrollState {
    pub offset: f32,
    pub target: f32,
    pub content_height: f32,
    pub view_height: f32,
}

impl ScrollState {
    pub fn max_scroll(&self) -> f32 {
        (self.content_height - self.view_height).max(0.0)
    }

    pub fn update(&mut self, rect: Rect, input: &InputSnapshot) -> bool {
        self.view_height = rect.h;
        let max = self.max_scroll();
        if input.hovered(rect) && input.wheel_delta.abs() > 0.001 {
            self.target = (self.target - input.wheel_delta * 48.0).clamp(0.0, max);
        } else {
            self.target = self.target.clamp(0.0, max);
        }
        let k = (1.0 - (-18.0 * input.dt).exp()).clamp(0.0, 1.0);
        self.offset += (self.target - self.offset) * k;
        if (self.target - self.offset).abs() < 0.3 {
            self.offset = self.target;
            false
        } else {
            true
        }
    }
}

pub struct UiCtx<'a> {
    pub draw: &'a DrawCtx,
    pub fonts: &'a mut FontRegistry,
    pub shaders: &'a mut ShaderRegistry,
    pub bitmaps: &'a mut BitmapCache,
    pub gpu: &'a GpuContext,
    pub input: &'a InputSnapshot,
    pub colors: &'a Colors,
    pub theme: ThemeId,
    pub theme_def: &'static DesktopThemeDef,
    pub widget_style: &'static WidgetStyleDef,
    pub accent: Rgba,
    pub accent2: Rgba,
    pub ui_scale: f32,
    pub active_focus: &'a mut Option<String>,
    pub active_drag: &'a mut Option<String>,
}

impl<'a> UiCtx<'a> {
    pub fn font_ui(&self) -> &str {
        if let Some(f) = self.theme_def.bar.ui_font {
            if !f.is_empty() {
                return f;
            }
        }
        if !self.theme_def.bar.font.is_empty() {
            self.theme_def.bar.font
        } else {
            "Segoe UI"
        }
    }

    pub fn font_display(&self) -> &str {
        if !self.widget_style.display.is_empty() {
            self.widget_style.display
        } else {
            self.font_ui()
        }
    }

    pub fn font_mono(&self) -> &str {
        if !self.widget_style.mono.is_empty() {
            self.widget_style.mono
        } else {
            "Consolas"
        }
    }

    pub fn s(&self, px: f32) -> f32 {
        px * self.ui_scale
    }
}

pub fn map_corner_shape(shape: StripShapeId) -> CornerShape {
    match shape {
        StripShapeId::Chamfer | StripShapeId::Neon | StripShapeId::Posture => CornerShape::Chamfered,
        StripShapeId::Deco => CornerShape::Stepped,
        StripShapeId::Square | StripShapeId::Print => CornerShape::Square,
        StripShapeId::Crenel => CornerShape::Crenelated,
        StripShapeId::Cusp => CornerShape::PointedArch,
        _ => CornerShape::Rounded,
    }
}

pub fn map_trim(trim: TrimKind) -> TrimStyle {
    match trim {
        TrimKind::None => TrimStyle::None,
        TrimKind::Lume => TrimStyle::Luminous,
        TrimKind::Temple => TrimStyle::TempleZari,
        TrimKind::Ticks => TrimStyle::VernierTicks,
        TrimKind::Rivets => TrimStyle::BrassRivets,
        TrimKind::Gauge => TrimStyle::HudBrackets,
        TrimKind::Rules => TrimStyle::DoubleRule,
        TrimKind::Merlons => TrimStyle::Battlements,
        TrimKind::Thorns => TrimStyle::Thorns,
    }
}

pub fn theme_chrome(theme: ThemeId, colors: &Colors, fill: Rgba, radius: f32) -> FrameChrome {
    let def = theme_for(theme);
    let st = strip_style(def.bar.shape);
    let accent = accent_of(theme, colors);
    let mut corner_shape = map_corner_shape(def.bar.shape);
    if theme == ThemeId::Gothic {
        corner_shape = CornerShape::PointedArch;
    } else if theme == ThemeId::ArtDeco {
        corner_shape = CornerShape::Stepped;
    }
    let trim = match theme {
        ThemeId::ArtDeco => TrimStyle::DecoSunburst,
        ThemeId::Sekiro => TrimStyle::BrushStroke,
        ThemeId::Gothic => TrimStyle::GothicArch,
        ThemeId::Hud => TrimStyle::HudBrackets,
        _ => {
            let t = map_trim(st.trim);
            if t == TrimStyle::None {
                TrimStyle::Solid
            } else {
                t
            }
        }
    };
    FrameChrome {
        corner_shape,
        trim,
        radius: def.panel_radius(radius),
        chamfer: st.r.max(6.0),
        border_width: if def.bar.border > 0 { def.bar.border as f32 } else { 1.0 },
        fill,
        fill_secondary: None,
        border: def.border_color(colors),
        accent,
        glow: if matches!(theme, ThemeId::Cyberpunk | ThemeId::Abyss | ThemeId::Grimoire) {
            Some(accent.with_alpha(0.32))
        } else {
            None
        },
        popout: None,
        shadow_alpha: 0.35,
        opacity: 1.0,
    }
}

pub fn popout_chrome(
    theme: ThemeId,
    colors: &Colors,
    side: PopoutSide,
    fill: Rgba,
    radius: f32,
    flare: f32,
) -> FrameChrome {
    let mut c = theme_chrome(theme, colors, fill, radius);
    c.corner_shape = CornerShape::Flared {
        side,
        flare: flare.round().clamp(0.0, u16::MAX as f32) as u16,
    };
    c.popout = Some(PopoutFlair {
        side,
        flare_radius: flare,
    });
    c
}

pub fn draw_button(
    ctx: &mut UiCtx<'_>,
    rect: Rect,
    label: &str,
    icon: Option<&str>,
    active: bool,
) -> bool {
    let hovered = ctx.input.hovered(rect);
    let clicked = ctx.input.clicked(rect);
    let bg = if active {
        ctx.accent.with_alpha(0.28)
    } else if hovered {
        ctx.colors.role("surface_container_highest")
    } else {
        ctx.colors.role("surface_container_high")
    };
    let fg = if active {
        ctx.accent
    } else {
        ctx.colors.role("on_surface")
    };
    let r = ctx.theme_def.rad(10.0);
    let chrome = theme_chrome(ctx.theme, ctx.colors, bg, r);
    let _ = qs_render::draw_chrome_frame(ctx.draw, rect, &chrome);

    let pad = ctx.s(10.0);
    if let Some(ic) = icon {
        let icon_w = if label.is_empty() { rect.w } else { ctx.s(20.0) };
        let icon_r = Rect::new(
            if label.is_empty() { rect.x } else { rect.x + pad },
            rect.y,
            icon_w,
            rect.h,
        );
        let _ = ctx.draw.draw_icon(ctx.fonts, ic, icon_r, ctx.s(17.0), fg);
    }
    if !label.is_empty() {
        let x_off = if icon.is_some() { ctx.s(30.0) } else { pad };
        let text_r = Rect::new(rect.x + x_off, rect.y, (rect.w - x_off - pad).max(4.0), rect.h);
        let align = if icon.is_some() {
            TextAlign::CenterLeft
        } else {
            TextAlign::Center
        };
        let fam = ctx.font_ui().to_string();
        let _ = ctx.draw.draw_text(
            ctx.fonts,
            label,
            text_r,
            &fam,
            ctx.s(13.0),
            FontWeight::Medium,
            false,
            align,
            TextWrap::NoWrap,
            fg,
        );
    }
    clicked
}

pub fn draw_toggle(ctx: &UiCtx<'_>, rect: Rect, on: bool) -> bool {
    let hovered = ctx.input.hovered(rect);
    let clicked = ctx.input.clicked(rect);
    let track = if on {
        ctx.accent
    } else if hovered {
        ctx.colors.role("surface_variant")
    } else {
        ctx.colors.role("surface_container_highest")
    };
    let r = rect.h * 0.5;
    ctx.draw.fill_rounded_rect(rect, r, r, track);
    ctx.draw.stroke_rounded_rect(rect, r, r, ctx.colors.role("outline_variant"), 1.0);
    let knob_r = (rect.h - 6.0).max(4.0) * 0.5;
    let cx = if on {
        rect.right() - knob_r - 3.0
    } else {
        rect.x + knob_r + 3.0
    };
    let cy = rect.y + rect.h * 0.5;
    let knob_col = if on {
        ctx.colors.role("on_primary")
    } else {
        ctx.colors.role("on_surface_variant")
    };
    ctx.draw.draw_circle(Point::new(cx, cy), knob_r, knob_col);
    clicked
}

pub fn draw_slider(
    ctx: &mut UiCtx<'_>,
    rect: Rect,
    value: &mut f32,
    min: f32,
    max: f32,
    drag_id: &str,
) -> bool {
    let mut changed = false;
    if ctx.input.clicked(rect) {
        *ctx.active_drag = Some(drag_id.to_string());
    }
    if ctx.active_drag.as_deref() == Some(drag_id) {
        if ctx.input.left_down {
            let frac = ((ctx.input.mouse_x - rect.x) / rect.w.max(1.0)).clamp(0.0, 1.0);
            let next = min + (max - min) * frac;
            if (next - *value).abs() > 1e-4 {
                *value = next;
                changed = true;
            }
        } else {
            *ctx.active_drag = None;
        }
    }
    let frac = ((*value - min) / (max - min).max(1e-5)).clamp(0.0, 1.0);
    let track_h = ctx.s(6.0);
    let track = Rect::new(rect.x, rect.y + (rect.h - track_h) * 0.5, rect.w, track_h);
    ctx.draw.fill_rounded_rect(
        track,
        track_h * 0.5,
        track_h * 0.5,
        ctx.colors.role("surface_container_highest"),
    );
    if frac > 0.0 {
        let fill = Rect::new(track.x, track.y, track.w * frac, track_h);
        ctx.draw
            .fill_rounded_rect(fill, track_h * 0.5, track_h * 0.5, ctx.accent);
    }
    let kx = rect.x + rect.w * frac;
    let ky = rect.y + rect.h * 0.5;
    ctx.draw.draw_circle(Point::new(kx, ky), ctx.s(7.0), ctx.accent);
    ctx.draw
        .stroke_circle(Point::new(kx, ky), ctx.s(7.0), ctx.colors.role("surface"), 1.5);
    changed
}

pub fn draw_text_field(
    ctx: &mut UiCtx<'_>,
    rect: Rect,
    state: &mut TextInputState,
    focus_id: &str,
) -> bool {
    if ctx.input.clicked(rect) {
        *ctx.active_focus = Some(focus_id.to_string());
    }
    let focused = ctx.active_focus.as_deref() == Some(focus_id);
    let submitted = if focused {
        state.handle_input(ctx.input)
    } else {
        false
    };

    let bg = ctx.colors.role("surface_container_low");
    let border = if focused {
        ctx.accent
    } else {
        ctx.colors.role("outline_variant")
    };
    let r = ctx.theme_def.rad(8.0);
    ctx.draw.fill_rounded_rect(rect, r, r, bg);
    ctx.draw
        .stroke_rounded_rect(rect, r, r, border, if focused { 1.5 } else { 1.0 });

    let pad = ctx.s(10.0);
    let inner = rect.inset(pad, 2.0);
    let (display_str, col) = if state.text.is_empty() {
        (
            state.placeholder.clone(),
            ctx.colors.role("on_surface_variant").with_alpha(0.65),
        )
    } else if state.masked {
        ("*".repeat(state.text.chars().count()), ctx.colors.role("on_surface"))
    } else {
        (state.text.clone(), ctx.colors.role("on_surface"))
    };

    let fam = ctx.font_ui().to_string();
    let _ = ctx.draw.draw_text(
        ctx.fonts,
        &display_str,
        inner,
        &fam,
        ctx.s(13.0),
        FontWeight::Regular,
        false,
        TextAlign::CenterLeft,
        TextWrap::NoWrap,
        col,
    );

    if focused && ((ctx.input.now_secs * 2.0) as i64 % 2 == 0) {
        let prefix = if state.masked {
            "*".repeat(state.text[..state.cursor.min(state.text.len())].chars().count())
        } else {
            state.text[..state.cursor.min(state.text.len())].to_string()
        };
        let m = ctx
            .draw
            .measure_text(
                ctx.fonts,
                &prefix,
                &fam,
                ctx.s(13.0),
                FontWeight::Regular,
                false,
                inner.w,
                inner.h,
                TextWrap::NoWrap,
            )
            .unwrap_or_default();
        let cx = (inner.x + m.width_including_trailing_whitespace).min(inner.right());
        ctx.draw.draw_line(
            Point::new(cx, inner.y + 4.0),
            Point::new(cx, inner.bottom() - 4.0),
            ctx.accent,
            1.5,
        );
    }
    submitted
}

pub fn draw_tab_bar(
    ctx: &mut UiCtx<'_>,
    rect: Rect,
    tabs: &[(&str, &str)],
    current: usize,
) -> Option<usize> {
    if tabs.is_empty() {
        return None;
    }
    let w = rect.w / tabs.len() as f32;
    let mut picked = None;
    for (i, (label, icon)) in tabs.iter().enumerate() {
        let r = Rect::new(rect.x + w * i as f32 + 2.0, rect.y + 2.0, w - 4.0, rect.h - 4.0);
        if draw_button(ctx, r, label, (!icon.is_empty()).then_some(*icon), i == current) {
            picked = Some(i);
        }
    }
    picked
}

pub fn draw_progress_bar(ctx: &UiCtx<'_>, rect: Rect, frac: f32, color: Rgba) {
    let frac = frac.clamp(0.0, 1.0);
    let r = rect.h * 0.5;
    ctx.draw.fill_rounded_rect(
        rect,
        r,
        r,
        ctx.colors.role("surface_container_highest"),
    );
    if frac > 0.005 {
        ctx.draw
            .fill_rounded_rect(Rect::new(rect.x, rect.y, rect.w * frac, rect.h), r, r, color);
    }
}

pub fn draw_spinner(ctx: &UiCtx<'_>, center: Point, radius: f32, color: Rgba) {
    let angle = ((ctx.input.now_secs * 280.0) % 360.0) as f32;
    ctx.draw
        .stroke_circle(center, radius, color.with_alpha(0.18), 2.2);
    ctx.draw
        .draw_arc(center, radius, radius, angle, 110.0, color, 2.4);
}

/// Renders a themed meter bar matching all 18 `WidgetBarKind` styles (`WidgetBar.qml`).
pub fn draw_widget_meter(ctx: &mut UiCtx<'_>, rect: Rect, frac: f32, accent: Rgba) {
    let frac = frac.clamp(0.0, 1.0);
    let track = ctx.colors.role("surface_container_highest");
    match ctx.widget_style.bar {
        WidgetBarKind::Segments | WidgetBarKind::Mala => {
            let count = 14usize;
            let gap = 3.0;
            let seg_w = ((rect.w - gap * (count as f32 - 1.0)) / count as f32).max(2.0);
            let lit = (frac * count as f32).round() as usize;
            let round_r = if ctx.widget_style.bar == WidgetBarKind::Mala {
                rect.h * 0.5
            } else {
                1.0
            };
            for i in 0..count {
                let r = Rect::new(rect.x + i as f32 * (seg_w + gap), rect.y, seg_w, rect.h);
                let c = if i < lit { accent } else { track };
                ctx.draw.fill_rounded_rect(r, round_r, round_r, c);
            }
        }
        WidgetBarKind::Hazard => {
            ctx.draw.fill_rect(rect, track);
            let fill = Rect::new(rect.x, rect.y, rect.w * frac, rect.h);
            ctx.draw.fill_rect(fill, accent);
            let stripe_col = ctx.colors.role("surface").with_alpha(0.45);
            let mut sx = rect.x;
            while sx < fill.right() {
                ctx.draw.draw_line(
                    Point::new(sx, rect.bottom()),
                    Point::new((sx + rect.h).min(fill.right()), rect.y),
                    stripe_col,
                    2.0,
                );
                sx += 8.0;
            }
        }
        WidgetBarKind::Ascii => {
            let blocks = 12usize;
            let filled = (frac * blocks as f32).round() as usize;
            let s = format!("[{}{}]", "#".repeat(filled), "-".repeat(blocks - filled));
            let fam = ctx.font_mono().to_string();
            let _ = ctx.draw.draw_text(
                ctx.fonts,
                &s,
                rect,
                &fam,
                ctx.s(11.0),
                FontWeight::Regular,
                false,
                TextAlign::CenterLeft,
                TextWrap::NoWrap,
                accent,
            );
        }
        WidgetBarKind::Vernier | WidgetBarKind::Rule => {
            let cy = rect.y + rect.h * 0.5;
            ctx.draw.draw_line(Point::new(rect.x, cy), Point::new(rect.right(), cy), track, 1.5);
            ctx.draw.draw_line(
                Point::new(rect.x, cy),
                Point::new(rect.x + rect.w * frac, cy),
                accent,
                2.5,
            );
            for i in 0..=10 {
                let tx = rect.x + rect.w * (i as f32 / 10.0);
                let tick = if i % 5 == 0 { 5.0 } else { 3.0 };
                ctx.draw
                    .draw_line(Point::new(tx, cy - tick), Point::new(tx, cy + tick), accent.with_alpha(0.55), 1.0);
            }
        }
        _ => draw_progress_bar(ctx, rect, frac, accent),
    }
}

pub fn draw_semi_gauge(
    ctx: &mut UiCtx<'_>,
    center: Point,
    radius: f32,
    frac: f32,
    label: &str,
    value_str: &str,
    accent: Rgba,
) {
    let frac = frac.clamp(0.0, 1.0);
    let track = ctx.colors.role("surface_container_highest");
    ctx.draw.draw_arc(center, radius, radius, 135.0, 270.0, track, 8.0);
    if frac > 0.01 {
        ctx.draw
            .draw_arc(center, radius, radius, 135.0, 270.0 * frac, accent, 8.0);
    }
    let fam = ctx.font_ui().to_string();
    let _ = ctx.draw.draw_text(
        ctx.fonts,
        value_str,
        Rect::new(center.x - radius, center.y - 14.0, radius * 2.0, 24.0),
        &fam,
        ctx.s(15.0),
        FontWeight::Bold,
        false,
        TextAlign::Center,
        TextWrap::NoWrap,
        ctx.colors.role("on_surface"),
    );
    let _ = ctx.draw.draw_text(
        ctx.fonts,
        label,
        Rect::new(center.x - radius, center.y + 10.0, radius * 2.0, 18.0),
        &fam,
        ctx.s(11.0),
        FontWeight::Medium,
        false,
        TextAlign::Center,
        TextWrap::NoWrap,
        ctx.colors.role("on_surface_variant"),
    );
}

pub fn clamp_rect_to_screen(r: Rect, sw: f32, sh: f32, margin: f32) -> Rect {
    let x = r.x.clamp(margin, (sw - r.w - margin).max(margin));
    let y = r.y.clamp(margin, (sh - r.h - margin).max(margin));
    Rect::new(x, y, r.w, r.h)
}

pub fn format_duration_mmss(secs: u64) -> String {
    format!("{:02}:{:02}", secs / 60, secs % 60)
}

pub fn format_uptime(secs: u64) -> String {
    let h = secs / 3600;
    let m = (secs % 3600) / 60;
    format!("{h}h {m:02}m")
}
