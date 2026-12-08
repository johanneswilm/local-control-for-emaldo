# Open issues

Only problems that are **not yet resolved** are listed here. Fixed items are
not kept in this file: their mechanics are folded into the current-state docs
(`REGISTERS.md`, `PANEL_UC8276.md`, `DRIVER_OPERATION.md`) and the change
history lives in `CHANGES.md`.

## 1. EV charging: no field test, no live data source
- The panel's Vehicle value and the `vehicle_w` telemetry field stay 0:
  no charging power can be measured yet.
- This unit has a built-in EV charger, but its port has never answered on
  the real unit: standard Modbus reads got nothing, and a 45 s passive read
  with the cable plugged in showed 0 bytes. The charger uses its own compact
  frames with the checksum's bytes reversed (`EV_PROTOCOL.md`), which is the
  likely reason standard requests were ignored.
- The vendor app's request frames are known: captured from v2.35.3 in the
  emulator, with the same constants in v2.35.7 and v2.36.8. Our driver has a
  client for them (`app/src/ev.rs`), switched off by default behind
  `hardware.ev_enabled`.
- **What is missing before EV charging can really run:**
  - **A reply from a real charger has never been seen.** The reply formats in
    the client come from the vendor app's parser and from stand-ins. The
    first `lce --ev-probe` on the unit decides whether they are right; a
    timeout means they are not.
  - **The status records are not understood**, so nothing can tell the driver
    whether a cable is connected, a car is attached or charging is running.
    Needs one read-only probe with the cable plugged in, then with the car
    attached, comparing the records. Until then `session` in the telemetry
    reflects what we commanded and transport health, not what the charger
    does.
  - **The MCU side is unresolved.** The app sends `0x0008` and `0xFF11` to
    the MCU and reads gun status with `0x100A`; the inverter telemetry on
    this unit has never shown the gun-present flag — and Bmtp itself is
    silent (issue 3). Until a probe with the car attached shows otherwise,
    assume the EV stage has to be enabled before the charger delivers power.
  - **Control logic is built but unproven.** Surplus-charging auto mode,
    manual start/stop/current, window, grid-import limit and the inverter
    health gate exist (`app/src/ev_ctrl.rs`); none has run against a real
    charger, and the vendor's own session semantics (app-driven sessions,
    `EvChargeSetting`/`SetEvInstantCharge`) may still differ.
  - **No web UI tile.** The REST API (`GET/POST /api/v1/ev`), the MQTT
    commands and the Home Assistant entities are the interface.
  - **Locking was never observed.** The car did not lock the connector on
    2026-12-07. With this connector type the car operates the lock, and many
    cars lock only once they detect an active charging point (general
    knowledge, not tested here), so an inactive charger is the likely cause.
  - **The port must be free:** vendor app stopped, and the device node
    present after a CH9344 re-enumeration.
- **Live test 2026-12-07 (EV cable in, car asking to charge):** the Volvo
  went "plugging in", yet the unit showed **no LED change** (`ev_red`/
  `ev_green` 0), **no CH9344 port opened by any process**, and a 45 s
  read of `/dev/ttyCH9344USB4` produced **0 bytes**. No software was
  driving the charger during that test, so the passive read says nothing
  about what the charger answers.
- **Vendor-app window 2026-12-08 (egress blocked, battery charged, driver
  stopped):** the vendor app (v2.35.5, live binary `/root/bin/app`) started
  from a cold boot with the full vendor stack, logged `device_id`, and
  stayed up (an earlier "silent exit" reading was our own process-name
  error: the live app is `/root/bin/app`, not the emulator's
  `/app/emaldo_iot_fw`). It holds `/dev/mcu1` and **no CH9344 port at all**,
  and the EV LEDs stayed 0/0 the whole time.
- **Charger probe sweep 2026-12-08 (cable seated, app running):** the EV
  identity read was tried on **all eight CH9344 ports (USB0-USB7)** and on
  USB4 repeatedly — every port answers `timeout`, no identity, no status.
  So the charger's controller does not speak our (vendor-derived) frames
  anywhere on the hub today, with the cable seated and the vendor app up.
  Remaining explanations: the EV stage has to be enabled first (MCU link,
  cloud, or a vendor handshake we have not replicated), or the charger
  needs power from a stage that is off. Bmtp stayed silent throughout
  (issue 3).
- The emulator can now produce the vendor app's gun traffic
  (`EV_PROTOCOL.md` "Reproducing the capture"). The stand-in values are
  guesses, not charger data.
## 2. Unvalidated fields in the 0x0FA0 gauge block
- `0x0FB2` (constant ≈ −1550, purpose unknown), `0x0FBE` (temperature-ish,
  scale unconfirmed), `0x0FA5..0x0FAD` (names unknown), and the SOC candidate
  at byte 0x36 are still unvalidated. See the checklist in `REGISTERS.md`.
  None of them feed live control; battery/grid truth is CAN + b-sensor.

## 3. Sidecar Bmtp layer silent (Din layer alive)
- The sidecar MCU answers Din queries/IO writes via `mcu_driver.ko`
  (see `DRIVER_OPERATION.md` "The MCU link (sidecar)"), but Bmtp is
  silent on both `/dev/mcu1` and `/dev/ttymxc2` (0x1000 timeouts).
  `mcu_rst` (GPIO pulse) is inert on this unit, so there is no remote
  recovery for it.
- Two explanations are open, and the 2026-12-08 probe (all 16 read
  commands timeout, zero responses, still after the day's power cycle)
  does not separate them:
  - a hung/crashed Bmtp task in the firmware region beyond the shipped
    OTA artifact — power cycles revived the link twice before, which
    fits a task only a reset clears;
  - the link needs a feeder: the owner recalls the MCU being driven
    ("fed") by the vendor app or another vendor executable, and features
    behind the MCU going dark whenever the vendor stack is stopped.
    Against a missing init handshake speaks that the vendor SDK opens
    the port and sends bare requests with no session setup (no
    connect/handshake function exists in `bmtpsdk`); for it speaks that
    every observed dark period coincided with the vendor stack stopped.
- Discriminating tests, run 2026-12-08: a cold vendor boot, then a full
  power cycle with the vendor stack booting and the cable seated. Result:
  Bmtp answered nothing in either case (probe before, during and after;
  zero responses). The app survives both boots (the earlier "silent
  exit" was our own process-name error) and parks on its MCU stage with
  eight open `/dev/mcu1` descriptors and no serial ports — it never
  reaches the hardware or EV stage while Bmtp is dead. The link has now
  failed to revive on two consecutive power cycles (it revived on the
  two earlier ones), so the "power cycle fixes it" rule no longer holds
  and a failing sidecar is the leading explanation. Capturing the app's
  first bytes on `/dev/ttymxc2` remains undone (the emulator capture
  shows the app writing `0x0006 LInControl` and `0x0008 EvGunControl`
  early). The sidecar reflash path exists (the vendor `/root/bin/ota`
  CLI plus the archived sidecar image) but the artifact is partial and a
  bad flash bricks the board — an owner decision, not a routine step.
- Impact: no inverter telemetry via the MCU path, no vendor-app
  power tiles; `mcu_protocol` stays false. Mitigation already in place:
  live read paths are CAN + b-sensor. For EV: the gun is talked to on
  its own serial port and does not need the MCU link
  (`EV_PROTOCOL.md`), but the gun-present flag in the inverter block
  (`0x1012`) and the gun status (`0x100a`) are unreachable while Bmtp
  is silent.
- **The proposed fix: custom sidecar firmware via SWD** — see the
  community issue johanneswilm/local-control-for-emaldo#21 for the full
  plan. In short: the sidecar is a small Cortex-M (firmware 1.0.4,
  36.6 KB — archived at `firmware/ota/sidecar-1.0.4.bin`, so a
  vendor-identical restore is always possible). SWD access gives the
  chip identification, a full firmware dump (the hung Bmtp task's RE),
  then a flash patch or our own minimal firmware — the Din layer first
  (the kernel module already speaks it), then a Bmtp-compatible layer,
  then the power controls. The route is reversible: the vendor firmware
  is re-flashable via SWD at any time. Hardware needed: an SWD adapter
  (ST-Link v2 clone or CMSIS-DAP) and the sidecar's SWD pads.

## 4. Sidecar OTA artifact is a partial image (blocks blind firmware RE)
- `sidecar-1.0.4.bin` (vendor CDN, md5-verified) covers only
  `0x08000000..0x08008F38`; the vector table, the function-pointer
  tables at `0x8A28`/`0x8EAC` and the `main()` entry point
  (`0x0800F20C`) reference code up to `0x0800F525+` that is not
  shipped. The Bmtp server, `con_pwr`/`iot_pwr` GPIO logic and the
  command dispatch live in the missing ~25 KB.
- The kernel `mcu_driver.ko` does contain a full ymodem sender +
  `Din_updata_mode`, and the vendor `/root/bin/ota` CLI pushes sidecar
  images over `/dev/ttymxc2` (UART3, the sidecar's second UART), so the
  module→sidecar update channel exists. A custom firmware effort must
  author a complete, self-contained flash image (the shipped artifact is
  only a prefix) and has **no remote recovery**: `mcu_rst` is inert, so
  a bricked sidecar needs physical access — and it controls `iot_pwr`,
  the module's own rail. Combined with `con_power` not gating the bleed
  (D5), custom firmware is currently unjustified.

## Notes
- Load is derived when no direct reading exists: `load = PV + grid(net) −
  battery(+charge)` (`telemetry::derive_load`), recomputed on every CAN/grid
  update so it never uses a stale battery value. Values outside
  −2 kW..50 kW are rejected as stale-input artifacts.
