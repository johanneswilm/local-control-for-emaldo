# Open issues

Only problems that are **not yet resolved** are listed here. Fixed items are
not kept: their mechanics are folded into the current-state docs
(`EV_PROTOCOL.md`, `REGISTERS.md`, `DRIVER_OPERATION.md`) and the change history
lives in `CHANGES.md`.

_Last reviewed 2026-12-08 after built-in EV charging was brought up on the real
unit (12 A three-phase, driver role, via Modbus `0x0FD3=1` AC-output enable)._

## 1. EV charging: works; small non-blocking items
Charging is fully functional on the real unit — a car charged at 12 A/phase
(~8.2 kW), driven by our own control (set current → start), with the vendor app
stopped. Protocol, measurement records, the start sequence, the main-fuse
limiter, the inverter `0x0FD3` AC-output enable and the web/REST/MQTT interfaces
are all confirmed (`docs/EV_PROTOCOL.md`). What remains is polish, none of it
blocking:

- **Live multi-hour run of the auto modes** (PV-excess, cheapest-hours-to-
  deadline). These are unit-tested and exercised briefly, but not yet observed
  steering a car through a whole scheduled night. Low risk; watch the first one.
- **Connector locking** is operated by the car, not commanded by the box;
  harmless for charging.
- **Gun status / gun LEDs** (`0x100a` gun status, `0x1012` gun-present flag)
  come over the MCU telemetry link. They are informational only — charging does
  not need them (see "MCU link" below).

## 2. Unvalidated fields in the 0x0FA0 gauge block
- `0x0FB2` (constant ≈ −1550, purpose unknown), `0x0FBE` (temperature-ish,
  scale unconfirmed), `0x0FA5..0x0FAD` (names unknown), and the SOC candidate
  at byte `0x36` are still unvalidated (`REGISTERS.md` checklist). None feed
  live control; battery/grid truth is CAN + b-sensor.

## Notes

- **The MCU / sidecar is healthy and is NOT required for any feature.** No
  custom firmware or SWD work is needed. Findings that closed this:
  - It is a normal Din device driven over `/dev/mcu1` via `mcu_driver.ko`;
    sysfs (`inverter_*`, `ev_red/green`, `con_power`, …) is the interface. It is
    idle when unopened and polls while a process holds the device — not broken.
  - The vendor app controls everything through **sysfs `echo`**, not raw Bmtp
    frames (raw frame writes to `/dev/mcu1` fail with EFAULT).
  - The EV gun is powered by the inverter **AC output** (Modbus `0x0FD3=1`),
    not by the MCU — so EV charging is independent of the MCU link. `0x0FD3=1`
    is now written automatically when an EV session wakes.
  - `temperature = -999` is the MCU's "no reading" sentinel for that field, not
    a fault. The one genuinely MCU-only nicety (gun-status telemetry) is
    cosmetic and noted in issue 1.
  - The older "sidecar dead / needs reflash / SWD" analysis is superseded; the
    sidecar panel is an optional telemetry source, and live telemetry comes from
    CAN + the b-sensor.
- Load is derived when no direct reading exists: `load = PV + grid(net) −
  battery(+charge)` (`telemetry::derive_load`), recomputed on every CAN/grid
  update so it never uses a stale battery value. Values outside −2 kW..50 kW
  are rejected as stale-input artifacts.
- **EV transient fuse safety** (belt and braces on top of the main-fuse
  limiter): the meter is polled every 2 s so the limiter reacts to house spikes
  quickly, and `policy.ev_fuse_assist` can discharge the battery for the few
  seconds the EV takes to ramp down. See `CHANGES.md`.
