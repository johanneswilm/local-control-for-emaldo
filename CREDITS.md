# Credits & acknowledgements

This project builds on the work of others. Where we reference or re-use
their designs, findings, or protocols, they are credited here.

## Home Assistant integrations

- **[pylenius/ha-emaldo](https://github.com/pylenius/ha-emaldo)** — the Home
  Assistant integration for the Emaldo Power Core (the `emaldo` component and
  its `power_store_*` entities). Our Home Assistant entity/feature comparison,
  the `power_store_*` surface we mirror where useful, and much of the
  behavioural knowledge behind `ha-emaldo-local` derive from this integration
  and the maintainers' reverse-engineering. Thank you.

- **[wertigpar/ha-battery-optimizer](https://github.com/wertigpar/ha-battery-optimizer)**
  — the Home Assistant battery optimizer (96-slot, 15-minute price + PV
  planning pushed as a rolling override window). Our on-box **planner**
  (`driver/src/optimizer.rs`) and the Plan chart were informed by its schedule
  model, price/PV strategy, and the actual-vs-forecast scaling approach.
  Maintainer: [@wertigpar](https://github.com/wertigpar). Thank you.

- **[johanneswilm/ha-emaldo-local](https://github.com/johanneswilm/ha-emaldo-local)**
  — the local cutover of the Emaldo integration for the post-cloud case; the
  same author maintains this repository, and its takeover findings (E2E relay,
  hosts pinning, OTA contract) inform `bridge/` and `docs/`.

## Built-in EV charger (EV-gun)

- **[@joelagrell](https://github.com/joelagrell/local-control-for-emaldo)** —
  the fork whose built-in EV-charger work unblocked EV charging on the Power
  Core. Two contributions matter most:
  - **Inverter AC output enable (`0x0FD3 = 1`, `ToggleAlternatingCurrent`,
    Modbus FC16 to each inverter).** The EV-gun board is powered from the
    inverter **AC output stage**, which is separate from the MCU sysfs
    `inverter_*` run switches. Writing `0x0FD3=1` on wake is what actually
    powers the gun so it answers on `/dev/ttyCH9344USB4`. This was the missing
    piece in our own EV work — the gun stayed silent (`temperature=-999`) until
    we adopted it (`bus::enable_ac_output_all`, called from our EV controller's
    Waking phase). Verified live: a car charged at 12 A three-phase.
  - The **EV-gun serial driver** (`evgun.rs`): plain-UART (`TIOCSRS485`
    cleared), the vendor's swapped CRC16 order, the register map (state, IEC
    61851 CP status, max ampere, per-phase V/I, relay/PCB temperatures), and an
    **IEC-61851-aware regulator** with 6 A minimum, fast ramp-down / slow
    ramp-up hysteresis, a stale-meter fail-safe and a thermal melting-fuse hold
    window — plus joint 3-phase EV + battery load balancing. Our own client and
    fuse limiter follow the same protocol findings; the regulator design is
    referenced for further hardening.
  - **Ported into this project** (beyond the AC-output enable): the **2 s
    meter poll** with a smoothed `net_w_avg` (median-of-3 + mean, step reset),
    the reusable **`SignalFilter`** (median-of-3 + moving average, single-spike
    rejection), the **Open-Meteo azimuth fix** (0..360 → −180..180, 0 = South),
    and the idea of a **per-phase fuse budget** that informed our EV transient
    battery assist. The faster metering directly shortens the EV fuse-limiter
    reaction time.
  - **Referenced for further work** (not yet ported): per-phase inverter
    set-point steering (`phase_map`), the adaptive house-load-following
    damping/deadband, the broadened inverter-sleep conditions with faster
    reconnect, and the web/HA extras (animated EV flow, 96-slot EV schedule,
    per-phase grid-current and pack-temperature entities). Thank you.

## Planner improvements

- **[Martin Lykke Olesen](https://github.com/martinlykkeolesen)** — the DP, greedy
  and follow-the-house planner work, the hourly-tariff handling and the
  pluggable-planner contract. He collected a year of battery data from his own
  install and turned it into a long backtest of the planners: that run is where
  a great number of improvements to the DP and greedy planners came from,
  together with the `lce-planner-api` contract that lets third-party planning
  models plug in. Thank you.

## Main fuse guard, Simple planner & external PV reader

- **[Hannes Westman](https://github.com/klaparp/local-control-for-emaldo)** —
  the fork whose **main fuse guard** (`fuse.rs`), **"Simple" planner**
  (`simple.rs`) and **external inverter reader** (`extpv.rs`, Growatt and
  SunSpec/SolarEdge over read-only Modbus TCP) we ported into this project,
  together with the **Hardware tab** (`hardware/`, the unit's own read-only
  self-report for the web UI), the fuse-aware planning (the planner counts
  on recent fuse headroom), the DP fix that counts the minimum spread once
  per cycle instead of on both legs of an arbitrage cycle, and the tariff fix
  that adds VAT to the wholesale day-ahead price instead of assuming it is
  included. The Plan tab rework is also his: recorded prices, battery power
  and SOC next to the plan behind a "now" marker, click-to-read and
  drag-to-pan, selectable spans, and prices shown in SEK via Nord Pool's own
  exchange rate — as is the advanced Batteries tab with per-pack readings,
  per-cell voltage tiles and the balance summary. The same port brought the
  user accounts with admin/viewer roles, the hard safety limits enforced in
  the policy and the register controller, the timed emergency charge with
  the latched emergency-recharge fixes, the in-app software update with
  automatic rollback, and the live power figures on the sign-in page. His
  install
  reports also drove the SSH watchdog (`net-helper.service`, after the vendor
  stack stopped the ssh service on two units), the idempotent takeover-guide
  steps, the MQTT credential fields in the web UI and the completed `scp`
  instructions. The follow-up ports are his too: the reserve recharge
  (hysteresis around the reserve — sink below it, then bring the pack back
  in the cheapest quarter-hours instead of trickling), the on-page
  branding (logo on every page, editable name served without login) and the
  CPU-load reductions (changed-values-only MQTT publishes once a second,
  no more whole-state clones per update, TLS session tickets). Thank you.

## Reverse-engineering & libraries

- The Emaldo E2E / REST reverse-engineering (Python API/CLI and E2E client,
  reflected in `emaldo_re/`) — the community efforts that first documented the
  vendor protocol. Our `docs/PROTOCOL.md` and `docs/API.md` extend that work
  rather than replace it.

## Hardware & protocol references

- The CAN "DIN" cabinet/battery wire format and the BAK battery frame
  documentation used by `driver/src/can.rs` / `can_poll.rs` and the emulator
  fakes were reconstructed from captures and vendor-binary analysis; the
  emulator bench in `emulator/` is shared tooling from this project's own
  reverse-engineering effort.

## Initiative
- **[Johannes Wilm](https://github.com/johanneswilm)** - the initial app itself 
  and takeover instructions.

---

If you maintain one of these projects and would like a different
description or link, or if we have inadvertently used your work without
credit, please open an issue. The goal is one working, openly-documented
path for Emaldo owners before the vendor cloud disappears.
