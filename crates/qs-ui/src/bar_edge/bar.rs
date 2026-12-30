//! Top/Bottom/Left/Right Bar (`Pills`, `Strip`, `Floating`, `Frame`), `BarFrame`,
//! all 13 bar widgets, drag-to-group/reorder/edge-dock, `OpeningConfig`, and procedural `BarPet`.

use crate::bar_edge::{apply_caps, format_rate, ClipGuard};
use crate::kit::{popout_chrome, theme_chrome, UiCtx};
use crate::shell_state::{PanelId, ShellAction, ShellState};
use qs_core::color::{Colors, Rgba};
use qs_core::config::{
    resolve_bar_palette, BarLayoutConfig, BarResolvedPalette, BarSettingsConfig, BarStyle,
    ScreenEdge, BAR_ALL_WIDGET_IDS,
};
use qs_core::pet::{now_ms, PetSpecies, PetState};
use qs_sys::media::MediaPlaybackStatus;
use qs_render::{
    draw_chrome_frame, FontWeight, Point, PopoutSide, Rect, TextAlign, TextWrap, TrimStyle,
};
use qs_themes::{strip_style, theme_for, StripStyleDef, ThemeId, TrimKind};
use std::time::Instant;
use windows::Win32::Graphics::Direct2D::Common::{
    D2D_SIZE_F, D2D1_FIGURE_BEGIN_FILLED, D2D1_FIGURE_BEGIN_HOLLOW, D2D1_FIGURE_END_CLOSED,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1_ARC_SEGMENT, D2D1_ARC_SIZE_SMALL, D2D1_ELLIPSE, D2D1_SWEEP_DIRECTION_CLOCKWISE,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BarSide {
    Left,
    Right,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AtomLoc {
    pub side: BarSide,
    pub island: usize,
    pub atom: usize,
}

#[derive(Debug, Clone)]
pub struct AtomHit {
    pub loc: AtomLoc,
    pub id: String,
    pub rect: Rect,
}

#[derive(Debug, Clone)]
pub struct IslandHit {
    pub side: BarSide,
    pub island: usize,
    pub rect: Rect,
}

#[derive(Debug, Clone)]
pub enum BarDragState {
    None,
    PendingAtom {
        loc: AtomLoc,
        id: String,
        start_x: f32,
        start_y: f32,
        panel: Option<PanelId>,
    },
    DraggingAtom {
        loc: AtomLoc,
        id: String,
        shift_island: bool,
    },
    DraggingEdge {
        start_edge: ScreenEdge,
        preview_edge: ScreenEdge,
    },
}

impl Default for BarDragState {
    fn default() -> Self {
        Self::None
    }
}

/// All 9 procedural poses supported by `BarPet` (Mochi).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum PetPose {
    #[default]
    Idle,
    Walk,
    Sit,
    Sleep,
    Dangle,
    Happy,
    Stretch,
    Groom,
    Alert,
}

impl PetPose {
    pub const ALL: [Self; 9] = [
        Self::Idle,
        Self::Walk,
        Self::Sit,
        Self::Sleep,
        Self::Dangle,
        Self::Happy,
        Self::Stretch,
        Self::Groom,
        Self::Alert,
    ];
}

/// Autonomous procedural bar companion sprite (`Cat`, `Fox`, `Bunny`) with 9 poses and
/// 17 theme costume accessories.
#[derive(Debug, Clone)]
pub struct BarPet {
    pub pos_norm: f32,
    pub facing_right: bool,
    pub pose: PetPose,
    pub pose_timer: f32,
    pub pose_duration: f32,
    pub blink_timer: f32,
    pub blink_left: f32,
    pub anim_time: f32,
    pub rng_state: u32,
}

impl Default for BarPet {
    fn default() -> Self {
        Self {
            pos_norm: 0.5,
            facing_right: true,
            pose: PetPose::Sit,
            pose_timer: 0.0,
            pose_duration: 4.5,
            blink_timer: 2.8,
            blink_left: 0.0,
            anim_time: 0.0,
            rng_state: 0x9E37_79B9,
        }
    }
}

impl BarPet {
    fn next_rand(&mut self) -> f32 {
        let mut x = self.rng_state;
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        self.rng_state = x;
        (x & 0xFFFF) as f32 / 65535.0
    }

    pub fn step(&mut self, pet: &PetState, edge: ScreenEdge, hour_24: u32, dt: f32) {
        if dt <= 0.0 {
            return;
        }
        let dt = dt.clamp(0.001, 0.5);
        self.anim_time += dt;

        // Blink timer
        if self.blink_left > 0.0 {
            self.blink_left = (self.blink_left - dt).max(0.0);
        } else {
            self.blink_timer -= dt;
            if self.blink_timer <= 0.0 {
                self.blink_left = 0.14;
                self.blink_timer = 2.2 + self.next_rand() * 3.8;
            }
        }

        let now = now_ms();
        let night_sleep = pet.sleep_at_night && (hour_24 >= 23 || hour_24 < 6);
        if pet.asleep || night_sleep {
            self.pose = PetPose::Sleep;
            return;
        }
        if pet.happy_until_ms > now && self.pose == PetPose::Happy {
            self.pose_timer += dt;
            if self.pose_timer < 2.2 {
                return;
            }
        }

        self.pose_timer += dt;
        if self.pose == PetPose::Walk {
            let dir = if self.facing_right { 1.0 } else { -1.0 };
            self.pos_norm += dir * 0.22 * dt;
            if self.pos_norm >= 0.86 {
                self.pos_norm = 0.86;
                self.facing_right = false;
            } else if self.pos_norm <= 0.14 {
                self.pos_norm = 0.14;
                self.facing_right = true;
            }
        }

        if self.pose_timer >= self.pose_duration {
            self.pose_timer = 0.0;
            let r = self.next_rand();
            self.pose = if r < 0.28 {
                if self.next_rand() > 0.5 {
                    self.facing_right = !self.facing_right;
                }
                self.pose_duration = 2.8 + self.next_rand() * 3.2;
                PetPose::Walk
            } else if r < 0.48 {
                self.pose_duration = 3.5 + self.next_rand() * 4.0;
                PetPose::Sit
            } else if r < 0.62 {
                self.pose_duration = 3.0 + self.next_rand() * 3.0;
                PetPose::Idle
            } else if r < 0.72 && edge == ScreenEdge::Top {
                self.pose_duration = 3.2 + self.next_rand() * 2.5;
                PetPose::Dangle
            } else if r < 0.82 {
                self.pose_duration = 1.8 + self.next_rand() * 1.4;
                PetPose::Stretch
            } else if r < 0.91 {
                self.pose_duration = 2.2 + self.next_rand() * 1.8;
                PetPose::Groom
            } else if r < 0.96 {
                self.pose_duration = 1.8 + self.next_rand() * 1.5;
                PetPose::Alert
            } else {
                self.pose_duration = 4.5 + self.next_rand() * 4.0;
                PetPose::Sleep
            };
        }
    }

    pub fn trigger_happy(&mut self) {
        self.pose = PetPose::Happy;
        self.pose_timer = 0.0;
        self.pose_duration = 2.4;
    }

    pub fn draw(
        &self,
        ctx: &mut UiCtx<'_>,
        rect: Rect,
        pet: &PetState,
        theme: ThemeId,
        edge: ScreenEdge,
        palette: &BarResolvedPalette,
    ) {
        let s = ctx.ui_scale;
        let (fur_main, fur_belly, ear_inner, nose_col) = pet_fur_palette(&pet.fur, ctx.accent);

        let cx = if edge.is_vertical() {
            rect.center().x
        } else {
            rect.x + rect.w * self.pos_norm.clamp(0.18, 0.82)
        };
        let cy = rect.center().y;
        let face = if self.facing_right { 1.0 } else { -1.0 };

        let bob = match self.pose {
            PetPose::Walk => (self.anim_time * 12.0).sin().abs() * -1.8 * s,
            PetPose::Happy => (self.anim_time * 14.0).sin().abs() * -3.5 * s,
            PetPose::Idle => (self.anim_time * 2.8).sin() * 0.6 * s,
            PetPose::Stretch => 1.5 * s,
            PetPose::Dangle => (self.anim_time * 4.0).sin() * 1.2 * s,
            _ => 0.0,
        };

        let unit = (rect.h.min(rect.w) * 0.34).clamp(7.0, 12.5 * s);
        let body_y = if self.pose == PetPose::Dangle {
            rect.bottom() - unit * 0.35 + bob
        } else if self.pose == PetPose::Sleep {
            cy + unit * 0.25
        } else {
            cy + unit * 0.12 + bob
        };

        // Tail
        let tail_sway = (self.anim_time * 4.2).sin() * unit * 0.32;
        let tail_start = Point::new(cx - face * unit * 0.72, body_y + unit * 0.12);
        let tail_ctrl = Point::new(cx - face * unit * 1.35, body_y - unit * 0.4 + tail_sway);
        let tail_end = match pet.species {
            PetSpecies::Bunny => Point::new(cx - face * unit * 0.92, body_y + unit * 0.02),
            _ => Point::new(cx - face * unit * 1.25, body_y - unit * 0.75 + tail_sway),
        };
        match pet.species {
            PetSpecies::Bunny => {
                ctx.draw.draw_circle(tail_end, unit * 0.28, fur_belly);
            }
            PetSpecies::Fox => {
                ctx.draw.draw_bezier(tail_start, tail_ctrl, tail_end, tail_end, fur_main, unit * 0.38);
                ctx.draw.draw_circle(tail_end, unit * 0.2, fur_belly);
            }
            PetSpecies::Cat => {
                ctx.draw.draw_bezier(tail_start, tail_ctrl, tail_end, tail_end, fur_main, unit * 0.22);
            }
        }

        // Body silhouette per pose
        let (body_w, body_h) = match self.pose {
            PetPose::Sleep => (unit * 1.15, unit * 0.65),
            PetPose::Stretch => (unit * 1.28, unit * 0.62),
            PetPose::Sit => (unit * 0.78, unit * 0.88),
            _ => (unit * 0.92, unit * 0.72),
        };
        let body_rect = Rect::new(
            cx - body_w,
            body_y - body_h * 0.65,
            body_w * 2.0,
            body_h * 1.35,
        );
        ctx.draw
            .fill_rounded_rect(body_rect, body_h * 0.7, body_h * 0.7, fur_main);

        // Belly patch
        let belly_rect = Rect::new(
            cx - body_w * 0.45,
            body_y - body_h * 0.2,
            body_w * 0.9,
            body_h * 0.72,
        );
        ctx.draw
            .fill_rounded_rect(belly_rect, body_h * 0.4, body_h * 0.4, fur_belly);

        // Paws
        let paw_y = body_rect.bottom() - unit * 0.08;
        match self.pose {
            PetPose::Walk => {
                let stride = (self.anim_time * 11.0).sin() * unit * 0.28;
                ctx.draw
                    .draw_circle(Point::new(cx - unit * 0.42 + stride, paw_y), unit * 0.17, fur_belly);
                ctx.draw
                    .draw_circle(Point::new(cx + unit * 0.42 - stride, paw_y), unit * 0.17, fur_belly);
            }
            PetPose::Dangle => {
                let swing = (self.anim_time * 5.0).sin() * unit * 0.22;
                ctx.draw.draw_line(
                    Point::new(cx - unit * 0.35, paw_y - unit * 0.1),
                    Point::new(cx - unit * 0.38 + swing, paw_y + unit * 0.55),
                    fur_main,
                    unit * 0.24,
                );
                ctx.draw.draw_line(
                    Point::new(cx + unit * 0.35, paw_y - unit * 0.1),
                    Point::new(cx + unit * 0.38 - swing, paw_y + unit * 0.55),
                    fur_main,
                    unit * 0.24,
                );
            }
            PetPose::Sleep => {}
            _ => {
                ctx.draw
                    .draw_circle(Point::new(cx - unit * 0.38, paw_y), unit * 0.16, fur_belly);
                ctx.draw
                    .draw_circle(Point::new(cx + unit * 0.38, paw_y), unit * 0.16, fur_belly);
            }
        }

        // Head
        let head_x = match self.pose {
            PetPose::Sleep => cx + face * unit * 0.36,
            PetPose::Stretch => cx + face * unit * 0.55,
            _ => cx + face * unit * 0.16,
        };
        let head_y = match self.pose {
            PetPose::Sleep => body_y - unit * 0.1,
            PetPose::Sit => body_y - unit * 0.72,
            _ => body_y - unit * 0.58,
        };
        let head_r = unit * 0.62;

        // Ears behind head
        draw_pet_ears(
            ctx,
            pet.species,
            Point::new(head_x, head_y),
            head_r,
            self.pose == PetPose::Alert,
            fur_main,
            ear_inner,
        );

        ctx.draw.draw_circle(Point::new(head_x, head_y), head_r, fur_main);

        // Grooming raised paw
        if self.pose == PetPose::Groom {
            let lick = (self.anim_time * 7.5).sin().abs() * unit * 0.18;
            ctx.draw.draw_circle(
                Point::new(head_x + face * head_r * 0.52, head_y + head_r * 0.35 - lick),
                unit * 0.18,
                fur_belly,
            );
        }

        // Eyes & expressions
        let eye_col = Rgba::from_rgb_u8(22, 20, 26);
        let eye_y = head_y - head_r * 0.08;
        let eye_dx = head_r * 0.36;
        let closed = self.pose == PetPose::Sleep || self.blink_left > 0.0;
        if closed {
            for sign in [-1.0, 1.0] {
                let ex = head_x + sign * eye_dx + face * head_r * 0.12;
                ctx.draw.draw_line(
                    Point::new(ex - head_r * 0.14, eye_y),
                    Point::new(ex + head_r * 0.14, eye_y),
                    eye_col,
                    1.3 * s,
                );
            }
        } else if self.pose == PetPose::Happy {
            for sign in [-1.0, 1.0] {
                let ex = head_x + sign * eye_dx + face * head_r * 0.12;
                ctx.draw.draw_arc(
                    Point::new(ex, eye_y + head_r * 0.06),
                    head_r * 0.16,
                    head_r * 0.14,
                    200.0,
                    140.0,
                    eye_col,
                    1.4 * s,
                );
            }
        } else {
            let eye_r = if self.pose == PetPose::Alert {
                head_r * 0.16
            } else {
                head_r * 0.13
            };
            for sign in [-1.0, 1.0] {
                let ex = head_x + sign * eye_dx + face * head_r * 0.12;
                ctx.draw.draw_circle(Point::new(ex, eye_y), eye_r, eye_col);
                ctx.draw.draw_circle(
                    Point::new(ex - eye_r * 0.3, eye_y - eye_r * 0.3),
                    eye_r * 0.35,
                    Rgba::WHITE,
                );
            }
        }

        // Cute nose & blush
        let nx = head_x + face * head_r * 0.18;
        ctx.draw
            .draw_circle(Point::new(nx, head_y + head_r * 0.18), head_r * 0.1, nose_col);
        ctx.draw.draw_circle(
            Point::new(nx - head_r * 0.42, head_y + head_r * 0.2),
            head_r * 0.14,
            nose_col.with_alpha(0.32),
        );
        ctx.draw.draw_circle(
            Point::new(nx + head_r * 0.42, head_y + head_r * 0.2),
            head_r * 0.14,
            nose_col.with_alpha(0.32),
        );

        // Theme costume accessory (all 17 desktop themes!)
        draw_pet_costume(
            ctx,
            Point::new(head_x, head_y),
            Point::new(cx, body_y),
            head_r,
            theme,
            ctx.accent,
            ctx.accent2,
            face,
            self.anim_time,
        );

        // Pose effects (Sleep Zzz, Happy heart, Alert !)
        let fam = ctx.font_ui().to_string();
        match self.pose {
            PetPose::Sleep => {
                let float_y = (self.anim_time * 2.0).sin() * 2.0 * s;
                let _ = ctx.draw.draw_text(
                    ctx.fonts,
                    "z",
                    Rect::new(head_x + head_r * 0.7, head_y - head_r * 1.4 + float_y, 16.0 * s, 14.0 * s),
                    &fam,
                    9.5 * s,
                    FontWeight::Bold,
                    true,
                    TextAlign::Center,
                    TextWrap::NoWrap,
                    palette.ink.with_alpha(0.8),
                );
            }
            PetPose::Happy => {
                let float_y = (self.anim_time * 5.0).sin().abs() * 3.0 * s;
                let _ = ctx.draw.draw_text(
                    ctx.fonts,
                    "♥",
                    Rect::new(head_x - 6.0 * s, head_y - head_r * 1.8 - float_y, 14.0 * s, 14.0 * s),
                    &fam,
                    10.0 * s,
                    FontWeight::Bold,
                    false,
                    TextAlign::Center,
                    TextWrap::NoWrap,
                    ctx.accent,
                );
            }
            PetPose::Alert => {
                let _ = ctx.draw.draw_text(
                    ctx.fonts,
                    "!",
                    Rect::new(head_x - 5.0 * s, head_y - head_r * 1.75, 12.0 * s, 14.0 * s),
                    &fam,
                    11.0 * s,
                    FontWeight::Black,
                    false,
                    TextAlign::Center,
                    TextWrap::NoWrap,
                    ctx.accent,
                );
            }
            _ => {}
        }
    }
}

fn pet_fur_palette(fur: &str, accent: Rgba) -> (Rgba, Rgba, Rgba, Rgba) {
    let ear_inner = Rgba::from_rgb_u8(244, 164, 184);
    let nose = Rgba::from_rgb_u8(232, 120, 146);
    match fur.trim().to_ascii_lowercase().as_str() {
        "cream" => (
            Rgba::from_rgb_u8(245, 232, 206),
            Rgba::from_rgb_u8(255, 249, 238),
            ear_inner,
            nose,
        ),
        "midnight" => (
            Rgba::from_rgb_u8(46, 48, 62),
            Rgba::from_rgb_u8(94, 98, 120),
            Rgba::from_rgb_u8(168, 112, 142),
            Rgba::from_rgb_u8(216, 130, 156),
        ),
        "sakura" => (
            Rgba::from_rgb_u8(246, 204, 218),
            Rgba::from_rgb_u8(255, 242, 246),
            Rgba::from_rgb_u8(226, 136, 166),
            nose,
        ),
        "calico" => (
            Rgba::from_rgb_u8(236, 178, 118),
            Rgba::from_rgb_u8(252, 248, 242),
            ear_inner,
            nose,
        ),
        "accent" => (
            accent,
            accent.lighter(1.35),
            ear_inner,
            nose,
        ),
        _ => (
            Rgba::from_rgb_u8(230, 148, 86),
            Rgba::from_rgb_u8(252, 238, 220),
            ear_inner,
            nose,
        ),
    }
}

fn draw_pet_ears(
    ctx: &UiCtx<'_>,
    species: PetSpecies,
    head: Point,
    r: f32,
    perked: bool,
    fur: Rgba,
    inner: Rgba,
) {
    let lift = if perked { 1.2 } else { 1.0 };
    match species {
        PetSpecies::Bunny => {
            for sign in [-1.0, 1.0] {
                let ear_w = r * 0.34;
                let ear_h = r * 1.12 * lift;
                let rect = Rect::new(
                    head.x + sign * r * 0.36 - ear_w * 0.5,
                    head.y - r * 0.68 - ear_h * 0.8,
                    ear_w,
                    ear_h,
                );
                ctx.draw.fill_rounded_rect(rect, ear_w * 0.5, ear_w * 0.5, fur);
                ctx.draw
                    .fill_rounded_rect(rect.inset(ear_w * 0.25, ear_h * 0.16), ear_w * 0.3, ear_w * 0.3, inner);
            }
        }
        PetSpecies::Fox => {
            for sign in [-1.0, 1.0] {
                let base_x = head.x + sign * r * 0.54;
                let pts = [
                    Point::new(base_x - sign * r * 0.25, head.y - r * 0.48),
                    Point::new(base_x + sign * r * 0.18, head.y - r * 1.38 * lift),
                    Point::new(base_x + sign * r * 0.34, head.y - r * 0.34),
                ];
                ctx.draw.fill_polygon(&pts, fur);
                let tip = [
                    Point::new(base_x + sign * r * 0.04, head.y - r * 1.05 * lift),
                    Point::new(base_x + sign * r * 0.18, head.y - r * 1.38 * lift),
                    Point::new(base_x + sign * r * 0.26, head.y - r * 0.96 * lift),
                ];
                ctx.draw.fill_polygon(&tip, Rgba::from_rgb_u8(36, 30, 32));
            }
        }
        PetSpecies::Cat => {
            for sign in [-1.0, 1.0] {
                let base_x = head.x + sign * r * 0.5;
                let pts = [
                    Point::new(base_x - sign * r * 0.25, head.y - r * 0.5),
                    Point::new(base_x + sign * r * 0.1, head.y - r * 1.18 * lift),
                    Point::new(base_x + sign * r * 0.32, head.y - r * 0.38),
                ];
                ctx.draw.fill_polygon(&pts, fur);
                let inner_pts = [
                    Point::new(base_x - sign * r * 0.12, head.y - r * 0.52),
                    Point::new(base_x + sign * r * 0.09, head.y - r * 0.98 * lift),
                    Point::new(base_x + sign * r * 0.22, head.y - r * 0.46),
                ];
                ctx.draw.fill_polygon(&inner_pts, inner);
            }
        }
    }
}

/// Renders one of the 17 distinct procedural theme costumes on Mochi (`BarPet`).
#[allow(clippy::too_many_arguments)]
fn draw_pet_costume(
    ctx: &UiCtx<'_>,
    head: Point,
    body: Point,
    r: f32,
    theme: ThemeId,
    accent: Rgba,
    accent2: Rgba,
    face: f32,
    anim_time: f32,
) {
    match theme {
        ThemeId::Plain => {}
        ThemeId::Hud => {
            // Arcade neon visor + antenna
            let visor = Rect::new(head.x - r * 0.55, head.y - r * 0.24, r * 1.1, r * 0.34);
            ctx.draw.fill_chamfered_rect(visor, r * 0.1, accent.with_alpha(0.75));
            ctx.draw.stroke_chamfered_rect(visor, r * 0.1, Rgba::WHITE.with_alpha(0.8), 1.0);
            ctx.draw.draw_line(
                Point::new(head.x - face * r * 0.45, head.y - r * 0.7),
                Point::new(head.x - face * r * 0.6, head.y - r * 1.35),
                accent,
                1.4,
            );
            ctx.draw.draw_circle(
                Point::new(head.x - face * r * 0.6, head.y - r * 1.38),
                r * 0.12,
                accent2,
            );
        }
        ThemeId::Terminal => {
            // Phosphor CRT glasses
            let gr = r * 0.22;
            for sign in [-1.0, 1.0] {
                let gx = head.x + sign * r * 0.36 + face * r * 0.1;
                let gy = head.y - r * 0.08;
                ctx.draw.stroke_rect(
                    Rect::new(gx - gr, gy - gr * 0.8, gr * 2.0, gr * 1.6),
                    accent,
                    1.3,
                );
            }
            ctx.draw.draw_line(
                Point::new(head.x - r * 0.1 + face * r * 0.1, head.y - r * 0.08),
                Point::new(head.x + r * 0.1 + face * r * 0.1, head.y - r * 0.08),
                accent,
                1.2,
            );
        }
        ThemeId::Cosmos => {
            // Glass astronaut helmet dome
            ctx.draw
                .stroke_circle(head, r * 1.24, accent.with_alpha(0.85), 1.4);
            ctx.draw.draw_arc(
                head,
                r * 1.08,
                r * 1.08,
                215.0,
                65.0,
                Rgba::WHITE.with_alpha(0.75),
                1.3,
            );
        }
        ThemeId::Zen => {
            // Bamboo leaf perched on top of head
            let p0 = Point::new(head.x - r * 0.1, head.y - r * 0.92);
            let p1 = Point::new(head.x + face * r * 0.65, head.y - r * 1.25);
            let leaf = [
                p0,
                Point::new(head.x + face * r * 0.3, head.y - r * 1.32),
                p1,
                Point::new(head.x + face * r * 0.28, head.y - r * 0.95),
            ];
            ctx.draw.fill_polygon(&leaf, accent);
        }
        ThemeId::Xianxia => {
            // Jade cultivation hairpin + flowing ribbon
            ctx.draw.draw_line(
                Point::new(head.x - r * 0.75, head.y - r * 0.82),
                Point::new(head.x + r * 0.75, head.y - r * 0.98),
                Rgba::from_rgb_u8(102, 206, 168),
                1.8,
            );
            ctx.draw.draw_circle(
                Point::new(head.x + r * 0.75, head.y - r * 0.98),
                r * 0.15,
                accent2,
            );
        }
        ThemeId::Cyberpunk => {
            // Dual-neon angular cyber visor
            let pts = [
                Point::new(head.x - r * 0.6, head.y - r * 0.28),
                Point::new(head.x + r * 0.72, head.y - r * 0.22),
                Point::new(head.x + r * 0.52, head.y + r * 0.08),
                Point::new(head.x - r * 0.45, head.y + r * 0.04),
            ];
            ctx.draw.fill_polygon(&pts, accent.with_alpha(0.75));
            ctx.draw.stroke_polygon(&pts, accent2, 1.2, true);
        }
        ThemeId::Wabisabi => {
            // Conical straw kasa hat with kintsugi gold band
            let hat = [
                Point::new(head.x - r * 1.35, head.y - r * 0.62),
                Point::new(head.x, head.y - r * 1.48),
                Point::new(head.x + r * 1.35, head.y - r * 0.62),
            ];
            ctx.draw.fill_polygon(&hat, Rgba::from_rgb_u8(204, 176, 124));
            ctx.draw.draw_line(
                Point::new(head.x - r * 0.7, head.y - r * 0.96),
                Point::new(head.x + r * 0.7, head.y - r * 0.96),
                accent,
                1.4,
            );
        }
        ThemeId::ArtDeco => {
            // Gilt top hat
            let brim = Rect::new(head.x - r * 0.85, head.y - r * 0.98, r * 1.7, r * 0.2);
            let crown = Rect::new(head.x - r * 0.52, head.y - r * 1.68, r * 1.04, r * 0.74);
            ctx.draw.fill_rect(crown, Rgba::from_rgb_u8(24, 22, 20));
            ctx.draw.fill_rect(
                Rect::new(crown.x, crown.bottom() - r * 0.22, crown.w, r * 0.16),
                accent,
            );
            ctx.draw.fill_rect(brim, Rgba::from_rgb_u8(24, 22, 20));
            ctx.draw.stroke_rect(crown, accent, 0.9);
        }
        ThemeId::Gothic => {
            // Pointed cathedral velvet cap & jewel choker
            let mitre = [
                Point::new(head.x - r * 0.58, head.y - r * 0.82),
                Point::new(head.x, head.y - r * 1.72),
                Point::new(head.x + r * 0.58, head.y - r * 0.82),
            ];
            ctx.draw.fill_polygon(&mitre, accent2.darker(1.6));
            ctx.draw.stroke_polygon(&mitre, accent, 1.1, true);
            ctx.draw.draw_circle(Point::new(head.x, body.y - r * 0.08), r * 0.14, accent);
        }
        ThemeId::Newspaper => {
            // Folded paper press boat hat
            let hat = [
                Point::new(head.x - r * 0.95, head.y - r * 0.72),
                Point::new(head.x - r * 0.55, head.y - r * 1.38),
                Point::new(head.x, head.y - r * 1.18),
                Point::new(head.x + r * 0.55, head.y - r * 1.38),
                Point::new(head.x + r * 0.95, head.y - r * 0.72),
            ];
            ctx.draw.fill_polygon(&hat, Rgba::from_rgb_u8(236, 229, 212));
            ctx.draw.stroke_polygon(&hat, Rgba::from_rgb_u8(40, 38, 34), 1.0, true);
        }
        ThemeId::Wasteland => {
            // Brass aviator/welder goggles on forehead
            ctx.draw.draw_line(
                Point::new(head.x - r * 0.82, head.y - r * 0.52),
                Point::new(head.x + r * 0.82, head.y - r * 0.52),
                Rgba::from_rgb_u8(88, 66, 44),
                2.2,
            );
            for sign in [-1.0, 1.0] {
                let p = Point::new(head.x + sign * r * 0.34, head.y - r * 0.54);
                ctx.draw.draw_circle(p, r * 0.26, accent2);
                ctx.draw.stroke_circle(p, r * 0.26, accent, 1.2);
            }
        }
        ThemeId::Observatory => {
            // Brass monocle + starry astronomer cap
            let mx = head.x + face * r * 0.4;
            let my = head.y - r * 0.08;
            ctx.draw.stroke_circle(Point::new(mx, my), r * 0.24, accent, 1.3);
            let cap = [
                Point::new(head.x - r * 0.65, head.y - r * 0.78),
                Point::new(head.x - face * r * 0.2, head.y - r * 1.66),
                Point::new(head.x + r * 0.65, head.y - r * 0.78),
            ];
            ctx.draw.fill_polygon(&cap, accent2);
            ctx.draw.draw_circle(Point::new(head.x, head.y - r * 1.12), r * 0.12, accent);
        }
        ThemeId::Abyss => {
            // Diving helmet collar + bioluminescent lure antenna
            ctx.draw
                .stroke_circle(head, r * 1.18, Rgba::from_rgb_u8(168, 134, 72), 2.2);
            let lure_tip = Point::new(
                head.x + face * r * 0.75,
                head.y - r * 1.32 + (anim_time * 3.0).sin() * r * 0.1,
            );
            ctx.draw.draw_bezier(
                Point::new(head.x, head.y - r * 0.9),
                Point::new(head.x + face * r * 0.5, head.y - r * 1.65),
                lure_tip,
                lure_tip,
                accent2,
                1.4,
            );
            ctx.draw.draw_circle(lure_tip, r * 0.18, accent);
        }
        ThemeId::Devaloka => {
            // Temple gold mukut crown + marigold garland dots
            let crown = [
                Point::new(head.x - r * 0.55, head.y - r * 0.78),
                Point::new(head.x - r * 0.28, head.y - r * 1.25),
                Point::new(head.x, head.y - r * 1.52),
                Point::new(head.x + r * 0.28, head.y - r * 1.25),
                Point::new(head.x + r * 0.55, head.y - r * 0.78),
            ];
            ctx.draw.fill_polygon(&crown, accent);
            ctx.draw.draw_circle(Point::new(head.x, head.y - r * 0.5), r * 0.1, accent2);
        }
        ThemeId::Siege => {
            // Steel knight helm + heraldic plume
            let helm = Rect::new(head.x - r * 0.75, head.y - r * 1.05, r * 1.5, r * 0.52);
            ctx.draw
                .fill_rounded_rect(helm, r * 0.35, r * 0.35, Rgba::from_rgb_u8(152, 160, 172));
            let plume = [
                Point::new(head.x - face * r * 0.15, head.y - r * 1.08),
                Point::new(head.x - face * r * 0.95, head.y - r * 1.52),
                Point::new(head.x - face * r * 0.65, head.y - r * 0.92),
            ];
            ctx.draw.fill_polygon(&plume, accent);
        }
        ThemeId::Sekiro => {
            // Shinobi fluttering crimson scarf + straw jingasa hat
            let scarf_wave = (anim_time * 6.0).sin() * r * 0.22;
            ctx.draw.draw_line(
                Point::new(head.x - r * 0.5, body.y - r * 0.12),
                Point::new(head.x + r * 0.5, body.y - r * 0.12),
                accent,
                r * 0.32,
            );
            ctx.draw.draw_line(
                Point::new(head.x - face * r * 0.45, body.y - r * 0.1),
                Point::new(head.x - face * r * 1.35, body.y + r * 0.1 + scarf_wave),
                accent,
                r * 0.24,
            );
            let jingasa = [
                Point::new(head.x - r * 1.28, head.y - r * 0.68),
                Point::new(head.x, head.y - r * 1.36),
                Point::new(head.x + r * 1.28, head.y - r * 0.68),
            ];
            ctx.draw.fill_polygon(&jingasa, Rgba::from_rgb_u8(146, 120, 82));
        }
        ThemeId::Grimoire => {
            // Crooked witch hat with glowing moon sigil
            let brim = [
                Point::new(head.x - r * 1.15, head.y - r * 0.72),
                Point::new(head.x + r * 1.15, head.y - r * 0.72),
                Point::new(head.x + r * 0.85, head.y - r * 0.86),
                Point::new(head.x - r * 0.85, head.y - r * 0.86),
            ];
            let cone = [
                Point::new(head.x - r * 0.65, head.y - r * 0.84),
                Point::new(head.x - face * r * 0.45, head.y - r * 1.85),
                Point::new(head.x + r * 0.65, head.y - r * 0.84),
            ];
            let hat_col = Rgba::from_rgb_u8(34, 24, 42);
            ctx.draw.fill_polygon(&cone, hat_col);
            ctx.draw.fill_polygon(&brim, hat_col);
            ctx.draw.draw_line(
                Point::new(head.x - r * 0.56, head.y - r * 0.92),
                Point::new(head.x + r * 0.56, head.y - r * 0.92),
                accent,
                1.6,
            );
        }
    }
}

/// Interactive Bar renderer + layout / drag / opening state.
#[derive(Debug, Default)]
pub struct BarView {
    pub atom_hits: Vec<AtomHit>,
    pub island_hits: Vec<IslandHit>,
    pub drag: BarDragState,
    pub hovered_atom: Option<(String, f64)>,
    pub hover_opened_panel: Option<PanelId>,
    pub left_bar_since: Option<f64>,
    pub marquee_offset: f32,
    pub marquee_track: String,
    pub pet: BarPet,
    pub pet_anim_accum: f32,
    pub last_bar_rect: Rect,
}

impl BarView {
    fn has_active_widget(state: &ShellState, id: &str) -> bool {
        state.bar_settings.shown(id)
            && (state.bar_layout.left.iter().any(|g| g.iter().any(|w| w == id))
                || state.bar_layout.right.iter().any(|g| g.iter().any(|w| w == id)))
    }

    /// Returns `true` only when 60 FPS continuous bar animation is genuinely required
    /// (active drag, scrolling media ticker, or happy pet excitement).
    pub fn is_actively_animating(&self, state: &ShellState) -> bool {
        let minimal = state.edge_line.enabled && state.edge_line.minimal;
        if minimal {
            return false;
        }
        let has_playing_media = state.media.as_ref().is_some_and(|m| !m.title.is_empty());
        let media_scrolling = Self::has_active_widget(state, "media")
            && has_playing_media
            && (state.bar_settings.overflow == "always"
                || (state.bar_settings.overflow == "hover"
                    && self.hovered_atom.as_ref().is_some_and(|(id, _)| id == "media")));
        let pet_happy = Self::has_active_widget(state, "pet") && self.pet.pose == PetPose::Happy;
        media_scrolling || !matches!(self.drag, BarDragState::None) || pet_happy
    }

    /// Recommended idle sleep interval (ms) matching `BarPet`'s current pose cadence.
    pub fn idle_wait_ms(&self, state: &ShellState) -> u32 {
        let minimal = state.edge_line.enabled && state.edge_line.minimal;
        if minimal || !Self::has_active_widget(state, "pet") {
            return 1000;
        }
        if matches!(
            self.pet.pose,
            PetPose::Walk | PetPose::Happy | PetPose::Stretch | PetPose::Groom | PetPose::Alert
        ) || self.pet.blink_left > 0.0
        {
            100
        } else {
            450
        }
    }

    pub fn step(&mut self, state: &ShellState, dt: f32) -> bool {
        let minimal = state.edge_line.enabled && state.edge_line.minimal;
        if minimal {
            return false;
        }
        let pet_on_bar = Self::has_active_widget(state, "pet");
        let prev_pose = self.pet.pose;
        let prev_blink = self.pet.blink_left > 0.0;
        if pet_on_bar {
            self.pet.step(&state.pet, state.bar_layout.edge, state.now_local.hour, dt);
        }
        if self.is_actively_animating(state) {
            self.pet_anim_accum = 0.0;
            return true;
        }
        if !pet_on_bar {
            return false;
        }
        if self.pet.pose != prev_pose || (self.pet.blink_left > 0.0) != prev_blink {
            self.pet_anim_accum = 0.0;
            return true;
        }
        let active_motion = matches!(
            self.pet.pose,
            PetPose::Walk | PetPose::Stretch | PetPose::Groom | PetPose::Alert
        ) || self.pet.blink_left > 0.0;
        let cadence = if active_motion { 0.095 } else { 0.45 };
        self.pet_anim_accum += dt.max(0.0);
        if self.pet_anim_accum >= cadence {
            self.pet_anim_accum = 0.0;
            true
        } else {
            false
        }
    }

    pub fn render(&mut self, ctx: &mut UiCtx<'_>, state: &mut ShellState) {
        if state.edge_line.enabled && state.edge_line.minimal {
            self.atom_hits.clear();
            self.island_hits.clear();
            self.last_bar_rect = Rect::ZERO;
            return;
        }

        let bar_r = crate::bar_edge::bar_rect(state);
        self.last_bar_rect = bar_r;
        if bar_r.w <= 1.0 || bar_r.h <= 1.0 {
            return;
        }

        let theme_id = state.active_theme_id();
        let theme_def = theme_for(theme_id);
        let strip_st = strip_style(theme_def.bar.shape);
        let palette = resolve_bar_palette(&state.colors, state.active_accent(), &state.bar_settings);
        let edge = state.bar_layout.edge;
        let vertical = edge.is_vertical();
        let scale = ctx.ui_scale;
        let style = state.bar_settings.style;

        // 1. Draw bar surface for Strip, Floating, or Frame
        self.draw_bar_surface(ctx, bar_r, edge, style, &state.bar_settings, strip_st, theme_id, &palette);

        // 2. Compute layout rectangles for left (or top) and right (or bottom) islands
        self.atom_hits.clear();
        self.island_hits.clear();

        let pad_main = if style == BarStyle::Floating {
            8.0 * scale
        } else {
            6.0 * scale
        };
        let pad_cross = 3.0 * scale;
        let island_gap = 6.0 * scale;
        let atom_gap = if state.bar_settings.is_flat() { 2.0 * scale } else { 3.0 * scale };

        let content_rect = bar_r.inset(
            if vertical { pad_cross } else { pad_main },
            if vertical { pad_main } else { pad_cross },
        );

        let left_islands = filter_visible_islands(&state.bar_layout.left, &state.bar_settings, &state.pet);
        let right_islands = filter_visible_islands(&state.bar_layout.right, &state.bar_settings, &state.pet);

        let left_rects = self.measure_side_islands(
            ctx,
            state,
            &left_islands,
            BarSide::Left,
            content_rect,
            vertical,
            island_gap,
            atom_gap,
            false,
        );
        let right_rects = self.measure_side_islands(
            ctx,
            state,
            &right_islands,
            BarSide::Right,
            content_rect,
            vertical,
            island_gap,
            atom_gap,
            true,
        );

        // 3. Draw islands & widgets
        for island in left_rects.into_iter().chain(right_rects.into_iter()) {
            self.island_hits.push(IslandHit {
                side: island.side,
                island: island.island_idx,
                rect: island.rect,
            });
            self.draw_island_container(
                ctx,
                island.rect,
                style,
                &state.bar_settings,
                theme_id,
                &palette,
            );
            for (idx, atom) in island.atoms.iter().enumerate() {
                if idx > 0 && (state.bar_settings.is_flat() || island.atoms.len() > 1) {
                    if vertical {
                        ctx.draw.draw_line(
                            Point::new(atom.rect.x + 5.0 * scale, atom.rect.y - atom_gap * 0.5),
                            Point::new(atom.rect.right() - 5.0 * scale, atom.rect.y - atom_gap * 0.5),
                            palette.divider,
                            1.0,
                        );
                    } else {
                        ctx.draw.draw_line(
                            Point::new(atom.rect.x - atom_gap * 0.5, atom.rect.y + 6.0 * scale),
                            Point::new(atom.rect.x - atom_gap * 0.5, atom.rect.bottom() - 6.0 * scale),
                            palette.divider,
                            1.0,
                        );
                    }
                }
                self.atom_hits.push(atom.clone());
                self.draw_atom(ctx, state, atom, &palette, vertical, theme_id);
            }
        }

        // 4. Handle drag, click, hover opening, and wheel interactions
        self.handle_interactions(ctx, state, bar_r, &palette);
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_bar_surface(
        &self,
        ctx: &UiCtx<'_>,
        bar_r: Rect,
        edge: ScreenEdge,
        style: BarStyle,
        settings: &BarSettingsConfig,
        strip_st: &'static StripStyleDef,
        theme_id: ThemeId,
        palette: &BarResolvedPalette,
    ) {
        let theme_def = theme_for(theme_id);
        let border_col = if settings.outline {
            palette.outline
        } else if theme_def.bar.border > 0 {
            theme_def.border_color(&Colors::default()).with_alpha(palette.fill.a).max_or(palette.outline)
        } else {
            Rgba::TRANSPARENT
        };
        let border_actual = if settings.outline {
            palette.outline
        } else if theme_def.bar.border > 0 {
            palette.outline
        } else {
            Rgba::TRANSPARENT
        };

        match style {
            BarStyle::Pills => {}
            BarStyle::Strip | BarStyle::Frame => {
                ctx.draw.fill_rect(bar_r, palette.fill);
                if border_actual.a > 0.01 {
                    draw_inner_edge_line(ctx, bar_r, edge, border_actual, 1.0);
                }
                draw_strip_edge_trim(ctx, bar_r, edge, strip_st.trim, palette.glyph);
            }
            BarStyle::Floating => {
                let thick = if edge.is_vertical() { bar_r.w } else { bar_r.h };
                let ends = strip_st.ends(&theme_def.bar, thick.round() as i32, true);
                if strip_st.uneven {
                    draw_variable_rounded_rect(
                        ctx,
                        bar_r,
                        ends,
                        palette.fill,
                        border_actual,
                        if border_actual.a > 0.01 { 1.0 } else { 0.0 },
                    );
                } else {
                    let mut chrome = theme_chrome(theme_id, &Colors::default(), palette.fill, ends[0]);
                    chrome.border = border_actual;
                    chrome.border_width = if border_actual.a > 0.01 { 1.0 } else { 0.0 };
                    chrome.accent = palette.glyph;
                    chrome.shadow_alpha = 0.22;
                    if border_actual.a <= 0.01 {
                        chrome.trim = TrimStyle::None;
                    }
                    let _ = draw_chrome_frame(ctx.draw, bar_r, &chrome);
                }
            }
        }
        let _ = border_col;
    }

    fn draw_island_container(
        &self,
        ctx: &UiCtx<'_>,
        rect: Rect,
        style: BarStyle,
        settings: &BarSettingsConfig,
        theme_id: ThemeId,
        palette: &BarResolvedPalette,
    ) {
        let theme_def = theme_for(theme_id);
        let hovered = ctx.input.hovered(rect);
        if style == BarStyle::Pills {
            let h = rect.h.min(rect.w);
            let r = theme_def.radius(12.0 * ctx.ui_scale, h);
            let fill = if hovered {
                palette.group.tint(palette.wash)
            } else {
                palette.group
            };
            let mut chrome = theme_chrome(theme_id, &Colors::default(), fill, r);
            let has_border = settings.outline || theme_def.bar.border > 0;
            chrome.border = if has_border {
                palette.outline
            } else {
                Rgba::TRANSPARENT
            };
            chrome.border_width = if has_border { 1.0 } else { 0.0 };
            chrome.accent = palette.glyph;
            chrome.shadow_alpha = 0.16;
            if !has_border && chrome.trim == TrimStyle::Solid {
                chrome.trim = TrimStyle::None;
            }
            let _ = draw_chrome_frame(ctx.draw, rect, &chrome);
        } else if hovered {
            let r = theme_def.radius(8.0 * ctx.ui_scale, rect.h.min(rect.w));
            ctx.draw.fill_rounded_rect(rect, r, r, palette.wash);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn measure_side_islands(
        &self,
        ctx: &mut UiCtx<'_>,
        state: &ShellState,
        islands: &[(usize, Vec<String>)],
        side: BarSide,
        bounds: Rect,
        vertical: bool,
        island_gap: f32,
        atom_gap: f32,
        align_end: bool,
    ) -> Vec<MeasuredIsland> {
        let scale = ctx.ui_scale;
        let pad_x = if vertical { 2.0 * scale } else { 6.0 * scale };
        let pad_y = if vertical { 5.0 * scale } else { 2.0 * scale };

        let mut measured: Vec<(usize, Vec<(String, usize, f32)>, f32)> = Vec::new();
        let mut total_main = 0.0f32;

        for (island_idx, atom_ids) in islands {
            let mut atom_sizes = Vec::with_capacity(atom_ids.len());
            let mut inner_main = 0.0f32;
            for (atom_idx, id) in atom_ids.iter().enumerate() {
                let sz = self.measure_atom_extent(ctx, state, id, vertical);
                if atom_idx > 0 {
                    inner_main += atom_gap;
                }
                inner_main += sz;
                atom_sizes.push((id.clone(), atom_idx, sz));
            }
            let island_main = inner_main + if vertical { pad_y * 2.0 } else { pad_x * 2.0 };
            if !measured.is_empty() {
                total_main += island_gap;
            }
            total_main += island_main;
            measured.push((*island_idx, atom_sizes, island_main));
        }

        let mut cursor = if vertical {
            if align_end {
                (bounds.bottom() - total_main).max(bounds.y)
            } else {
                bounds.y
            }
        } else if align_end {
            (bounds.right() - total_main).max(bounds.x)
        } else {
            bounds.x
        };

        let mut out = Vec::with_capacity(measured.len());
        for (island_idx, atoms, island_main) in measured {
            let rect = if vertical {
                Rect::new(bounds.x, cursor, bounds.w, island_main)
            } else {
                Rect::new(cursor, bounds.y, island_main, bounds.h)
            };
            let mut inner_cur = if vertical { rect.y + pad_y } else { rect.x + pad_x };
            let mut hit_atoms = Vec::with_capacity(atoms.len());
            for (idx, (id, orig_atom_idx, sz)) in atoms.into_iter().enumerate() {
                if idx > 0 {
                    inner_cur += atom_gap;
                }
                let atom_rect = if vertical {
                    Rect::new(rect.x + pad_x, inner_cur, (rect.w - pad_x * 2.0).max(8.0), sz)
                } else {
                    Rect::new(inner_cur, rect.y + pad_y, sz, (rect.h - pad_y * 2.0).max(8.0))
                };
                hit_atoms.push(AtomHit {
                    loc: AtomLoc {
                        side,
                        island: island_idx,
                        atom: orig_atom_idx,
                    },
                    id,
                    rect: atom_rect,
                });
                inner_cur += sz;
            }
            out.push(MeasuredIsland {
                side,
                island_idx,
                rect,
                atoms: hit_atoms,
            });
            cursor += island_main + island_gap;
        }
        out
    }

    fn measure_atom_extent(
        &self,
        ctx: &mut UiCtx<'_>,
        state: &ShellState,
        id: &str,
        vertical: bool,
    ) -> f32 {
        let s = ctx.ui_scale;
        if let Some(w) = state.bar_settings.resolved_width(id) {
            if !vertical {
                return (w as f32 * s).min(state.screen_w * 0.28);
            }
        }
        if vertical {
            return match id {
                "media" => 56.0 * s,
                "pet" => 44.0 * s,
                "clock" => 42.0 * s,
                "tray" => 40.0 * s,
                "settings" | "updates" | "bluetooth" => 30.0 * s,
                _ => 34.0 * s,
            };
        }

        let fam = bar_font_family(ctx);
        let fsize = bar_font_size(ctx);
        let label = self.atom_short_label(state, id);
        let text_w = if label.is_empty() {
            0.0
        } else {
            ctx.draw
                .measure_text(
                    ctx.fonts,
                    &label,
                    &fam,
                    fsize,
                    FontWeight::Medium,
                    false,
                    300.0 * s,
                    32.0 * s,
                    TextWrap::NoWrap,
                )
                .map(|m| m.width_including_trailing_whitespace)
                .unwrap_or(label.len() as f32 * 7.0 * s)
        };

        match id {
            "settings" => 26.0 * s,
            "pet" => 84.0 * s,
            "tray" => 66.0 * s,
            "media" => 190.0 * s,
            "clock" => (text_w + 18.0 * s).max(54.0 * s),
            _ if label.is_empty() => 28.0 * s,
            _ => (24.0 * s + text_w + 10.0 * s).max(46.0 * s),
        }
    }

    fn atom_short_label(&self, state: &ShellState, id: &str) -> String {
        match id {
            "cpu" => format!("{:.0}%", state.vitals.cpu_percent),
            "battery" => {
                if state.battery.present {
                    format!("{}%", state.battery.percentage)
                } else {
                    "AC".to_string()
                }
            }
            "clock" => format!("{:02}:{:02}", state.now_local.hour, state.now_local.minute),
            "bluetooth" => {
                let conn = state.bt_devices.iter().filter(|d| d.connected).count();
                if conn > 0 {
                    format!("{conn}")
                } else {
                    String::new()
                }
            }
            "network" => {
                if let Some(net) = state.wifi_networks.iter().find(|n| n.connected) {
                    if net.ssid.chars().count() > 10 {
                        format!("{}…", net.ssid.chars().take(9).collect::<String>())
                    } else {
                        net.ssid.clone()
                    }
                } else {
                    format_rate(state.throughput.rx_bytes_per_sec)
                }
            }
            "volume" => {
                if state.audio.muted {
                    "MUTE".to_string()
                } else {
                    format!("{:.0}%", (state.audio.volume * 100.0).round())
                }
            }
            "temp" => match state.vitals.temp_celsius {
                Some(t) => format!("{t:.0}°"),
                None => "--°".to_string(),
            },
            "memory" => format!("{:.0}%", state.vitals.ram_percent),
            "updates" => {
                let n = state.winget_updates.len();
                if n > 0 { format!("{n}") } else { String::new() }
            }
            "settings" => String::new(),
            "media" => match &state.media {
                Some(m) if !m.title.is_empty() => {
                    if m.artist.is_empty() {
                        m.title.clone()
                    } else {
                        format!("{} — {}", m.title, m.artist)
                    }
                }
                _ => "No media".to_string(),
            },
            _ => String::new(),
        }
    }

    fn draw_atom(
        &mut self,
        ctx: &mut UiCtx<'_>,
        state: &ShellState,
        atom: &AtomHit,
        palette: &BarResolvedPalette,
        vertical: bool,
        theme_id: ThemeId,
    ) {
        let s = ctx.ui_scale;
        let r = atom.rect;
        let hovered = ctx.input.hovered(r);
        let active_panel = widget_panel_for(&atom.id).is_some_and(|p| state.is_open(p));

        if hovered || active_panel {
            let bg = if active_panel {
                palette.lit
            } else {
                palette.wash
            };
            let corner_r = theme_for(theme_id).radius(7.0 * s, r.h.min(r.w));
            ctx.draw.fill_rounded_rect(r, corner_r, corner_r, bg);
        }

        let icon_col = if active_panel {
            palette.highlight
        } else if atom.id == "temp" && state.vitals.temp_celsius.is_some_and(|t| t >= 80.0) {
            ctx.colors.role("error")
        } else {
            palette.glyph
        };
        let text_col = if active_panel {
            palette.highlight
        } else {
            palette.ink
        };

        // Special interactive widgets: Pet, Tray, Media
        match atom.id.as_str() {
            "pet" => {
                self.pet
                    .draw(ctx, r, &state.pet, theme_id, state.bar_layout.edge, palette);
                if !state.pet_bubble_text.is_empty()
                    && state.pet_bubble_until.is_some_and(|u| u > Instant::now())
                {
                    let bw = (state.pet_bubble_text.len() as f32 * 6.8 * s + 16.0 * s).clamp(52.0, 180.0);
                    let by = if state.bar_layout.edge == ScreenEdge::Bottom {
                        r.y - 28.0 * s
                    } else {
                        r.bottom() + 4.0 * s
                    };
                    let br = Rect::new((r.center().x - bw * 0.5).max(8.0), by, bw, 24.0 * s);
                    let side = match state.bar_layout.edge {
                        ScreenEdge::Top => PopoutSide::Top,
                        ScreenEdge::Bottom => PopoutSide::Bottom,
                        ScreenEdge::Left => PopoutSide::Left,
                        ScreenEdge::Right => PopoutSide::Right,
                    };
                    let pop = popout_chrome(theme_id, ctx.colors, side, palette.fill.set_alpha(0.95), 8.0, 6.0);
                    let _ = draw_chrome_frame(ctx.draw, br, &pop);
                    let fam = ctx.font_ui().to_string();
                    let _ = ctx.draw.draw_text(
                        ctx.fonts,
                        &state.pet_bubble_text,
                        br.inset(6.0, 2.0),
                        &fam,
                        10.5 * s,
                        FontWeight::Medium,
                        false,
                        TextAlign::Center,
                        TextWrap::NoWrap,
                        palette.ink,
                    );
                }
                return;
            }
            "tray" => {
                self.draw_tray_atom(ctx, state, r, palette, vertical);
                return;
            }
            "media" => {
                self.draw_media_atom(ctx, state, r, palette, vertical, hovered);
                return;
            }
            _ => {}
        }

        let icon = widget_icon(&atom.id, state);
        let raw_label = self.atom_short_label(state, &atom.id);
        let label = apply_caps(&raw_label, theme_for(theme_id).bar.caps);
        let fam = bar_font_family(ctx);
        let fsize = bar_font_size(ctx);

        if label.is_empty() {
            let _ = ctx.draw.draw_icon(ctx.fonts, icon, r, 16.0 * s, icon_col);
            if atom.id == "updates" && !state.winget_updates.is_empty() {
                ctx.draw.draw_circle(
                    Point::new(r.right() - 6.0 * s, r.y + 7.0 * s),
                    3.0 * s,
                    palette.highlight,
                );
            }
            return;
        }

        if vertical {
            let icon_r = Rect::new(r.x, r.y + 2.0 * s, r.w, r.h * 0.48);
            let txt_r = Rect::new(r.x, r.y + r.h * 0.46, r.w, r.h * 0.5);
            let _ = ctx.draw.draw_icon(ctx.fonts, icon, icon_r, 14.0 * s, icon_col);
            let _ = ctx.draw.draw_text(
                ctx.fonts,
                &label,
                txt_r,
                &fam,
                (fsize - 2.0).max(9.0),
                FontWeight::Medium,
                false,
                TextAlign::Center,
                TextWrap::NoWrap,
                text_col,
            );
        } else {
            let icon_w = 20.0 * s;
            let icon_r = Rect::new(r.x + 3.0 * s, r.y, icon_w, r.h);
            let txt_r = Rect::new(
                r.x + icon_w + 3.0 * s,
                r.y,
                (r.w - icon_w - 6.0 * s).max(4.0),
                r.h,
            );
            let _ = ctx.draw.draw_icon(ctx.fonts, icon, icon_r, 15.0 * s, icon_col);
            let _ = ctx.draw.draw_text(
                ctx.fonts,
                &label,
                txt_r,
                &fam,
                fsize,
                FontWeight::Medium,
                false,
                TextAlign::CenterLeft,
                TextWrap::NoWrap,
                text_col,
            );
        }
    }

    fn draw_tray_atom(
        &self,
        ctx: &mut UiCtx<'_>,
        state: &ShellState,
        r: Rect,
        palette: &BarResolvedPalette,
        vertical: bool,
    ) {
        let s = ctx.ui_scale;
        let items: [(&str, bool, Rgba); 4] = [
            (
                "videocam",
                state.recording_active,
                Rgba::from_rgb_u8(239, 68, 68),
            ),
            (
                if state.notifications_cfg.dnd { "notifications_off" } else { "notifications" },
                state.notifications_cfg.dnd || !state.system_notifications.is_empty(),
                palette.highlight,
            ),
            (
                "nightlight",
                state.night_light_cfg.enabled,
                Rgba::from_rgb_u8(245, 188, 92),
            ),
            ("widgets", !state.windows.is_empty(), palette.glyph),
        ];

        if vertical {
            let cell_h = r.h / 2.0;
            let cell_w = r.w / 2.0;
            for (idx, (ic, lit, col)) in items.iter().enumerate() {
                let gx = (idx % 2) as f32;
                let gy = (idx / 2) as f32;
                let cell = Rect::new(r.x + gx * cell_w, r.y + gy * cell_h, cell_w, cell_h);
                let c = if *lit { *col } else { palette.ink.with_alpha(0.45) };
                let _ = ctx.draw.draw_icon(ctx.fonts, ic, cell, 12.0 * s, c);
            }
        } else {
            let cell_w = r.w / items.len() as f32;
            for (idx, (ic, lit, col)) in items.iter().enumerate() {
                let cell = Rect::new(r.x + idx as f32 * cell_w, r.y, cell_w, r.h);
                let c = if *lit { *col } else { palette.ink.with_alpha(0.45) };
                let _ = ctx.draw.draw_icon(ctx.fonts, ic, cell, 13.5 * s, c);
            }
        }
    }

    fn draw_media_atom(
        &mut self,
        ctx: &mut UiCtx<'_>,
        state: &ShellState,
        r: Rect,
        palette: &BarResolvedPalette,
        vertical: bool,
        hovered: bool,
    ) {
        let s = ctx.ui_scale;
        let playing = state
            .media
            .as_ref()
            .is_some_and(|m| m.status == MediaPlaybackStatus::Playing);

        if vertical {
            let icon_r = Rect::new(r.x, r.y + 4.0 * s, r.w, 22.0 * s);
            let _ = ctx.draw.draw_icon(
                ctx.fonts,
                if playing { "music_note" } else { "audiotrack" },
                icon_r,
                16.0 * s,
                if playing { palette.highlight } else { palette.glyph },
            );
            let state_txt = if playing { "PLAY" } else { "IDLE" };
            let fam = bar_font_family(ctx);
            let _ = ctx.draw.draw_text(
                ctx.fonts,
                state_txt,
                Rect::new(r.x, r.y + 26.0 * s, r.w, 20.0 * s),
                &fam,
                9.5 * s,
                FontWeight::Bold,
                false,
                TextAlign::Center,
                TextWrap::NoWrap,
                palette.ink,
            );
            return;
        }

        let icon_r = Rect::new(r.x + 4.0 * s, r.y, 20.0 * s, r.h);
        let _ = ctx.draw.draw_icon(
            ctx.fonts,
            if playing { "music_note" } else { "audiotrack" },
            icon_r,
            15.0 * s,
            if playing { palette.highlight } else { palette.glyph },
        );

        let text_area = Rect::new(
            r.x + 26.0 * s,
            r.y,
            (r.w - 32.0 * s).max(16.0),
            r.h,
        );
        let track_str = apply_caps(&self.atom_short_label(state, "media"), theme_for(state.active_theme_id()).bar.caps);
        if self.marquee_track != track_str {
            self.marquee_track = track_str.clone();
            self.marquee_offset = 0.0;
        }

        let fam = bar_font_family(ctx);
        let fsize = bar_font_size(ctx);
        let text_w = ctx
            .draw
            .measure_text(
                ctx.fonts,
                &track_str,
                &fam,
                fsize,
                FontWeight::Medium,
                false,
                2000.0,
                text_area.h,
                TextWrap::NoWrap,
            )
            .map(|m| m.width_including_trailing_whitespace)
            .unwrap_or(0.0);

        let should_scroll = text_w > text_area.w
            && match state.bar_settings.overflow.as_str() {
                "always" => true,
                "hover" => hovered,
                _ => false,
            };

        let gap = 36.0 * s;
        if should_scroll {
            let cycle = text_w + gap;
            self.marquee_offset = (self.marquee_offset + state.bar_settings.scroll_px_per_sec() * ctx.input.dt) % cycle;
        } else {
            self.marquee_offset = 0.0;
        }

        let _clip = ClipGuard::push(ctx.draw, text_area);
        let x0 = text_area.x - self.marquee_offset;
        let _ = ctx.draw.draw_text(
            ctx.fonts,
            &track_str,
            Rect::new(x0, text_area.y, text_w.max(text_area.w) + 8.0, text_area.h),
            &fam,
            fsize,
            FontWeight::Medium,
            false,
            TextAlign::CenterLeft,
            TextWrap::NoWrap,
            palette.ink,
        );
        if should_scroll {
            let x1 = x0 + text_w + gap;
            if x1 < text_area.right() {
                let _ = ctx.draw.draw_text(
                    ctx.fonts,
                    &track_str,
                    Rect::new(x1, text_area.y, text_w + 8.0, text_area.h),
                    &fam,
                    fsize,
                    FontWeight::Medium,
                    false,
                    TextAlign::CenterLeft,
                    TextWrap::NoWrap,
                    palette.ink,
                );
            }
        }
    }

    fn handle_interactions(
        &mut self,
        ctx: &mut UiCtx<'_>,
        state: &mut ShellState,
        bar_r: Rect,
        palette: &BarResolvedPalette,
    ) {
        let s = ctx.ui_scale;
        let mx = ctx.input.mouse_x;
        let my = ctx.input.mouse_y;
        let hovered_atom_hit = self.atom_hits.iter().find(|a| a.rect.contains(Point::new(mx, my))).cloned();

        // Scroll wheel quick actions on volume & media
        if ctx.input.wheel_delta.abs() > 0.001 {
            if let Some(hit) = &hovered_atom_hit {
                if hit.id == "volume" {
                    let step = ctx.input.wheel_delta * 0.05;
                    let next = (state.audio.volume + step).clamp(0.0, 1.5);
                    state.actions.push(ShellAction::SetVolume(next));
                } else if hit.id == "media" {
                    if ctx.input.wheel_delta > 0.0 {
                        let _ = qs_sys::media::MediaController::next();
                    } else {
                        let _ = qs_sys::media::MediaController::previous();
                    }
                }
            }
        }

        // Right-click actions
        if ctx.input.right_pressed {
            if let Some(hit) = &hovered_atom_hit {
                match hit.id.as_str() {
                    "pet" => state.actions.push(ShellAction::TogglePanel(PanelId::PetHub)),
                    "volume" => state.actions.push(ShellAction::ToggleMute),
                    "battery" => state.actions.push(ShellAction::CyclePowerProfile),
                    "media" => {
                        let _ = qs_sys::media::MediaController::toggle_play_pause();
                    }
                    "settings" => state.actions.push(ShellAction::TogglePanel(PanelId::ControlCenter)),
                    _ => {}
                }
            }
        }

        // OpeningConfig hover opening
        if state.opening.bar == "hover" && matches!(self.drag, BarDragState::None) {
            if let Some(hit) = &hovered_atom_hit {
                self.left_bar_since = None;
                let same = self.hovered_atom.as_ref().is_some_and(|(id, _)| id == &hit.id);
                let entered_at = if same {
                    self.hovered_atom.as_ref().map(|(_, t)| *t).unwrap_or(ctx.input.now_secs)
                } else {
                    self.hovered_atom = Some((hit.id.clone(), ctx.input.now_secs));
                    ctx.input.now_secs
                };
                if ((ctx.input.now_secs - entered_at) * 1000.0) >= state.opening.bar_delay as f64 {
                    if let Some(panel) = widget_panel_for(&hit.id) {
                        if !state.is_open(panel) {
                            state.actions.push(ShellAction::OpenPanel(panel));
                            self.hover_opened_panel = Some(panel);
                        }
                    }
                }
            } else {
                self.hovered_atom = None;
                if state.opening.close_on_leave && !bar_r.contains(Point::new(mx, my)) {
                    if let Some(panel) = self.hover_opened_panel {
                        let since = self.left_bar_since.get_or_insert(ctx.input.now_secs);
                        if ((ctx.input.now_secs - *since) * 1000.0) >= state.opening.close_delay as f64 {
                            state.actions.push(ShellAction::ClosePanel(panel));
                            self.hover_opened_panel = None;
                            self.left_bar_since = None;
                        }
                    }
                } else {
                    self.left_bar_since = None;
                }
            }
        } else {
            self.hovered_atom = hovered_atom_hit.as_ref().map(|h| (h.id.clone(), ctx.input.now_secs));
        }

        // Left mouse press -> start pending atom drag or empty bar stretch edge drag
        if ctx.input.left_pressed {
            if let Some(hit) = &hovered_atom_hit {
                self.drag = BarDragState::PendingAtom {
                    loc: hit.loc,
                    id: hit.id.clone(),
                    start_x: mx,
                    start_y: my,
                    panel: widget_panel_for(&hit.id),
                };
            } else if bar_r.contains(Point::new(mx, my)) {
                self.drag = BarDragState::DraggingEdge {
                    start_edge: state.bar_layout.edge,
                    preview_edge: state.bar_layout.edge,
                };
            }
        }

        // Active drag updates & drop finalization
        let mut next_drag = None;
        match &mut self.drag {
            BarDragState::None => {}
            BarDragState::PendingAtom {
                loc,
                id,
                start_x,
                start_y,
                panel,
            } => {
                let dist = (mx - *start_x).hypot(my - *start_y);
                if dist >= 6.0 * s && ctx.input.left_down {
                    next_drag = Some(BarDragState::DraggingAtom {
                        loc: *loc,
                        id: id.clone(),
                        shift_island: ctx.input.shift,
                    });
                } else if ctx.input.left_released || !ctx.input.left_down {
                    if id == "pet" {
                        if state.pet.pat() {
                            self.pet.trigger_happy();
                            state.pet_bubble_text = format!("{} ♥", state.pet.bond_title());
                            state.pet_bubble_until = Some(Instant::now() + std::time::Duration::from_secs(3));
                            state.actions.push(ShellAction::SavePet);
                        } else {
                            state.actions.push(ShellAction::TogglePanel(PanelId::PetHub));
                        }
                    } else if let Some(p) = *panel {
                        state.actions.push(ShellAction::TogglePanel(p));
                    }
                    next_drag = Some(BarDragState::None);
                }
            }
            BarDragState::DraggingAtom {
                loc,
                id,
                shift_island,
            } => {
                // Draw floating ghost pill & target indicator
                let ghost = Rect::new(mx - 36.0 * s, my - 14.0 * s, 72.0 * s, 28.0 * s);
                ctx.draw.fill_rounded_rect(ghost, 8.0 * s, 8.0 * s, palette.fill.set_alpha(0.9));
                ctx.draw.stroke_rounded_rect(ghost, 8.0 * s, 8.0 * s, palette.highlight, 1.5);
                let _ = ctx.draw.draw_icon(ctx.fonts, widget_icon(id, state), ghost, 15.0 * s, palette.highlight);

                let target_atom = self
                    .atom_hits
                    .iter()
                    .find(|a| a.rect.contains(Point::new(mx, my)) && a.loc != *loc);
                if let Some(t) = target_atom {
                    ctx.draw.stroke_rounded_rect(t.rect.inset(-2.0, -2.0), 6.0 * s, 6.0 * s, palette.highlight, 2.0);
                }

                if ctx.input.left_released || !ctx.input.left_down {
                    let changed = if *shift_island {
                        let dst_side = side_from_point(mx, my, state.screen_w, state.screen_h, state.bar_layout.edge);
                        let insert_idx = island_insert_index(&self.island_hits, dst_side, mx, my, state.bar_layout.edge.is_vertical());
                        reorder_island(&mut state.bar_layout, loc.side, loc.island, dst_side, insert_idx)
                    } else if let Some(target) = target_atom {
                        group_atom(&mut state.bar_layout, *loc, target.loc.side, target.loc.island, target.loc.atom)
                    } else if bar_r.contains(Point::new(mx, my)) {
                        let dst_side = side_from_point(mx, my, state.screen_w, state.screen_h, state.bar_layout.edge);
                        let insert_idx = island_insert_index(&self.island_hits, dst_side, mx, my, state.bar_layout.edge.is_vertical());
                        move_atom_to_new_island(&mut state.bar_layout, *loc, dst_side, insert_idx)
                    } else {
                        false
                    };
                    if changed {
                        state.bar_layout.ensure_settings();
                        state.actions.push(ShellAction::SaveBarLayout);
                    }
                    next_drag = Some(BarDragState::None);
                }
            }
            BarDragState::DraggingEdge {
                start_edge,
                preview_edge,
            } => {
                *preview_edge = edge_from_cursor(mx, my, state.screen_w, state.screen_h);
                let prev_r = preview_edge_rect(*preview_edge, state.screen_w, state.screen_h, 42.0 * s);
                ctx.draw.fill_rect(prev_r, palette.highlight.with_alpha(0.24));
                ctx.draw.stroke_rect(prev_r, palette.highlight, 2.0);
                if ctx.input.left_released || !ctx.input.left_down {
                    if *preview_edge != *start_edge {
                        state.actions.push(ShellAction::SetBarEdge(*preview_edge));
                    }
                    next_drag = Some(BarDragState::None);
                }
            }
        }
        if let Some(nd) = next_drag {
            self.drag = nd;
        }
    }
}

struct MeasuredIsland {
    side: BarSide,
    island_idx: usize,
    rect: Rect,
    atoms: Vec<AtomHit>,
}

fn filter_visible_islands(
    side: &[Vec<String>],
    settings: &BarSettingsConfig,
    pet: &PetState,
) -> Vec<(usize, Vec<String>)> {
    side.iter()
        .enumerate()
        .filter_map(|(idx, atoms)| {
            let visible: Vec<String> = atoms
                .iter()
                .filter(|id| {
                    let known_or_valid = BAR_ALL_WIDGET_IDS.contains(&id.as_str());
                    if !known_or_valid || !settings.shown(id) {
                        return false;
                    }
                    if id.as_str() == "pet" && !pet.shown {
                        return false;
                    }
                    true
                })
                .cloned()
                .collect();
            if visible.is_empty() {
                None
            } else {
                Some((idx, visible))
            }
        })
        .collect()
}

pub fn widget_panel_for(id: &str) -> Option<PanelId> {
    match id {
        "cpu" | "temp" | "memory" => Some(PanelId::System),
        "battery" | "volume" | "tray" => Some(PanelId::ControlCenter),
        "clock" => Some(PanelId::Calendar),
        "bluetooth" => Some(PanelId::NetworkBluetooth),
        "network" => Some(PanelId::NetworkWifi),
        "updates" => Some(PanelId::Updates),
        "settings" => Some(PanelId::Customizer),
        "media" => Some(PanelId::Media),
        "pet" => Some(PanelId::PetHub),
        _ => None,
    }
}

pub fn widget_icon(id: &str, state: &ShellState) -> &'static str {
    match id {
        "cpu" => "speed",
        "battery" => {
            if state.battery.charging {
                "battery_charging_full"
            } else {
                "battery_full"
            }
        }
        "clock" => "schedule",
        "bluetooth" => "bluetooth",
        "network" => {
            if state.airplane_mode {
                "wifi_off"
            } else {
                "wifi"
            }
        }
        "volume" => {
            if state.audio.muted || state.audio.volume <= 0.01 {
                "volume_off"
            } else if state.audio.volume < 0.45 {
                "volume_down"
            } else {
                "volume_up"
            }
        }
        "temp" => "thermostat",
        "memory" => "memory",
        "updates" => "system_update",
        "settings" => "settings",
        "media" => "music_note",
        "tray" => "widgets",
        "pet" => "pets",
        _ => "widgets",
    }
}

fn bar_font_family(ctx: &UiCtx<'_>) -> String {
    if !ctx.theme_def.bar.font.is_empty() {
        ctx.theme_def.bar.font.to_string()
    } else {
        ctx.font_ui().to_string()
    }
}

fn bar_font_size(ctx: &UiCtx<'_>) -> f32 {
    ((12.5 + ctx.theme_def.bar.size_delta as f32).clamp(9.5, 16.0)) * ctx.ui_scale
}

/// Groups an atom (`src`) into an existing target island `(dst_side, dst_island)` near `dst_atom`.
pub fn group_atom(
    layout: &mut BarLayoutConfig,
    src: AtomLoc,
    dst_side: BarSide,
    dst_island: usize,
    dst_atom: usize,
) -> bool {
    if src.side == dst_side && src.island == dst_island && src.atom == dst_atom {
        return false;
    }
    let old_len = side_vec(layout, src.side).len();
    let removed = remove_atom_at(layout, src);
    let Some(atom_id) = removed else {
        return false;
    };
    let removed_whole_island = side_vec(layout, src.side).len() < old_len;
    let adjusted_dst_island = if removed_whole_island && src.side == dst_side && src.island < dst_island {
        dst_island.saturating_sub(1)
    } else {
        dst_island
    };

    let target_list = side_vec_mut(layout, dst_side);
    if target_list.is_empty() {
        target_list.push(vec![atom_id]);
        return true;
    }
    let idx = adjusted_dst_island.min(target_list.len() - 1);
    let pos = if !removed_whole_island && src.side == dst_side && src.island == idx && src.atom < dst_atom {
        dst_atom.min(target_list[idx].len())
    } else {
        (dst_atom + 1).min(target_list[idx].len())
    };
    target_list[idx].insert(pos, atom_id);
    true
}

/// Extracts an atom (`src`) and inserts it as a brand new singleton island at `dst_island_insert`.
pub fn move_atom_to_new_island(
    layout: &mut BarLayoutConfig,
    src: AtomLoc,
    dst_side: BarSide,
    dst_island_insert: usize,
) -> bool {
    let old_len = side_vec(layout, src.side).len();
    let Some(atom_id) = remove_atom_at(layout, src) else {
        return false;
    };
    let removed_whole_island = side_vec(layout, src.side).len() < old_len;
    let mut insert_at = dst_island_insert;
    if removed_whole_island && src.side == dst_side && src.island < insert_at {
        insert_at = insert_at.saturating_sub(1);
    }
    let target_list = side_vec_mut(layout, dst_side);
    let clamped = insert_at.min(target_list.len());
    target_list.insert(clamped, vec![atom_id]);
    true
}

/// Reorders a whole island (`src_side`, `src_island`) to `(dst_side, dst_island_insert)`.
pub fn reorder_island(
    layout: &mut BarLayoutConfig,
    src_side: BarSide,
    src_island: usize,
    dst_side: BarSide,
    dst_island_insert: usize,
) -> bool {
    let src_list = side_vec_mut(layout, src_side);
    if src_island >= src_list.len() {
        return false;
    }
    let island = src_list.remove(src_island);
    let mut insert_at = dst_island_insert;
    if src_side == dst_side && src_island < insert_at {
        insert_at = insert_at.saturating_sub(1);
    }
    let dst_list = side_vec_mut(layout, dst_side);
    let clamped = insert_at.min(dst_list.len());
    dst_list.insert(clamped, island);
    true
}

fn side_vec(layout: &BarLayoutConfig, side: BarSide) -> &Vec<Vec<String>> {
    match side {
        BarSide::Left => &layout.left,
        BarSide::Right => &layout.right,
    }
}

fn side_vec_mut(layout: &mut BarLayoutConfig, side: BarSide) -> &mut Vec<Vec<String>> {
    match side {
        BarSide::Left => &mut layout.left,
        BarSide::Right => &mut layout.right,
    }
}

fn remove_atom_at(layout: &mut BarLayoutConfig, loc: AtomLoc) -> Option<String> {
    let list = side_vec_mut(layout, loc.side);
    let island = list.get_mut(loc.island)?;
    if loc.atom >= island.len() {
        return None;
    }
    let id = island.remove(loc.atom);
    if island.is_empty() {
        list.remove(loc.island);
    }
    Some(id)
}

fn side_from_point(x: f32, y: f32, sw: f32, sh: f32, edge: ScreenEdge) -> BarSide {
    if edge.is_vertical() {
        if y < sh * 0.5 { BarSide::Left } else { BarSide::Right }
    } else if x < sw * 0.5 {
        BarSide::Left
    } else {
        BarSide::Right
    }
}

fn island_insert_index(
    hits: &[IslandHit],
    side: BarSide,
    x: f32,
    y: f32,
    vertical: bool,
) -> usize {
    let mut count = 0usize;
    for h in hits.iter().filter(|h| h.side == side) {
        let mid = if vertical { h.rect.center().y } else { h.rect.center().x };
        let pos = if vertical { y } else { x };
        if pos > mid {
            count += 1;
        }
    }
    count
}

/// Maps cursor position `(x, y)` inside screen `(sw, sh)` to the nearest `ScreenEdge`.
pub fn edge_from_cursor(x: f32, y: f32, sw: f32, sh: f32) -> ScreenEdge {
    let sw = sw.max(1.0);
    let sh = sh.max(1.0);
    let d_top = (y / sh).clamp(0.0, 1.0);
    let d_bottom = ((sh - y) / sh).clamp(0.0, 1.0);
    let d_left = (x / sw).clamp(0.0, 1.0);
    let d_right = ((sw - x) / sw).clamp(0.0, 1.0);

    let mut best = (d_top, ScreenEdge::Top);
    for cand in [
        (d_bottom, ScreenEdge::Bottom),
        (d_left, ScreenEdge::Left),
        (d_right, ScreenEdge::Right),
    ] {
        if cand.0 < best.0 {
            best = cand;
        }
    }
    best.1
}

fn preview_edge_rect(edge: ScreenEdge, sw: f32, sh: f32, size: f32) -> Rect {
    match edge {
        ScreenEdge::Top => Rect::new(0.0, 0.0, sw, size),
        ScreenEdge::Bottom => Rect::new(0.0, sh - size, sw, size),
        ScreenEdge::Left => Rect::new(0.0, 0.0, size, sh),
        ScreenEdge::Right => Rect::new(sw - size, 0.0, size, sh),
    }
}

/// Renders the `BarFrame` bands (`Far`, `Start`, `End`) around the screen when `BarStyle::Frame`.
pub fn render_bar_frame(ctx: &mut UiCtx<'_>, state: &ShellState) {
    if !state.bar_settings.is_framed() || (state.edge_line.enabled && state.edge_line.minimal) {
        return;
    }
    let theme_id = state.active_theme_id();
    let theme_def = theme_for(theme_id);
    let strip_st = strip_style(theme_def.bar.shape);
    let palette = resolve_bar_palette(&state.colors, state.active_accent(), &state.bar_settings);
    let edge = state.bar_layout.edge;
    let bar_size = (42.0 * ctx.ui_scale).round() as i32;
    let frame_w = (state.bar_settings.frame_width as f32 * ctx.ui_scale).round() as i32;

    for role in [
        qs_themes::FramePieceRole::Far,
        qs_themes::FramePieceRole::Start,
        qs_themes::FramePieceRole::End,
    ] {
        let piece = strip_st.frame_piece(role, edge, bar_size, frame_w, true);
        let fr = strip_st.frame_rect(&piece, edge, state.screen_w, state.screen_h);
        // Only paint the solid outer band thickness (`frame_w`) plus any trim overhang
        let draw_rect = match piece.edge {
            ScreenEdge::Top => Rect::new(fr.x, fr.y, fr.w, frame_w as f32),
            ScreenEdge::Bottom => Rect::new(fr.x, state.screen_h - frame_w as f32, fr.w, frame_w as f32),
            ScreenEdge::Left => Rect::new(fr.x, fr.y, frame_w as f32, fr.h),
            ScreenEdge::Right => Rect::new(state.screen_w - frame_w as f32, fr.y, frame_w as f32, fr.h),
        };
        ctx.draw.fill_rect(draw_rect, palette.fill);
        if state.bar_settings.outline || theme_def.bar.border > 0 {
            draw_inner_edge_line(ctx, draw_rect, piece.edge, palette.outline, 1.0);
        }
        draw_strip_edge_trim(ctx, draw_rect, piece.edge, strip_st.trim, palette.glyph);
    }
}

fn draw_inner_edge_line(ctx: &UiCtx<'_>, r: Rect, edge: ScreenEdge, col: Rgba, w: f32) {
    match edge {
        ScreenEdge::Top => ctx.draw.draw_line(Point::new(r.x, r.bottom()), Point::new(r.right(), r.bottom()), col, w),
        ScreenEdge::Bottom => ctx.draw.draw_line(Point::new(r.x, r.y), Point::new(r.right(), r.y), col, w),
        ScreenEdge::Left => ctx.draw.draw_line(Point::new(r.right(), r.y), Point::new(r.right(), r.bottom()), col, w),
        ScreenEdge::Right => ctx.draw.draw_line(Point::new(r.x, r.y), Point::new(r.x, r.bottom()), col, w),
    }
}

fn draw_strip_edge_trim(
    ctx: &UiCtx<'_>,
    r: Rect,
    edge: ScreenEdge,
    trim: TrimKind,
    accent: Rgba,
) {
    let s = ctx.ui_scale;
    match trim {
        TrimKind::None => {}
        TrimKind::Lume => {
            draw_inner_edge_line(ctx, r, edge, accent.with_alpha(0.72), 1.8 * s);
        }
        TrimKind::Rules => {
            draw_inner_edge_line(ctx, r, edge, accent.with_alpha(0.75), 1.2 * s);
            let inner = match edge {
                ScreenEdge::Top => r.offset(0.0, -3.0 * s),
                ScreenEdge::Bottom => r.offset(0.0, 3.0 * s),
                ScreenEdge::Left => r.offset(-3.0 * s, 0.0),
                ScreenEdge::Right => r.offset(3.0 * s, 0.0),
            };
            draw_inner_edge_line(ctx, inner, edge, accent.with_alpha(0.45), 0.9 * s);
        }
        TrimKind::Merlons => {
            let tooth = 10.0 * s;
            let depth = 4.0 * s;
            if edge.is_vertical() {
                let mut y = r.y + 8.0 * s;
                while y + tooth < r.bottom() - 8.0 * s {
                    let mx = if edge == ScreenEdge::Left { r.right() } else { r.x - depth };
                    ctx.draw.fill_rect(Rect::new(mx, y, depth, tooth * 0.55), accent.with_alpha(0.55));
                    y += tooth;
                }
            } else {
                let mut x = r.x + 8.0 * s;
                while x + tooth < r.right() - 8.0 * s {
                    let my = if edge == ScreenEdge::Top { r.bottom() } else { r.y - depth };
                    ctx.draw.fill_rect(Rect::new(x, my, tooth * 0.55, depth), accent.with_alpha(0.55));
                    x += tooth;
                }
            }
        }
        TrimKind::Thorns => {
            let step = 18.0 * s;
            if !edge.is_vertical() {
                let mut x = r.x + 12.0 * s;
                let base_y = if edge == ScreenEdge::Top { r.bottom() } else { r.y };
                let dir = if edge == ScreenEdge::Top { 1.0 } else { -1.0 };
                while x < r.right() - 12.0 * s {
                    let pts = [
                        Point::new(x - 3.0 * s, base_y),
                        Point::new(x + 2.0 * s, base_y + dir * 4.0 * s),
                        Point::new(x + 3.0 * s, base_y),
                    ];
                    ctx.draw.fill_polygon(&pts, accent.with_alpha(0.6));
                    x += step;
                }
            }
        }
        TrimKind::Ticks => {
            let step = 12.0 * s;
            if !edge.is_vertical() {
                let mut x = r.x + 10.0 * s;
                let base_y = if edge == ScreenEdge::Top { r.bottom() } else { r.y };
                let dir = if edge == ScreenEdge::Top { -1.0 } else { 1.0 };
                while x < r.right() - 10.0 * s {
                    ctx.draw.draw_line(
                        Point::new(x, base_y),
                        Point::new(x, base_y + dir * 3.5 * s),
                        accent.with_alpha(0.5),
                        1.0,
                    );
                    x += step;
                }
            }
        }
        _ => {
            draw_inner_edge_line(ctx, r, edge, accent.with_alpha(0.35), 1.0);
        }
    }
}

fn draw_variable_rounded_rect(
    ctx: &UiCtx<'_>,
    r: Rect,
    radii: [f32; 4],
    fill: Rgba,
    stroke: Rgba,
    stroke_w: f32,
) {
    let max_r = (r.w * 0.5).min(r.h * 0.5);
    let r0 = radii[0].clamp(0.0, max_r);
    let r1 = radii[1].clamp(0.0, max_r);
    let r2 = radii[2].clamp(0.0, max_r);
    let r3 = radii[3].clamp(0.0, max_r);

    let pt = |x: f32, y: f32| {
        let mut p = D2D1_ELLIPSE::default().point;
        p.X = x;
        p.Y = y;
        p
    };
    let arc = |x: f32, y: f32, rad: f32| D2D1_ARC_SEGMENT {
        point: pt(x, y),
        size: D2D_SIZE_F { width: rad, height: rad },
        rotationAngle: 0.0,
        sweepDirection: D2D1_SWEEP_DIRECTION_CLOCKWISE,
        arcSize: D2D1_ARC_SIZE_SMALL,
    };

    let build = |filled: bool| -> Option<windows::Win32::Graphics::Direct2D::ID2D1PathGeometry> {
        let path = unsafe { ctx.draw.factory().CreatePathGeometry().ok()? };
        let sink = unsafe { path.Open().ok()? };
        let begin = if filled {
            D2D1_FIGURE_BEGIN_FILLED
        } else {
            D2D1_FIGURE_BEGIN_HOLLOW
        };
        unsafe {
            sink.BeginFigure(pt(r.x + r0, r.y), begin);
            sink.AddLine(pt(r.right() - r1, r.y));
            if r1 > 0.5 {
                sink.AddArc(&arc(r.right(), r.y + r1, r1));
            }
            sink.AddLine(pt(r.right(), r.bottom() - r2));
            if r2 > 0.5 {
                sink.AddArc(&arc(r.right() - r2, r.bottom(), r2));
            }
            sink.AddLine(pt(r.x + r3, r.bottom()));
            if r3 > 0.5 {
                sink.AddArc(&arc(r.x, r.bottom() - r3, r3));
            }
            sink.AddLine(pt(r.x, r.y + r0));
            if r0 > 0.5 {
                sink.AddArc(&arc(r.x + r0, r.y, r0));
            }
            sink.EndFigure(D2D1_FIGURE_END_CLOSED);
            sink.Close().ok()?;
        }
        Some(path.into())
    };

    if let Some(geom) = build(true) {
        ctx.draw.fill_geometry(&geom, fill);
    }
    if stroke_w > 0.0 && stroke.a > 0.01 {
        if let Some(geom) = build(false) {
            ctx.draw.stroke_geometry(&geom, stroke, stroke_w, true);
        }
    }
}

trait AlphaHelper {
    fn max_or(self, other: Self) -> Self;
}
impl AlphaHelper for Rgba {
    fn max_or(self, other: Self) -> Self {
        if self.a > 0.01 { self } else { other }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use qs_core::config::BarLayoutConfig;

    #[test]
    fn group_and_reorder_bar_atoms_preserves_order_and_cleans_empty_islands() {
        let mut layout = BarLayoutConfig::default();
        // Move "cpu" (Left, 0, 0) into "battery" island (Left, 1, 0)
        let ok = group_atom(
            &mut layout,
            AtomLoc { side: BarSide::Left, island: 0, atom: 0 },
            BarSide::Left,
            1,
            0,
        );
        assert!(ok);
        // Empty island 0 removed, so island 0 now contains ["battery", "cpu"]
        assert_eq!(layout.left[0], vec!["battery".to_string(), "cpu".to_string()]);
        assert_eq!(layout.left.len(), 3);

        // Extract "cpu" (Left, 0, 1) into a new island on Right side at index 0
        let ok2 = move_atom_to_new_island(
            &mut layout,
            AtomLoc { side: BarSide::Left, island: 0, atom: 1 },
            BarSide::Right,
            0,
        );
        assert!(ok2);
        assert_eq!(layout.left[0], vec!["battery".to_string()]);
        assert_eq!(layout.right[0], vec!["cpu".to_string()]);

        // Reorder Right island 0 ("cpu") to end of Right
        let right_len = layout.right.len();
        assert!(reorder_island(&mut layout, BarSide::Right, 0, BarSide::Right, right_len));
        assert_eq!(layout.right.last().unwrap(), &vec!["cpu".to_string()]);
    }

    #[test]
    fn edge_from_cursor_picks_nearest_screen_edge() {
        assert_eq!(edge_from_cursor(500.0, 12.0, 1366.0, 768.0), ScreenEdge::Top);
        assert_eq!(edge_from_cursor(500.0, 755.0, 1366.0, 768.0), ScreenEdge::Bottom);
        assert_eq!(edge_from_cursor(14.0, 400.0, 1366.0, 768.0), ScreenEdge::Left);
        assert_eq!(edge_from_cursor(1350.0, 400.0, 1366.0, 768.0), ScreenEdge::Right);
    }

    #[test]
    fn pet_poses_and_palette_resolve_for_all_themes() {
        assert_eq!(PetPose::ALL.len(), 9);
        assert_eq!(ThemeId::THEMES.len(), 17);
        let colors = Colors::default();
        let mut settings = BarSettingsConfig::default();
        settings.tone = "vivid".into();
        let pal = resolve_bar_palette(&colors, Rgba::from_rgb_u8(208, 188, 254), &settings);
        assert!(pal.ink.wcag_contrast(pal.fill.set_alpha(1.0)) >= 3.0);
    }
}
