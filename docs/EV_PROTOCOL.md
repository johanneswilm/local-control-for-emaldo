# EV charger (gun) serial protocol

What the vendor app sends to the built-in EV charger, where each fact comes
from, and what our driver does with it.

**Nothing here has been confirmed against a real charger.** The frames were
captured from the vendor app (v2.35.3) running against stand-ins in the
emulator and read out of the vendor binary. On the real unit the charger's
port has never answered anything we sent (`ISSUES.md` #1).

## Status at a glance

| Fact | Basis |
|---|---|
| Request frames, every type | Captured from the vendor app in the emulator; identical constants in v2.35.7 and v2.36.8 |
| CRC order, slave address, baud rate | Captured, and read from the vendor binary |
| Reply framing rules | Read from the vendor app's parser |
| Reply contents and record meanings | **Unknown.** The values below are assumptions that passed the app's checks |
| Behaviour of a real charger | **Never observed** |

## Port

- **Device:** `/dev/ttyCH9344USB4`, the path the vendor app configures for the
  charger. After the CH9344 adapter re-enumerates the number can change
  (`DRIVER_OPERATION.md`), so check the node exists.
- **Line:** 9600 baud, 8N1. The vendor app opens the meter and the charger
  with the same constant (`0x2580`).
- **Slave address:** 1 in every frame seen.
- **A standard Modbus request has never been answered.** The likely reason is
  the reversed CRC byte order (below), which makes a normal master's frame
  invalid for the charger; this was not tested on the hardware.

## Frame format

A frame is a payload followed by a CRC-16 (the Modbus polynomial
`0xA001`, start value `0xFFFF`), computed over the payload.

**The CRC is sent high byte first.** On the inverter and meter ports the low
byte goes first, as Modbus RTU requires. Example: for `01 04 00 34` the
Modbus wire order would be `41 ce`; the charger receives `ce 41`.

Requests use function codes 3, 4 and 0x10 but are not standard Modbus
requests: the register count is omitted or replaced.

## Requests

Payloads and complete frames, including the checksum. "Captured" means seen on
the wire from the vendor app. "Binary only" means read from the app's code
and never sent by the app in the emulator.

| Purpose | Payload | Frame | Basis |
|---|---|---|---|
| Read serial number record | `01 04 00 34` | `01 04 00 34 ce 41` | Captured |
| Read firmware version record | `01 04 00 35` | `01 04 00 35 0e 80` | Captured |
| Read state | `01 04 00 0a` | `01 04 00 0a 1e c0` | Captured |
| Read status block | `01 04 00 06` | `01 04 00 06 1b c0` | Captured |
| Read measurement records | `01 04 00 rr` | see below | Captured |
| Read maximum charging current | `01 03 00 32 00 00` | `01 03 00 32 00 00 05 e4` | Captured |
| Read error word | `01 04 00 09` | `01 04 00 09 1f 80` | Captured |
| Stop charging | `01 10 00 31 00 01` | `01 10 00 31 00 01 06 50` | Captured |
| Start charging | `01 10 00 30 00 01` | `01 10 00 30 00 01 c6 01` | Binary only |
| Set maximum charging current | `01 03 00 32 01 aa` | 12 A: `01 03 00 32 01 0c 90 e5` | Binary only |

Measurement records. The app reads them in this order in every cycle:

| Record | Frame |
|---|---|
| `00` | `01 04 00 00 19 40` |
| `03` | `01 04 00 03 18 00` |
| `01` | `01 04 00 01 d9 81` |
| `04` | `01 04 00 04 da 41` |
| `02` | `01 04 00 02 d8 c1` |
| `05` | `01 04 00 05 1a 80` |

In the set-current command `aa` is the current in whole amperes. The app
accepts 6 to 16; 16 A gives `01 03 00 32 01 10 59 e4`.

## Replies

These rules come from the vendor app's receive routine. A real charger has
never been seen replying.

- **Normal reply:** slave, function, byte count, data, CRC. The app treats the
  reply as complete when its total length is byte count + 5.
- **Exception:** 5 bytes with the function code plus `0x80`.
- **Writes:** the stop, start and set-current requests are answered by a frame
  of 8 bytes, which is what an echo of the request would be. The app treats an
  8-byte reply whose fifth byte is `0xff` as a failure for start and stop.
- **CRC:** checked on every reply, high byte first.

Lengths and checks the app applies before using a reply:

| Request | What the app requires |
|---|---|
| State (`0x0a`) | More than 3 bytes in total; the first data byte must be `0x02`, otherwise the read cycle stops there |
| Status block (`0x06`) | More than 7 bytes in total |
| Measurements (`0x00`..`0x05`) | 4 data bytes each, taken as one 32-bit value |
| Error word (`0x09`) | First two bytes compared against a constant |
| Maximum current (`0x32`) | At least 4 bytes; the first data byte is used |
| Serial and version (`0x34`, `0x35`) | At least 16 bytes; 13 data bytes are copied and a carriage return appended |

## What the records mean

Mostly unknown. The names in the vendor code hint at the content but the
values have never been decoded from a real charger.

| Record | Vendor code names | Known |
|---|---|---|
| `0x0a` | state | `0x02` is required for the app to continue; other values' meaning is unknown |
| `0x06` | status block | Nothing |
| `0x00`..`0x05` | `getVC`, `getCPStatus`, `getRelayTemp`, `getPCBBoardTemp` | 32-bit values; unit, scale and byte order unknown |
| `0x09` | error | A word; the app sets its own error `0x800` when it does not match |
| `0x34` | serial number | 13 characters of text |
| `0x35` | firmware version | 13 characters of text |
| `0x32` | maximum charging current | Amperes, 6 to 16 |

Not known at all: which field reports "cable connected", "car attached" or
"charging", and how the charger reports a charge in progress.

## What the vendor app does

From decompiling v2.35.3 and watching it in the emulator.

- **The app's hardware layer opens the gun port at start-up** in every run
  where the inverter and meter ports were also present. It does this before
  any traffic on the MCU link. With only the gun port present it did not open
  the port within a minute.
- **Gun polling is switched on for the Power Core model.** The same check has
  a second condition that was not decoded.
- **The first two requests are the handshake**: the serial record, then the
  version record. While the handshake fails the app repeats it about every
  6 seconds and sends nothing else.
- **After a valid handshake the app runs a read cycle about every 2 seconds:**
  state, status block, the six measurement records, maximum current, error
  word.
- **The app sends a stop-charging command in most cycles.** In one capture it
  was sent in 33 of 41 cycles. What triggers it was not determined. It never
  sent a start command, because nothing in the sandbox requested a charge.
- **A gate runs before each gun read.** It checks that the inverters are
  healthy, that the app has not shut the charger down, and its own last gun
  status. In the emulator the gun traffic only appeared when the inverter and
  meter ports were also answering.
- **LEDs:** the app has code for red and green light modes on the gun; the
  kernel exposes them as `ev_red` and `ev_green` (`REGISTERS.md`). The logic
  was not decoded.

## MCU side

The app also talks about the charger over the housekeeping MCU link. These
frames were seen from the app in the emulator:

| Command | Payload sent by the app | Note |
|---|---|---|
| `0x100A` ReadEvGunStatus | none | The reply is 4 bytes: operating status, light status, error word (`app/src/mcu_proto.rs`) |
| `0x0008` | `00000000` | Four zero bytes; the vendor SDK has an EV control command |
| `0xFF11` | none | Unknown |
| `0x1012` | `0101ae0f` | Inverter register `0x0FAE` read through the MCU bridge |

The MCU's error and power reports carry EV fields (`GlobalErr.ev_gun`, an
`ev_gun` field in the input and output power reports). On this unit the
inverter telemetry has never shown the gun-present flag set.

Whether the MCU or the inverter stage must be switched on before the charger
delivers power is not known. The vendor SDK has no session setup: it opens the
port and sends requests, so a silent link is not explained by a missing
handshake on the caller's side.

## Vendor app versions

| Version | Frame building | Note |
|---|---|---|
| v2.35.3 | Captured | The version in the emulator image |
| v2.35.7 | Same constants, 94–97% identical instruction order | None |
| v2.36.8 | Same constants | Current vendor release, archived 2026-12-08; not run in the emulator |

In v2.36.8 the frame transmitter, the gun constructor, the hello routine and
the read gate changed in size. The transmitter keeps the same CRC handling
and reply checks, and the read gate checks the same conditions.

## Driver implementation

`app/src/ev.rs` holds the client (frames, parser, serial exchange);
`app/src/ev_ctrl.rs` runs the session controller. Everything is off by
default because none of it has run against a real charger.

```json
"hardware": {
  "ev_enabled": false,
  "ev_port": "/dev/ttyCH9344USB4",
  "ev_baud": 9600,
  "ev_timeout_ms": 400,
  "ev_poll_interval_secs": 6,
  "ev_auto": false,
  "ev_voltage_v": 230,
  "ev_phases": 1,
  "ev_max_grid_import_w": 0,
  "ev_window": "",
  "ev_require_inverters": true
}
```

- **`ev_enabled`** turns everything on. Without it the commands refuse with
  exit code 2.
- **The controller owns the port in one thread**: it reads identity and
  status every `ev_poll_interval_secs` and publishes the result as `ev` in
  the telemetry state; commands are serviced between ticks; port access is
  serialized with a lock file (`<state dir>/ev-gun.lock`) shared with the
  CLI commands.
- **Session model:** a start sets the current and then starts charging; a
  session ends on the stop command, on the watchdog (the charger misses three
  consecutive reads while a session is active), or on an interlock. The
  controller cannot confirm charging from the charger itself yet (record
  meanings unknown, `ISSUES.md` #1) — `session` reflects what we commanded
  plus transport health, nothing more.
- **Interlocks:** every start is refused while the vendor app is running.
  With `ev_require_inverters` on, starts are refused and active sessions
  stopped while the inverters are unhealthy (the vendor app checks the same
  thing). With `ev_max_grid_import_w` set, starts are refused and sessions
  stopped while the grid imports more than the limit; this needs the
  b-sensor. Auto starts are additionally restricted to `ev_window` (local
  time, `HH:MM-HH:MM`, overnight ranges allowed). Manual starts skip the
  window but not the rest.
- **Auto mode** (`ev_auto`): charges with the measured grid surplus, at
  `floor(surplus / (voltage × phases))` amperes clamped to 6–16 A, and stops
  after two consecutive ticks below the 6 A minimum. Surplus tracking adjusts
  the current as the surplus moves. Manual sessions are never auto-stopped
  for surplus reasons.
- **User paths:**
  - CLI: `lce --ev-probe`, `lce --ev-start`, `lce --ev-stop`,
    `lce --ev-set-current A`. The write commands respect `--read-only` and
    `control.writes_enabled`.
  - Web: `GET /api/v1/ev`, and `POST /api/v1/ev` with
    `{"cmd": "start"|"stop"|"current"|"mode", "amps": N}`.
  - MQTT: `cmd/ev_start`, `cmd/ev_stop`, `cmd/ev_set_current`,
    `cmd/ev_mode`, `cmd/ev_switch` with answers on `resp/<cmd>`. Home
    Assistant entities appear once the charger answers: a sensor, a charging
    switch, a current number and an auto/manual mode select.
- **Journal:** every command — CLI, web, MQTT, auto and watchdog — lands in
  `writes.log` exactly like the inverter writes.
- **No web UI tile yet**; the API and the MQTT entities are the interface
  until the charger has been validated on hardware.

Testing so far: unit tests for every frame, the parser, the window parser,
the gates and the surplus math; an exchange test against a fake charger on a
pseudo-terminal; and a run of the CLI against a Python stand-in on the host.
No hardware.

## Reproducing the capture in the emulator

The vendor app only drives the gun when stand-ins answer on the inverter and
meter ports as well as the gun port. A gun stand-in has to answer with the
checksum high byte first, and both identity records must be exactly as long as
their byte count says; with a wrong record length the app repeats the
handshake forever.

The capture of 2026-12-08 and the stand-in script are in
`bucket/ev-session/emu-capture/`, which is not part of the repository.

## Open points

Listed with what would unblock them in `ISSUES.md` #1.
