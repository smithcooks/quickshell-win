//! ControlCenter, NotificationToasts, OSD, NetworkPanel, SystemPanel, UpdatesPanel,
//! MediaPanel, Calendar, GitHub, Notes/Notepad, Clipboard, ScreenshotEditor,
//! SharePicker, Avatar, PetHub, and Anime/Manga/Novel/Ollama/Aikira.

pub mod control;
pub mod readers_ai;
pub mod sys_net;
pub mod tools;

pub use control::{ControlCenterView, NotificationToastsView, OsdView};
pub use readers_ai::{
    AikiraView, AnimePanelView, MangaReaderView, NovelReaderView, OllamaChatView,
};
pub use sys_net::{MediaPanelView, NetworkPanelView, SystemPanelView, UpdatesPanelView};
pub use tools::{
    AvatarPickerView, CalendarView, ClipboardView, GhPopoutView, NotepadView, NotesDrawerView,
    PetBubbleView, PetHubView, ScreenshotEditorView, SharePickerView,
};

use crate::kit::{
    clamp_rect_to_screen, draw_button, theme_chrome, InputSnapshot, ScrollState, UiCtx,
};
use crate::shell_state::{PanelId, ShellAction, ShellState};
use qs_core::color::Rgba;
use qs_render::{
    draw_chrome_frame, BitmapCache, CachedBitmap, DrawCtx, FontRegistry, FontWeight, GpuContext,
    Point, Rect, ShaderRegistry, TextAlign, TextWrap,
};
use qs_themes::{theme_for, widget_style};
use std::os::windows::process::CommandExt;
use std::process::{Command, Stdio};
use std::sync::mpsc::{self, Receiver, TryRecvError};
use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F;
use windows::Win32::Graphics::Direct2D::D2D1_ANTIALIAS_MODE_PER_PRIMITIVE;

const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// RAII Direct2D axis-aligned clip guard working over `&DrawCtx`.
pub(crate) struct ClipGuard<'a> {
    draw: &'a DrawCtx,
}

impl<'a> ClipGuard<'a> {
    pub(crate) fn push(draw: &'a DrawCtx, rect: Rect) -> Self {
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

impl Drop for ClipGuard<'_> {
    fn drop(&mut self) {
        unsafe {
            self.draw.raw().PopAxisAlignedClip();
        }
    }
}

/// Non-blocking background worker slot polled once per frame.
pub(crate) struct AsyncSlot<T> {
    rx: Option<Receiver<T>>,
    pub in_flight: bool,
    pub last_error: Option<String>,
}

impl<T: Send + 'static> Default for AsyncSlot<T> {
    fn default() -> Self {
        Self {
            rx: None,
            in_flight: false,
            last_error: None,
        }
    }
}

impl<T: Send + 'static> AsyncSlot<T> {
    pub(crate) fn spawn<F>(&mut self, work: F)
    where
        F: FnOnce() -> T + Send + 'static,
    {
        let (tx, rx) = mpsc::channel();
        self.rx = Some(rx);
        self.in_flight = true;
        self.last_error = None;
        std::thread::spawn(move || {
            let res = work();
            let _ = tx.send(res);
        });
    }

    pub(crate) fn poll(&mut self) -> Option<T> {
        let rx = self.rx.as_ref()?;
        match rx.try_recv() {
            Ok(val) => {
                self.rx = None;
                self.in_flight = false;
                Some(val)
            }
            Err(TryRecvError::Empty) => None,
            Err(TryRecvError::Disconnected) => {
                self.rx = None;
                self.in_flight = false;
                self.last_error = Some("Background worker disconnected".into());
                None
            }
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum PanelCorner {
    TopRight,
    TopLeft,
    BottomRight,
    #[allow(dead_code)]
    BottomLeft,
    Center,
}

/// Anchors a panel cleanly inside screen bounds while respecting Bar/BarFrame insets.
pub(crate) fn anchor_panel(state: &ShellState, w: f32, h: f32, corner: PanelCorner) -> Rect {
    let (top, bottom, left, right) = state.reserve_insets();
    let pad = 12.0 * state.ui_scale;
    let sw = state.screen_w.max(320.0);
    let sh = state.screen_h.max(240.0);
    let cw = w.min((sw - left - right - pad * 2.0).max(200.0));
    let ch = h.min((sh - top - bottom - pad * 2.0).max(160.0));

    let raw = match corner {
        PanelCorner::TopRight => Rect::new(sw - right - pad - cw, top + pad, cw, ch),
        PanelCorner::TopLeft => Rect::new(left + pad, top + pad, cw, ch),
        PanelCorner::BottomRight => Rect::new(sw - right - pad - cw, sh - bottom - pad - ch, cw, ch),
        PanelCorner::BottomLeft => Rect::new(left + pad, sh - bottom - pad - ch, cw, ch),
        PanelCorner::Center => Rect::new(
            left + ((sw - left - right - cw) * 0.5),
            top + ((sh - top - bottom - ch) * 0.5),
            cw,
            ch,
        ),
    };
    clamp_rect_to_screen(raw, sw, sh, 8.0)
}

pub(crate) fn panel_fill(ctx: &UiCtx<'_>) -> Rgba {
    if ctx.widget_style.paper {
        Rgba::from_rgba_u8(0xf3, 0xef, 0xe2, 248)
    } else if ctx.widget_style.frame.is_dark_frame() && !ctx.colors.is_dark() {
        Rgba::from_rgba_u8(24, 22, 28, 245)
    } else {
        ctx.colors.role("surface_container").with_alpha(0.96)
    }
}

pub(crate) fn card_fill(ctx: &UiCtx<'_>, highlighted: bool) -> Rgba {
    if highlighted {
        return ctx.accent.with_alpha(0.20);
    }
    if ctx.widget_style.paper {
        Rgba::from_rgba_u8(0xe8, 0xe3, 0xd4, 240)
    } else if ctx.widget_style.frame.is_dark_frame() && !ctx.colors.is_dark() {
        Rgba::from_rgba_u8(36, 33, 42, 235)
    } else {
        ctx.colors.role("surface_container_high").with_alpha(0.92)
    }
}

pub(crate) fn panel_ink(ctx: &UiCtx<'_>) -> Rgba {
    ctx.widget_style.control_ink(ctx.colors)
}

pub(crate) fn panel_muted(ctx: &UiCtx<'_>) -> Rgba {
    panel_ink(ctx).with_alpha(0.68)
}

/// Draws a themed outer frame with header title & close button, returning the inner content `Rect`.
pub(crate) fn draw_panel_shell(
    ctx: &mut UiCtx<'_>,
    rect: Rect,
    title: &str,
    close_panel: Option<PanelId>,
    state: &mut ShellState,
) -> Rect {
    let fill = panel_fill(ctx);
    let r = ctx.widget_style.control_radius(16.0);
    let chrome = theme_chrome(ctx.theme, ctx.colors, fill, r);
    let _ = draw_chrome_frame(ctx.draw, rect, &chrome);

    let pad = ctx.s(14.0);
    let header_h = ctx.s(36.0);
    let fam = ctx.widget_style.control_ui_font();
    let fam = if fam.is_empty() {
        ctx.font_ui().to_string()
    } else {
        fam.to_string()
    };
    let ink = panel_ink(ctx);

    let title_w = (rect.w - pad * 2.0 - ctx.s(34.0)).max(20.0);
    let _ = ctx.draw.draw_text(
        ctx.fonts,
        &ctx.widget_style.format_label(title),
        Rect::new(rect.x + pad, rect.y + ctx.s(8.0), title_w, header_h - ctx.s(6.0)),
        &fam,
        ctx.s(14.0),
        FontWeight::SemiBold,
        false,
        TextAlign::CenterLeft,
        TextWrap::NoWrap,
        ink,
    );

    if let Some(pid) = close_panel {
        let btn_r = Rect::new(
            rect.right() - pad - ctx.s(28.0),
            rect.y + ctx.s(8.0),
            ctx.s(28.0),
            ctx.s(26.0),
        );
        if draw_button(ctx, btn_r, "", Some("close"), false) {
            state.actions.push(ShellAction::ClosePanel(pid));
        }
    }

    ctx.draw.draw_line(
        Point::new(rect.x + pad, rect.y + header_h + ctx.s(2.0)),
        Point::new(rect.right() - pad, rect.y + header_h + ctx.s(2.0)),
        ink.with_alpha(0.12),
        1.0,
    );

    Rect::new(
        rect.x + pad,
        rect.y + header_h + ctx.s(8.0),
        (rect.w - pad * 2.0).max(10.0),
        (rect.h - header_h - pad - ctx.s(8.0)).max(10.0),
    )
}

pub(crate) fn draw_control_card(
    ctx: &UiCtx<'_>,
    rect: Rect,
    corner_idx: usize,
    highlighted: bool,
) {
    let fill = card_fill(ctx, highlighted);
    let r = ctx.widget_style.control_corner(12.0, corner_idx);
    let mut chrome = theme_chrome(ctx.theme, ctx.colors, fill, r);
    chrome.shadow_alpha = 0.14;
    if highlighted {
        chrome.border = ctx.accent.with_alpha(0.8);
    }
    let _ = draw_chrome_frame(ctx.draw, rect, &chrome);
}

pub(crate) fn draw_chip(ctx: &mut UiCtx<'_>, rect: Rect, label: &str, active: bool) -> bool {
    draw_button(ctx, rect, label, None, active)
}

pub(crate) fn draw_sparkline(
    ctx: &UiCtx<'_>,
    rect: Rect,
    samples: &[f32],
    max_val: f32,
    color: Rgba,
) {
    if rect.w <= 4.0 || rect.h <= 4.0 {
        return;
    }
    ctx.draw
        .fill_rounded_rect(rect, 6.0, 6.0, ctx.colors.role("surface_container_low"));
    if samples.len() < 2 {
        return;
    }
    let denom = max_val.max(1e-3);
    let n = samples.len();
    let mut pts = Vec::with_capacity(n);
    for (i, &val) in samples.iter().enumerate() {
        let x = rect.x + 4.0 + (rect.w - 8.0) * (i as f32 / (n - 1) as f32);
        let frac = (val / denom).clamp(0.0, 1.0);
        let y = rect.bottom() - 4.0 - (rect.h - 8.0) * frac;
        pts.push(Point::new(x, y));
    }
    let mut poly = pts.clone();
    poly.push(Point::new(pts.last().unwrap().x, rect.bottom() - 3.0));
    poly.push(Point::new(pts[0].x, rect.bottom() - 3.0));
    ctx.draw.fill_polygon(&poly, color.with_alpha(0.18));
    ctx.draw.stroke_polygon(&pts, color, 1.8, false);
}

pub(crate) fn draw_scrollbar(ctx: &UiCtx<'_>, viewport: Rect, scroll: &ScrollState) {
    if scroll.content_height <= viewport.h + 1.0 {
        return;
    }
    let track = Rect::new(viewport.right() - 4.0, viewport.y + 2.0, 3.0, viewport.h - 4.0);
    ctx.draw
        .fill_rounded_rect(track, 1.5, 1.5, panel_ink(ctx).with_alpha(0.10));
    let ratio = (viewport.h / scroll.content_height).clamp(0.08, 1.0);
    let thumb_h = (track.h * ratio).max(18.0);
    let max_scroll = scroll.max_scroll().max(1.0);
    let pos_frac = (scroll.offset / max_scroll).clamp(0.0, 1.0);
    let ty = track.y + (track.h - thumb_h) * pos_frac;
    ctx.draw.fill_rounded_rect(
        Rect::new(track.x, ty, track.w, thumb_h),
        1.5,
        1.5,
        ctx.accent.with_alpha(0.65),
    );
}

pub(crate) fn format_bytes_rate(bps: u64) -> String {
    if bps >= 1_048_576 {
        format!("{:.1} MB/s", bps as f64 / 1_048_576.0)
    } else if bps >= 1024 {
        format!("{:.1} KB/s", bps as f64 / 1024.0)
    } else {
        format!("{bps} B/s")
    }
}

pub(crate) fn open_url(url: &str) {
    let trimmed = url.trim();
    if trimmed.is_empty() {
        return;
    }
    let _ = Command::new("rundll32.exe")
        .args(["url.dll,FileProtocolHandler", trimmed])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW)
        .spawn();
}

pub(crate) fn encode_bgra_bmp(width: u32, height: u32, bgra: &[u8]) -> Vec<u8> {
    let pixel_bytes = (width as usize) * (height as usize) * 4;
    let file_size = 54 + pixel_bytes;
    let mut out = Vec::with_capacity(file_size);
    out.extend_from_slice(b"BM");
    out.extend_from_slice(&(file_size as u32).to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(&54u32.to_le_bytes());
    out.extend_from_slice(&40u32.to_le_bytes());
    out.extend_from_slice(&(width as i32).to_le_bytes());
    out.extend_from_slice(&(-(height as i32)).to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&32u16.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(&(pixel_bytes as u32).to_le_bytes());
    out.extend_from_slice(&[0u8; 16]);
    let take = pixel_bytes.min(bgra.len());
    out.extend_from_slice(&bgra[..take]);
    if take < pixel_bytes {
        out.resize(file_size, 0);
    }
    out
}

pub(crate) fn get_or_upload_bgra(
    bitmaps: &mut BitmapCache,
    gpu: &GpuContext,
    key: &str,
    width: u32,
    height: u32,
    bgra: &[u8],
) -> Option<CachedBitmap> {
    if let Some(hit) = bitmaps.get(key) {
        return Some(hit.clone());
    }
    if width == 0 || height == 0 || bgra.len() < (width as usize) * (height as usize) * 4 {
        return None;
    }
    let bmp = encode_bgra_bmp(width, height, bgra);
    bitmaps.insert_bytes(gpu, key.to_string(), &bmp, false).ok().cloned()
}

/// Top-level coordinator owning state for all Control/System/Media/Tools/Readers/AI panels.
pub struct PanelsMediaAiController {
    pub active_focus: Option<String>,
    pub active_drag: Option<String>,
    pub control_center: ControlCenterView,
    pub toasts: NotificationToastsView,
    pub osd: OsdView,
    pub network: NetworkPanelView,
    pub system: SystemPanelView,
    pub updates: UpdatesPanelView,
    pub media: MediaPanelView,
    pub calendar: CalendarView,
    pub github: GhPopoutView,
    pub notes: NotesDrawerView,
    pub notepad: NotepadView,
    pub clipboard: ClipboardView,
    pub screenshot_editor: ScreenshotEditorView,
    pub share_picker: SharePickerView,
    pub avatar_picker: AvatarPickerView,
    pub pet_hub: PetHubView,
    pub pet_bubble: PetBubbleView,
    pub anime: AnimePanelView,
    pub manga: MangaReaderView,
    pub novel: NovelReaderView,
    pub ollama: OllamaChatView,
    pub aikira: AikiraView,
}

impl Default for PanelsMediaAiController {
    fn default() -> Self {
        Self::new()
    }
}

impl PanelsMediaAiController {
    pub fn new() -> Self {
        Self {
            active_focus: None,
            active_drag: None,
            control_center: ControlCenterView::new(),
            toasts: NotificationToastsView::new(),
            osd: OsdView::new(),
            network: NetworkPanelView::new(),
            system: SystemPanelView::new(),
            updates: UpdatesPanelView::new(),
            media: MediaPanelView::new(),
            calendar: CalendarView::new(),
            github: GhPopoutView::new(),
            notes: NotesDrawerView::new(),
            notepad: NotepadView::new(),
            clipboard: ClipboardView::new(),
            screenshot_editor: ScreenshotEditorView::new(),
            share_picker: SharePickerView::new(),
            avatar_picker: AvatarPickerView::new(),
            pet_hub: PetHubView::new(),
            pet_bubble: PetBubbleView::new(),
            anime: AnimePanelView::new(),
            manga: MangaReaderView::new(),
            novel: NovelReaderView::new(),
            ollama: OllamaChatView::new(),
            aikira: AikiraView::new(),
        }
    }

    pub fn tick(&mut self, state: &mut ShellState) {
        self.pet_hub.check_due_reminders(state);
        self.github.tick_timer(state);
    }

    pub fn is_animating(&self, state: &ShellState) -> bool {
        self.control_center.is_animating()
            || self.osd.is_animating(state)
            || !state.toasts.is_empty()
            || state.pet_bubble_until.is_some()
            || self.github.timer_running
            || ((state.is_open(PanelId::NetworkWifi) || state.is_open(PanelId::NetworkBluetooth))
                && self.network.is_busy())
            || self.updates.is_busy()
            || self.media.is_busy(state)
            || self.anime.is_busy()
            || self.manga.is_busy()
            || self.novel.is_busy()
            || self.ollama.is_streaming()
            || self.aikira.is_streaming()
    }

    fn make_ctx<'a>(
        &'a mut self,
        colors: &'a qs_core::color::Colors,
        theme: qs_themes::ThemeId,
        accent: Rgba,
        accent2: Rgba,
        ui_scale: f32,
        draw: &'a DrawCtx,
        fonts: &'a mut FontRegistry,
        shaders: &'a mut ShaderRegistry,
        bitmaps: &'a mut BitmapCache,
        gpu: &'a GpuContext,
        input: &'a InputSnapshot,
    ) -> UiCtx<'a> {
        UiCtx {
            draw,
            fonts,
            shaders,
            bitmaps,
            gpu,
            input,
            colors,
            theme,
            theme_def: theme_for(theme),
            widget_style: widget_style(theme),
            accent,
            accent2,
            ui_scale: ui_scale.max(0.5),
            active_focus: &mut self.active_focus,
            active_drag: &mut self.active_drag,
        }
    }

    pub fn render_all(
        &mut self,
        state: &mut ShellState,
        draw: &DrawCtx,
        fonts: &mut FontRegistry,
        shaders: &mut ShaderRegistry,
        bitmaps: &mut BitmapCache,
        gpu: &GpuContext,
        input: &InputSnapshot,
    ) -> bool {
        self.tick(state);
        self.render_control_center(state, draw, fonts, shaders, bitmaps, gpu, input);
        self.render_network(state, draw, fonts, shaders, bitmaps, gpu, input);
        self.render_system(state, draw, fonts, shaders, bitmaps, gpu, input);
        self.render_updates(state, draw, fonts, shaders, bitmaps, gpu, input);
        self.render_media(state, draw, fonts, shaders, bitmaps, gpu, input);
        self.render_calendar(state, draw, fonts, shaders, bitmaps, gpu, input);
        self.render_github(state, draw, fonts, shaders, bitmaps, gpu, input);
        self.render_notes(state, draw, fonts, shaders, bitmaps, gpu, input);
        self.render_notepad(state, draw, fonts, shaders, bitmaps, gpu, input);
        self.render_clipboard(state, draw, fonts, shaders, bitmaps, gpu, input);
        self.render_share_picker(state, draw, fonts, shaders, bitmaps, gpu, input);
        self.render_avatar_picker(state, draw, fonts, shaders, bitmaps, gpu, input);
        self.render_pet_hub(state, draw, fonts, shaders, bitmaps, gpu, input);
        self.render_anime(state, draw, fonts, shaders, bitmaps, gpu, input);
        self.render_manga(state, draw, fonts, shaders, bitmaps, gpu, input);
        self.render_novel(state, draw, fonts, shaders, bitmaps, gpu, input);
        self.render_ollama(state, draw, fonts, shaders, bitmaps, gpu, input);
        self.render_aikira(state, draw, fonts, shaders, bitmaps, gpu, input);
        self.render_screenshot_editor(state, draw, fonts, shaders, bitmaps, gpu, input);
        self.render_pet_bubble(state, draw, fonts, shaders, bitmaps, gpu, input);
        self.render_toasts(state, draw, fonts, shaders, bitmaps, gpu, input);
        self.render_osd(state, draw, fonts, shaders, bitmaps, gpu, input);
        self.is_animating(state)
    }

    pub fn render_control_center(
        &mut self,
        state: &mut ShellState,
        draw: &DrawCtx,
        fonts: &mut FontRegistry,
        shaders: &mut ShaderRegistry,
        bitmaps: &mut BitmapCache,
        gpu: &GpuContext,
        input: &InputSnapshot,
    ) {
        let mut view = std::mem::take(&mut self.control_center);
        let colors = state.colors.clone();
        let theme = state.active_theme_id();
        let accent = state.active_accent();
        let accent2 = state.active_accent2();
        let ui_scale = state.ui_scale;
        {
            let mut ctx = self.make_ctx(
                &colors, theme, accent, accent2, ui_scale, draw, fonts, shaders, bitmaps, gpu,
                input,
            );
            view.render(&mut ctx, state);
        }
        self.control_center = view;
    }

    pub fn render_toasts(
        &mut self,
        state: &mut ShellState,
        draw: &DrawCtx,
        fonts: &mut FontRegistry,
        shaders: &mut ShaderRegistry,
        bitmaps: &mut BitmapCache,
        gpu: &GpuContext,
        input: &InputSnapshot,
    ) {
        let mut view = std::mem::take(&mut self.toasts);
        let colors = state.colors.clone();
        let theme = state.active_theme_id();
        let accent = state.active_accent();
        let accent2 = state.active_accent2();
        let ui_scale = state.ui_scale;
        {
            let mut ctx = self.make_ctx(
                &colors, theme, accent, accent2, ui_scale, draw, fonts, shaders, bitmaps, gpu,
                input,
            );
            view.render(&mut ctx, state);
        }
        self.toasts = view;
    }

    pub fn render_osd(
        &mut self,
        state: &mut ShellState,
        draw: &DrawCtx,
        fonts: &mut FontRegistry,
        shaders: &mut ShaderRegistry,
        bitmaps: &mut BitmapCache,
        gpu: &GpuContext,
        input: &InputSnapshot,
    ) {
        let mut view = std::mem::take(&mut self.osd);
        let colors = state.colors.clone();
        let theme = state.active_theme_id();
        let accent = state.active_accent();
        let accent2 = state.active_accent2();
        let ui_scale = state.ui_scale;
        {
            let mut ctx = self.make_ctx(
                &colors, theme, accent, accent2, ui_scale, draw, fonts, shaders, bitmaps, gpu,
                input,
            );
            view.render(&mut ctx, state);
        }
        self.osd = view;
    }

    pub fn render_network(
        &mut self,
        state: &mut ShellState,
        draw: &DrawCtx,
        fonts: &mut FontRegistry,
        shaders: &mut ShaderRegistry,
        bitmaps: &mut BitmapCache,
        gpu: &GpuContext,
        input: &InputSnapshot,
    ) {
        let mut view = std::mem::take(&mut self.network);
        let colors = state.colors.clone();
        let theme = state.active_theme_id();
        let accent = state.active_accent();
        let accent2 = state.active_accent2();
        let ui_scale = state.ui_scale;
        {
            let mut ctx = self.make_ctx(
                &colors, theme, accent, accent2, ui_scale, draw, fonts, shaders, bitmaps, gpu,
                input,
            );
            view.render(&mut ctx, state);
        }
        self.network = view;
    }

    pub fn render_system(
        &mut self,
        state: &mut ShellState,
        draw: &DrawCtx,
        fonts: &mut FontRegistry,
        shaders: &mut ShaderRegistry,
        bitmaps: &mut BitmapCache,
        gpu: &GpuContext,
        input: &InputSnapshot,
    ) {
        let mut view = std::mem::take(&mut self.system);
        let colors = state.colors.clone();
        let theme = state.active_theme_id();
        let accent = state.active_accent();
        let accent2 = state.active_accent2();
        let ui_scale = state.ui_scale;
        {
            let mut ctx = self.make_ctx(
                &colors, theme, accent, accent2, ui_scale, draw, fonts, shaders, bitmaps, gpu,
                input,
            );
            view.render(&mut ctx, state);
        }
        self.system = view;
    }

    pub fn render_updates(
        &mut self,
        state: &mut ShellState,
        draw: &DrawCtx,
        fonts: &mut FontRegistry,
        shaders: &mut ShaderRegistry,
        bitmaps: &mut BitmapCache,
        gpu: &GpuContext,
        input: &InputSnapshot,
    ) {
        let mut view = std::mem::take(&mut self.updates);
        let colors = state.colors.clone();
        let theme = state.active_theme_id();
        let accent = state.active_accent();
        let accent2 = state.active_accent2();
        let ui_scale = state.ui_scale;
        {
            let mut ctx = self.make_ctx(
                &colors, theme, accent, accent2, ui_scale, draw, fonts, shaders, bitmaps, gpu,
                input,
            );
            view.render(&mut ctx, state);
        }
        self.updates = view;
    }

    pub fn render_media(
        &mut self,
        state: &mut ShellState,
        draw: &DrawCtx,
        fonts: &mut FontRegistry,
        shaders: &mut ShaderRegistry,
        bitmaps: &mut BitmapCache,
        gpu: &GpuContext,
        input: &InputSnapshot,
    ) {
        let mut view = std::mem::take(&mut self.media);
        let colors = state.colors.clone();
        let theme = state.active_theme_id();
        let accent = state.active_accent();
        let accent2 = state.active_accent2();
        let ui_scale = state.ui_scale;
        {
            let mut ctx = self.make_ctx(
                &colors, theme, accent, accent2, ui_scale, draw, fonts, shaders, bitmaps, gpu,
                input,
            );
            view.render(&mut ctx, state);
        }
        self.media = view;
    }

    pub fn render_calendar(
        &mut self,
        state: &mut ShellState,
        draw: &DrawCtx,
        fonts: &mut FontRegistry,
        shaders: &mut ShaderRegistry,
        bitmaps: &mut BitmapCache,
        gpu: &GpuContext,
        input: &InputSnapshot,
    ) {
        let mut view = std::mem::take(&mut self.calendar);
        let colors = state.colors.clone();
        let theme = state.active_theme_id();
        let accent = state.active_accent();
        let accent2 = state.active_accent2();
        let ui_scale = state.ui_scale;
        {
            let mut ctx = self.make_ctx(
                &colors, theme, accent, accent2, ui_scale, draw, fonts, shaders, bitmaps, gpu,
                input,
            );
            view.render(&mut ctx, state);
        }
        self.calendar = view;
    }

    pub fn render_github(
        &mut self,
        state: &mut ShellState,
        draw: &DrawCtx,
        fonts: &mut FontRegistry,
        shaders: &mut ShaderRegistry,
        bitmaps: &mut BitmapCache,
        gpu: &GpuContext,
        input: &InputSnapshot,
    ) {
        let mut view = std::mem::take(&mut self.github);
        let colors = state.colors.clone();
        let theme = state.active_theme_id();
        let accent = state.active_accent();
        let accent2 = state.active_accent2();
        let ui_scale = state.ui_scale;
        {
            let mut ctx = self.make_ctx(
                &colors, theme, accent, accent2, ui_scale, draw, fonts, shaders, bitmaps, gpu,
                input,
            );
            view.render(&mut ctx, state);
        }
        self.github = view;
    }

    pub fn render_notes(
        &mut self,
        state: &mut ShellState,
        draw: &DrawCtx,
        fonts: &mut FontRegistry,
        shaders: &mut ShaderRegistry,
        bitmaps: &mut BitmapCache,
        gpu: &GpuContext,
        input: &InputSnapshot,
    ) {
        let mut view = std::mem::take(&mut self.notes);
        let colors = state.colors.clone();
        let theme = state.active_theme_id();
        let accent = state.active_accent();
        let accent2 = state.active_accent2();
        let ui_scale = state.ui_scale;
        {
            let mut ctx = self.make_ctx(
                &colors, theme, accent, accent2, ui_scale, draw, fonts, shaders, bitmaps, gpu,
                input,
            );
            view.render(&mut ctx, state);
        }
        self.notes = view;
    }

    pub fn render_notepad(
        &mut self,
        state: &mut ShellState,
        draw: &DrawCtx,
        fonts: &mut FontRegistry,
        shaders: &mut ShaderRegistry,
        bitmaps: &mut BitmapCache,
        gpu: &GpuContext,
        input: &InputSnapshot,
    ) {
        let mut view = std::mem::take(&mut self.notepad);
        let colors = state.colors.clone();
        let theme = state.active_theme_id();
        let accent = state.active_accent();
        let accent2 = state.active_accent2();
        let ui_scale = state.ui_scale;
        {
            let mut ctx = self.make_ctx(
                &colors, theme, accent, accent2, ui_scale, draw, fonts, shaders, bitmaps, gpu,
                input,
            );
            view.render(&mut ctx, state);
        }
        self.notepad = view;
    }

    pub fn render_clipboard(
        &mut self,
        state: &mut ShellState,
        draw: &DrawCtx,
        fonts: &mut FontRegistry,
        shaders: &mut ShaderRegistry,
        bitmaps: &mut BitmapCache,
        gpu: &GpuContext,
        input: &InputSnapshot,
    ) {
        let mut view = std::mem::take(&mut self.clipboard);
        let colors = state.colors.clone();
        let theme = state.active_theme_id();
        let accent = state.active_accent();
        let accent2 = state.active_accent2();
        let ui_scale = state.ui_scale;
        {
            let mut ctx = self.make_ctx(
                &colors, theme, accent, accent2, ui_scale, draw, fonts, shaders, bitmaps, gpu,
                input,
            );
            view.render(&mut ctx, state);
        }
        self.clipboard = view;
    }

    pub fn render_screenshot_editor(
        &mut self,
        state: &mut ShellState,
        draw: &DrawCtx,
        fonts: &mut FontRegistry,
        shaders: &mut ShaderRegistry,
        bitmaps: &mut BitmapCache,
        gpu: &GpuContext,
        input: &InputSnapshot,
    ) {
        let mut view = std::mem::take(&mut self.screenshot_editor);
        let colors = state.colors.clone();
        let theme = state.active_theme_id();
        let accent = state.active_accent();
        let accent2 = state.active_accent2();
        let ui_scale = state.ui_scale;
        {
            let mut ctx = self.make_ctx(
                &colors, theme, accent, accent2, ui_scale, draw, fonts, shaders, bitmaps, gpu,
                input,
            );
            view.render(&mut ctx, state);
        }
        self.screenshot_editor = view;
    }

    pub fn render_share_picker(
        &mut self,
        state: &mut ShellState,
        draw: &DrawCtx,
        fonts: &mut FontRegistry,
        shaders: &mut ShaderRegistry,
        bitmaps: &mut BitmapCache,
        gpu: &GpuContext,
        input: &InputSnapshot,
    ) {
        let mut view = std::mem::take(&mut self.share_picker);
        let colors = state.colors.clone();
        let theme = state.active_theme_id();
        let accent = state.active_accent();
        let accent2 = state.active_accent2();
        let ui_scale = state.ui_scale;
        {
            let mut ctx = self.make_ctx(
                &colors, theme, accent, accent2, ui_scale, draw, fonts, shaders, bitmaps, gpu,
                input,
            );
            view.render(&mut ctx, state);
        }
        self.share_picker = view;
    }

    pub fn render_avatar_picker(
        &mut self,
        state: &mut ShellState,
        draw: &DrawCtx,
        fonts: &mut FontRegistry,
        shaders: &mut ShaderRegistry,
        bitmaps: &mut BitmapCache,
        gpu: &GpuContext,
        input: &InputSnapshot,
    ) {
        let mut view = std::mem::take(&mut self.avatar_picker);
        let colors = state.colors.clone();
        let theme = state.active_theme_id();
        let accent = state.active_accent();
        let accent2 = state.active_accent2();
        let ui_scale = state.ui_scale;
        {
            let mut ctx = self.make_ctx(
                &colors, theme, accent, accent2, ui_scale, draw, fonts, shaders, bitmaps, gpu,
                input,
            );
            view.render(&mut ctx, state);
        }
        self.avatar_picker = view;
    }

    pub fn render_pet_hub(
        &mut self,
        state: &mut ShellState,
        draw: &DrawCtx,
        fonts: &mut FontRegistry,
        shaders: &mut ShaderRegistry,
        bitmaps: &mut BitmapCache,
        gpu: &GpuContext,
        input: &InputSnapshot,
    ) {
        let mut view = std::mem::take(&mut self.pet_hub);
        let colors = state.colors.clone();
        let theme = state.active_theme_id();
        let accent = state.active_accent();
        let accent2 = state.active_accent2();
        let ui_scale = state.ui_scale;
        {
            let mut ctx = self.make_ctx(
                &colors, theme, accent, accent2, ui_scale, draw, fonts, shaders, bitmaps, gpu,
                input,
            );
            view.render(&mut ctx, state);
        }
        self.pet_hub = view;
    }

    pub fn render_pet_bubble(
        &mut self,
        state: &mut ShellState,
        draw: &DrawCtx,
        fonts: &mut FontRegistry,
        shaders: &mut ShaderRegistry,
        bitmaps: &mut BitmapCache,
        gpu: &GpuContext,
        input: &InputSnapshot,
    ) {
        let mut view = std::mem::take(&mut self.pet_bubble);
        let colors = state.colors.clone();
        let theme = state.active_theme_id();
        let accent = state.active_accent();
        let accent2 = state.active_accent2();
        let ui_scale = state.ui_scale;
        {
            let mut ctx = self.make_ctx(
                &colors, theme, accent, accent2, ui_scale, draw, fonts, shaders, bitmaps, gpu,
                input,
            );
            view.render(&mut ctx, state);
        }
        self.pet_bubble = view;
    }

    pub fn render_anime(
        &mut self,
        state: &mut ShellState,
        draw: &DrawCtx,
        fonts: &mut FontRegistry,
        shaders: &mut ShaderRegistry,
        bitmaps: &mut BitmapCache,
        gpu: &GpuContext,
        input: &InputSnapshot,
    ) {
        let mut view = std::mem::take(&mut self.anime);
        let colors = state.colors.clone();
        let theme = state.active_theme_id();
        let accent = state.active_accent();
        let accent2 = state.active_accent2();
        let ui_scale = state.ui_scale;
        {
            let mut ctx = self.make_ctx(
                &colors, theme, accent, accent2, ui_scale, draw, fonts, shaders, bitmaps, gpu,
                input,
            );
            view.render(&mut ctx, state);
        }
        self.anime = view;
    }

    pub fn render_manga(
        &mut self,
        state: &mut ShellState,
        draw: &DrawCtx,
        fonts: &mut FontRegistry,
        shaders: &mut ShaderRegistry,
        bitmaps: &mut BitmapCache,
        gpu: &GpuContext,
        input: &InputSnapshot,
    ) {
        let mut view = std::mem::take(&mut self.manga);
        let colors = state.colors.clone();
        let theme = state.active_theme_id();
        let accent = state.active_accent();
        let accent2 = state.active_accent2();
        let ui_scale = state.ui_scale;
        {
            let mut ctx = self.make_ctx(
                &colors, theme, accent, accent2, ui_scale, draw, fonts, shaders, bitmaps, gpu,
                input,
            );
            view.render(&mut ctx, state);
        }
        self.manga = view;
    }

    pub fn render_novel(
        &mut self,
        state: &mut ShellState,
        draw: &DrawCtx,
        fonts: &mut FontRegistry,
        shaders: &mut ShaderRegistry,
        bitmaps: &mut BitmapCache,
        gpu: &GpuContext,
        input: &InputSnapshot,
    ) {
        let mut view = std::mem::take(&mut self.novel);
        let colors = state.colors.clone();
        let theme = state.active_theme_id();
        let accent = state.active_accent();
        let accent2 = state.active_accent2();
        let ui_scale = state.ui_scale;
        {
            let mut ctx = self.make_ctx(
                &colors, theme, accent, accent2, ui_scale, draw, fonts, shaders, bitmaps, gpu,
                input,
            );
            view.render(&mut ctx, state);
        }
        self.novel = view;
    }

    pub fn render_ollama(
        &mut self,
        state: &mut ShellState,
        draw: &DrawCtx,
        fonts: &mut FontRegistry,
        shaders: &mut ShaderRegistry,
        bitmaps: &mut BitmapCache,
        gpu: &GpuContext,
        input: &InputSnapshot,
    ) {
        let mut view = std::mem::take(&mut self.ollama);
        let colors = state.colors.clone();
        let theme = state.active_theme_id();
        let accent = state.active_accent();
        let accent2 = state.active_accent2();
        let ui_scale = state.ui_scale;
        {
            let mut ctx = self.make_ctx(
                &colors, theme, accent, accent2, ui_scale, draw, fonts, shaders, bitmaps, gpu,
                input,
            );
            view.render(&mut ctx, state);
        }
        self.ollama = view;
    }

    pub fn render_aikira(
        &mut self,
        state: &mut ShellState,
        draw: &DrawCtx,
        fonts: &mut FontRegistry,
        shaders: &mut ShaderRegistry,
        bitmaps: &mut BitmapCache,
        gpu: &GpuContext,
        input: &InputSnapshot,
    ) {
        let mut view = std::mem::take(&mut self.aikira);
        let colors = state.colors.clone();
        let theme = state.active_theme_id();
        let accent = state.active_accent();
        let accent2 = state.active_accent2();
        let ui_scale = state.ui_scale;
        {
            let mut ctx = self.make_ctx(
                &colors, theme, accent, accent2, ui_scale, draw, fonts, shaders, bitmaps, gpu,
                input,
            );
            view.render(&mut ctx, state);
        }
        self.aikira = view;
    }
}
