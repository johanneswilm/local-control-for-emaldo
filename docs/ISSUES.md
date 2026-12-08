# Open issues

Only problems that are **not yet resolved** are listed here. Fixed items are
not kept in this file: their mechanics are folded into the current-state docs
(`REGISTERS.md`, `PANEL_UC8276.md`, `DRIVER_OPERATION.md`) and the change
history lives in `CHANGES.md`.

## 1. EV charging: working; a few UX/validation items remain
- **2026-12-08: EV charging works end to end on the real unit.** The gun
  answers every frame; a car charged three-phase driven directly by our gun
  control (set current → start), independent of the (dead) MCU and with the
  vendor app stopped. Protocol, measurement records (per-phase V/I,
  big-endian float32) and the start sequence are confirmed on hardware
  (`docs/EV_PROTOCOL.md`). The driver client (`app/src/ev.rs`) matches, the
  web EV tab + REST + MQTT are the interface, and `ev.charging_w`/`vehicle_w`
  carry the measured charge, so `session`, `ready` and power are live.
- Main-fuse limiter (`ev_grid_fuse_a` + `ev_fuse_reserve_a`) keeps house + EV
  under the grid connection and is verified live (kettle step throttles the
  EV). It uses the derived `load` (PV + grid − battery) minus the EV, so it is
  correct at night when the battery discharges (a `grid − ev` formula would
  fake free headroom — fixed and regression-tested).
- **Still open (none block charging):**
  - **Live overnight run** of the auto modes (PV-excess, cheapest-hours-to-
    deadline) against a real session — unit-tested, but not yet observed
    driving a car through a full scheduled night.
  - **Connector locking** is car-side and not commanded by the box; harmless
    for charging.
  - **Gun-present flag / gun LEDs** (`0x1012`, `0x100a`) live behind the dead
    MCU link (issue 3); charging does not need them.

## 2. Unvalidated fields in the 0x0FA0 gauge block
- `0x0FB2` (constant ≈ −1550, purpose unknown), `0x0FBE` (temperature-ish,
  scale unconfirmed), `0x0FA5..0x0FAD` (names unknown), and the SOC candidate
  at byte 0x36 are still unvalidated. See the checklist in `REGISTERS.md`.
  None of them feed live control; battery/grid truth is CAN + b-sensor.

- **KEY MISSING STEP found in Joel's fork (2026-12-08): the EV-gun board is
  powered by the inverter AC OUTPUT, which is enabled with Modbus FC16
  `0x0FD3 = 1` (ToggleAlternatingCurrent) to every inverter over RS485 — NOT
  by the MCU sysfs `inverter_*`.** Their `bus.enable_ac_output_all()` writes
  `0x0FD3=1` on startup and whenever the gun is silent, then the gun answers
  on USB4. Our sysfs `inverter_*` only tells the MCU to run the inverter; the
  AC output stage is a separate register we never set — which is why the gun
  never gets power (`temperature=-999`, USB4 timeout) even with inverters
  "1 1 1" and the LEDs on. We already have `AC_ON_OFF=0x0FD3`,
  `modbus::write_multiple_registers`, `bus.retry_stale_port`, `is_connected`,
  and `control` treats it as a writable switch — so the fix is to call it.
  Caveat: it needs the **inverter RS485 bus connected**; on our unit the
  control path logged `bus not connected`, so that must be up too. Their EV
  driver also uses a **plain UART (TIOCSRS485 cleared) + vendor CRC order**,
  and has a full IEC-61851 regulator / fuse logic worth reviewing.

## 3. Sidecar Bmtp layer silent (Din layer alive)
- **The vendor EV control is ONLY these sysfs echoes (extracted verbatim, in
  file order, 2026-12-08):**
  `echo 1 > .../ev_red`, `.../ev_green`; `echo 0 > .../ev_red`,
  `.../ev_green`; `echo 1 > .../inverter_0/1/2`; `echo 0 > .../inverter_0/1/2`.
  So bring-up = **inverters on (sysfs) → wait a few s → EV LED on (sysfs)**;
  there is no MCU frame and no SWD. Our driver should reproduce exactly this
  sysfs sequence when starting an EV session (and not rely on sleep-release
  alone). This is what "the vendor app does" — it is all in our code to do.
- **The vendor app drives the MCU/EV through sysfs `echo`, not Bmtp (binary
  strings, 2026-12-08).** The vendor `emaldo_iot_fw` contains literal shell
  commands it runs: `echo 0|1 > /sys/class/mcu/mcu1/ev_green`,
  `.../ev_red`, `.../inverter_{0,1,2}`, and reads `.../con_power`
  (`EVGun ReadMaxChargingAmpere`). So the **action interface is sysfs writes**
  (the working Din path) — the app does not push raw Bmtp frames to
  `/dev/mcu1` for EV. Raw `write()` of Bmtp to `/dev/mcu1` fails with EFAULT
  ("Bad address"), confirming that is not the interface.
- **Charge attempt 2026-12-08 22:13 (deployed 0.15.0 + protection): the full
  vendor-equivalent bring-up ran and reached the gun.** `start` -> `Waking` ->
  `ev_enable_sysfs` set inverters `1 1 1` and EV LEDs `1,1` (writes now stick),
  gate passed (meter ok, inverters healthy, fuse headroom 14 A), waited 5 s,
  attempted start, retried, gave up after 60 s. Gun still `timeout` on USB4 and
  `temperature=-999` with rail up + LEDs on. So the sysfs enable sequence and
  Waking flow are correct; the **EV-gun controller does not answer serial**
  regardless. Next lead: the vendor drives a specific LED **blink**
  (`ev_red/green 0` then `1`) with a retry loop ("GPIO not toggled in 5s",
  `redlightworkaround`) — pattern/timing, not just steady on.
- **EV gun is not up: `ev_green`/`ev_red` reset to 0 and `temperature=-999`
  even after the vendor's inverter-on + LED-blink sequence.** Writing
  `ev_green=1` is accepted but the sysfs value falls back to 0 — the MCU
  derives the LED from the gun controller's real state, and the controller is
  reporting nothing. So the enable is via sysfs (which we can do), but the gun
  controller itself is what is not present/answering. What makes the controller
  come up is the open question — the vendor works on a healthy unit, so it is
  a normal-mode path (wiring/CP/power sequence or an MCU-side poll trigger we
  have not reproduced), not SWD.


- **Refined 2026-12-08 21:45 — the Din link works; only the MCU sits idle
  when unopened.** With nothing holding `/dev/mcu1`: zero `irq_work`/`mask`/
  `batt_per`/`Din_data` (no unsolicited traffic). While a process holds it,
  `Din_data_analysis` runs and parses real frames (`Din_xor= 73/00/e0`,
  `memmove = 4/5/11`; occasional `do not find header` for out-of-sync bytes),
  and the IRQ path fills `batt_per/pwr_status/con_power_status`. So the
  MCU<->driver **Din link is alive and bidirectional**. `temperature = -999`
  is the MCU's fixed "no reading" sentinel for that field, not proof the MCU
  is down. The remaining gap is the **EV-gun controller** (the gun does not
  answer on USB4 and the MCU reports no EV temperature), which is downstream
  of (or beside) the MCU Din layer — see issue #21.


- **Correction 2026-12-08 21:03 — the sidecar is NOT dead; it is healthy.**
  After the reboot the kernel module `mcu_driver.ko` is successfully polling
  the MCU over its **Din** layer: dmesg shows `Din_data_analysis ... memmove`,
  `Din_xor=`, and **`do not find header` count = 0**; `mcu_ioctl 1436` runs
  every ~0.8 s and is answered. Sysfs is live: `mcu_mode=release_app`,
  `mcu_version=1.0.4`, `hardware_version=2`, `mcu_status=1 1 1`, inverters
  `1 1 1`, `con_power=1`. So the MCU behaves the same as under the vendor app —
  it is a healthy component, not a fault. The earlier "dead" reading was our
  **raw Bmtp writes on `/dev/mcu1`/`/dev/ttymxc2`**, which are the *wrong
  interface*: the kernel driver owns the UART and speaks **Din via
  `ioctl 0x1436`**, exposing state through sysfs. Userspace must read sysfs /
  use the ioctl, not push raw frames. Our `mcu_control` raw burst is therefore
  ineffective here (harmless; leave it off).
- **The EV LEDs are the LightMode control and are writable:** `ev_red`/
  `ev_green` are rw sysfs nodes (this is the vendor `setLightMode`/
  `ForceSettingLightMode`/`redlightworkaround`). Writing them works and holds.
  But the gun still does **not** answer USB4 in any LED state — so the gun's
  serial availability is gated by something else, not the LEDs.
- **MCU ABI fully mapped from `mcu_driver.ko` (2026-12-08, 21:15).**
  - `mcu_ioctl`: logs `mcu_ioctl 1436` on **every** call (a fixed label, not
    the cmd). The only recognised cmd is **`0x40047400`** (`_IOW('t',0x74,u8)`):
    it `copy_from_user`s **one byte**; if `1` → `Din_updata_mode` (YMODEM
    update), else stores the byte as the update-mode flag. There is **no**
    general Din/EV ioctl and **no** read ioctl.
  - Sysfs writes compare against **ASCII `'1'`(0x31)/`'0'`(0x30)**: `con_power`,
    `ev_red`, `ev_green`, `inverter_*`, `network_4g_power`, `updata_mode`
    (only `1`), `mcu_rst` (schedules a GPIO pulse via `rst_work`).
  - **The kernel driver does NOT self-poll the MCU.** With no process holding
    `/dev/mcu1` there is zero `Din_data`/ioctl activity and `temperature` stays
    `-999`. All MCU traffic is driven by the process that opens the device.
    (The ~2/s `mcu_ioctl 1436` we saw were **our own `lce`** — its
    `TIOCSRS485` on open hitting the char device; not a vendor heartbeat.)
  - **`write()` to `/dev/mcu1` does forward to the MCU UART** (dmesg shows
    `uart_init_buffer`/`imx_uart_set_clk line=1 baud=115200` on write). So raw
    Din/Bmtp writes are possible, but the **MCU is not replying** to our frames
    (`temperature=-999`), which is why our `--ev-probe`/`--mcu-send` time out.
  - **Din request format decoded:** `Din_data_packing` = `[4-byte
    Din_head_flag][len_hi][len_lo][cmd][datalen][data..][xor over 1..n]`.
    `mcu_write` forwards raw bytes via `uart_send` (not Din-wrapped);
    `mcu_open` arms a **workqueue** that sends the `Din_get_*` requests
    (`Din_get_status`/`Din_get_temperature`/… → `Din_data_packing` →
    `uart_send`). So opening `/dev/mcu1` starts the driver's own Din poll.
  - **Live with `lce` holding the fd:** the driver's IRQ path is active —
    `irq_work() c=10 restart`, `batt_per = 0, charge=1, dc_input=1,
    pwr_status=1, con_power_status=1`, UART RX masks 188/189/190/199 — so the
    MCU **is** sending something the low-level IRQ parser consumes. But the
    **Din layer parses nothing** (`Din_data_analysis` count 0,
    `do not find header` 1) and `temperature` stays `-999`. So the MCU's
    replies don't satisfy the driver's Din framing — a firmware-level
    MCU<->driver mismatch on this unit, outside our app.
  - **Open question / next:** get a Din *reply* from the MCU. Either our
    frame format/checksum differs from what the MCU expects, or the MCU only
    answers a specific first request. The emulator's `fake_mcu.py` shows the
    exact Bmtp request the vendor app sends (`0x1003` first) and the reply
    layout — comparing our on-wire bytes to that is the next step.

- **`/dev/mcu1` is an ioctl device, not a frame stream (mcu_driver.ko RE).**
  The kernel module exposes two ioctls: `0x1436` (1436) → `Din_updata_mode`
  (enter YMODEM firmware-update mode) and `0x1441` (1441) → the status/control
  path (copies a user struct via `arm_copy_from_user`). The constant
  `mcu_ioctl 1436` lines in dmesg are the driver's own ~0.8 s poll. Userspace
  raw `write()` of Bmtp/Din frames on `/dev/mcu1` or `/dev/ttymxc2` is the
  **wrong interface** — that is why our `mcu_control` burst and `--mcu-send`
  never get a reply. To drive the EV gun the way the vendor app does, we must
  call **`ioctl(0x1441, &arg)`** with the driver's request struct (to decode),
  not write frames. The gun's enable is a Din command issued through this
  ioctl; Bmtp `0x0008` heartbeat is not strictly required (the gun kept working
  after the app stopped sending it).
- **`temperature = -999.00`** persists (a sentinel = "no reading"), consistent
  with the EV-gun controller not reporting to the MCU. This is the strongest
  current lead for what is actually missing.

- **What the vendor app sends the MCU, captured in the emulator (2026-12-08).**
  With `fake_mcu.py` stubbing `/dev/ttymxc2`, the app's MCU conversation was
  logged (`/sandbox/ttymxc2_traffic.log`, frame `00 00 01 | len u16le | id u16le
  | cmd u16le | ver | enc | data | crc`). Startup order: `0x1003` (MCU info)
  then **`0xFF11` within ~0.4 s** (no data, `ver=0x10`) — this is the first EV/
  subsystem command at boot, matching the `0x0008`/`0xFF11` note. Steady-state
  polls: `0x1000` global-err every 5 s, `0x1005` battery 7 s, `0x1004`
  inverter 18 s, `0x100E` case 30 s, **`0x100A` EvGunStatus 46 s**, `0x1003`
  MCU-info 222 s, **`0xFF11` re-sent irregularly (~137 s, and on state
  changes)**. `0x1014` (EV data) is not polled. So the MCU is a
  **telemetry/status channel that also carries an EV-gun enable-ish `0xFF11`
  at boot — but the gun's USB4 serial still answered today while the MCU was
  silent**, so the gun's serial path does not *require* an MCU reply.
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
  exit" was our own process-name error). Correction (2026-12-08): it does
  **not** park on the MCU stage — it opens `/dev/mcu1`, reads the cached
  snapshot once, issues no further ioctls, and proceeds to the hardware/EV
  stage and drives the EV gun. The MCU link is effectively separate from and
  not required by the EV path. The link has now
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
