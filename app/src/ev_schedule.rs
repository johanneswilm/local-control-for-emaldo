//! EV charge scheduling helpers: the PV-excess and cheapest-hours decisions.
//!
//! Pure functions over plain inputs (prices, time, config) so they are easy to
//! test; the controller calls them each poll to decide *whether* to charge and
//! *at what current*. They never touch hardware.

use crate::telemetry::PriceSlot;

/// kWh delivered per hour at `amps`.
fn kwh_per_hour(amps: u8, watts_per_amp: f64) -> f64 {
    amps as f64 * watts_per_amp / 1000.0
}

/// Seconds until the next local `HH:MM` deadline. `now_local` is the current
/// local time in seconds-of-day; returns the span until the next occurrence
/// (today if still ahead, else tomorrow).
pub fn secs_until(now_local_secs: u32, hhmm: &str) -> Option<u32> {
    let (h, m) = hhmm.trim().split_once(':')?;
    let h: u32 = h.trim().parse().ok()?;
    let m: u32 = m.trim().parse().ok()?;
    if h > 23 || m > 59 {
        return None;
    }
    let target = h * 3600 + m * 60;
    let now = now_local_secs % 86_400;
    Some(if target > now {
        target - now
    } else {
        86_400 - now + target
    })
}

/// Does the cheapest-hours plan say "charge now"?
///
/// We need `target_kwh` delivered before the deadline. The slots before the
/// deadline (excluding the current one) are sorted by price; the cheapest are
/// greedily reserved until the target is met, and the highest price among the
/// reserved slots is the *threshold*: we charge whenever the current slot's
/// price is at or below it (i.e. the current slot is worth using). When the
/// deadline is close and the reserved slots can no longer cover the target,
/// the threshold rises so we charge regardless of price (we must finish).
///
/// `amps` is the current we would charge at; used to convert slots to kWh.
pub fn cheapest_should_charge(
    now_unix: u64,
    now_local_secs: u32,
    ready_by: &str,
    target_kwh: f64,
    amps: u8,
    slots: &[PriceSlot],
    watts_per_amp: f64,
) -> bool {
    if target_kwh <= 0.0 || slots.is_empty() {
        // No target: charge greedily in the cheapest time of the next 24 h
        // is ambiguous without a target; treat "no target" as "charge now".
        return true;
    }
    let deadline_secs = secs_until(now_local_secs, ready_by).unwrap_or(86_400);
    // Slot length from the data (15 min = 900 s typical); fall back to 900.
    let slot_len = if slots.len() >= 2 {
        slots[1].start.saturating_sub(slots[0].start).max(60)
    } else {
        900
    };
    let per_slot_kwh = kwh_per_hour(amps, watts_per_amp) * (slot_len as f64 / 3600.0);
    let deadline = now_unix + deadline_secs as u64;

    // Future slots before the deadline, excluding ones already past or now.
    let mut future: Vec<&PriceSlot> = slots
        .iter()
        .filter(|s| s.start > now_unix && s.start < deadline)
        .collect();
    future.sort_by(|a, b| {
        a.eur_kwh
            .partial_cmp(&b.eur_kwh)
            .unwrap_or(std::cmp::Ordering::Equal)
    });

    // Reserve cheapest slots until the target is covered.
    let mut reserved = 0.0;
    let mut threshold = f64::NEG_INFINITY;
    for s in &future {
        if reserved >= target_kwh {
            break;
        }
        reserved += per_slot_kwh;
        threshold = threshold.max(s.eur_kwh);
    }
    if reserved < target_kwh {
        // Not enough future slots before the deadline even using them all:
        // charge whenever we can (must finish).
        return true;
    }

    // Current slot price (the slot whose start <= now < start+slot_len).
    let current_price = slots
        .iter()
        .filter(|s| s.start <= now_unix && now_unix < s.start + slot_len)
        .map(|s| s.eur_kwh)
        .next();
    match current_price {
        Some(p) => p <= threshold,
        None => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn slot(start: u64, price: f64) -> PriceSlot {
        PriceSlot {
            start,
            local_hhmm: String::new(),
            eur_kwh: price,
            estimated: false,
        }
    }

    #[test]
    fn secs_until_wraps_to_tomorrow() {
        assert_eq!(secs_until(6 * 3600, "08:00"), Some(7200));
        assert_eq!(secs_until(9 * 3600, "08:00"), Some(86400 - 3600));
        assert_eq!(secs_until(0, "25:00"), None);
    }

    #[test]
    fn charges_in_cheapest_slots_until_target_met() {
        // 3-phase 230 V, 6 A => 4.14 kW => ~1.035 kWh / 15-min slot.
        let vpa = 690.0;
        let now = 1000u64;
        // Target 2 kWh ~ 2 slots. Cheapest two slots are at 400 and 700.
        let slots = vec![
            slot(now, 0.30),
            slot(1000 + 900, 0.20),  // 1900
            slot(1000 + 1800, 0.10), // 2800 cheapest
            slot(1000 + 2700, 0.15), // 3700 second cheapest
            slot(1000 + 3600, 0.40),
        ];
        // Deadline far away (23:00). Current slot at 0.30 > threshold(0.15) -> wait.
        let charge = cheapest_should_charge(now, 6 * 3600, "23:00", 2.0, 6, &slots, vpa);
        assert!(
            !charge,
            "current 0.30 is pricier than the 0.15 threshold -> wait"
        );
    }

    #[test]
    fn charges_when_current_slot_is_among_the_cheapest_needed() {
        let vpa = 690.0;
        let now = 1000u64;
        let slots = vec![
            slot(now, 0.05), // current, cheapest
            slot(1000 + 900, 0.30),
            slot(1000 + 1800, 0.32),
        ];
        assert!(cheapest_should_charge(
            now,
            6 * 3600,
            "23:00",
            1.0,
            6,
            &slots,
            vpa
        ));
    }

    #[test]
    fn charges_even_at_high_price_when_deadline_is_near() {
        let vpa = 690.0;
        let now = 1000u64;
        // Only 1 future slot, need 2 kWh but one slot gives ~1 kWh -> can't
        // finish -> charge now regardless of price.
        let slots = vec![slot(now, 0.9), slot(1000 + 900, 0.9)];
        assert!(cheapest_should_charge(
            now,
            21 * 3600,
            "22:00",
            5.0,
            6,
            &slots,
            vpa
        ));
    }

    #[test]
    fn no_target_charges_now() {
        let slots = vec![slot(1000, 0.5)];
        assert!(cheapest_should_charge(1000, 0, "", 0.0, 6, &slots, 690.0));
    }
}
