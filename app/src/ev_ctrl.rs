// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 Johannes Wilm

use crate::config::Store as ConfigStore;
use crate::control::{self, WriteRecord};
use crate::ev::{self, EvError, EvGun};
use crate::telemetry::{self, Store as TelemStore};
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

pub const WATCHDOG_MISSES: u32 = 3;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Action {
    Start,
    Stop,
    SetCurrent,
}

pub struct EvCmd {
    pub action: Action,
    pub amps: u8,
    pub source: String,
    pub reply: Sender<Result<String, String>>,
}

#[derive(Clone)]
pub struct Hub {
    tx: Arc<Mutex<Sender<EvCmd>>>,
}

impl Hub {
    pub fn new() -> (Hub, Receiver<EvCmd>) {
        let (tx, rx) = std::sync::mpsc::channel();
        (
            Hub {
                tx: Arc::new(Mutex::new(tx)),
            },
            rx,
        )
    }

    pub fn request(
        &self,
        action: Action,
        amps: u8,
        source: &str,
        wait: Duration,
    ) -> Result<String, String> {
        let (reply_tx, reply_rx) = std::sync::mpsc::channel();
        let cmd = EvCmd {
            action,
            amps,
            source: source.to_string(),
            reply: reply_tx,
        };
        self.tx
            .lock()
            .unwrap()
            .send(cmd)
            .map_err(|_| "ev controller is not running".to_string())?;
        reply_rx
            .recv_timeout(wait)
            .unwrap_or_else(|_| Err("ev controller did not answer in time".into()))
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Phase {
    Idle,
    Starting,
    Charging,
    Stopping,
}

impl Phase {
    fn label(self) -> &'static str {
        match self {
            Phase::Idle => "idle",
            Phase::Starting => "starting",
            Phase::Charging => "charging",
            Phase::Stopping => "stopping",
        }
    }
    fn active(self) -> bool {
        matches!(self, Phase::Starting | Phase::Charging)
    }
}

struct Session {
    phase: Phase,
    target_amps: u8,
    manual: bool,
    started_at: u64,
    low_surplus_streak: u32,
}

impl Session {
    fn new(phase: Phase, target_amps: u8, manual: bool) -> Session {
        Session {
            phase,
            target_amps,
            manual,
            started_at: telemetry::now_unix(),
            low_surplus_streak: 0,
        }
    }
}

pub fn watts_per_amp(hw: &crate::config::HardwareConfig) -> f64 {
    (hw.ev_voltage_v.max(1) * hw.ev_phases.max(1)) as f64
}

pub fn desired_amps(hw: &crate::config::HardwareConfig, st: &telemetry::State) -> u8 {
    let surplus = -st.grid.net_w;
    if surplus <= 0.0 {
        return 0;
    }
    ((surplus / watts_per_amp(hw)).floor() as u8).min(ev::MAX_CURRENT_A)
}

pub fn window_allows(window: &str, tz_offset_secs: i32, now: u64) -> Result<bool, String> {
    let w = window.trim();
    if w.is_empty() {
        return Ok(true);
    }
    let (start, end) = w
        .split_once('-')
        .ok_or_else(|| format!("bad ev_window {window:?} (want HH:MM-HH:MM)"))?;
    let parse = |s: &str| -> Result<u32, String> {
        let (h, m) = s
            .trim()
            .split_once(':')
            .ok_or_else(|| format!("bad time {s:?}"))?;
        let h: u32 = h.trim().parse().map_err(|_| format!("bad hour in {s:?}"))?;
        let m: u32 = m
            .trim()
            .parse()
            .map_err(|_| format!("bad minute in {s:?}"))?;
        if h > 23 || m > 59 {
            return Err(format!("time out of range in {s:?}"));
        }
        Ok(h * 60 + m)
    };
    let (start, end) = (parse(start)?, parse(end)?);
    let local = (now as i64 + tz_offset_secs as i64).rem_euclid(86_400) as u32;
    let mins = (local / 60) % 1440;
    Ok(if start <= end {
        mins >= start && mins < end
    } else {
        mins >= start || mins < end
    })
}

fn inverters_healthy(st: &telemetry::State, expected: usize) -> bool {
    if expected == 0 {
        return true;
    }
    st.inverters.len() >= expected
        && st
            .inverters
            .iter()
            .all(|i| i.running && i.faults.is_empty())
}

fn gate(
    hw: &crate::config::HardwareConfig,
    tz_offset_secs: i32,
    st: &telemetry::State,
    vendor_app: bool,
    for_auto_start: bool,
) -> Result<(), String> {
    if vendor_app {
        return Err("vendor app running, hardware is not ours".into());
    }
    if hw.ev_require_inverters && !inverters_healthy(st, hw.inverter_ports.len()) {
        return Err("inverters not healthy".into());
    }
    if hw.ev_max_grid_import_w > 0 {
        if !st.meter.available {
            return Err("no grid meter reading".into());
        }
        if st.grid.net_w > hw.ev_max_grid_import_w as f64 {
            return Err(format!(
                "grid import {:.0} W over limit {} W",
                st.grid.net_w, hw.ev_max_grid_import_w
            ));
        }
    }
    if for_auto_start && !window_allows(&hw.ev_window, tz_offset_secs, telemetry::now_unix())? {
        return Err("outside ev_window".into());
    }
    Ok(())
}

struct Ctx {
    cfg: Arc<ConfigStore>,
    telem: Arc<TelemStore>,
    state_dir: PathBuf,
}

struct View {
    session: &'static str,
    target_current_a: u8,
    desired_current_a: u8,
    blocked_reason: String,
    auto: bool,
    session_started_at: u64,
}

impl Ctx {
    fn hw(&self) -> crate::config::HardwareConfig {
        self.cfg.get().hardware.clone()
    }

    fn tz(&self) -> i32 {
        self.cfg.get().prices.tz_offset_secs as i32
    }

    fn vendor_app(&self) -> bool {
        crate::vendor_app_running()
    }

    fn journal(&self, name: &str, amps: i32, source: &str, result: &str, reason: &str) {
        control::append_write_record(
            &self.state_dir,
            &WriteRecord {
                ts: telemetry::now_unix(),
                source: source.to_string(),
                register: "ev:gun".to_string(),
                name: name.to_string(),
                value: amps,
                result: result.to_string(),
                reason: reason.to_string(),
            },
        );
    }

    fn publish_control(&self, view: &View) {
        self.telem.update(|st| {
            st.ev.session = view.session.to_string();
            st.ev.target_current_a = view.target_current_a;
            st.ev.desired_current_a = view.desired_current_a;
            st.ev.blocked_reason = view.blocked_reason.clone();
            st.ev.auto = view.auto;
            st.ev.session_started_at = view.session_started_at;
        });
    }

    fn publish_reading(&self, view: &View, reading: &ev::Reading) {
        self.telem.update(|st| {
            let id = reading.identity.clone().unwrap_or_default();
            let status = reading.status.clone().unwrap_or_default();
            st.ev = telemetry::EvState {
                available: true,
                updated_at: reading.at,
                online: reading.error.is_none(),
                state: status.state,
                max_current_a: status.max_current_a().unwrap_or(0),
                serial: id.serial,
                version: id.version,
                last_error: reading.error.clone().unwrap_or_default(),
                session: view.session.to_string(),
                target_current_a: view.target_current_a,
                desired_current_a: view.desired_current_a,
                blocked_reason: view.blocked_reason.clone(),
                auto: view.auto,
                session_started_at: view.session_started_at,
            };
        });
    }

    fn view(
        &self,
        hw: &crate::config::HardwareConfig,
        session: Option<&Session>,
        blocked: Option<&str>,
        desired: u8,
    ) -> View {
        let (session_label, target, started_at) = match session {
            Some(s) => (s.phase.label(), s.target_amps, s.started_at),
            None => ("idle", 0, 0),
        };
        View {
            session: session_label,
            target_current_a: target,
            desired_current_a: desired,
            blocked_reason: blocked.unwrap_or("").to_string(),
            auto: hw.ev_auto,
            session_started_at: started_at,
        }
    }

    fn with_gun<T>(
        &self,
        hw: &crate::config::HardwareConfig,
        f: impl FnOnce(&mut EvGun) -> Result<T, EvError>,
    ) -> Result<T, String> {
        let _lock = ev::PortLock::acquire(&self.state_dir, Duration::from_secs(10))?;
        let mut gun = EvGun::open(
            &hw.ev_port,
            hw.ev_baud,
            Duration::from_millis(hw.ev_timeout_ms.max(100)),
        )?;
        f(&mut gun).map_err(|e| e.to_string())
    }

    fn send_start(&self, hw: &crate::config::HardwareConfig, amps: u8) -> Result<(), String> {
        self.with_gun(hw, |gun| {
            gun.set_max_current(amps)?;
            gun.start_charging()?;
            Ok(())
        })
    }

    fn send_stop(&self, hw: &crate::config::HardwareConfig) -> Result<(), String> {
        self.with_gun(hw, |gun| gun.stop_charging().map(|_| ()))
    }

    fn send_current(&self, hw: &crate::config::HardwareConfig, amps: u8) -> Result<(), String> {
        self.with_gun(hw, |gun| gun.set_max_current(amps).map(|_| ()))
    }
}

fn journal_send(
    ctx: &Ctx,
    name: &str,
    amps: i32,
    source: &str,
    sent: &Result<(), String>,
    reason: &str,
) {
    let result = match sent {
        Ok(()) => "written".to_string(),
        Err(e) => format!("error: {e}"),
    };
    ctx.journal(name, amps, source, &result, reason);
}

fn default_amps(st: &telemetry::State) -> u8 {
    match st.ev.max_current_a {
        a if (ev::MIN_CURRENT_A..=ev::MAX_CURRENT_A).contains(&a) => a,
        _ => ev::MAX_CURRENT_A,
    }
}

fn handle_command(
    ctx: &Ctx,
    session: &mut Option<Session>,
    action: Action,
    amps: u8,
    source: &str,
) -> Result<String, String> {
    let hw = ctx.hw();
    if !hw.ev_enabled {
        return Err("ev disabled (hardware.ev_enabled is false)".into());
    }
    let st = ctx.telem.current();
    match action {
        Action::Stop => {
            if let Some(s) = session.as_mut() {
                if s.phase.active() {
                    let sent = ctx.send_stop(&hw);
                    journal_send(ctx, "ev_gun_stop", 0, source, &sent, "user request");
                    s.phase = Phase::Stopping;
                    s.target_amps = 0;
                    return match sent {
                        Ok(()) => Ok("stop sent".to_string()),
                        Err(e) => Err(format!("stop failed: {e}")),
                    };
                }
            }
            Ok("not charging".to_string())
        }
        Action::Start | Action::SetCurrent => {
            let amps = if amps != 0 { amps } else { default_amps(&st) };
            if !(ev::MIN_CURRENT_A..=ev::MAX_CURRENT_A).contains(&amps) {
                return Err(format!(
                    "current {amps} A outside {}..{} A",
                    ev::MIN_CURRENT_A,
                    ev::MAX_CURRENT_A
                ));
            }
            if let Some(s) = session.as_mut() {
                if s.phase.active() {
                    let sent = ctx.send_current(&hw, amps);
                    journal_send(
                        ctx,
                        "ev_gun_max_current",
                        amps as i32,
                        source,
                        &sent,
                        "user request",
                    );
                    return match sent {
                        Ok(()) => {
                            s.target_amps = amps;
                            s.manual = true;
                            Ok(format!("current set to {amps} A"))
                        }
                        Err(e) => Err(format!("set current failed: {e}")),
                    };
                }
            }
            if let Err(reason) = gate(&hw, ctx.tz(), &st, ctx.vendor_app(), false) {
                ctx.journal("ev_gun_start", amps as i32, source, "rejected", &reason);
                return Err(format!("refused: {reason}"));
            }
            let sent = ctx.send_start(&hw, amps);
            journal_send(
                ctx,
                "ev_gun_start",
                amps as i32,
                source,
                &sent,
                "user request",
            );
            match sent {
                Ok(()) => {
                    *session = Some(Session::new(Phase::Starting, amps, true));
                    Ok(format!("charging requested at {amps} A"))
                }
                Err(e) => Err(format!("start failed: {e}")),
            }
        }
    }
}

fn auto_step(
    ctx: &Ctx,
    session: &mut Option<Session>,
    st: &telemetry::State,
    desired: u8,
) -> Option<String> {
    let hw = ctx.hw();
    if !hw.ev_auto {
        return None;
    }
    match session.as_mut() {
        Some(s) if s.phase == Phase::Charging && !s.manual => {
            if let Err(reason) = gate(&hw, ctx.tz(), st, ctx.vendor_app(), true) {
                let sent = ctx.send_stop(&hw);
                journal_send(ctx, "ev_gun_stop", 0, "policy", &sent, &reason);
                s.phase = Phase::Stopping;
                s.target_amps = 0;
                return Some(format!("auto session stopped: {reason}"));
            }
            if desired < ev::MIN_CURRENT_A {
                s.low_surplus_streak += 1;
                if s.low_surplus_streak >= 2 {
                    let sent = ctx.send_stop(&hw);
                    journal_send(ctx, "ev_gun_stop", 0, "policy", &sent, "no surplus");
                    s.phase = Phase::Stopping;
                    s.target_amps = 0;
                    return Some("auto session stopped: no surplus".to_string());
                }
            } else {
                s.low_surplus_streak = 0;
                if desired != s.target_amps {
                    let sent = ctx.send_current(&hw, desired);
                    journal_send(
                        ctx,
                        "ev_gun_max_current",
                        desired as i32,
                        "policy",
                        &sent,
                        "surplus tracking",
                    );
                    if sent.is_ok() {
                        s.target_amps = desired;
                    }
                }
            }
            None
        }
        Some(_) => None,
        None => {
            if desired < ev::MIN_CURRENT_A {
                return None;
            }
            if let Err(reason) = gate(&hw, ctx.tz(), st, ctx.vendor_app(), true) {
                return Some(reason);
            }
            let sent = ctx.send_start(&hw, desired);
            journal_send(
                ctx,
                "ev_gun_start",
                desired as i32,
                "policy",
                &sent,
                "surplus charging",
            );
            match sent {
                Ok(()) => {
                    *session = Some(Session::new(Phase::Starting, desired, false));
                    None
                }
                Err(e) => Some(format!("auto start failed: {e}")),
            }
        }
    }
}

fn watchdog_stop(ctx: &Ctx, session: &mut Session, reason: &str, source: &str) -> String {
    let hw = ctx.hw();
    let sent = ctx.send_stop(&hw);
    journal_send(ctx, "ev_gun_stop", 0, source, &sent, reason);
    session.phase = Phase::Stopping;
    session.target_amps = 0;
    reason.to_string()
}

fn tick(ctx: &Ctx, session: &mut Option<Session>, error_streak: &mut u32) {
    let hw = ctx.hw();
    let reading = ev::read_once(
        &hw.ev_port,
        hw.ev_baud,
        Duration::from_millis(hw.ev_timeout_ms.max(100)),
    );
    let st = ctx.telem.current();
    let desired = desired_amps(&hw, &st);
    let mut blocked: Option<String> = None;
    if reading.error.is_some() {
        *error_streak += 1;
    } else {
        *error_streak = 0;
        if let Some(s) = session.as_mut() {
            if s.phase == Phase::Starting {
                s.phase = Phase::Charging;
            }
            if s.phase == Phase::Stopping {
                s.phase = Phase::Idle;
                *session = None;
            }
        }
    }
    if let Some(s) = session.as_mut() {
        if s.phase.active() {
            if *error_streak >= WATCHDOG_MISSES {
                blocked = Some(watchdog_stop(ctx, s, "gun stopped answering", "watchdog"));
            } else if let Err(reason) = gate(&hw, ctx.tz(), &st, ctx.vendor_app(), false) {
                blocked = Some(watchdog_stop(ctx, s, &reason, "watchdog"));
            }
        }
    }
    if blocked.is_none() {
        blocked = auto_step(ctx, session, &st, desired);
    }
    let view = ctx.view(&hw, session.as_ref(), blocked.as_deref(), desired);
    ctx.publish_reading(&view, &reading);
    if let Some(reason) = &blocked {
        if !reason.is_empty() && !reason.starts_with("outside") {
            ctx.telem.add_event("info", "evgun", reason.clone());
        }
    }
}

pub fn start(
    cfg: Arc<ConfigStore>,
    telem: Arc<TelemStore>,
    state_dir: PathBuf,
    rx: Receiver<EvCmd>,
) {
    std::thread::Builder::new()
        .name("evctrl".into())
        .spawn(move || {
            let ctx = Ctx {
                cfg,
                telem,
                state_dir,
            };
            let mut session: Option<Session> = None;
            let mut error_streak = 0u32;
            loop {
                let interval = Duration::from_secs(ctx.hw().ev_poll_interval_secs.max(1));
                let deadline = Instant::now() + interval;
                loop {
                    let left = deadline.saturating_duration_since(Instant::now());
                    if left.is_zero() {
                        break;
                    }
                    match rx.recv_timeout(left) {
                        Ok(cmd) => {
                            let res = handle_command(
                                &ctx,
                                &mut session,
                                cmd.action,
                                cmd.amps,
                                &cmd.source,
                            );
                            if let Err(e) = &res {
                                ctx.telem.add_event("warn", "evctrl", e.clone());
                            }
                            let _ = cmd.reply.send(res);
                            let view = ctx.view(
                                &ctx.hw(),
                                session.as_ref(),
                                None,
                                desired_amps(&ctx.hw(), &ctx.telem.current()),
                            );
                            ctx.publish_control(&view);
                        }
                        Err(RecvTimeoutError::Timeout) => break,
                        Err(RecvTimeoutError::Disconnected) => return,
                    }
                }
                tick(&ctx, &mut session, &mut error_streak);
            }
        })
        .expect("spawn evctrl");
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::telemetry::EvState;

    fn hw() -> crate::config::HardwareConfig {
        crate::config::HardwareConfig::default()
    }

    fn st() -> telemetry::State {
        telemetry::State {
            ev: EvState {
                available: true,
                ..Default::default()
            },
            ..Default::default()
        }
    }

    #[test]
    fn window_parses_local_time_ranges() {
        assert!(window_allows("", 0, 0).unwrap());
        assert!(window_allows(" 00:00-23:59 ", 0, 0).unwrap());
        assert!(window_allows("01:00-02:00", 0, 3_600 + 61).unwrap());
        assert!(window_allows("01:00-02:00", 0, 5_000).unwrap());
        assert!(!window_allows("01:00-02:00", 0, 7_200).unwrap());
        assert!(window_allows("22:00-06:00", 0, 23 * 3600 + 30 * 60).unwrap());
        assert!(window_allows("22:00-06:00", 0, 3 * 3600).unwrap());
        assert!(!window_allows("22:00-06:00", 0, 12 * 3600).unwrap());
        assert!(window_allows("bad", 0, 0).is_err());
        assert!(window_allows("25:00-06:00", 0, 0).is_err());
    }

    #[test]
    fn surplus_maps_to_amperes_and_is_capped() {
        let mut h = hw();
        let mut s = st();
        s.grid.net_w = -230.0 * 10.0;
        assert_eq!(desired_amps(&h, &s), 10);
        s.grid.net_w = -230.0 * 40.0;
        assert_eq!(desired_amps(&h, &s), 16);
        s.grid.net_w = 100.0;
        assert_eq!(desired_amps(&h, &s), 0);
        h.ev_phases = 3;
        s.grid.net_w = -690.0;
        assert_eq!(desired_amps(&h, &s), 1);
    }

    #[test]
    fn gate_blocks_on_unhealthy_inverters_and_import() {
        let mut h = hw();
        h.ev_require_inverters = true;
        h.ev_max_grid_import_w = 10_000;
        let mut s = st();
        s.inverters = Vec::new();
        let err = gate(&h, 0, &s, false, false).unwrap_err();
        assert_eq!(err, "inverters not healthy");
        s.inverters = (0..3)
            .map(|i| telemetry::InverterState {
                index: i,
                running: true,
                faults: vec![],
                ..Default::default()
            })
            .collect();
        s.meter.available = true;
        assert!(gate(&h, 0, &s, false, false).is_ok());
        s.inverters[1].faults.push("hot".into());
        assert_eq!(
            gate(&h, 0, &s, false, false).unwrap_err(),
            "inverters not healthy"
        );
        s.inverters[1].faults.clear();
        s.grid.net_w = 12_000.0;
        assert!(gate(&h, 0, &s, false, false)
            .unwrap_err()
            .contains("over limit"));
        assert!(gate(&h, 0, &s, true, false)
            .unwrap_err()
            .contains("vendor app"));
    }

    #[test]
    fn grid_limit_without_meter_blocks_auto_and_manual() {
        let mut h = hw();
        h.ev_max_grid_import_w = 5_000;
        let s = st();
        assert!(gate(&h, 0, &s, false, false).is_err());
        assert!(gate(&h, 0, &s, false, true).is_err());
    }
}
