//! NetworkPanel (`WifiFan` 2.4/5/6 GHz spectrum, RX/TX sparkline, Bluetooth `OrbitMap`, DNS/VPN),
//! SystemPanel (3 `SemiCircularGraph` gauges + `ScreenTools`), UpdatesPanel (`winget` multi-select),
//! and MediaPanel (album art, multi-player SMTC cycle, `CavaBars`, synced lyrics, `sp_dc` input).

use super::{
    anchor_panel, draw_control_card, draw_panel_shell, draw_scrollbar, draw_sparkline,
    format_bytes_rate, open_url, panel_ink, panel_muted, AsyncSlot, ClipGuard, PanelCorner,
};
use crate::kit::{
    draw_button, draw_semi_gauge, draw_slider, draw_spinner, draw_tab_bar,
    draw_text_field, format_duration_mmss, format_uptime, ScrollState, TextInputState, UiCtx,
};
use crate::shell_state::{PanelId, ShellAction, ShellState};
use qs_core::config::save_json;
use qs_render::{FontWeight, Point, Rect, TextAlign, TextWrap};
use qs_sys::cava::CAVA_BARS;
use qs_sys::dns_vpn::{
    parse_dns_response, reset_interface_dns_dhcp, set_interface_dns, DnsProbeResult, DnsResolver,
    WireGuardManager, WireGuardProfileInfo,
};
use qs_sys::input_power::{check_winget_updates, upgrade_winget_package, WingetPackage};
use qs_sys::media::{fetch_synced_lyrics, MediaController, MediaPlaybackStatus, MediaSessionInfo, SyncedLyrics};
use qs_sys::network::{BluetoothDeviceInfo, BluetoothManager, BluetoothRadioInfo, WifiBand, WifiManager, WifiNetwork, WifiSecurity};
use std::collections::HashSet;
use std::f32::consts::PI;
use std::net::IpAddr;
use std::time::{Duration, Instant};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NetworkTab {
    Wifi,
    Bluetooth,
    DnsVpn,
}

/// Computes `(point_on_fan, band_ring_index)` inside the 180° semicircular `WifiFan` dial.
pub fn wifi_fan_polar(
    center: Point,
    max_r: f32,
    net: &WifiNetwork,
) -> (Point, usize) {
    let band_idx = match net.band {
        WifiBand::Band24GHz | WifiBand::Unknown => 0,
        WifiBand::Band5GHz => 1,
        WifiBand::Band6GHz => 2,
    };
    let (band_min, band_max, ch_norm) = match band_idx {
        0 => {
            let ch = net.channel.clamp(1, 14) as f32;
            (0.24, 0.48, (ch - 1.0) / 13.0)
        }
        1 => {
            let ch = net.channel.clamp(36, 165) as f32;
            (0.50, 0.73, (ch - 36.0) / (165.0 - 36.0))
        }
        _ => {
            let ch = net.channel.clamp(1, 233) as f32;
            (0.75, 0.97, (ch - 1.0) / 232.0)
        }
    };
    let sig = (net.signal_percent as f32 / 100.0).clamp(0.0, 1.0);
    let r = max_r * (band_min + (band_max - band_min) * (0.2 + 0.8 * sig));
    // Semicircle from -166° (left) to -14° (right)
    let angle_deg = -166.0 + ch_norm.clamp(0.0, 1.0) * 152.0;
    let rad = angle_deg.to_radians();
    (
        Point::new(center.x + r * rad.cos(), center.y + r * rad.sin()),
        band_idx,
    )
}

/// Returns which `OrbitMap` ring (`0` = Connected, `1` = Paired/Remembered, `2` = Discovered) a Bluetooth device belongs to.
pub fn orbit_ring_index(dev: &BluetoothDeviceInfo) -> usize {
    if dev.connected {
        0
    } else if dev.paired || dev.remembered {
        1
    } else {
        2
    }
}

pub struct NetworkPanelView {
    pub tab: NetworkTab,
    pub scroll: ScrollState,
    // Wi-Fi state
    pub selected_ssid: Option<String>,
    pub password_prompt_ssid: Option<String>,
    pub password_input: TextInputState,
    wifi_scan_slot: AsyncSlot<Result<Vec<WifiNetwork>, String>>,
    wifi_action_slot: AsyncSlot<Result<String, String>>,
    wifi_status_msg: String,
    // Bluetooth state
    pub bt_radio: Option<BluetoothRadioInfo>,
    pub selected_bt_addr: Option<String>,
    pub bt_pair_target: Option<BluetoothDeviceInfo>,
    pub bt_pin_input: TextInputState,
    bt_scan_slot: AsyncSlot<Result<(BluetoothRadioInfo, Vec<BluetoothDeviceInfo>), String>>,
    bt_status_msg: String,
    // DNS & VPN state
    pub dns_iface_input: TextInputState,
    pub dns_custom_server: TextInputState,
    pub dns_label_input: TextInputState,
    pub dns_probe_result: Option<DnsProbeResult>,
    dns_probe_slot: AsyncSlot<DnsProbeResult>,
    dns_apply_slot: AsyncSlot<Result<String, String>>,
    pub wg_profiles: Vec<WireGuardProfileInfo>,
    wg_list_slot: AsyncSlot<Vec<WireGuardProfileInfo>>,
    wg_action_slot: AsyncSlot<Result<String, String>>,
    dns_vpn_status: String,
    init_dns_vpn_loaded: bool,
    last_open_panel: Option<PanelId>,
}

impl Default for NetworkPanelView {
    fn default() -> Self {
        Self::new()
    }
}

impl NetworkPanelView {
    pub fn new() -> Self {
        let mut pw = TextInputState::with_placeholder("Wi-Fi password...");
        pw.masked = true;
        Self {
            tab: NetworkTab::Wifi,
            scroll: ScrollState::default(),
            selected_ssid: None,
            password_prompt_ssid: None,
            password_input: pw,
            wifi_scan_slot: AsyncSlot::default(),
            wifi_action_slot: AsyncSlot::default(),
            wifi_status_msg: String::new(),
            bt_radio: None,
            selected_bt_addr: None,
            bt_pair_target: None,
            bt_pin_input: TextInputState::with_placeholder("PIN / Passkey (optional)"),
            bt_scan_slot: AsyncSlot::default(),
            bt_status_msg: String::new(),
            dns_iface_input: TextInputState::with_placeholder("Interface (e.g. Wi-Fi)"),
            dns_custom_server: TextInputState::with_placeholder("1.1.1.1"),
            dns_label_input: TextInputState::with_placeholder("Label note for server"),
            dns_probe_result: None,
            dns_probe_slot: AsyncSlot::default(),
            dns_apply_slot: AsyncSlot::default(),
            wg_profiles: Vec::new(),
            wg_list_slot: AsyncSlot::default(),
            wg_action_slot: AsyncSlot::default(),
            dns_vpn_status: String::new(),
            init_dns_vpn_loaded: false,
            last_open_panel: None,
        }
    }

    pub fn is_busy(&self) -> bool {
        self.wifi_scan_slot.in_flight
            || self.wifi_action_slot.in_flight
            || self.bt_scan_slot.in_flight
            || self.dns_probe_slot.in_flight
            || self.dns_apply_slot.in_flight
            || self.wg_list_slot.in_flight
            || self.wg_action_slot.in_flight
            || self.tab == NetworkTab::Bluetooth
    }

    fn poll_workers(&mut self, state: &mut ShellState) {
        if let Some(res) = self.wifi_scan_slot.poll() {
            match res {
                Ok(nets) => {
                    state.wifi_networks = nets;
                    self.wifi_status_msg = format!("{} networks", state.wifi_networks.len());
                }
                Err(e) => self.wifi_status_msg = e,
            }
        }
        if let Some(res) = self.wifi_action_slot.poll() {
            match res {
                Ok(msg) => {
                    self.wifi_status_msg = msg;
                    self.trigger_wifi_scan(false);
                }
                Err(e) => self.wifi_status_msg = e,
            }
        }
        if let Some(res) = self.bt_scan_slot.poll() {
            match res {
                Ok((radio, devs)) => {
                    self.bt_radio = Some(radio);
                    state.bt_devices = devs;
                    self.bt_status_msg = format!("{} Bluetooth devices", state.bt_devices.len());
                }
                Err(e) => self.bt_status_msg = e,
            }
        }
        if let Some(probe) = self.dns_probe_slot.poll() {
            self.dns_probe_result = Some(probe);
        }
        if let Some(res) = self.dns_apply_slot.poll() {
            match res {
                Ok(msg) => self.dns_vpn_status = msg,
                Err(e) => self.dns_vpn_status = e,
            }
        }
        if let Some(profs) = self.wg_list_slot.poll() {
            self.wg_profiles = profs;
        }
        if let Some(res) = self.wg_action_slot.poll() {
            match res {
                Ok(msg) => {
                    self.dns_vpn_status = msg;
                    self.wg_list_slot
                        .spawn(|| WireGuardManager::list_profiles(None));
                }
                Err(e) => self.dns_vpn_status = e,
            }
        }
    }

    fn trigger_wifi_scan(&mut self, trigger_hw_scan: bool) {
        if self.wifi_scan_slot.in_flight {
            return;
        }
        self.wifi_scan_slot.spawn(move || {
            let ifaces = WifiManager::list_interfaces().map_err(|e| e.to_string())?;
            let Some(first) = ifaces.first() else {
                return Err("No Wi-Fi adapter found".into());
            };
            if trigger_hw_scan {
                let _ = WifiManager::trigger_scan(&first.guid);
            }
            WifiManager::list_networks(&first.guid).map_err(|e| e.to_string())
        });
    }

    fn trigger_bt_scan(&mut self, inquiry: bool) {
        if self.bt_scan_slot.in_flight {
            return;
        }
        self.bt_scan_slot.spawn(move || {
            let radio = BluetoothManager::radio_status();
            let devs = BluetoothManager::list_devices(inquiry).map_err(|e| e.to_string())?;
            Ok((radio, devs))
        });
    }

    pub fn render(&mut self, ctx: &mut UiCtx<'_>, state: &mut ShellState) {
        self.poll_workers(state);

        let wifi_open = state.is_open(PanelId::NetworkWifi);
        let bt_open = state.is_open(PanelId::NetworkBluetooth);
        if !wifi_open && !bt_open {
            self.last_open_panel = None;
            return;
        }

        let active_pid = if bt_open && self.last_open_panel != Some(PanelId::NetworkBluetooth) {
            self.tab = NetworkTab::Bluetooth;
            self.last_open_panel = Some(PanelId::NetworkBluetooth);
            PanelId::NetworkBluetooth
        } else if wifi_open && self.last_open_panel.is_none() {
            self.tab = NetworkTab::Wifi;
            self.last_open_panel = Some(PanelId::NetworkWifi);
            PanelId::NetworkWifi
        } else if bt_open {
            PanelId::NetworkBluetooth
        } else {
            PanelId::NetworkWifi
        };

        if self.dns_iface_input.text.is_empty() {
            let iface = if state.throughput.active_interface.is_empty() {
                "Wi-Fi"
            } else {
                &state.throughput.active_interface
            };
            self.dns_iface_input.set_text(iface);
        }
        if !self.init_dns_vpn_loaded {
            self.init_dns_vpn_loaded = true;
            self.wg_list_slot
                .spawn(|| WireGuardManager::list_profiles(None));
            self.trigger_wifi_scan(false);
            self.trigger_bt_scan(false);
        }

        let rect = anchor_panel(state, ctx.s(450.0), ctx.s(640.0), PanelCorner::TopRight);
        let inner = draw_panel_shell(ctx, rect, "Network & Connectivity", Some(active_pid), state);

        // Close both if X clicked
        if state.actions.iter().any(|a| matches!(a, ShellAction::ClosePanel(p) if *p == active_pid)) {
            state.actions.push(ShellAction::ClosePanel(PanelId::NetworkWifi));
            state.actions.push(ShellAction::ClosePanel(PanelId::NetworkBluetooth));
        }

        let tabs = [
            ("Wi-Fi", "wifi"),
            ("Bluetooth", "bluetooth"),
            ("DNS / VPN", "vpn_lock"),
        ];
        let tab_idx = match self.tab {
            NetworkTab::Wifi => 0,
            NetworkTab::Bluetooth => 1,
            NetworkTab::DnsVpn => 2,
        };
        let tab_r = Rect::new(inner.x, inner.y, inner.w, ctx.s(32.0));
        if let Some(picked) = draw_tab_bar(ctx, tab_r, &tabs, tab_idx) {
            self.tab = match picked {
                0 => NetworkTab::Wifi,
                1 => NetworkTab::Bluetooth,
                _ => NetworkTab::DnsVpn,
            };
        }

        let body = Rect::new(
            inner.x,
            tab_r.bottom() + ctx.s(8.0),
            inner.w,
            (inner.bottom() - tab_r.bottom() - ctx.s(8.0)).max(60.0),
        );

        match self.tab {
            NetworkTab::Wifi => self.render_wifi_tab(ctx, state, body),
            NetworkTab::Bluetooth => self.render_bluetooth_tab(ctx, state, body),
            NetworkTab::DnsVpn => self.render_dns_vpn_tab(ctx, state, body),
        }
    }

    fn render_wifi_tab(&mut self, ctx: &mut UiCtx<'_>, state: &mut ShellState, area: Rect) {
        // Quick action row (Scan + DNS/VPN jump)
        let top_h = ctx.s(30.0);
        let scan_r = Rect::new(area.x, area.y, ctx.s(96.0), top_h);
        if draw_button(ctx, scan_r, "Scan", Some("refresh"), self.wifi_scan_slot.in_flight) {
            self.trigger_wifi_scan(true);
        }
        let dns_r = Rect::new(scan_r.right() + ctx.s(6.0), area.y, ctx.s(76.0), top_h);
        if draw_button(ctx, dns_r, "DNS", Some("dns"), false) {
            self.tab = NetworkTab::DnsVpn;
        }
        let vpn_r = Rect::new(dns_r.right() + ctx.s(6.0), area.y, ctx.s(76.0), top_h);
        if draw_button(ctx, vpn_r, "VPN", Some("vpn_lock"), false) {
            self.tab = NetworkTab::DnsVpn;
        }
        let fam = ctx.font_ui().to_string();
        let _ = ctx.draw.draw_text(
            ctx.fonts,
            &self.wifi_status_msg,
            Rect::new(vpn_r.right() + ctx.s(6.0), area.y, (area.right() - vpn_r.right() - ctx.s(6.0)).max(20.0), top_h),
            &fam,
            ctx.s(11.0),
            FontWeight::Regular,
            false,
            TextAlign::CenterRight,
            TextWrap::NoWrap,
            panel_muted(ctx),
        );

        // WifiFan semicircular 2.4 / 5 / 6 GHz spectrum
        let fan_r = Rect::new(area.x, area.y + top_h + ctx.s(8.0), area.w, ctx.s(148.0));
        draw_control_card(ctx, fan_r, 0, false);
        let center = Point::new(fan_r.center().x, fan_r.bottom() - ctx.s(16.0));
        let max_r = (fan_r.h - ctx.s(26.0)).min(fan_r.w * 0.44);
        let ring_cols = [
            ctx.accent.with_alpha(0.32),
            ctx.accent2.with_alpha(0.36),
            ctx.colors.role("tertiary").with_alpha(0.38),
        ];
        for (i, ring_frac) in [0.48_f32, 0.73, 0.97].iter().enumerate() {
            let rr = max_r * *ring_frac;
            ctx.draw.draw_arc(center, rr, rr, -172.0, 164.0, ring_cols[i], 1.5);
        }
        for (lbl, ring_frac) in [("2.4G", 0.36_f32), ("5G", 0.61), ("6G", 0.86)] {
            let lx = center.x - max_r * ring_frac;
            let _ = ctx.draw.draw_text(
                ctx.fonts,
                lbl,
                Rect::new(lx - ctx.s(16.0), center.y - ctx.s(2.0), ctx.s(32.0), ctx.s(14.0)),
                &fam,
                ctx.s(9.5),
                FontWeight::SemiBold,
                false,
                TextAlign::Center,
                TextWrap::NoWrap,
                panel_muted(ctx),
            );
        }

        for net in &state.wifi_networks {
            let (pt, band_idx) = wifi_fan_polar(center, max_r, net);
            let col = if net.connected {
                ctx.accent
            } else if band_idx == 2 {
                ctx.colors.role("tertiary")
            } else if band_idx == 1 {
                ctx.accent2
            } else {
                panel_ink(ctx).with_alpha(0.75)
            };
            ctx.draw.draw_line(center, pt, col.with_alpha(0.28), 1.0);
            ctx.draw.draw_circle(pt, if net.connected { 5.5 } else { 3.8 }, col);
            if net.connected {
                ctx.draw.stroke_circle(pt, 8.5, ctx.accent, 1.3);
            }
        }

        // RX / TX Sparkline
        let tp_r = Rect::new(area.x, fan_r.bottom() + ctx.s(8.0), area.w, ctx.s(76.0));
        draw_control_card(ctx, tp_r, 1, false);
        let rx_s: Vec<f32> = state.rx_history.iter().copied().collect();
        let tx_s: Vec<f32> = state.tx_history.iter().copied().collect();
        let peak = rx_s
            .iter()
            .chain(tx_s.iter())
            .copied()
            .fold(1024.0_f32, f32::max);
        let half_w = (tp_r.w - ctx.s(24.0)) * 0.5;
        let _ = ctx.draw.draw_text(
            ctx.fonts,
            &format!("↓ {}", format_bytes_rate(state.throughput.rx_bytes_per_sec)),
            Rect::new(tp_r.x + ctx.s(10.0), tp_r.y + ctx.s(4.0), half_w, ctx.s(18.0)),
            &fam,
            ctx.s(11.0),
            FontWeight::SemiBold,
            false,
            TextAlign::CenterLeft,
            TextWrap::NoWrap,
            ctx.accent,
        );
        let _ = ctx.draw.draw_text(
            ctx.fonts,
            &format!("↑ {}", format_bytes_rate(state.throughput.tx_bytes_per_sec)),
            Rect::new(tp_r.x + ctx.s(14.0) + half_w, tp_r.y + ctx.s(4.0), half_w, ctx.s(18.0)),
            &fam,
            ctx.s(11.0),
            FontWeight::SemiBold,
            false,
            TextAlign::CenterRight,
            TextWrap::NoWrap,
            ctx.accent2,
        );
        draw_sparkline(
            ctx,
            Rect::new(tp_r.x + ctx.s(8.0), tp_r.y + ctx.s(24.0), half_w, ctx.s(44.0)),
            &rx_s,
            peak,
            ctx.accent,
        );
        draw_sparkline(
            ctx,
            Rect::new(tp_r.x + ctx.s(16.0) + half_w, tp_r.y + ctx.s(24.0), half_w, ctx.s(44.0)),
            &tx_s,
            peak,
            ctx.accent2,
        );

        // Optional WPA2 Password Prompt
        let mut list_top = tp_r.bottom() + ctx.s(8.0);
        if let Some(ssid) = self.password_prompt_ssid.clone() {
            let pr = Rect::new(area.x, list_top, area.w, ctx.s(76.0));
            draw_control_card(ctx, pr, 2, true);
            let _ = ctx.draw.draw_text(
                ctx.fonts,
                &format!("Connect to \"{ssid}\""),
                Rect::new(pr.x + ctx.s(10.0), pr.y + ctx.s(6.0), pr.w - ctx.s(20.0), ctx.s(18.0)),
                &fam,
                ctx.s(12.0),
                FontWeight::SemiBold,
                false,
                TextAlign::CenterLeft,
                TextWrap::NoWrap,
                panel_ink(ctx),
            );
            let field_r = Rect::new(pr.x + ctx.s(10.0), pr.y + ctx.s(30.0), pr.w - ctx.s(160.0), ctx.s(34.0));
            let submitted = draw_text_field(ctx, field_r, &mut self.password_input, "wifi_psk");
            let conn_r = Rect::new(field_r.right() + ctx.s(6.0), field_r.y, ctx.s(72.0), ctx.s(34.0));
            let canc_r = Rect::new(conn_r.right() + ctx.s(4.0), field_r.y, ctx.s(68.0), ctx.s(34.0));
            if draw_button(ctx, conn_r, "Join", None, true) || submitted {
                let psk = self.password_input.text.clone();
                let target_ssid = ssid.clone();
                self.password_prompt_ssid = None;
                self.password_input.clear();
                self.wifi_action_slot.spawn(move || {
                    let ifaces = WifiManager::list_interfaces().map_err(|e| e.to_string())?;
                    let guid = &ifaces.first().ok_or("No Wi-Fi adapter")?.guid;
                    WifiManager::connect(guid, &target_ssid, Some(&psk))
                        .map(|_| format!("Connected to {target_ssid}"))
                        .map_err(|e| e.to_string())
                });
            }
            if draw_button(ctx, canc_r, "Cancel", None, false) {
                self.password_prompt_ssid = None;
                self.password_input.clear();
            }
            list_top = pr.bottom() + ctx.s(8.0);
        }

        // Wi-Fi list
        let list_vp = Rect::new(area.x, list_top, area.w, (area.bottom() - list_top).max(40.0));
        self.scroll.update(list_vp, ctx.input);
        let row_h = ctx.s(48.0);
        let mut cy = list_vp.y - self.scroll.offset;
        {
            let _clip = ClipGuard::push(ctx.draw, list_vp);
            let nets = state.wifi_networks.clone();
            for (i, net) in nets.iter().enumerate() {
                let rr = Rect::new(list_vp.x, cy, list_vp.w - ctx.s(6.0), row_h - ctx.s(4.0));
                if rr.bottom() >= list_vp.y && rr.y <= list_vp.bottom() {
                    draw_control_card(ctx, rr, i, net.connected);
                    let band_str = match net.band {
                        WifiBand::Band24GHz => "2.4G",
                        WifiBand::Band5GHz => "5G",
                        WifiBand::Band6GHz => "6G",
                        WifiBand::Unknown => "",
                    };
                    let sec_str = match net.security {
                        WifiSecurity::Open => "Open",
                        WifiSecurity::Wep => "WEP",
                        WifiSecurity::Wpa => "WPA",
                        WifiSecurity::Wpa2 => "WPA2",
                        WifiSecurity::Wpa3 => "WPA3",
                        WifiSecurity::Enterprise => "802.1X",
                        WifiSecurity::Unknown => "Secured",
                    };
                    let _ = ctx.draw.draw_icon(
                        ctx.fonts,
                        "wifi",
                        Rect::new(rr.x + ctx.s(8.0), rr.y, ctx.s(24.0), rr.h),
                        ctx.s(17.0),
                        if net.connected { ctx.accent } else { panel_ink(ctx) },
                    );
                    let _ = ctx.draw.draw_text(
                        ctx.fonts,
                        &net.ssid,
                        Rect::new(rr.x + ctx.s(36.0), rr.y + ctx.s(4.0), rr.w - ctx.s(175.0), ctx.s(18.0)),
                        &fam,
                        ctx.s(12.5),
                        FontWeight::SemiBold,
                        false,
                        TextAlign::CenterLeft,
                        TextWrap::NoWrap,
                        panel_ink(ctx),
                    );
                    let _ = ctx.draw.draw_text(
                        ctx.fonts,
                        &format!("{}% · {} · Ch{} {} ({} dBm)", net.signal_percent, sec_str, net.channel, band_str, net.rssi_dbm),
                        Rect::new(rr.x + ctx.s(36.0), rr.y + ctx.s(22.0), rr.w - ctx.s(175.0), ctx.s(16.0)),
                        &fam,
                        ctx.s(10.5),
                        FontWeight::Regular,
                        false,
                        TextAlign::CenterLeft,
                        TextWrap::NoWrap,
                        panel_muted(ctx),
                    );

                    if net.connected {
                        let disc_r = Rect::new(rr.right() - ctx.s(86.0), rr.y + ctx.s(8.0), ctx.s(78.0), ctx.s(28.0));
                        if draw_button(ctx, disc_r, "Disconnect", None, true) {
                            self.wifi_action_slot.spawn(|| {
                                let ifaces = WifiManager::list_interfaces().map_err(|e| e.to_string())?;
                                let guid = &ifaces.first().ok_or("No Wi-Fi adapter")?.guid;
                                WifiManager::disconnect(guid)
                                    .map(|_| "Disconnected".into())
                                    .map_err(|e| e.to_string())
                            });
                        }
                    } else {
                        if net.saved && !net.profile_name.is_empty() {
                            let fgt_r = Rect::new(rr.right() - ctx.s(132.0), rr.y + ctx.s(8.0), ctx.s(54.0), ctx.s(28.0));
                            if draw_button(ctx, fgt_r, "Forget", None, false) {
                                let prof = net.profile_name.clone();
                                self.wifi_action_slot.spawn(move || {
                                    let ifaces = WifiManager::list_interfaces().map_err(|e| e.to_string())?;
                                    let guid = &ifaces.first().ok_or("No Wi-Fi adapter")?.guid;
                                    WifiManager::forget(guid, &prof)
                                        .map(|_| format!("Forgot {prof}"))
                                        .map_err(|e| e.to_string())
                                });
                            }
                        }
                        let join_r = Rect::new(rr.right() - ctx.s(72.0), rr.y + ctx.s(8.0), ctx.s(64.0), ctx.s(28.0));
                        if draw_button(ctx, join_r, "Connect", None, false) {
                            if net.saved || net.security == WifiSecurity::Open {
                                let ssid = net.ssid.clone();
                                self.wifi_action_slot.spawn(move || {
                                    let ifaces = WifiManager::list_interfaces().map_err(|e| e.to_string())?;
                                    let guid = &ifaces.first().ok_or("No Wi-Fi adapter")?.guid;
                                    WifiManager::connect(guid, &ssid, None)
                                        .map(|_| format!("Connected to {ssid}"))
                                        .map_err(|e| e.to_string())
                                });
                            } else {
                                self.password_prompt_ssid = Some(net.ssid.clone());
                                self.password_input.clear();
                                *ctx.active_focus = Some("wifi_psk".into());
                            }
                        }
                    }
                }
                cy += row_h;
            }
        }
        self.scroll.content_height = (state.wifi_networks.len() as f32 * row_h).max(list_vp.h);
        draw_scrollbar(ctx, list_vp, &self.scroll);
    }

    fn render_bluetooth_tab(&mut self, ctx: &mut UiCtx<'_>, state: &mut ShellState, area: Rect) {
        let top_h = ctx.s(30.0);
        let scan_r = Rect::new(area.x, area.y, ctx.s(110.0), top_h);
        if draw_button(ctx, scan_r, "Discover", Some("refresh"), self.bt_scan_slot.in_flight) {
            self.trigger_bt_scan(true);
        }
        let fam = ctx.font_ui().to_string();
        let radio_txt = self
            .bt_radio
            .as_ref()
            .map(|r| {
                format!(
                    "{} · {}",
                    if r.present { "Radio Ready" } else { "No Radio" },
                    r.address.as_deref().unwrap_or("")
                )
            })
            .unwrap_or_else(|| self.bt_status_msg.clone());
        let _ = ctx.draw.draw_text(
            ctx.fonts,
            &radio_txt,
            Rect::new(scan_r.right() + ctx.s(8.0), area.y, (area.right() - scan_r.right() - ctx.s(8.0)).max(20.0), top_h),
            &fam,
            ctx.s(11.0),
            FontWeight::Regular,
            false,
            TextAlign::CenterRight,
            TextWrap::NoWrap,
            panel_muted(ctx),
        );

        // OrbitMap 3-ring visualizer
        let orb_r = Rect::new(area.x, area.y + top_h + ctx.s(8.0), area.w, ctx.s(186.0));
        draw_control_card(ctx, orb_r, 0, false);
        let center = orb_r.center();
        let max_rad = (orb_r.h * 0.44).min(orb_r.w * 0.44);
        let ring_radii = [max_rad * 0.36, max_rad * 0.66, max_rad * 0.96];
        for (i, &rr) in ring_radii.iter().enumerate() {
            let col = if i == 0 {
                ctx.accent.with_alpha(0.55)
            } else if i == 1 {
                ctx.accent2.with_alpha(0.42)
            } else {
                panel_muted(ctx).with_alpha(0.28)
            };
            ctx.draw.stroke_circle(center, rr, col, 1.4);
        }
        ctx.draw.draw_circle(center, ctx.s(10.0), ctx.accent.with_alpha(0.25));
        let _ = ctx.draw.draw_icon(
            ctx.fonts,
            "bluetooth",
            Rect::new(center.x - ctx.s(10.0), center.y - ctx.s(10.0), ctx.s(20.0), ctx.s(20.0)),
            ctx.s(14.0),
            ctx.accent,
        );

        let mut ring_counts = [0usize; 3];
        for dev in &state.bt_devices {
            ring_counts[orbit_ring_index(dev)] += 1;
        }
        let mut ring_seen = [0usize; 3];
        let time_s = ctx.input.now_secs as f32;

        for dev in &state.bt_devices {
            let ring = orbit_ring_index(dev);
            let idx = ring_seen[ring];
            ring_seen[ring] += 1;
            let count = ring_counts[ring].max(1);
            let speed = [0.25_f32, -0.16, 0.10][ring];
            let angle = (idx as f32 / count as f32) * 2.0 * PI + time_s * speed;
            let rr = ring_radii[ring];
            let pos = Point::new(center.x + rr * angle.cos(), center.y + rr * angle.sin());
            let selected = self.selected_bt_addr.as_deref() == Some(dev.address.as_str());
            let col = match ring {
                0 => ctx.accent,
                1 => ctx.accent2,
                _ => panel_ink(ctx).with_alpha(0.65),
            };
            ctx.draw.draw_circle(pos, if selected { 7.5 } else { 5.5 }, col);
            if selected {
                ctx.draw.stroke_circle(pos, 10.5, ctx.accent, 1.5);
            }
            let hit_r = Rect::new(pos.x - 10.0, pos.y - 10.0, 20.0, 20.0);
            if ctx.input.clicked(hit_r) {
                self.selected_bt_addr = Some(dev.address.clone());
            }
        }

        // Pairing Prompt if active
        let mut list_top = orb_r.bottom() + ctx.s(8.0);
        if let Some(target) = self.bt_pair_target.clone() {
            let pr = Rect::new(area.x, list_top, area.w, ctx.s(76.0));
            draw_control_card(ctx, pr, 1, true);
            let _ = ctx.draw.draw_text(
                ctx.fonts,
                &format!("Pair \"{}\" ({})", target.name, target.address),
                Rect::new(pr.x + ctx.s(10.0), pr.y + ctx.s(6.0), pr.w - ctx.s(20.0), ctx.s(18.0)),
                &fam,
                ctx.s(12.0),
                FontWeight::SemiBold,
                false,
                TextAlign::CenterLeft,
                TextWrap::NoWrap,
                panel_ink(ctx),
            );
            let pin_r = Rect::new(pr.x + ctx.s(10.0), pr.y + ctx.s(30.0), pr.w - ctx.s(170.0), ctx.s(34.0));
            let submitted = draw_text_field(ctx, pin_r, &mut self.bt_pin_input, "bt_pin");
            let pair_r = Rect::new(pin_r.right() + ctx.s(6.0), pin_r.y, ctx.s(78.0), ctx.s(34.0));
            let canc_r = Rect::new(pair_r.right() + ctx.s(4.0), pin_r.y, ctx.s(68.0), ctx.s(34.0));
            if draw_button(ctx, pair_r, "Pair", None, true) || submitted {
                self.bt_status_msg = format!("Opening Windows Bluetooth pairing for {}…", target.name);
                open_url("ms-settings:bluetooth");
                self.bt_pair_target = None;
                self.bt_pin_input.clear();
            }
            if draw_button(ctx, canc_r, "Cancel", None, false) {
                self.bt_pair_target = None;
                self.bt_pin_input.clear();
            }
            list_top = pr.bottom() + ctx.s(8.0);
        }

        // Device list
        let list_vp = Rect::new(area.x, list_top, area.w, (area.bottom() - list_top).max(40.0));
        self.scroll.update(list_vp, ctx.input);
        let row_h = ctx.s(46.0);
        let mut cy = list_vp.y - self.scroll.offset;
        {
            let _clip = ClipGuard::push(ctx.draw, list_vp);
            let devs = state.bt_devices.clone();
            for (i, dev) in devs.iter().enumerate() {
                let rr = Rect::new(list_vp.x, cy, list_vp.w - ctx.s(6.0), row_h - ctx.s(4.0));
                if rr.bottom() >= list_vp.y && rr.y <= list_vp.bottom() {
                    let sel = self.selected_bt_addr.as_deref() == Some(dev.address.as_str());
                    draw_control_card(ctx, rr, i, dev.connected || sel);
                    let badge = if dev.connected {
                        "Connected"
                    } else if dev.paired {
                        "Paired"
                    } else {
                        "Nearby"
                    };
                    let _ = ctx.draw.draw_text(
                        ctx.fonts,
                        &dev.name,
                        Rect::new(rr.x + ctx.s(10.0), rr.y + ctx.s(4.0), rr.w - ctx.s(96.0), ctx.s(18.0)),
                        &fam,
                        ctx.s(12.5),
                        FontWeight::SemiBold,
                        false,
                        TextAlign::CenterLeft,
                        TextWrap::NoWrap,
                        panel_ink(ctx),
                    );
                    let _ = ctx.draw.draw_text(
                        ctx.fonts,
                        &format!("{} · {} · {badge}", dev.category, dev.address),
                        Rect::new(rr.x + ctx.s(10.0), rr.y + ctx.s(22.0), rr.w - ctx.s(96.0), ctx.s(16.0)),
                        &fam,
                        ctx.s(10.5),
                        FontWeight::Regular,
                        false,
                        TextAlign::CenterLeft,
                        TextWrap::NoWrap,
                        panel_muted(ctx),
                    );
                    let btn_r = Rect::new(rr.right() - ctx.s(76.0), rr.y + ctx.s(7.0), ctx.s(68.0), ctx.s(28.0));
                    if draw_button(
                        ctx,
                        btn_r,
                        if dev.paired { "Manage" } else { "Pair" },
                        None,
                        dev.connected,
                    ) {
                        self.bt_pair_target = Some(dev.clone());
                        self.selected_bt_addr = Some(dev.address.clone());
                    }
                }
                cy += row_h;
            }
        }
        self.scroll.content_height = (state.bt_devices.len() as f32 * row_h).max(list_vp.h);
        draw_scrollbar(ctx, list_vp, &self.scroll);
    }

    fn render_dns_vpn_tab(&mut self, ctx: &mut UiCtx<'_>, state: &mut ShellState, area: Rect) {
        let fam = ctx.font_ui().to_string();
        let mut y = area.y;

        // DNS Card
        let dns_h = ctx.s(246.0);
        let dns_r = Rect::new(area.x, y, area.w, dns_h);
        draw_control_card(ctx, dns_r, 0, false);
        let pad = ctx.s(10.0);
        let _ = ctx.draw.draw_text(
            ctx.fonts,
            "DNS Resolver & DoT Probe",
            Rect::new(dns_r.x + pad, dns_r.y + ctx.s(8.0), dns_r.w - pad * 2.0, ctx.s(20.0)),
            &fam,
            ctx.s(12.5),
            FontWeight::Bold,
            false,
            TextAlign::CenterLeft,
            TextWrap::NoWrap,
            panel_ink(ctx),
        );

        let row1_y = dns_r.y + ctx.s(32.0);
        let half = (dns_r.w - pad * 2.0 - ctx.s(6.0)) * 0.5;
        draw_text_field(
            ctx,
            Rect::new(dns_r.x + pad, row1_y, half, ctx.s(30.0)),
            &mut self.dns_iface_input,
            "dns_iface",
        );
        draw_text_field(
            ctx,
            Rect::new(dns_r.x + pad + half + ctx.s(6.0), row1_y, half, ctx.s(30.0)),
            &mut self.dns_custom_server,
            "dns_srv",
        );

        let presets = [
            ("Cloudflare", "1.1.1.1", Some("1.0.0.1"), "one.one.one.one"),
            ("Quad9", "9.9.9.9", Some("149.112.112.112"), "dns.quad9.net"),
            ("Google", "8.8.8.8", Some("8.8.4.4"), "dns.google"),
        ];
        let row2_y = row1_y + ctx.s(36.0);
        let pw = (dns_r.w - pad * 2.0 - ctx.s(18.0)) / 4.0;
        for (i, (name, p1, p2, sni)) in presets.iter().enumerate() {
            let pr = Rect::new(dns_r.x + pad + i as f32 * (pw + ctx.s(6.0)), row2_y, pw, ctx.s(28.0));
            if draw_button(ctx, pr, name, None, self.dns_custom_server.text == *p1) {
                self.dns_custom_server.set_text(*p1);
                let iface = self.dns_iface_input.text.clone();
                let prim = (*p1).to_string();
                let sec = p2.map(String::from);
                let sni_s = (*sni).to_string();
                if let Ok(ip) = prim.parse::<IpAddr>() {
                    self.dns_probe_slot.spawn(move || {
                        DnsResolver::probe_server(ip, &sni_s, "example.com", Duration::from_secs(3))
                    });
                }
                self.dns_apply_slot.spawn(move || {
                    set_interface_dns(&iface, &prim, sec.as_deref())
                        .map(|_| format!("DNS set to {prim} on {iface}"))
                        .map_err(|e| e.to_string())
                });
            }
        }
        let dhcp_r = Rect::new(dns_r.x + pad + 3.0 * (pw + ctx.s(6.0)), row2_y, pw, ctx.s(28.0));
        if draw_button(ctx, dhcp_r, "DHCP", None, false) {
            let iface = self.dns_iface_input.text.clone();
            self.dns_apply_slot.spawn(move || {
                reset_interface_dns_dhcp(&iface)
                    .map(|_| format!("Reset DNS to DHCP on {iface}"))
                    .map_err(|e| e.to_string())
            });
        }

        let row3_y = row2_y + ctx.s(36.0);
        let probe_r = Rect::new(dns_r.x + pad, row3_y, ctx.s(110.0), ctx.s(28.0));
        if draw_button(ctx, probe_r, "Probe DoT", Some("dns"), self.dns_probe_slot.in_flight) {
            let srv = if self.dns_custom_server.text.trim().is_empty() {
                "1.1.1.1".to_string()
            } else {
                self.dns_custom_server.text.trim().to_string()
            };
            if let Ok(ip) = srv.parse::<IpAddr>() {
                let sni = match srv.as_str() {
                    "9.9.9.9" => "dns.quad9.net",
                    "8.8.8.8" => "dns.google",
                    _ => "one.one.one.one",
                }
                .to_string();
                self.dns_probe_slot.spawn(move || {
                    DnsResolver::probe_server(ip, &sni, "example.com", Duration::from_secs(3))
                });
            } else {
                self.dns_vpn_status = "Invalid IPv4/IPv6 DNS address".into();
            }
        }

        // Custom label note for DNS server
        let lbl_r = Rect::new(probe_r.right() + ctx.s(6.0), row3_y, (dns_r.right() - pad - probe_r.right() - ctx.s(68.0)).max(40.0), ctx.s(28.0));
        draw_text_field(ctx, lbl_r, &mut self.dns_label_input, "dns_lbl");
        let save_lbl_r = Rect::new(lbl_r.right() + ctx.s(4.0), row3_y, ctx.s(58.0), ctx.s(28.0));
        if draw_button(ctx, save_lbl_r, "Save", None, false) && !self.dns_custom_server.text.trim().is_empty() {
            state.dns_cfg.labels.insert(
                self.dns_custom_server.text.trim().to_string(),
                self.dns_label_input.text.trim().to_string(),
            );
            let _ = save_json(&state.paths.config_dir.join("dns.json"), &state.dns_cfg);
            self.dns_vpn_status = "Saved DNS label".into();
        }

        let probe_summary = if let Some(ref pr) = self.dns_probe_result {
            format!(
                "{} | UDP: {} ({}ms) | DoT/853: {} ({}ms) | Hijack: {}",
                pr.server,
                if pr.udp_ok { "OK" } else { "Fail" },
                pr.udp_latency_ms.unwrap_or(0),
                if pr.dot_ok { "OK" } else { "Fail" },
                pr.dot_latency_ms.unwrap_or(0),
                if pr.udp_intercepted { "INTERCEPTED!" } else { "Clean" }
            )
        } else if !self.dns_vpn_status.is_empty() {
            self.dns_vpn_status.clone()
        } else {
            let _ = parse_dns_response(&[], None, 0); // link sanity check only if needed; skipped
            "Select a DNS preset or enter IP and Probe DoT".into()
        };
        let _ = ctx.draw.draw_text(
            ctx.fonts,
            &probe_summary,
            Rect::new(dns_r.x + pad, row3_y + ctx.s(34.0), dns_r.w - pad * 2.0, ctx.s(64.0)),
            &fam,
            ctx.s(11.0),
            FontWeight::Regular,
            false,
            TextAlign::TopLeft,
            TextWrap::Wrap,
            panel_muted(ctx),
        );

        y += dns_h + ctx.s(10.0);

        // WireGuard VPN Card
        let vpn_r = Rect::new(area.x, y, area.w, (area.bottom() - y).max(90.0));
        draw_control_card(ctx, vpn_r, 1, false);
        let _ = ctx.draw.draw_text(
            ctx.fonts,
            "WireGuard VPN Tunnels",
            Rect::new(vpn_r.x + pad, vpn_r.y + ctx.s(8.0), vpn_r.w - ctx.s(110.0), ctx.s(22.0)),
            &fam,
            ctx.s(12.5),
            FontWeight::Bold,
            false,
            TextAlign::CenterLeft,
            TextWrap::NoWrap,
            panel_ink(ctx),
        );
        let ref_wg = Rect::new(vpn_r.right() - pad - ctx.s(80.0), vpn_r.y + ctx.s(6.0), ctx.s(80.0), ctx.s(26.0));
        if draw_button(ctx, ref_wg, "Refresh", Some("refresh"), self.wg_list_slot.in_flight) {
            self.wg_list_slot
                .spawn(|| WireGuardManager::list_profiles(None));
        }

        let mut wy = vpn_r.y + ctx.s(38.0);
        if self.wg_profiles.is_empty() {
            let _ = ctx.draw.draw_text(
                ctx.fonts,
                "No WireGuard .conf profiles found in C:\\ProgramData\\WireGuard\\Configurations",
                Rect::new(vpn_r.x + pad, wy, vpn_r.w - pad * 2.0, ctx.s(40.0)),
                &fam,
                ctx.s(11.0),
                FontWeight::Regular,
                false,
                TextAlign::TopLeft,
                TextWrap::Wrap,
                panel_muted(ctx),
            );
        } else {
            let profiles = self.wg_profiles.clone();
            for p in profiles {
                if wy + ctx.s(36.0) > vpn_r.bottom() - ctx.s(6.0) {
                    break;
                }
                let pr = Rect::new(vpn_r.x + pad, wy, vpn_r.w - pad * 2.0, ctx.s(34.0));
                let _ = ctx.draw.draw_text(
                    ctx.fonts,
                    &format!(
                        "{} ({})",
                        p.name,
                        p.endpoint.as_deref().unwrap_or("local")
                    ),
                    Rect::new(pr.x, pr.y, pr.w - ctx.s(92.0), pr.h),
                    &fam,
                    ctx.s(11.5),
                    FontWeight::Medium,
                    false,
                    TextAlign::CenterLeft,
                    TextWrap::NoWrap,
                    panel_ink(ctx),
                );
                let btn_r = Rect::new(pr.right() - ctx.s(86.0), pr.y + ctx.s(3.0), ctx.s(86.0), ctx.s(28.0));
                if draw_button(
                    ctx,
                    btn_r,
                    if p.active { "Disconnect" } else { "Connect" },
                    Some("vpn_lock"),
                    p.active,
                ) {
                    if p.active {
                        let name = p.name.clone();
                        self.wg_action_slot.spawn(move || {
                            WireGuardManager::disconnect(&name)
                                .map(|_| format!("Disconnected {name}"))
                                .map_err(|e| e.to_string())
                        });
                    } else {
                        let path = p.path.clone();
                        let name = p.name.clone();
                        self.wg_action_slot.spawn(move || {
                            WireGuardManager::connect(&path)
                                .map(|_| format!("Connected {name}"))
                                .map_err(|e| e.to_string())
                        });
                    }
                }
                wy += ctx.s(38.0);
            }
        }
    }
}

/// SystemPanelView: 3 SemiCircularGraph gauges (CPU/RAM/Disk) + CPU history + ScreenTools.
pub struct SystemPanelView;

impl Default for SystemPanelView {
    fn default() -> Self {
        Self::new()
    }
}

impl SystemPanelView {
    pub fn new() -> Self {
        Self
    }

    pub fn render(&mut self, ctx: &mut UiCtx<'_>, state: &mut ShellState) {
        if !state.is_open(PanelId::System) {
            return;
        }
        let rect = anchor_panel(state, ctx.s(460.0), ctx.s(470.0), PanelCorner::TopRight);
        let inner = draw_panel_shell(ctx, rect, "System Monitor & Screen Tools", Some(PanelId::System), state);
        let fam = ctx.font_ui().to_string();

        // 3 SemiCircularGraph gauges
        let gauge_card = Rect::new(inner.x, inner.y, inner.w, ctx.s(140.0));
        draw_control_card(ctx, gauge_card, 0, false);
        let col_w = gauge_card.w / 3.0;
        let cy = gauge_card.y + ctx.s(68.0);
        let rad = ctx.s(44.0);
        draw_semi_gauge(
            ctx,
            Point::new(gauge_card.x + col_w * 0.5, cy),
            rad,
            state.vitals.cpu_percent / 100.0,
            "CPU",
            &format!("{:.0}%", state.vitals.cpu_percent),
            ctx.accent,
        );
        draw_semi_gauge(
            ctx,
            Point::new(gauge_card.x + col_w * 1.5, cy),
            rad,
            state.vitals.ram_percent / 100.0,
            "RAM",
            &format!("{:.0}%", state.vitals.ram_percent),
            ctx.accent2,
        );
        draw_semi_gauge(
            ctx,
            Point::new(gauge_card.x + col_w * 2.5, cy),
            rad,
            state.vitals.disk_percent / 100.0,
            "Disk",
            &format!("{:.0}%", state.vitals.disk_percent),
            ctx.colors.role("tertiary"),
        );

        let stats_txt = format!(
            "RAM: {:.1}/{:.1} GB   Temp: {}   Uptime: {}   Profile: {}",
            state.vitals.ram_used_mb as f32 / 1024.0,
            state.vitals.ram_total_mb as f32 / 1024.0,
            state
                .vitals
                .temp_celsius
                .map(|t| format!("{t:.0}°C"))
                .unwrap_or_else(|| "N/A".into()),
            format_uptime(state.vitals.uptime_secs),
            state.power_profile.label()
        );
        let _ = ctx.draw.draw_text(
            ctx.fonts,
            &stats_txt,
            Rect::new(gauge_card.x + ctx.s(10.0), gauge_card.bottom() - ctx.s(26.0), gauge_card.w - ctx.s(20.0), ctx.s(20.0)),
            &fam,
            ctx.s(11.0),
            FontWeight::Medium,
            false,
            TextAlign::Center,
            TextWrap::NoWrap,
            panel_muted(ctx),
        );

        // CPU Sparkline
        let spark_card = Rect::new(inner.x, gauge_card.bottom() + ctx.s(10.0), inner.w, ctx.s(100.0));
        draw_control_card(ctx, spark_card, 1, false);
        let _ = ctx.draw.draw_text(
            ctx.fonts,
            "CPU History",
            Rect::new(spark_card.x + ctx.s(12.0), spark_card.y + ctx.s(6.0), spark_card.w - ctx.s(24.0), ctx.s(18.0)),
            &fam,
            ctx.s(11.5),
            FontWeight::SemiBold,
            false,
            TextAlign::CenterLeft,
            TextWrap::NoWrap,
            panel_ink(ctx),
        );
        let hist: Vec<f32> = state.cpu_history.iter().copied().collect();
        draw_sparkline(
            ctx,
            Rect::new(spark_card.x + ctx.s(10.0), spark_card.y + ctx.s(28.0), spark_card.w - ctx.s(20.0), ctx.s(62.0)),
            &hist,
            100.0,
            ctx.accent,
        );

        // ScreenTools (sound toggle, Record/Stop, Screenshot, SharePicker)
        let tools_card = Rect::new(inner.x, spark_card.bottom() + ctx.s(10.0), inner.w, (inner.bottom() - spark_card.bottom() - ctx.s(10.0)).max(96.0));
        draw_control_card(ctx, tools_card, 2, false);
        let _ = ctx.draw.draw_text(
            ctx.fonts,
            "Screen Tools",
            Rect::new(tools_card.x + ctx.s(12.0), tools_card.y + ctx.s(8.0), tools_card.w - ctx.s(24.0), ctx.s(20.0)),
            &fam,
            ctx.s(12.0),
            FontWeight::Bold,
            false,
            TextAlign::CenterLeft,
            TextWrap::NoWrap,
            panel_ink(ctx),
        );

        let pad = ctx.s(10.0);
        let row1_y = tools_card.y + ctx.s(34.0);
        let bw = (tools_card.w - pad * 2.0 - ctx.s(8.0)) * 0.5;
        let bh = ctx.s(36.0);

        let sound_lbl = if state.screen_record_cfg.sound { "Audio: On" } else { "Audio: Off" };
        if draw_button(
            ctx,
            Rect::new(tools_card.x + pad, row1_y, bw, bh),
            sound_lbl,
            Some(if state.screen_record_cfg.sound { "mic" } else { "mic_off" }),
            state.screen_record_cfg.sound,
        ) {
            state.screen_record_cfg.sound = !state.screen_record_cfg.sound;
            let _ = save_json(
                &state.paths.config_dir.join("screenrecord.json"),
                &state.screen_record_cfg,
            );
        }

        let rec_lbl = if state.recording_active {
            let secs = state
                .recording_started
                .map(|t| t.elapsed().as_secs())
                .unwrap_or(0);
            format!("Stop ({})", format_duration_mmss(secs))
        } else {
            "Record Screen".into()
        };
        if draw_button(
            ctx,
            Rect::new(tools_card.x + pad + bw + ctx.s(8.0), row1_y, bw, bh),
            &rec_lbl,
            Some("radio_button_checked"),
            state.recording_active,
        ) {
            state.actions.push(ShellAction::ToggleRecord);
        }

        let row2_y = row1_y + bh + ctx.s(8.0);
        if draw_button(
            ctx,
            Rect::new(tools_card.x + pad, row2_y, bw, bh),
            "Screenshot",
            Some("screenshot"),
            false,
        ) {
            state.actions.push(ShellAction::TakeScreenshotFull);
        }
        if draw_button(
            ctx,
            Rect::new(tools_card.x + pad + bw + ctx.s(8.0), row2_y, bw, bh),
            "Share Picker",
            Some("dashboard"),
            state.is_open(PanelId::SharePicker),
        ) {
            state.actions.push(ShellAction::OpenPanel(PanelId::SharePicker));
        }
    }
}

/// UpdatesPanelView: `winget` package list with multi-select, refresh, and Update buttons.
pub struct UpdatesPanelView {
    pub selected: HashSet<String>,
    pub scroll: ScrollState,
    pub status: String,
    refresh_slot: AsyncSlot<Result<Vec<WingetPackage>, String>>,
    upgrade_slot: AsyncSlot<(Vec<String>, Vec<String>)>,
    auto_fetched: bool,
}

impl Default for UpdatesPanelView {
    fn default() -> Self {
        Self::new()
    }
}

impl UpdatesPanelView {
    pub fn new() -> Self {
        Self {
            selected: HashSet::new(),
            scroll: ScrollState::default(),
            status: String::new(),
            refresh_slot: AsyncSlot::default(),
            upgrade_slot: AsyncSlot::default(),
            auto_fetched: false,
        }
    }

    pub fn is_busy(&self) -> bool {
        self.refresh_slot.in_flight || self.upgrade_slot.in_flight
    }

    fn poll_workers(&mut self, state: &mut ShellState) {
        if let Some(res) = self.refresh_slot.poll() {
            match res {
                Ok(pkgs) => {
                    self.status = format!("{} upgrades available", pkgs.len());
                    state.winget_updates = pkgs;
                }
                Err(e) => self.status = e,
            }
        }
        if let Some((ok_ids, errs)) = self.upgrade_slot.poll() {
            for id in &ok_ids {
                self.selected.remove(id);
            }
            if errs.is_empty() {
                self.status = format!("Updated {} package(s)", ok_ids.len());
                state.actions.push(ShellAction::Notify {
                    title: "Winget Updates Complete".into(),
                    body: format!("Successfully updated {} package(s).", ok_ids.len()),
                    critical: false,
                });
            } else {
                self.status = format!("{} ok, {} failed: {}", ok_ids.len(), errs.len(), errs[0]);
            }
            self.trigger_refresh();
        }
    }

    fn trigger_refresh(&mut self) {
        if self.refresh_slot.in_flight {
            return;
        }
        self.status = "Checking winget updates…".into();
        self.refresh_slot
            .spawn(|| check_winget_updates().map_err(|e| e.to_string()));
    }

    fn trigger_upgrade(&mut self, ids: Vec<String>) {
        if ids.is_empty() || self.upgrade_slot.in_flight {
            return;
        }
        self.status = format!("Updating {} package(s)…", ids.len());
        self.upgrade_slot.spawn(move || {
            let mut ok = Vec::new();
            let mut errs = Vec::new();
            for id in ids {
                match upgrade_winget_package(&id) {
                    Ok(()) => ok.push(id),
                    Err(e) => errs.push(format!("{id}: {e}")),
                }
            }
            (ok, errs)
        });
    }

    pub fn render(&mut self, ctx: &mut UiCtx<'_>, state: &mut ShellState) {
        self.poll_workers(state);
        if !state.is_open(PanelId::Updates) {
            return;
        }
        if !self.auto_fetched && state.winget_updates.is_empty() {
            self.auto_fetched = true;
            self.trigger_refresh();
        }

        let rect = anchor_panel(state, ctx.s(500.0), ctx.s(520.0), PanelCorner::TopRight);
        let inner = draw_panel_shell(ctx, rect, "Software Updates (winget)", Some(PanelId::Updates), state);
        let fam = ctx.font_ui().to_string();

        // Toolbar
        let tb_h = ctx.s(32.0);
        let ref_r = Rect::new(inner.x, inner.y, ctx.s(86.0), tb_h);
        if draw_button(ctx, ref_r, "Refresh", Some("refresh"), self.refresh_slot.in_flight) {
            self.trigger_refresh();
        }
        let all_selected = !state.winget_updates.is_empty()
            && state.winget_updates.iter().all(|p| self.selected.contains(&p.id));
        let sel_r = Rect::new(ref_r.right() + ctx.s(6.0), inner.y, ctx.s(96.0), tb_h);
        if draw_button(
            ctx,
            sel_r,
            if all_selected { "Select None" } else { "Select All" },
            None,
            all_selected,
        ) {
            if all_selected {
                self.selected.clear();
            } else {
                for p in &state.winget_updates {
                    self.selected.insert(p.id.clone());
                }
            }
        }
        let upd_r = Rect::new(sel_r.right() + ctx.s(6.0), inner.y, ctx.s(132.0), tb_h);
        let upd_lbl = format!("Update ({})", self.selected.len());
        if draw_button(ctx, upd_r, &upd_lbl, Some("system_update"), !self.selected.is_empty()) {
            let ids: Vec<String> = self.selected.iter().cloned().collect();
            self.trigger_upgrade(ids);
        }
        if self.is_busy() {
            draw_spinner(
                ctx,
                Point::new(inner.right() - ctx.s(16.0), inner.y + tb_h * 0.5),
                ctx.s(9.0),
                ctx.accent,
            );
        }

        let status_r = Rect::new(inner.x, inner.y + tb_h + ctx.s(6.0), inner.w, ctx.s(20.0));
        let _ = ctx.draw.draw_text(
            ctx.fonts,
            if self.status.is_empty() {
                "Ready"
            } else {
                &self.status
            },
            status_r,
            &fam,
            ctx.s(11.0),
            FontWeight::Regular,
            false,
            TextAlign::CenterLeft,
            TextWrap::NoWrap,
            panel_muted(ctx),
        );

        let list_vp = Rect::new(
            inner.x,
            status_r.bottom() + ctx.s(6.0),
            inner.w,
            (inner.bottom() - status_r.bottom() - ctx.s(6.0)).max(60.0),
        );
        self.scroll.update(list_vp, ctx.input);
        let row_h = ctx.s(54.0);
        let mut cy = list_vp.y - self.scroll.offset;

        {
            let _clip = ClipGuard::push(ctx.draw, list_vp);
            if state.winget_updates.is_empty() && !self.refresh_slot.in_flight {
                let _ = ctx.draw.draw_text(
                    ctx.fonts,
                    "All winget packages are up to date.",
                    list_vp,
                    &fam,
                    ctx.s(13.0),
                    FontWeight::Medium,
                    false,
                    TextAlign::Center,
                    TextWrap::NoWrap,
                    panel_muted(ctx),
                );
            } else {
                let pkgs = state.winget_updates.clone();
                for (i, pkg) in pkgs.iter().enumerate() {
                    let rr = Rect::new(list_vp.x, cy, list_vp.w - ctx.s(6.0), row_h - ctx.s(4.0));
                    if rr.bottom() >= list_vp.y && rr.y <= list_vp.bottom() {
                        let checked = self.selected.contains(&pkg.id);
                        draw_control_card(ctx, rr, i, checked);

                        let chk_r = Rect::new(rr.x + ctx.s(8.0), rr.y + ctx.s(11.0), ctx.s(26.0), ctx.s(26.0));
                        if draw_button(ctx, chk_r, "", Some(if checked { "check" } else { "" }), checked) {
                            if checked {
                                self.selected.remove(&pkg.id);
                            } else {
                                self.selected.insert(pkg.id.clone());
                            }
                        }

                        let _ = ctx.draw.draw_text(
                            ctx.fonts,
                            &pkg.name,
                            Rect::new(chk_r.right() + ctx.s(8.0), rr.y + ctx.s(5.0), rr.w - ctx.s(128.0), ctx.s(18.0)),
                            &fam,
                            ctx.s(12.5),
                            FontWeight::SemiBold,
                            false,
                            TextAlign::CenterLeft,
                            TextWrap::NoWrap,
                            panel_ink(ctx),
                        );
                        let _ = ctx.draw.draw_text(
                            ctx.fonts,
                            &format!("{}  |  {} → {}", pkg.id, pkg.version, pkg.available),
                            Rect::new(chk_r.right() + ctx.s(8.0), rr.y + ctx.s(25.0), rr.w - ctx.s(128.0), ctx.s(16.0)),
                            &fam,
                            ctx.s(10.5),
                            FontWeight::Regular,
                            false,
                            TextAlign::CenterLeft,
                            TextWrap::NoWrap,
                            panel_muted(ctx),
                        );

                        let one_r = Rect::new(rr.right() - ctx.s(78.0), rr.y + ctx.s(11.0), ctx.s(70.0), ctx.s(28.0));
                        if draw_button(ctx, one_r, "Update", None, false) {
                            self.trigger_upgrade(vec![pkg.id.clone()]);
                        }
                    }
                    cy += row_h;
                }
            }
        }
        self.scroll.content_height = (state.winget_updates.len() as f32 * row_h).max(list_vp.h);
        draw_scrollbar(ctx, list_vp, &self.scroll);
    }
}

/// MediaPanelView: album art, playback controls, multi-player SMTC cycle, `CavaBars`,
/// synced lyrics, and `sp_dc` cookie input.
pub struct MediaPanelView {
    pub player_index: usize,
    pub sessions: Vec<MediaSessionInfo>,
    pub cava_peaks: [f32; CAVA_BARS],
    pub lyrics_scroll: ScrollState,
    pub sp_dc_input: TextInputState,
    pub last_track_key: String,
    pub lyrics_status: String,
    sessions_slot: AsyncSlot<Vec<MediaSessionInfo>>,
    art_slot: AsyncSlot<Option<(String, Vec<u8>)>>,
    lyrics_slot: AsyncSlot<Result<SyncedLyrics, String>>,
    sp_dc_loaded: bool,
    last_session_poll: Option<Instant>,
    art_cache_key: Option<String>,
}

impl Default for MediaPanelView {
    fn default() -> Self {
        Self::new()
    }
}

impl MediaPanelView {
    pub fn new() -> Self {
        let mut sp = TextInputState::with_placeholder("Spotify sp_dc cookie (optional)");
        sp.masked = true;
        Self {
            player_index: 0,
            sessions: Vec::new(),
            cava_peaks: [0.0; CAVA_BARS],
            lyrics_scroll: ScrollState::default(),
            sp_dc_input: sp,
            last_track_key: String::new(),
            lyrics_status: String::new(),
            sessions_slot: AsyncSlot::default(),
            art_slot: AsyncSlot::default(),
            lyrics_slot: AsyncSlot::default(),
            sp_dc_loaded: false,
            last_session_poll: None,
            art_cache_key: None,
        }
    }

    pub fn is_busy(&self, state: &ShellState) -> bool {
        state.is_open(PanelId::Media)
            || self.sessions_slot.in_flight
            || self.art_slot.in_flight
            || self.lyrics_slot.in_flight
    }

    fn poll_workers(&mut self, ctx: &mut UiCtx<'_>, state: &mut ShellState) {
        if let Some(list) = self.sessions_slot.poll() {
            if !list.is_empty() {
                self.sessions = list;
                self.player_index = self.player_index.min(self.sessions.len() - 1);
            }
        }
        if let Some(Some((key, bytes))) = self.art_slot.poll() {
            if ctx.bitmaps.insert_bytes(ctx.gpu, key.clone(), &bytes, false).is_ok() {
                self.art_cache_key = Some(key);
            }
        }
        if let Some(res) = self.lyrics_slot.poll() {
            match res {
                Ok(lyr) => {
                    self.lyrics_status = format!("Source: {}", lyr.source);
                    state.lyrics = Some(lyr);
                }
                Err(e) => {
                    self.lyrics_status = e;
                    state.lyrics = None;
                }
            }
        }
    }

    fn refresh_sessions(&mut self) {
        if self.sessions_slot.in_flight {
            return;
        }
        self.last_session_poll = Some(Instant::now());
        self.sessions_slot.spawn(enumerate_all_smtc_sessions);
    }

    fn fetch_lyrics_for(&mut self, state: &ShellState, info: &MediaSessionInfo) {
        if self.lyrics_slot.in_flight || info.title.trim().is_empty() {
            return;
        }
        let sp_dc = if state.lyrics_cfg.sp_dc.trim().is_empty() {
            None
        } else {
            Some(state.lyrics_cfg.sp_dc.clone())
        };
        let title = info.title.clone();
        let artist = info.artist.clone();
        let album = (!info.album.trim().is_empty()).then(|| info.album.clone());
        let dur = (info.duration_ms > 0).then(|| info.duration_ms / 1000);
        self.lyrics_status = "Fetching lyrics…".into();
        self.lyrics_slot.spawn(move || {
            fetch_synced_lyrics(
                sp_dc.as_deref(),
                &title,
                &artist,
                album.as_deref(),
                dur,
            )
            .map_err(|e| e.to_string())
        });
    }

    pub fn render(&mut self, ctx: &mut UiCtx<'_>, state: &mut ShellState) {
        self.poll_workers(ctx, state);
        if !state.is_open(PanelId::Media) {
            return;
        }
        if !self.sp_dc_loaded {
            self.sp_dc_loaded = true;
            self.sp_dc_input.set_text(&state.lyrics_cfg.sp_dc);
        }
        if self
            .last_session_poll
            .map(|t| t.elapsed() > Duration::from_secs(2))
            .unwrap_or(true)
        {
            self.refresh_sessions();
        }

        let active_session = self
            .sessions
            .get(self.player_index)
            .cloned()
            .or_else(|| state.media.clone());

        if let Some(ref info) = active_session {
            let tkey = format!("{}|{}|{}", info.app_id, info.title, info.artist);
            if tkey != self.last_track_key {
                self.last_track_key = tkey.clone();
                self.art_cache_key = None;
                self.fetch_lyrics_for(state, info);
                let art_key = format!("media_art:{tkey}");
                if !self.art_slot.in_flight {
                    self.art_slot.spawn(move || {
                        MediaController::current_session(true)
                            .ok()
                            .flatten()
                            .and_then(|s| s.album_art.map(|b| (art_key, b)))
                    });
                }
            }
        }

        let rect = anchor_panel(state, ctx.s(460.0), ctx.s(640.0), PanelCorner::TopRight);
        let inner = draw_panel_shell(ctx, rect, "Media Player & Lyrics", Some(PanelId::Media), state);
        let fam = ctx.font_ui().to_string();

        // Player card (Album Art + Controls + Multi-Player Cycle)
        let card_h = ctx.s(154.0);
        let card = Rect::new(inner.x, inner.y, inner.w, card_h);
        draw_control_card(ctx, card, 0, false);

        let art_sz = ctx.s(86.0);
        let art_r = Rect::new(card.x + ctx.s(12.0), card.y + ctx.s(12.0), art_sz, art_sz);
        if let Some(bmp) = self.art_cache_key.as_deref().and_then(|k| ctx.bitmaps.get(k)) {
            ctx.draw.draw_bitmap(&bmp.bitmap, art_r, None, 1.0);
        } else {
            ctx.draw
                .fill_rounded_rect(art_r, ctx.s(10.0), ctx.s(10.0), ctx.accent.with_alpha(0.18));
            let _ = ctx.draw.draw_icon(ctx.fonts, "music_note", art_r, ctx.s(30.0), ctx.accent);
        }
        ctx.draw
            .stroke_rounded_rect(art_r, ctx.s(10.0), ctx.s(10.0), ctx.accent.with_alpha(0.45), 1.0);

        // Multi-player cycle bar
        let player_count = self.sessions.len().max(if active_session.is_some() { 1 } else { 0 });
        let mx = art_r.right() + ctx.s(12.0);
        let mw = (card.right() - ctx.s(12.0) - mx).max(60.0);
        let cyc_r = Rect::new(mx, card.y + ctx.s(10.0), mw, ctx.s(22.0));
        if player_count > 1 {
            if draw_button(ctx, Rect::new(cyc_r.x, cyc_r.y, ctx.s(24.0), cyc_r.h), "", Some("chevron_left"), false) {
                self.player_index = (self.player_index + player_count - 1) % player_count;
            }
            if draw_button(ctx, Rect::new(cyc_r.right() - ctx.s(24.0), cyc_r.y, ctx.s(24.0), cyc_r.h), "", Some("chevron_right"), false) {
                self.player_index = (self.player_index + 1) % player_count;
            }
        }
        let app_label = active_session
            .as_ref()
            .map(|s| format!("Player {}/{}: {}", self.player_index + 1, player_count.max(1), s.app_id))
            .unwrap_or_else(|| "No active media session".into());
        let _ = ctx.draw.draw_text(
            ctx.fonts,
            &app_label,
            cyc_r.inset(ctx.s(28.0), 0.0),
            &fam,
            ctx.s(10.5),
            FontWeight::Medium,
            false,
            TextAlign::Center,
            TextWrap::NoWrap,
            panel_muted(ctx),
        );

        let title_txt = active_session
            .as_ref()
            .map(|s| if s.title.is_empty() { "Nothing playing" } else { &s.title })
            .unwrap_or("Nothing playing");
        let artist_txt = active_session
            .as_ref()
            .map(|s| s.artist.as_str())
            .unwrap_or("");
        let _ = ctx.draw.draw_text(
            ctx.fonts,
            title_txt,
            Rect::new(mx, card.y + ctx.s(36.0), mw, ctx.s(22.0)),
            &fam,
            ctx.s(14.0),
            FontWeight::Bold,
            false,
            TextAlign::CenterLeft,
            TextWrap::NoWrap,
            panel_ink(ctx),
        );
        let _ = ctx.draw.draw_text(
            ctx.fonts,
            artist_txt,
            Rect::new(mx, card.y + ctx.s(58.0), mw, ctx.s(18.0)),
            &fam,
            ctx.s(11.5),
            FontWeight::Regular,
            false,
            TextAlign::CenterLeft,
            TextWrap::NoWrap,
            panel_muted(ctx),
        );

        // Transport buttons
        let btn_sz = ctx.s(30.0);
        let btn_y = card.y + ctx.s(82.0);
        let target_idx = self.player_index;
        if draw_button(ctx, Rect::new(mx, btn_y, btn_sz, btn_sz), "", Some("skip_previous"), false) {
            std::thread::spawn(move || { let _ = smtc_session_action(target_idx, SmtcCmd::Previous); });
        }
        let playing = active_session.as_ref().is_some_and(|s| s.is_playing());
        if draw_button(
            ctx,
            Rect::new(mx + btn_sz + ctx.s(6.0), btn_y, btn_sz, btn_sz),
            "",
            Some(if playing { "pause" } else { "play_arrow" }),
            playing,
        ) {
            std::thread::spawn(move || { let _ = smtc_session_action(target_idx, SmtcCmd::Toggle); });
        }
        if draw_button(
            ctx,
            Rect::new(mx + (btn_sz + ctx.s(6.0)) * 2.0, btn_y, btn_sz, btn_sz),
            "",
            Some("skip_next"),
            false,
        ) {
            std::thread::spawn(move || { let _ = smtc_session_action(target_idx, SmtcCmd::Next); });
        }

        // Seek slider
        let dur_ms = active_session.as_ref().map(|s| s.duration_ms.max(1)).unwrap_or(1) as f32;
        let mut pos_ms = active_session.as_ref().map(|s| s.position_ms as f32).unwrap_or(0.0).min(dur_ms);
        let seek_r = Rect::new(card.x + ctx.s(12.0), card.y + ctx.s(118.0), card.w - ctx.s(24.0), ctx.s(24.0));
        if draw_slider(ctx, seek_r, &mut pos_ms, 0.0, dur_ms, "media_seek") {
            let p = pos_ms.round() as u64;
            std::thread::spawn(move || { let _ = smtc_session_action(target_idx, SmtcCmd::Seek(p)); });
        }

        // CavaBars 32-band visualizer
        let cava_r = Rect::new(inner.x, card.bottom() + ctx.s(8.0), inner.w, ctx.s(66.0));
        draw_control_card(ctx, cava_r, 1, false);
        let bars_box = cava_r.inset(ctx.s(10.0), ctx.s(8.0));
        let gap = 2.0;
        let bw = ((bars_box.w - gap * (CAVA_BARS as f32 - 1.0)) / CAVA_BARS as f32).max(2.0);
        for i in 0..CAVA_BARS {
            let val = state.cava_snapshot.values[i].clamp(0.0, 1.0);
            if val > self.cava_peaks[i] {
                self.cava_peaks[i] = val;
            } else {
                self.cava_peaks[i] = (self.cava_peaks[i] - ctx.input.dt * 0.65).max(val);
            }
            let bh = (bars_box.h * val).max(3.0);
            let x = bars_box.x + i as f32 * (bw + gap);
            let r = Rect::new(x, bars_box.bottom() - bh, bw, bh);
            let col = ctx.accent.lerp(ctx.accent2, i as f32 / (CAVA_BARS - 1) as f32);
            ctx.draw.fill_rounded_rect(r, 1.5, 1.5, col);
            let cap_y = bars_box.bottom() - (bars_box.h * self.cava_peaks[i]).max(3.0) - 2.0;
            ctx.draw
                .fill_rect(Rect::new(x, cap_y, bw, 2.0), col.with_alpha(0.85));
        }

        // sp_dc cookie row at bottom
        let sp_h = ctx.s(38.0);
        let sp_y = inner.bottom() - sp_h;
        draw_text_field(
            ctx,
            Rect::new(inner.x, sp_y, inner.w - ctx.s(146.0), ctx.s(32.0)),
            &mut self.sp_dc_input,
            "media_sp_dc",
        );
        if draw_button(
            ctx,
            Rect::new(inner.right() - ctx.s(140.0), sp_y, ctx.s(66.0), ctx.s(32.0)),
            "Save",
            None,
            false,
        ) {
            state.lyrics_cfg.sp_dc = self.sp_dc_input.text.trim().to_string();
            let _ = save_json(&state.paths.config_dir.join("lyrics.json"), &state.lyrics_cfg);
            if let Some(ref info) = active_session {
                self.fetch_lyrics_for(state, info);
            }
        }
        if draw_button(
            ctx,
            Rect::new(inner.right() - ctx.s(70.0), sp_y, ctx.s(70.0), ctx.s(32.0)),
            "Lyrics",
            Some("refresh"),
            self.lyrics_slot.in_flight,
        ) {
            if let Some(ref info) = active_session {
                self.fetch_lyrics_for(state, info);
            }
        }

        // Synced Lyrics panel
        let lyr_r = Rect::new(
            inner.x,
            cava_r.bottom() + ctx.s(8.0),
            inner.w,
            (sp_y - cava_r.bottom() - ctx.s(16.0)).max(60.0),
        );
        draw_control_card(ctx, lyr_r, 2, false);
        let lyr_vp = lyr_r.inset(ctx.s(10.0), ctx.s(8.0));
        self.lyrics_scroll.update(lyr_vp, ctx.input);

        let cur_pos_ms = active_session.as_ref().map(|s| s.position_ms).unwrap_or(0);
        let row_h = ctx.s(26.0);
        let mut cy = lyr_vp.y - self.lyrics_scroll.offset;
        let mut content_h = lyr_vp.h;
        {
            let _clip = ClipGuard::push(ctx.draw, lyr_vp);
            if let Some(ref lyr) = state.lyrics {
                if !lyr.lines.is_empty() {
                    let active_idx = lyr.active_line_index(cur_pos_ms);
                    content_h = lyr.lines.len() as f32 * row_h;
                    for (i, line) in lyr.lines.iter().enumerate() {
                        let lr = Rect::new(lyr_vp.x, cy, lyr_vp.w - ctx.s(6.0), row_h);
                        if lr.bottom() >= lyr_vp.y && lr.y <= lyr_vp.bottom() {
                            let is_active = active_idx == Some(i);
                            let _ = ctx.draw.draw_text(
                                ctx.fonts,
                                &line.text,
                                lr,
                                &fam,
                                if is_active { ctx.s(13.5) } else { ctx.s(12.0) },
                                if is_active { FontWeight::Bold } else { FontWeight::Regular },
                                false,
                                TextAlign::CenterLeft,
                                TextWrap::NoWrap,
                                if is_active { ctx.accent } else { panel_muted(ctx) },
                            );
                            if ctx.input.clicked(lr) {
                                let seek_target = line.time_ms;
                                std::thread::spawn(move || {
                                    let _ = smtc_session_action(target_idx, SmtcCmd::Seek(seek_target));
                                });
                            }
                        }
                        cy += row_h;
                    }
                } else if let Some(ref plain) = lyr.plain_text {
                    let lines: Vec<&str> = plain.lines().collect();
                    content_h = lines.len() as f32 * row_h;
                    for line in lines {
                        let lr = Rect::new(lyr_vp.x, cy, lyr_vp.w - ctx.s(6.0), row_h);
                        if lr.bottom() >= lyr_vp.y && lr.y <= lyr_vp.bottom() {
                            let _ = ctx.draw.draw_text(
                                ctx.fonts,
                                line,
                                lr,
                                &fam,
                                ctx.s(12.0),
                                FontWeight::Regular,
                                false,
                                TextAlign::CenterLeft,
                                TextWrap::NoWrap,
                                panel_ink(ctx),
                            );
                        }
                        cy += row_h;
                    }
                }
            } else {
                let _ = ctx.draw.draw_text(
                    ctx.fonts,
                    if self.lyrics_status.is_empty() {
                        "No synced lyrics loaded"
                    } else {
                        &self.lyrics_status
                    },
                    lyr_vp,
                    &fam,
                    ctx.s(12.0),
                    FontWeight::Regular,
                    false,
                    TextAlign::Center,
                    TextWrap::Wrap,
                    panel_muted(ctx),
                );
            }
        }
        self.lyrics_scroll.content_height = content_h.max(lyr_vp.h);
        draw_scrollbar(ctx, lyr_vp, &self.lyrics_scroll);
    }
}

#[derive(Debug, Clone, Copy)]
enum SmtcCmd {
    Toggle,
    Next,
    Previous,
    Seek(u64),
}

fn enumerate_all_smtc_sessions() -> Vec<MediaSessionInfo> {
    use windows::Media::Control::{
        GlobalSystemMediaTransportControlsSessionManager,
        GlobalSystemMediaTransportControlsSessionPlaybackStatus,
    };
    use windows::Win32::System::WinRT::{RoInitialize, RoUninitialize, RO_INIT_MULTITHREADED};

    let init_hr = unsafe { RoInitialize(RO_INIT_MULTITHREADED) };
    let mut out = Vec::new();
    if let Ok(op) = GlobalSystemMediaTransportControlsSessionManager::RequestAsync() {
        if let Ok(mgr) = op.join() {
            if let Ok(sessions) = mgr.GetSessions() {
                let count = sessions.Size().unwrap_or(0);
                for i in 0..count {
                    let Ok(s) = sessions.GetAt(i) else {
                        continue;
                    };
                    let app_id = s
                        .SourceAppUserModelId()
                        .map(|h| h.to_string())
                        .unwrap_or_default();
                    let props = s.TryGetMediaPropertiesAsync().ok().and_then(|p| p.join().ok());
                    let (title, artist, album) = match props {
                        Some(p) => (
                            p.Title().map(|h| h.to_string()).unwrap_or_default(),
                            p.Artist().map(|h| h.to_string()).unwrap_or_default(),
                            p.AlbumTitle().map(|h| h.to_string()).unwrap_or_default(),
                        ),
                        None => (String::new(), String::new(), String::new()),
                    };
                    let pb = s.GetPlaybackInfo().ok();
                    let status = pb
                        .as_ref()
                        .and_then(|p| p.PlaybackStatus().ok())
                        .map(|st| match st {
                            GlobalSystemMediaTransportControlsSessionPlaybackStatus::Playing => MediaPlaybackStatus::Playing,
                            GlobalSystemMediaTransportControlsSessionPlaybackStatus::Paused => MediaPlaybackStatus::Paused,
                            GlobalSystemMediaTransportControlsSessionPlaybackStatus::Opened => MediaPlaybackStatus::Opened,
                            _ => MediaPlaybackStatus::Stopped,
                        })
                        .unwrap_or(MediaPlaybackStatus::Stopped);
                    let (position_ms, duration_ms) = s
                        .GetTimelineProperties()
                        .ok()
                        .map(|tl| {
                            let pos = tl.Position().map(|t| (t.Duration / 10_000).max(0) as u64).unwrap_or(0);
                            let end = tl.EndTime().map(|t| (t.Duration / 10_000).max(0) as u64).unwrap_or(0);
                            (pos, end)
                        })
                        .unwrap_or((0, 0));
                    out.push(MediaSessionInfo {
                        app_id,
                        title,
                        artist,
                        album,
                        status,
                        position_ms,
                        duration_ms,
                        can_play: true,
                        can_pause: true,
                        can_next: true,
                        can_previous: true,
                        album_art: None,
                    });
                }
            }
        }
    }
    if init_hr.is_ok() {
        unsafe { RoUninitialize() };
    }
    out
}

fn smtc_session_action(index: usize, cmd: SmtcCmd) -> bool {
    use windows::Media::Control::GlobalSystemMediaTransportControlsSessionManager;
    use windows::Win32::System::WinRT::{RoInitialize, RoUninitialize, RO_INIT_MULTITHREADED};

    let init_hr = unsafe { RoInitialize(RO_INIT_MULTITHREADED) };
    let mut ok = false;
    if let Ok(op) = GlobalSystemMediaTransportControlsSessionManager::RequestAsync() {
        if let Ok(mgr) = op.join() {
            if let Ok(sessions) = mgr.GetSessions() {
                if let Ok(s) = sessions.GetAt(index as u32) {
                    ok = match cmd {
                        SmtcCmd::Toggle => s.TryTogglePlayPauseAsync().ok().and_then(|o| o.join().ok()).unwrap_or(false),
                        SmtcCmd::Next => s.TrySkipNextAsync().ok().and_then(|o| o.join().ok()).unwrap_or(false),
                        SmtcCmd::Previous => s.TrySkipPreviousAsync().ok().and_then(|o| o.join().ok()).unwrap_or(false),
                        SmtcCmd::Seek(ms) => s
                            .TryChangePlaybackPositionAsync((ms as i64).saturating_mul(10_000))
                            .ok()
                            .and_then(|o| o.join().ok())
                            .unwrap_or(false),
                    };
                }
            }
        }
    }
    if init_hr.is_ok() {
        unsafe { RoUninitialize() };
    }
    if !ok {
        ok = match cmd {
            SmtcCmd::Toggle => MediaController::toggle_play_pause().unwrap_or(false),
            SmtcCmd::Next => MediaController::next().unwrap_or(false),
            SmtcCmd::Previous => MediaController::previous().unwrap_or(false),
            SmtcCmd::Seek(ms) => MediaController::seek_ms(ms).unwrap_or(false),
        };
    }
    ok
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wifi_fan_separates_bands_radially() {
        let c = Point::new(200.0, 140.0);
        let mk = |band, channel, sig| WifiNetwork {
            ssid: "Net".into(),
            bssid: String::new(),
            signal_percent: sig,
            rssi_dbm: -50,
            channel,
            freq_mhz: 0,
            band,
            security: WifiSecurity::Wpa2,
            saved: false,
            connected: false,
            profile_name: String::new(),
        };
        let (p24, b24) = wifi_fan_polar(c, 100.0, &mk(WifiBand::Band24GHz, 6, 80));
        let (p5, b5) = wifi_fan_polar(c, 100.0, &mk(WifiBand::Band5GHz, 100, 80));
        let (p6, b6) = wifi_fan_polar(c, 100.0, &mk(WifiBand::Band6GHz, 117, 80));
        assert_eq!((b24, b5, b6), (0, 1, 2));
        let dist = |p: Point| ((p.x - c.x).powi(2) + (p.y - c.y).powi(2)).sqrt();
        assert!(dist(p24) < dist(p5));
        assert!(dist(p5) < dist(p6));
        assert!(p24.y < c.y && p5.y < c.y && p6.y < c.y);
    }

    #[test]
    fn orbit_ring_classifies_connected_paired_and_nearby() {
        let base = BluetoothDeviceInfo {
            name: "Dev".into(),
            address: "00:11:22:33:44:55".into(),
            address_u64: 1,
            connected: false,
            paired: false,
            remembered: false,
            category: "Audio".into(),
        };
        assert_eq!(orbit_ring_index(&base), 2);
        let mut paired = base.clone();
        paired.paired = true;
        assert_eq!(orbit_ring_index(&paired), 1);
        let mut conn = paired;
        conn.connected = true;
        assert_eq!(orbit_ring_index(&conn), 0);
    }
}
