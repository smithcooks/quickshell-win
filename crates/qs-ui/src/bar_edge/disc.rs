//! Corner revolver `WorkspaceDiscView`:
//! - 3 skins: `Default` (`cos^4` gear cog), `Waterwheel` (rim + spokes + wedge buckets), `Gris` (mitered angular ring)
//! - 4 screen corners (`TopLeft`, `TopRight`, `BottomLeft`, `BottomRight`)
//! - Smooth shortest-path spring rotation
//! - Auto-hide & corner hover reveal
//! - Click to switch workspace (`ShellAction::GoToWorkspace`) + hover window popup

use crate::kit::{clamp_rect_to_screen, theme_chrome, UiCtx};
use crate::shell_state::{ShellAction, ShellState};
use qs_core::color::Rgba;
use qs_core::config::{DiscCorner, DiscSkin, WorkspaceDiscConfig};
use qs_render::{draw_chrome_frame, FontWeight, Point, Rect, TextAlign, TextWrap};
use std::collections::HashMap;
use std::f32::consts::{PI, TAU};

#[derive(Debug)]
pub struct WorkspaceDiscView {
    pub rot_deg: f32,
    pub rot_vel: f32,
    pub reveal_progress: f32,
    pub open_progress: f32,
    pub last_workspace: usize,
    pub last_switch_secs: f64,
    pub initialized: bool,
    pub hovered_chamber: Option<usize>,
    pub disc_center: Point,
    pub chamber_centers: Vec<Point>,
    pub last_popup_rect: Rect,
    pub workspace_windows: HashMap<usize, Vec<(isize, String, String)>>,
}

impl Default for WorkspaceDiscView {
    fn default() -> Self {
        Self {
            rot_deg: 0.0,
            rot_vel: 0.0,
            reveal_progress: 1.0,
            open_progress: 0.0,
            last_workspace: 0,
            last_switch_secs: 0.0,
            initialized: false,
            hovered_chamber: None,
            disc_center: Point::ZERO,
            chamber_centers: Vec::new(),
            last_popup_rect: Rect::ZERO,
            workspace_windows: HashMap::new(),
        }
    }
}

impl WorkspaceDiscView {
    pub fn step(&mut self, state: &ShellState, dt: f32, now_secs: f64) -> bool {
        let dt = dt.clamp(0.001, 0.05);
        let cfg = &state.disc_config;
        let count = cfg.work_space_amount.max(1) as usize;
        let active = state.current_workspace.min(count - 1);

        if !self.initialized {
            self.initialized = true;
            self.last_workspace = active;
            self.rot_deg = target_rotation_deg(cfg.corner, active, count);
            self.reveal_progress = if cfg.visibility.eq_ignore_ascii_case("always") { 1.0 } else { 0.0 };
        }

        if active != self.last_workspace {
            self.last_workspace = active;
            self.last_switch_secs = now_secs;
        }

        // Smooth shortest-path spring rotation
        let target_deg = target_rotation_deg(cfg.corner, active, count);
        let delta = shortest_angle_delta(self.rot_deg, target_deg);
        let stiffness = if cfg.expressive { 240.0 } else { 320.0 };
        let damping = if cfg.expressive { 20.0 } else { 28.0 };
        let accel = delta * stiffness - self.rot_vel * damping;
        self.rot_vel += accel * dt;
        self.rot_deg += self.rot_vel * dt;

        let rot_settled = delta.abs() < 0.05 && self.rot_vel.abs() < 0.1;
        if rot_settled {
            self.rot_deg = target_deg;
            self.rot_vel = 0.0;
        } else {
            self.rot_deg = self.rot_deg.rem_euclid(360.0);
        }

        !rot_settled
    }

    pub fn render(&mut self, ctx: &mut UiCtx<'_>, state: &mut ShellState) {
        if state.edge_line.enabled && state.edge_line.minimal {
            self.hovered_chamber = None;
            self.chamber_centers.clear();
            return;
        }

        let cfg = &state.disc_config;
        let count = cfg.work_space_amount.max(cfg.min_work_space_amount).max(1) as usize;
        let active = state.current_workspace.min(count - 1);
        let scale = ctx.ui_scale;
        let insets = state.reserve_insets();

        // Snapshot current workspace's visible windows so switching workspaces retains memory
        let cur_wins: Vec<(isize, String, String)> = state
            .windows
            .iter()
            .filter(|w| w.is_visible && !w.title.is_empty())
            .map(|w| (w.hwnd, w.title.clone(), w.exe_name.clone()))
            .collect();
        self.workspace_windows.insert(active, cur_wins);

        // Ensure animation state is initialized/updated
        self.step(state, ctx.input.dt, ctx.input.now_secs);

        // Corner hover zone & reveal / open animations
        let corner_zone = corner_hover_zone(cfg.corner, insets, state.screen_w, state.screen_h, 92.0 * scale);
        let disc_r = cfg.disc_radius as f32 * scale;
        let hover_zone_hit = ctx.input.hovered(corner_zone)
            || (self.disc_center != Point::ZERO
                && (ctx.input.mouse_x - self.disc_center.x).hypot(ctx.input.mouse_y - self.disc_center.y)
                    <= disc_r + 18.0 * scale)
            || (self.last_popup_rect.w > 0.0 && ctx.input.hovered(self.last_popup_rect));

        let since_switch = (ctx.input.now_secs - self.last_switch_secs).max(0.0);
        let switch_active = cfg.reveal_on_switch && since_switch < cfg.hide_after as f64;
        let always_visible = cfg.visibility.eq_ignore_ascii_case("always");

        let want_reveal = always_visible || (cfg.reveal_on_hover && hover_zone_hit) || switch_active;
        let want_open = hover_zone_hit || (cfg.open_on_switch && switch_active);

        let k = (1.0 - (-12.0 * ctx.input.dt.clamp(0.001, 0.05)).exp()).clamp(0.0, 1.0);
        self.reveal_progress += ((if want_reveal { 1.0 } else { 0.0 }) - self.reveal_progress) * k;
        self.open_progress += ((if want_open { 1.0 } else { 0.0 }) - self.open_progress) * k;

        let center = compute_disc_center(
            cfg,
            insets,
            state.screen_w,
            state.screen_h,
            scale,
            self.reveal_progress,
            self.open_progress,
        );
        self.disc_center = center;

        let chamber_r = cfg.chamber_radius as f32 * scale;
        let chamber_sz = cfg.chamber_size as f32 * scale;
        let step_deg = 360.0 / count as f32;

        // Compute all chamber centers
        self.chamber_centers.clear();
        for i in 0..count {
            let ang = (self.rot_deg + i as f32 * step_deg).to_radians();
            self.chamber_centers.push(Point::new(
                center.x + chamber_r * ang.cos(),
                center.y + chamber_r * ang.sin(),
            ));
        }

        // Hit test chambers & disc wheel scrolling
        let mpos = ctx.input.mouse_pos();
        let mut hovered_idx = None;
        for (i, &cpt) in self.chamber_centers.iter().enumerate() {
            if (mpos.x - cpt.x).hypot(mpos.y - cpt.y) <= chamber_sz * 0.62 {
                hovered_idx = Some(i);
                break;
            }
        }
        let disc_hovered = (mpos.x - center.x).hypot(mpos.y - center.y) <= disc_r + 12.0 * scale;
        if hovered_idx.is_none() && !ctx.input.hovered(self.last_popup_rect) {
            self.hovered_chamber = None;
        } else if let Some(idx) = hovered_idx {
            self.hovered_chamber = Some(idx);
        }

        if ctx.input.left_pressed {
            if let Some(idx) = hovered_idx {
                state.actions.push(ShellAction::GoToWorkspace(idx));
            }
        }
        if disc_hovered && ctx.input.wheel_delta.abs() > 0.001 {
            let next = if ctx.input.wheel_delta < 0.0 {
                (active + 1) % count
            } else {
                (active + count - 1) % count
            };
            state.actions.push(ShellAction::GoToWorkspace(next));
        }

        // Render the selected skin
        let bg = ctx.colors.role("surface_container").set_alpha(0.94);
        let rim_col = ctx.colors.role("surface_container_highest");
        let outline = ctx.colors.role("outline_variant");
        let accent = ctx.accent;

        match cfg.skin {
            DiscSkin::Default => {
                let pts = gear_cog_points(
                    center,
                    disc_r,
                    count,
                    self.rot_deg,
                    cfg.tooth_width,
                    cfg.valley_depth,
                    180,
                );
                ctx.draw.fill_polygon(&pts, bg);
                ctx.draw.stroke_polygon(&pts, outline.tint(accent.with_alpha(0.28)), 1.6 * scale, true);
                ctx.draw.stroke_circle(center, disc_r * 0.72, outline.with_alpha(0.35), 1.0);
                ctx.draw.draw_circle(center, chamber_r * 0.36, rim_col);
                ctx.draw.stroke_circle(center, chamber_r * 0.36, accent.with_alpha(0.6), 1.4 * scale);
            }
            DiscSkin::Waterwheel => {
                self.draw_waterwheel_skin(ctx, center, disc_r, chamber_r, count, bg, rim_col, outline, accent);
            }
            DiscSkin::Gris => {
                self.draw_gris_skin(ctx, center, disc_r, chamber_r, count, bg, outline, accent);
            }
        }

        // Draw chambers & workspace numbers
        let fam = ctx.font_ui().to_string();
        for (i, &cpt) in self.chamber_centers.iter().enumerate() {
            let is_active = i == active;
            let is_hov = hovered_idx == Some(i);
            let win_count = self.workspace_windows.get(&i).map(|v| v.len()).unwrap_or(0);
            let r = chamber_sz * 0.5;
            let fill = if is_active {
                accent
            } else if is_hov {
                ctx.colors.role("surface_variant")
            } else {
                rim_col
            };
            let fg = if is_active {
                ctx.colors.role("on_primary")
            } else {
                ctx.colors.role("on_surface")
            };

            if cfg.skin == DiscSkin::Gris {
                let dpts = [
                    Point::new(cpt.x, cpt.y - r),
                    Point::new(cpt.x + r, cpt.y),
                    Point::new(cpt.x, cpt.y + r),
                    Point::new(cpt.x - r, cpt.y),
                ];
                ctx.draw.fill_polygon(&dpts, fill);
                ctx.draw.stroke_polygon(
                    &dpts,
                    if is_active { accent.lighter(1.2) } else { outline },
                    1.2 * scale,
                    true,
                );
            } else {
                ctx.draw.draw_circle(cpt, r, fill);
                ctx.draw.stroke_circle(
                    cpt,
                    r,
                    if is_active { accent.lighter(1.2) } else { outline.with_alpha(0.6) },
                    1.2 * scale,
                );
            }

            let num_str = format!("{}", i + 1);
            let _ = ctx.draw.draw_text(
                ctx.fonts,
                &num_str,
                Rect::new(cpt.x - r, cpt.y - r, r * 2.0, r * 2.0),
                &fam,
                (10.5 * scale).max(9.0),
                if is_active { FontWeight::Bold } else { FontWeight::Medium },
                false,
                TextAlign::Center,
                TextWrap::NoWrap,
                fg,
            );

            if win_count > 0 && !is_active {
                ctx.draw.draw_circle(
                    Point::new(cpt.x, cpt.y + r * 0.65),
                    2.0 * scale,
                    accent.with_alpha(0.85),
                );
            }
        }

        // Center hub badge
        let hub_r = (chamber_r * 0.34).max(10.0 * scale);
        let _ = ctx.draw.draw_text(
            ctx.fonts,
            &format!("{}", active + 1),
            Rect::new(center.x - hub_r, center.y - hub_r, hub_r * 2.0, hub_r * 2.0),
            &fam,
            10.0 * scale,
            FontWeight::Bold,
            false,
            TextAlign::Center,
            TextWrap::NoWrap,
            accent,
        );

        // Hover popup showing windows on hovered workspace
        if let Some(ws_idx) = self.hovered_chamber {
            self.render_hover_popup(ctx, state, ws_idx, center, disc_r);
        } else {
            self.last_popup_rect = Rect::ZERO;
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_waterwheel_skin(
        &self,
        ctx: &UiCtx<'_>,
        center: Point,
        disc_r: f32,
        chamber_r: f32,
        count: usize,
        bg: Rgba,
        rim_col: Rgba,
        outline: Rgba,
        accent: Rgba,
    ) {
        let s = ctx.ui_scale;
        let inner_rim = disc_r * 0.78;
        let step_rad = TAU / count.max(1) as f32;
        let rot_rad = self.rot_deg.to_radians();

        // Backing wheel disc
        ctx.draw.draw_circle(center, inner_rim, bg);
        ctx.draw.stroke_circle(center, disc_r * 0.9, rim_col, disc_r * 0.2);
        ctx.draw.stroke_circle(center, disc_r, outline, 1.5 * s);
        ctx.draw.stroke_circle(center, inner_rim, accent.with_alpha(0.45), 1.3 * s);

        // Radial spokes & outer angled wedge buckets
        for i in 0..count {
            let a = rot_rad + i as f32 * step_rad;
            let cos_a = a.cos();
            let sin_a = a.sin();
            let spoke_end = Point::new(center.x + inner_rim * cos_a, center.y + inner_rim * sin_a);
            ctx.draw.draw_line(center, spoke_end, outline.tint(accent.with_alpha(0.35)), 2.8 * s);

            // Wedge bucket angled forward along wheel tangent
            let b_ang = a + step_rad * 0.5;
            let perp = b_ang + PI * 0.5;
            let r_in = inner_rim * 0.96;
            let r_out = disc_r * 1.03;
            let w_in = 4.0 * s;
            let w_out = 9.5 * s;
            let tip_skew = 0.14;
            let p0 = Point::new(center.x + r_in * b_ang.cos() - w_in * perp.cos(), center.y + r_in * b_ang.sin() - w_in * perp.sin());
            let p1 = Point::new(center.x + r_in * b_ang.cos() + w_in * perp.cos(), center.y + r_in * b_ang.sin() + w_in * perp.sin());
            let p2 = Point::new(center.x + r_out * (b_ang + tip_skew).cos() + w_out * perp.cos(), center.y + r_out * (b_ang + tip_skew).sin() + w_out * perp.sin());
            let p3 = Point::new(center.x + r_out * (b_ang + tip_skew).cos() - w_out * perp.cos(), center.y + r_out * (b_ang + tip_skew).sin() - w_out * perp.sin());
            ctx.draw.fill_polygon(&[p0, p1, p2, p3], rim_col);
            ctx.draw.stroke_polygon(&[p0, p1, p2, p3], accent.with_alpha(0.7), 1.1 * s, true);
        }

        ctx.draw.draw_circle(center, chamber_r * 0.36, bg);
        ctx.draw.stroke_circle(center, chamber_r * 0.36, accent, 1.5 * s);
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_gris_skin(
        &self,
        ctx: &UiCtx<'_>,
        center: Point,
        disc_r: f32,
        chamber_r: f32,
        count: usize,
        bg: Rgba,
        outline: Rgba,
        accent: Rgba,
    ) {
        let s = ctx.ui_scale;
        let outer_pts = gris_ring_points(center, disc_r, count, self.rot_deg);
        let inner_pts = gris_ring_points(center, disc_r * 0.52, count, self.rot_deg + 180.0 / count.max(1) as f32);

        ctx.draw.fill_polygon(&outer_pts, bg);
        ctx.draw.stroke_polygon(&outer_pts, accent.with_alpha(0.82), 1.6 * s, true);
        ctx.draw.stroke_polygon(&inner_pts, outline.with_alpha(0.7), 1.1 * s, true);

        // Mitered diagonal rays linking outer corners to inner ring
        for (o, i) in outer_pts.iter().step_by(2).zip(inner_pts.iter().step_by(2)) {
            ctx.draw.draw_line(*o, *i, outline.with_alpha(0.42), 1.0 * s);
        }

        // Inner hub diamond
        let hr = chamber_r * 0.38;
        let hub = [
            Point::new(center.x, center.y - hr),
            Point::new(center.x + hr, center.y),
            Point::new(center.x, center.y + hr),
            Point::new(center.x - hr, center.y),
        ];
        ctx.draw.fill_polygon(&hub, ctx.colors.role("surface_container_highest"));
        ctx.draw.stroke_polygon(&hub, accent, 1.3 * s, true);
    }

    fn render_hover_popup(
        &mut self,
        ctx: &mut UiCtx<'_>,
        state: &mut ShellState,
        ws_idx: usize,
        center: Point,
        disc_r: f32,
    ) {
        let s = ctx.ui_scale;
        let wins = self.workspace_windows.get(&ws_idx).cloned().unwrap_or_default();
        let row_h = 26.0 * s;
        let hdr_h = 28.0 * s;
        let rows = wins.len().clamp(1, 6);
        let pop_w = 240.0 * s;
        let pop_h = hdr_h + rows as f32 * row_h + 10.0 * s;

        let (px, py) = match state.disc_config.corner {
            DiscCorner::BottomLeft => (center.x + disc_r + 12.0 * s, center.y - pop_h * 0.6),
            DiscCorner::BottomRight => (center.x - disc_r - pop_w - 12.0 * s, center.y - pop_h * 0.6),
            DiscCorner::TopLeft => (center.x + disc_r + 12.0 * s, center.y - pop_h * 0.4),
            DiscCorner::TopRight => (center.x - disc_r - pop_w - 12.0 * s, center.y - pop_h * 0.4),
        };
        let popup_r = clamp_rect_to_screen(
            Rect::new(px, py, pop_w, pop_h),
            state.screen_w,
            state.screen_h,
            8.0 * s,
        );
        self.last_popup_rect = popup_r;

        let chrome = theme_chrome(
            ctx.theme,
            ctx.colors,
            ctx.colors.role("surface_container_high").set_alpha(0.96),
            12.0 * s,
        );
        let _ = draw_chrome_frame(ctx.draw, popup_r, &chrome);

        let fam = ctx.font_ui().to_string();
        let hdr_r = Rect::new(popup_r.x + 10.0 * s, popup_r.y + 4.0 * s, popup_r.w - 20.0 * s, hdr_h);
        let title = format!("Workspace {}  ({})", ws_idx + 1, wins.len());
        let _ = ctx.draw.draw_text(
            ctx.fonts,
            &title,
            hdr_r,
            &fam,
            12.0 * s,
            FontWeight::Bold,
            false,
            TextAlign::CenterLeft,
            TextWrap::NoWrap,
            ctx.accent,
        );

        let list_y = popup_r.y + hdr_h + 2.0 * s;
        if wins.is_empty() {
            let empty_r = Rect::new(popup_r.x + 10.0 * s, list_y, popup_r.w - 20.0 * s, row_h);
            let _ = ctx.draw.draw_text(
                ctx.fonts,
                "No open windows",
                empty_r,
                &fam,
                11.5 * s,
                FontWeight::Regular,
                true,
                TextAlign::CenterLeft,
                TextWrap::NoWrap,
                ctx.colors.role("on_surface_variant"),
            );
        } else {
            for (idx, (hwnd, wtitle, exe)) in wins.iter().take(6).enumerate() {
                let row_r = Rect::new(
                    popup_r.x + 6.0 * s,
                    list_y + idx as f32 * row_h,
                    popup_r.w - 12.0 * s,
                    row_h - 2.0 * s,
                );
                let hov = ctx.input.hovered(row_r);
                if hov {
                    ctx.draw.fill_rounded_rect(
                        row_r,
                        6.0 * s,
                        6.0 * s,
                        ctx.colors.role("surface_variant").with_alpha(0.65),
                    );
                    if ctx.input.left_pressed {
                        state.actions.push(ShellAction::GoToWorkspace(ws_idx));
                        state.actions.push(ShellAction::FocusWindow(*hwnd));
                    }
                }
                let label = if exe.is_empty() {
                    wtitle.clone()
                } else {
                    format!("{exe} — {wtitle}")
                };
                let _ = ctx.draw.draw_text(
                    ctx.fonts,
                    &label,
                    row_r.inset(6.0 * s, 0.0),
                    &fam,
                    11.5 * s,
                    FontWeight::Regular,
                    false,
                    TextAlign::CenterLeft,
                    TextWrap::NoWrap,
                    ctx.colors.role("on_surface"),
                );
            }
        }
    }
}

/// Shortest signed angle delta (`-180.0..=180.0`) from `from_deg` to `to_deg`.
pub fn shortest_angle_delta(from_deg: f32, to_deg: f32) -> f32 {
    let mut d = (to_deg - from_deg).rem_euclid(360.0);
    if d > 180.0 {
        d -= 360.0;
    }
    d
}

/// Inward diagonal angle (degrees) pointing from the screen corner toward screen center.
pub fn corner_inward_angle_deg(corner: DiscCorner) -> f32 {
    match corner {
        DiscCorner::TopLeft => 45.0,
        DiscCorner::TopRight => 135.0,
        DiscCorner::BottomRight => 225.0,
        DiscCorner::BottomLeft => 315.0,
    }
}

pub fn target_rotation_deg(corner: DiscCorner, active_ws: usize, count: usize) -> f32 {
    let step = 360.0 / count.max(1) as f32;
    (corner_inward_angle_deg(corner) - active_ws as f32 * step).rem_euclid(360.0)
}

/// Corner anchor `(x, y)` and inward unit signs `(sx, sy)` respecting reserved bar/frame insets.
pub fn disc_corner_anchor(
    corner: DiscCorner,
    insets: (f32, f32, f32, f32),
    sw: f32,
    sh: f32,
) -> (f32, f32, f32, f32) {
    let (top, bottom, left, right) = insets;
    match corner {
        DiscCorner::TopLeft => (left, top, 1.0, 1.0),
        DiscCorner::TopRight => (sw - right, top, -1.0, 1.0),
        DiscCorner::BottomLeft => (left, sh - bottom, 1.0, -1.0),
        DiscCorner::BottomRight => (sw - right, sh - bottom, -1.0, -1.0),
    }
}

pub fn corner_hover_zone(
    corner: DiscCorner,
    insets: (f32, f32, f32, f32),
    sw: f32,
    sh: f32,
    size: f32,
) -> Rect {
    let (cx, cy, sx, sy) = disc_corner_anchor(corner, insets, sw, sh);
    let x = if sx > 0.0 { cx } else { cx - size };
    let y = if sy > 0.0 { cy } else { cy - size };
    Rect::new(x, y, size, size)
}

pub fn compute_disc_center(
    cfg: &WorkspaceDiscConfig,
    insets: (f32, f32, f32, f32),
    sw: f32,
    sh: f32,
    scale: f32,
    reveal: f32,
    open: f32,
) -> Point {
    let (ax, ay, sx, sy) = disc_corner_anchor(cfg.corner, insets, sw, sh);
    let disc_r = cfg.disc_radius as f32 * scale;
    let peek = cfg.peek_offset as f32 * scale;
    let hidden_off = peek - disc_r;
    let rest_off = peek + disc_r * 0.42;
    let open_off = disc_r + 12.0 * scale;

    let base_off = hidden_off + (rest_off - hidden_off) * reveal.clamp(0.0, 1.0);
    let final_off = base_off + (open_off - base_off) * open.clamp(0.0, 1.0);
    Point::new(ax + sx * final_off, ay + sy * final_off)
}

/// Computes `Default` gear-cog polygon vertices with `cos^4` valleys controlled by `tooth_width` & `valley_depth`.
pub fn gear_cog_points(
    center: Point,
    disc_r: f32,
    count: usize,
    rot_deg: f32,
    tooth_width: i32,
    valley_depth: i32,
    samples: usize,
) -> Vec<Point> {
    let n = count.max(3) as f32;
    let samples = samples.max(count.max(3) * 8);
    let tw = (tooth_width as f32 / 100.0).clamp(0.05, 0.95);
    let vd = (valley_depth as f32 / 100.0).clamp(0.0, 1.0);
    let max_dip = disc_r * (0.04 + 0.28 * vd);

    let sector = TAU / n;
    let half_sector = sector * 0.5;
    let tooth_half = half_sector * tw;
    let gap_half = (half_sector - tooth_half).max(1e-4);
    let rot_rad = rot_deg.to_radians();

    let mut pts = Vec::with_capacity(samples);
    for k in 0..samples {
        let theta = (k as f32 / samples as f32) * TAU;
        let mut rel = (theta - rot_rad).rem_euclid(sector);
        if rel > half_sector {
            rel -= sector;
        }
        let d = rel.abs();
        let valley_frac = if d > tooth_half {
            let u = ((d - tooth_half) / gap_half).clamp(0.0, 1.0);
            // Smooth C3 cos^4 valley curve (sin^4(u * pi/2) == cos^4((1 - u) * pi/2))
            (u * (PI * 0.5)).sin().powi(4)
        } else {
            0.0
        };
        let r = disc_r - max_dip * valley_frac;
        pts.push(Point::new(center.x + r * theta.cos(), center.y + r * theta.sin()));
    }
    pts
}

/// Computes `Gris` mitered angular ring vertices (`2 * count` beveled facets).
pub fn gris_ring_points(center: Point, outer_r: f32, count: usize, rot_deg: f32) -> Vec<Point> {
    let n = count.max(3);
    let step = TAU / n as f32;
    let bevel = step * 0.18;
    let rot = rot_deg.to_radians();
    let r_miter = outer_r * 0.93;
    let mut pts = Vec::with_capacity(n * 2);
    for i in 0..n {
        let a = rot + i as f32 * step;
        let a0 = a - bevel;
        let a1 = a + bevel;
        pts.push(Point::new(center.x + r_miter * a0.cos(), center.y + r_miter * a0.sin()));
        pts.push(Point::new(center.x + r_miter * a1.cos(), center.y + r_miter * a1.sin()));
    }
    pts
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shortest_angle_delta_wraps_across_360() {
        assert!((shortest_angle_delta(350.0, 10.0) - 20.0).abs() < 1e-4);
        assert!((shortest_angle_delta(10.0, 350.0) + 20.0).abs() < 1e-4);
        assert!((shortest_angle_delta(90.0, 90.0)).abs() < 1e-4);
    }

    #[test]
    fn disc_corner_geometry_positions_within_correct_quadrant() {
        let mut cfg = WorkspaceDiscConfig::default();
        let sw = 1366.0;
        let sh = 768.0;
        for (corner, expect_left, expect_top) in [
            (DiscCorner::TopLeft, true, true),
            (DiscCorner::TopRight, false, true),
            (DiscCorner::BottomLeft, true, false),
            (DiscCorner::BottomRight, false, false),
        ] {
            cfg.corner = corner;
            let c = compute_disc_center(&cfg, (42.0, 0.0, 0.0, 0.0), sw, sh, 1.0, 1.0, 1.0);
            assert_eq!(c.x < sw * 0.5, expect_left);
            assert_eq!(c.y < sh * 0.5, expect_top);
            if expect_top {
                assert!(c.y >= 42.0);
            }
        }
    }

    #[test]
    fn gear_cog_and_gris_ring_produce_expected_profiles() {
        let c = Point::new(100.0, 100.0);
        let pts = gear_cog_points(c, 55.0, 6, 0.0, 40, 28, 120);
        assert_eq!(pts.len(), 120);
        let radii: Vec<f32> = pts.iter().map(|p| (p.x - c.x).hypot(p.y - c.y)).collect();
        let max_r = radii.iter().copied().fold(0.0f32, f32::max);
        let min_r = radii.iter().copied().fold(f32::MAX, f32::min);
        assert!((max_r - 55.0).abs() < 0.5);
        assert!(min_r < max_r - 4.0);

        let gris = gris_ring_points(c, 55.0, 6, 0.0);
        assert_eq!(gris.len(), 12);
    }
}
