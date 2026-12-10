// SPDX-License-Identifier: GPL-3.0-only
//
// (Ported from Hannes Westman's fork: github.com/klaparp/local-control-for-emaldo.)
//
// The realtime power figures for the sign-in page. This is the one reading
// available without a login, so it holds only what the flow diagram draws.

use crate::config::Config;
use crate::telemetry::State;

/// None unless the server is closed to everything outside the LAN: these
/// figures show when a home is in use. Also none before a password is set,
/// and none when `web.live_without_login` is off — then the sign-in page
/// has no figures at all, everything behind the login.
pub fn live_json(cfg: &Config, st: &State) -> Option<serde_json::Value> {
    if !cfg.web.lan_only || cfg.admin.password_hash.is_empty() || !cfg.web.live_without_login {
        return None;
    }
    // Current slot price, so the flow diagram can show cost per hour. Market
    // currency; the signed-in page converts to the display currency.
    let now = st.updated_at;
    let price = st
        .prices
        .next_slots
        .iter()
        .find(|s| s.start <= now && now < s.start + 900)
        .or_else(|| st.prices.next_slots.last());
    Some(serde_json::json!({
        "pv_w": st.pv.power_w,
        "grid_w": st.grid.net_w,
        "battery_w": st.battery.power_w,
        "load_w": st.load.net_w,
        "ev_w": st.vehicle_w,
        "ev_enabled": st.ev.enabled,
        "soc_percent": st.battery.soc_percent,
        "price_eur_kwh": price.map(|s| s.eur_kwh),
        "price_currency": st.prices.currency,
        "updated_at": st.updated_at,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn signed_up() -> Config {
        let mut cfg = Config::default();
        cfg.admin.password_hash = "set".into();
        cfg.web.lan_only = true;
        cfg
    }

    #[test]
    fn gives_only_the_flow_figures() {
        let reply = live_json(&signed_up(), &State::default()).unwrap();
        let mut keys: Vec<_> = reply.as_object().unwrap().keys().cloned().collect();
        keys.sort();
        assert_eq!(keys, ["battery_w", "ev_enabled", "ev_w", "grid_w", "load_w",
            "price_currency", "price_eur_kwh", "pv_w", "soc_percent", "updated_at"]);
    }

    #[test]
    fn closed_to_anonymous_viewers_when_the_switch_is_off() {
        let mut cfg = signed_up();
        cfg.web.live_without_login = false;
        assert!(live_json(&cfg, &State::default()).is_none());
    }

    #[test]
    fn gives_the_price_of_the_current_quarter() {
        let slots = vec![
            crate::telemetry::PriceSlot { start: 0, local_hhmm: String::new(), eur_kwh: 0.10, estimated: false },
            crate::telemetry::PriceSlot { start: 900, local_hhmm: String::new(), eur_kwh: 0.20, estimated: false },
        ];
        let price_at = |now: u64| {
            let st = crate::telemetry::State {
                updated_at: now,
                prices: crate::telemetry::PricesState {
                    currency: "EUR".into(),
                    next_slots: slots.clone(),
                    ..Default::default()
                },
                ..Default::default()
            };
            live_json(&signed_up(), &st).unwrap()["price_eur_kwh"].as_f64()
        };
        assert_eq!(price_at(500), Some(0.10));
        assert_eq!(price_at(1000), Some(0.20));
        // Past the last known slot: fall back to the newest price rather than none.
        assert_eq!(price_at(5000), Some(0.20));
    }

    #[test]
    fn closed_without_the_lan_boundary_or_a_password() {
        let mut open = signed_up();
        open.web.lan_only = false;
        assert!(live_json(&open, &State::default()).is_none());
        assert!(live_json(&Config::default(), &State::default()).is_none());
    }
}
