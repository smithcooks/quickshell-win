//! Strip bar surface shapes, panel fillets, screen-frame geometry, and SVG path tracing.
//!
//! Ported from `quickshell/services/StripShape.qml` (GPL-3.0-or-later).

use crate::themes::BarLook;
use qs_core::config::ScreenEdge;
use serde::{Deserialize, Serialize};
use std::fmt::Write as _;

/// All 18 bar strip shapes used by `DesktopTheme` and `StripShape`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum StripShapeId {
    #[default]
    Round,
    Pill,
    Soft,
    Pebble,
    Seal,
    Lume,
    Zari,
    Scale,
    Plate,
    Cusp,
    Chamfer,
    Neon,
    Posture,
    Deco,
    Square,
    Print,
    Crenel,
    Thorn,
}

impl StripShapeId {
    pub const ALL: [Self; 18] = [
        Self::Round,
        Self::Pill,
        Self::Soft,
        Self::Pebble,
        Self::Seal,
        Self::Lume,
        Self::Zari,
        Self::Scale,
        Self::Plate,
        Self::Cusp,
        Self::Chamfer,
        Self::Neon,
        Self::Posture,
        Self::Deco,
        Self::Square,
        Self::Print,
        Self::Crenel,
        Self::Thorn,
    ];

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Round => "round",
            Self::Pill => "pill",
            Self::Soft => "soft",
            Self::Pebble => "pebble",
            Self::Seal => "seal",
            Self::Lume => "lume",
            Self::Zari => "zari",
            Self::Scale => "scale",
            Self::Plate => "plate",
            Self::Cusp => "cusp",
            Self::Chamfer => "chamfer",
            Self::Neon => "neon",
            Self::Posture => "posture",
            Self::Deco => "deco",
            Self::Square => "square",
            Self::Print => "print",
            Self::Crenel => "crenel",
            Self::Thorn => "thorn",
        }
    }

    pub fn from_str(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "round" => Some(Self::Round),
            "pill" => Some(Self::Pill),
            "soft" => Some(Self::Soft),
            "pebble" => Some(Self::Pebble),
            "seal" => Some(Self::Seal),
            "lume" => Some(Self::Lume),
            "zari" => Some(Self::Zari),
            "scale" => Some(Self::Scale),
            "plate" => Some(Self::Plate),
            "cusp" => Some(Self::Cusp),
            "chamfer" => Some(Self::Chamfer),
            "neon" => Some(Self::Neon),
            "posture" => Some(Self::Posture),
            "deco" => Some(Self::Deco),
            "square" => Some(Self::Square),
            "print" => Some(Self::Print),
            "crenel" => Some(Self::Crenel),
            "thorn" => Some(Self::Thorn),
            _ => None,
        }
    }

    /// Whether the shape draws square base corners (any corner treatments are cut by masks/frames).
    pub const fn is_square_shape(self) -> bool {
        matches!(
            self,
            Self::Chamfer
                | Self::Square
                | Self::Neon
                | Self::Deco
                | Self::Cusp
                | Self::Print
                | Self::Crenel
                | Self::Posture
        )
    }
}

/// How a fillet or panel corner turns.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CornerKind {
    Arc,
    Cut,
    Step,
    #[default]
    None,
}

impl CornerKind {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Arc => "arc",
            Self::Cut => "cut",
            Self::Step => "step",
            Self::None => "none",
        }
    }
}

/// Decorative trim drawn along the strip's inner edge.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TrimKind {
    #[default]
    None,
    Lume,
    Temple,
    Ticks,
    Rivets,
    Gauge,
    Rules,
    Merlons,
    Thorns,
}

impl TrimKind {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::None => "",
            Self::Lume => "lume",
            Self::Temple => "temple",
            Self::Ticks => "ticks",
            Self::Rivets => "rivets",
            Self::Gauge => "gauge",
            Self::Rules => "rules",
            Self::Merlons => "merlons",
            Self::Thorns => "thorns",
        }
    }
}

/// Geometric definition for a bar strip shape and its connected drawers.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct StripStyleDef {
    pub id: StripShapeId,
    pub fillet: CornerKind,
    pub r: f32,
    pub corner: CornerKind,
    pub c: f32,
    pub trim: TrimKind,
    pub uneven: bool,
}

pub const STRIP_STYLES: [StripStyleDef; 18] = [
    StripStyleDef { id: StripShapeId::Round,   fillet: CornerKind::Arc,  r: 18.0, corner: CornerKind::Arc,  c: 20.0, trim: TrimKind::None,    uneven: false },
    StripStyleDef { id: StripShapeId::Pill,    fillet: CornerKind::Arc,  r: 22.0, corner: CornerKind::Arc,  c: 26.0, trim: TrimKind::None,    uneven: false },
    StripStyleDef { id: StripShapeId::Soft,    fillet: CornerKind::Arc,  r: 16.0, corner: CornerKind::Arc,  c: 18.0, trim: TrimKind::None,    uneven: false },
    StripStyleDef { id: StripShapeId::Pebble,  fillet: CornerKind::Arc,  r: 16.0, corner: CornerKind::Arc,  c: 22.0, trim: TrimKind::None,    uneven: true  },
    StripStyleDef { id: StripShapeId::Seal,    fillet: CornerKind::Arc,  r: 9.0,  corner: CornerKind::Arc,  c: 5.0,  trim: TrimKind::None,    uneven: false },
    StripStyleDef { id: StripShapeId::Lume,    fillet: CornerKind::Arc,  r: 12.0, corner: CornerKind::Arc,  c: 12.0, trim: TrimKind::Lume,    uneven: false },
    StripStyleDef { id: StripShapeId::Zari,    fillet: CornerKind::Arc,  r: 10.0, corner: CornerKind::Arc,  c: 8.0,  trim: TrimKind::Temple,  uneven: false },
    StripStyleDef { id: StripShapeId::Scale,   fillet: CornerKind::Arc,  r: 9.0,  corner: CornerKind::Arc,  c: 9.0,  trim: TrimKind::Ticks,   uneven: false },
    StripStyleDef { id: StripShapeId::Plate,   fillet: CornerKind::Arc,  r: 6.0,  corner: CornerKind::Arc,  c: 3.0,  trim: TrimKind::Rivets,  uneven: false },
    StripStyleDef { id: StripShapeId::Cusp,    fillet: CornerKind::Arc,  r: 10.0, corner: CornerKind::Cut,  c: 7.0,  trim: TrimKind::None,    uneven: false },
    StripStyleDef { id: StripShapeId::Chamfer, fillet: CornerKind::Cut,  r: 12.0, corner: CornerKind::Cut,  c: 10.0, trim: TrimKind::None,    uneven: false },
    StripStyleDef { id: StripShapeId::Neon,    fillet: CornerKind::Cut,  r: 12.0, corner: CornerKind::Cut,  c: 12.0, trim: TrimKind::None,    uneven: false },
    StripStyleDef { id: StripShapeId::Posture, fillet: CornerKind::Cut,  r: 14.0, corner: CornerKind::Cut,  c: 8.0,  trim: TrimKind::Gauge,   uneven: false },
    StripStyleDef { id: StripShapeId::Deco,    fillet: CornerKind::Step, r: 12.0, corner: CornerKind::Step, c: 9.0,  trim: TrimKind::None,    uneven: false },
    StripStyleDef { id: StripShapeId::Square,  fillet: CornerKind::None, r: 0.0,  corner: CornerKind::None, c: 0.0,  trim: TrimKind::None,    uneven: false },
    StripStyleDef { id: StripShapeId::Print,   fillet: CornerKind::None, r: 0.0,  corner: CornerKind::None, c: 0.0,  trim: TrimKind::Rules,   uneven: false },
    StripStyleDef { id: StripShapeId::Crenel,  fillet: CornerKind::None, r: 0.0,  corner: CornerKind::None, c: 0.0,  trim: TrimKind::Merlons, uneven: false },
    StripStyleDef { id: StripShapeId::Thorn,   fillet: CornerKind::Arc,  r: 10.0, corner: CornerKind::Arc,  c: 4.0,  trim: TrimKind::Thorns,  uneven: false },
];

pub fn strip_style(shape: StripShapeId) -> &'static StripStyleDef {
    &STRIP_STYLES[shape as usize]
}

impl StripStyleDef {
    /// How far the decorative trim stands proud of the strip's inner edge.
    pub const fn proud(&self) -> f32 {
        match self.trim {
            TrimKind::Merlons => 5.0,
            TrimKind::Thorns => 4.0,
            _ => 0.0,
        }
    }

    /// How far below the inner edge the strip surface extends for fillets/trim.
    pub fn overhang(&self, active: bool) -> f32 {
        if active {
            self.r.max(self.proud())
        } else {
            0.0
        }
    }

    /// Distance the floating pill stands clear of the screen edge.
    pub const fn lift(floating: bool) -> i32 {
        if floating { 6 } else { 0 }
    }

    /// Thickness of the bar band (`bar_size - lift`).
    pub const fn thickness(bar_size: i32, floating: bool) -> i32 {
        bar_size - Self::lift(floating)
    }

    /// The four corners of a floating pill, clockwise from the bar's start on the screen edge.
    pub fn ends(&self, look: &BarLook, thickness: i32, floating: bool) -> [f32; 4] {
        if !floating {
            return [0.0; 4];
        }
        let half = thickness as f32 / 2.0;
        let size = match self.corner {
            CornerKind::Arc => look.radius(half, thickness as f32),
            CornerKind::None => 0.0,
            CornerKind::Cut | CornerKind::Step => self.c,
        };
        let mut out = [0.0; 4];
        for (i, slot) in out.iter_mut().enumerate() {
            *slot = look.corner(size, i).clamp(0.0, half);
        }
        out
    }

    pub fn end_r(ends: [f32; 4]) -> f32 {
        ends[0].max(ends[1]).max(ends[2]).max(ends[3])
    }

    /// A joint's fillet clamped to how deep the panel has currently emerged.
    pub fn fillet_of(&self, depth: f32) -> f32 {
        depth.clamp(0.0, self.r)
    }

    /// Minimum distance from screen sides before a panel snaps into the corner.
    pub fn corner_room(&self, floating: bool, side_inset: i32, frame_width: i32, end_r: f32) -> f32 {
        if floating {
            side_inset as f32 + end_r + self.r + 24.0
        } else {
            frame_width as f32 + 2.0 * self.r + 24.0
        }
    }

    /// How far from the screen's side a corner panel rests (`side` when floating, `frame` otherwise).
    pub const fn corner_inset(floating: bool, side_inset: i32, frame_width: i32) -> i32 {
        if floating { side_inset } else { frame_width }
    }

    /// Room a corner panel reserves past its body for the fillet into the screen/frame side.
    pub const fn corner_foot(&self, floating: bool) -> f32 {
        if floating { 0.0 } else { self.r }
    }

    /// Compute one piece of the full-screen frame (`BarFrame.qml`).
    pub fn frame_piece(
        &self,
        role: FramePieceRole,
        bar_edge: ScreenEdge,
        bar_size: i32,
        frame_width: i32,
        active: bool,
    ) -> FramePiece {
        let merlons = self.proud();
        let fw = frame_width as f32;
        let vertical = bar_edge.is_vertical();
        let over = self.overhang(active);
        if role == FramePieceRole::Far {
            let foot = self.r.max(merlons);
            return FramePiece {
                role,
                edge: bar_edge.opposite(),
                thick: fw + foot,
                foot,
                near: 0.0,
                far: 0.0,
            };
        }
        let edge = match (role, vertical) {
            (FramePieceRole::Start, true) => ScreenEdge::Top,
            (FramePieceRole::Start, false) => ScreenEdge::Left,
            (FramePieceRole::End, true) => ScreenEdge::Bottom,
            (FramePieceRole::End, false) => ScreenEdge::Right,
            (FramePieceRole::Far, _) => unreachable!(),
        };
        FramePiece {
            role,
            edge,
            thick: fw + merlons,
            foot: merlons,
            near: bar_size as f32 + over,
            far: fw + self.r.max(merlons),
        }
    }

    /// Bounding rectangle for a frame piece on a screen of `sw` × `sh`.
    pub fn frame_rect(&self, piece: &FramePiece, bar_edge: ScreenEdge, sw: f32, sh: f32) -> FrameRect {
        let across = !piece.edge.is_vertical();
        let len = (if across { sw } else { sh }) - piece.near - piece.far;
        let from = if matches!(bar_edge, ScreenEdge::Top | ScreenEdge::Left) {
            piece.near
        } else {
            piece.far
        };
        let x = match piece.edge {
            ScreenEdge::Right => sw - piece.thick,
            _ if across => from,
            _ => 0.0,
        };
        let y = match piece.edge {
            ScreenEdge::Bottom => sh - piece.thick,
            _ if across => 0.0,
            _ => from,
        };
        FrameRect {
            x,
            y,
            w: if across { len } else { piece.thick },
            h: if across { piece.thick } else { len },
        }
    }
}

/// Active panel joint along the bar strip.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StripJoin {
    pub key: String,
    pub from: i32,
    pub to: i32,
    pub depth: f32,
    pub start: bool,
    pub end: bool,
}

impl StripJoin {
    pub fn normalized(key: impl Into<String>, from: f32, to: f32, depth: f32, start: bool, end: bool) -> Self {
        Self {
            key: key.into(),
            from: from.round() as i32,
            to: to.round() as i32,
            depth: depth.clamp(0.0, 40.0),
            start,
            end,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FramePieceRole {
    Far,
    Start,
    End,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FramePiece {
    pub role: FramePieceRole,
    pub edge: ScreenEdge,
    pub thick: f32,
    pub foot: f32,
    pub near: f32,
    pub far: f32,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FrameRect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

/// 2D point used by strip SVG path tracing.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TracePoint {
    pub x: f32,
    pub y: f32,
    pub kind: CornerKind,
    pub size: f32,
}

impl TracePoint {
    pub const fn new(x: f32, y: f32, kind: CornerKind, size: f32) -> Self {
        Self { x, y, kind, size }
    }
}

fn fmt_num(out: &mut String, v: f32) {
    let rounded = (v * 100.0).round() / 100.0;
    let clean = if rounded.abs() < 1e-6 { 0.0 } else { rounded };
    if (clean - clean.round()).abs() < 1e-6 {
        let _ = write!(out, "{}", clean.round() as i64);
    } else {
        let s = format!("{clean:.2}");
        let trimmed = s.trim_end_matches('0').trim_end_matches('.');
        out.push_str(trimmed);
    }
}

/// SVG segment turning from `p` around corner `k` to `q` using `kind`.
pub fn turn_svg(kind: CornerKind, p: (f32, f32), k: (f32, f32), q: (f32, f32)) -> String {
    let size = (p.0 - k.0).hypot(p.1 - k.1);
    let mut out = String::new();
    if size < 0.01 || kind == CornerKind::None {
        out.push_str(" L ");
        fmt_num(&mut out, q.0);
        out.push(' ');
        fmt_num(&mut out, q.1);
        return out;
    }
    match kind {
        CornerKind::Arc => {
            let cx = p.0 + q.0 - k.0;
            let cy = p.1 + q.1 - k.1;
            let cross = (p.0 - cx) * (q.1 - cy) - (p.1 - cy) * (q.0 - cx);
            out.push_str(" A ");
            fmt_num(&mut out, size);
            out.push(' ');
            fmt_num(&mut out, size);
            out.push_str(" 0 0 ");
            out.push(if cross > 0.0 { '1' } else { '0' });
            out.push(' ');
            fmt_num(&mut out, q.0);
            out.push(' ');
            fmt_num(&mut out, q.1);
        }
        CornerKind::Step => {
            let n = 2.0;
            let a = ((p.0 - k.0) / n, (p.1 - k.1) / n);
            let b = ((q.0 - k.0) / n, (q.1 - k.1) / n);
            let mut x = p.0;
            let mut y = p.1;
            for _ in 0..2 {
                x += b.0;
                y += b.1;
                out.push_str(" L ");
                fmt_num(&mut out, x);
                out.push(' ');
                fmt_num(&mut out, y);
                x -= a.0;
                y -= a.1;
                out.push_str(" L ");
                fmt_num(&mut out, x);
                out.push(' ');
                fmt_num(&mut out, y);
            }
        }
        CornerKind::Cut | CornerKind::None => {
            out.push_str(" L ");
            fmt_num(&mut out, q.0);
            out.push(' ');
            fmt_num(&mut out, q.1);
        }
    }
    out
}

/// Trace an orthogonal polyline with corner treatments offset inward by `d`.
pub fn trace_svg(pts: &[TracePoint], d: f32) -> String {
    let dir = |p: TracePoint, q: TracePoint| -> (f32, f32) {
        let dx = q.x - p.x;
        let dy = q.y - p.y;
        let l = dx.hypot(dy);
        let len = if l > 0.0 { l } else { 1.0 };
        (dx / len, dy / len)
    };
    let left = |u: (f32, f32)| -> (f32, f32) { (u.1, -u.0) };

    let mut s = String::new();
    for i in 0..pts.len() {
        let p = pts[i];
        let uin = if i > 0 { Some(dir(pts[i - 1], p)) } else { None };
        let uout = if i + 1 < pts.len() { Some(dir(p, pts[i + 1])) } else { None };
        let nin = uin.map(left).unwrap_or((0.0, 0.0));
        let nout = uout.map(left).unwrap_or((0.0, 0.0));
        let o = (p.x + d * (nin.0 + nout.0), p.y + d * (nin.1 + nout.1));
        if i == 0 {
            s.push_str("M ");
            fmt_num(&mut s, o.0);
            s.push(' ');
            fmt_num(&mut s, o.1);
            continue;
        }
        if i + 1 == pts.len() || !(p.size > 0.0) || p.kind == CornerKind::None {
            s.push_str(" L ");
            fmt_num(&mut s, o.0);
            s.push(' ');
            fmt_num(&mut s, o.1);
            continue;
        }
        let u_in = uin.unwrap();
        let u_out = uout.unwrap();
        let right = u_in.0 * u_out.1 - u_in.1 * u_out.0 > 0.0;
        let k = if p.kind == CornerKind::Cut { 0.586 } else { 1.0 };
        let sign = if right { 1.0 } else { -1.0 };
        let size = (p.size + sign * d * k).max(0.0);
        let p_pt = (o.0 - u_in.0 * size, o.1 - u_in.1 * size);
        let q_pt = (o.0 + u_out.0 * size, o.1 + u_out.1 * size);
        s.push_str(" L ");
        fmt_num(&mut s, p_pt.0);
        s.push(' ');
        fmt_num(&mut s, p_pt.1);
        s.push_str(&turn_svg(p.kind, p_pt, o, q_pt));
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::themes::{look_for, theme_for};
    use crate::ThemeId;

    #[test]
    fn all_18_strip_styles_match_spec() {
        assert_eq!(StripShapeId::ALL.len(), 18);
        assert_eq!(STRIP_STYLES.len(), 18);
        for (idx, id) in StripShapeId::ALL.iter().enumerate() {
            let st = strip_style(*id);
            assert_eq!(st.id, *id);
            assert_eq!(idx, *id as usize);
        }

        let crenel = strip_style(StripShapeId::Crenel);
        assert_eq!(crenel.trim, TrimKind::Merlons);
        assert_eq!(crenel.proud(), 5.0);
        assert_eq!(crenel.overhang(true), 5.0);
        assert_eq!(crenel.overhang(false), 0.0);

        let thorn = strip_style(StripShapeId::Thorn);
        assert_eq!(thorn.trim, TrimKind::Thorns);
        assert_eq!(thorn.proud(), 4.0);
        assert_eq!(thorn.overhang(true), 10.0);

        let pebble = strip_style(StripShapeId::Pebble);
        assert!(pebble.uneven);
        let wabi_look = look_for(ThemeId::Wabisabi);
        let ends = pebble.ends(wabi_look, 36, true);
        assert!((ends[0] - 15.12).abs() < 0.05);
        assert!((ends[1] - 7.56).abs() < 0.05);
        assert!((ends[2] - 17.388).abs() < 0.05);
        assert!((ends[3] - 9.828).abs() < 0.05);
    }

    #[test]
    fn corner_and_frame_geometry() {
        let neon = strip_style(StripShapeId::Neon);
        assert_eq!(neon.corner_room(false, 20, 10, 0.0), 10.0 + 24.0 + 24.0);
        assert_eq!(neon.corner_room(true, 20, 10, 12.0), 20.0 + 12.0 + 12.0 + 24.0);
        assert_eq!(StripStyleDef::corner_inset(true, 20, 10), 20);
        assert_eq!(StripStyleDef::corner_inset(false, 20, 10), 10);
        assert_eq!(neon.corner_foot(true), 0.0);
        assert_eq!(neon.corner_foot(false), 12.0);

        let far = neon.frame_piece(FramePieceRole::Far, ScreenEdge::Top, 42, 10, true);
        assert_eq!(far.edge, ScreenEdge::Bottom);
        assert_eq!(far.thick, 22.0);
        let rect = neon.frame_rect(&far, ScreenEdge::Top, 1920.0, 1080.0);
        assert_eq!(rect.y, 1080.0 - 22.0);
        assert_eq!(rect.w, 1920.0);

        let _ = theme_for(ThemeId::Cyberpunk);
    }

    #[test]
    fn trace_svg_builds_arc_and_step() {
        let pts = [
            TracePoint::new(0.0, 0.0, CornerKind::None, 0.0),
            TracePoint::new(100.0, 0.0, CornerKind::Arc, 10.0),
            TracePoint::new(100.0, 50.0, CornerKind::None, 0.0),
        ];
        let path = trace_svg(&pts, 0.0);
        assert!(path.starts_with("M 0 0 L 90 0 A 10 10 0 0 "));
        assert!(path.ends_with(" L 100 50"));

        let step_pts = [
            TracePoint::new(0.0, 0.0, CornerKind::None, 0.0),
            TracePoint::new(40.0, 0.0, CornerKind::Step, 12.0),
            TracePoint::new(40.0, 40.0, CornerKind::None, 0.0),
        ];
        let step_path = trace_svg(&step_pts, 0.0);
        assert_eq!(step_path.matches(" L ").count(), 6);
    }
}
