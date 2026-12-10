# External car charger over OCPP 1.6J

The driver can run one external OCPP 1.6J charge point (Zaptec Go, Go 2 or
Pro, or another OCPP 1.6J wallbox) as the charge point's *central system*:
the charger connects to the driver over the LAN instead of a cloud or a home
assistant. This is for a charger wired on the house side — it is not the
Emaldo's own EV charging gun (`ev.rs`, the serial Modbus gun).

Off by default (`policy.ocpp_charger.enabled = false`). While off, no OCPP
port is opened at all.

## Setup

1. In Settings → "External car charger (OCPP)" tick **Control an external
   car charger**. The listener starts on port **8887** (change it under the
   same heading; a driver restart is needed after a port change — the UI
   says so when it is pending).
2. Point the charger's OCPP server at the driver: `ws://<driver-ip>:8887/<any-id>`,
   sub-protocol `ocpp1.6`.
3. Optional: set a password. The charger sends it as HTTP Basic auth (OCPP
   security profile 1). Without a password, any device on the LAN can start
   and stop charging.

With this the charger's charging control no longer needs its vendor cloud
or a home-assistant bridge: start, stop and the current limit all come
from the driver. Note that Zaptec keeps its cloud link alive even in OCPP
mode — for operational logging, support and firmware updates — so the
cloud leaves the control loop but the box still phones home unless you
block it at the firewall (which also stops Portal configuration and OTA).
Zaptec's own requirements (docs.zaptec.com, Nov 2026):

- **Enablement**: "Allow OCPP 1.6J" must be granted to the Zaptec Portal
  user group; the authentication type is switched per installation in
  Portal → Settings → Authentication, and that is where the central
  system URL goes: `ws://<driver-ip>:8887/ocpp` — Zaptec appends the
  serial itself, and the port can be given in the URL (defaults 80/443).
- **Firmware**: Go EU ≥ 2.4.2.4, Go UK ≥ 2.5.1.0, Go 2 ≥ 3.2.1.0, Pro
  (serials ZPR080000+ and ZPG) ≥ 7.5.4.0. Below that, a support ticket
  with the serial gets the OCPP-capable firmware released.
- In OCPP mode the Zaptec app and cloud-registered RFIDs are bypassed for
  charging: sessions run over the OCPP link (plug-in start and RemoteStart
  both work; the driver accepts any id tag).
- The boot notification identifies OCPP-mode boxes as
  `"chargePointModel": "Zaptec Go OCPP"`.
- Metering: the Go/Go2 and Pro report `Energy.Active.Import.Register`,
  `Power.Active.Import` and `Current.Offered` (not `Power.Offered`, not
  SoC). The Go's `MeterValueSampleInterval` defaults to 0 — silent — so
  the driver sets it to 10 s at boot and additionally sends
  `TriggerMessage(MeterValues)` each tick while a session runs. Charge
  points on native OCPP answer with `Current.Import` per phase when the
  sampled-data list requests it; if a model refuses the list, that
  refusal is written to the driver's event log.

## Is the charger behind the grid meter? (the important question)

Settings asks whether the charger's draw passes the same grid meter the
battery reads (`policy.ocpp_charger.in_grid_meter`, default: yes — the
usual wiring).

- **Metered (default).** The meter already sees the car: the fuse math
  removes the car's own power from the meter reading, and the shown grid
  and house figures need no correction.
- **Not metered** (separate metering point or a circuit the meter does not
  see). The meter reading excludes the car. The driver then:
  - does not subtract the car's power when computing the house load (the
    car never makes the house look negative);
  - adds the charge point's reported per-phase currents to the fuse watch
    (meter + charger per phase must stay under the fuse limit); and
  - adds the charge point's power to the **shown** grid import and house
    figures on the Overview.

  Note: the fuse watch can only see the charger's current when the charge
  point reports `Current.Import` per phase; where it does not, the metered
  check plus the configured maximum current are the guards. Energy history
  (the meter's kWh counters) never includes an unmetered charger.

## What the driver does

Every 5 seconds it decides, from the main meter and the battery
(`ev_control.rs`):

- **Pause charging**: stops the running charge and holds the car until
  resumed (Overview card or `POST /api/v1/ocpp {"action":"resume"}`).
- **Priority**: "Battery first" gives the car what the battery's grid
  charging leaves; "Car first" gives the car the room and the fuse guard
  cuts the battery back.
- **Charge speed**: the car's current limit, 6 to 32 A, sent as a charging
  profile (`TxDefaultProfile`, unit A).
- **Main fuse watch**: the car is limited to the room under the fuse
  guard's limit, and stops at once if any phase is over that limit (meter,
  plus the charger's own current when unmetered) or the meter is stale.
- **Charge from battery discharge** (off by default): while the battery is
  supplying the house, the car waits unless ticked. With the charger wired
  outside the battery this is a policy choice, not a physical one — the
  car cannot drain the battery either way.

Below 6 A there is no charge.

## Limits

- The car is not balanced per phase. The room is the total under the fuse
  limit; a phase over its limit stops the car at the next meter reading (5 s).
- A charge point that does not report `Power.Active.Import` gives the car
  a power of 0 W, so the room is overestimated. Zaptec Go sends it.
- Charging profiles on Zaptec Go are documented for the Go 2 and by evcc;
  the documentation does not give the unit for the Go. Check the first charge.
- One charge point at a time; a second connection replaces the first.
- The wire is plain `ws://` on the LAN: no TLS, no charge-point whitelist.
  Set the password.

## Endpoints

`GET /api/v1/ocpp` — status, charge point, vehicle, settings.
`POST /api/v1/ocpp` — `{"action":"pause"|"resume"}` or
`{"settings":{enabled, max_current_a, phases, priority,
charge_from_battery_discharge, in_grid_meter, ocpp_port, ocpp_password}}`.
Admin only. `GET /api/v1/config` shows the section with the password masked.

## Provenance

Protocol, server, control and driver modules (`ocpp.rs`, `ocpp_server.rs`,
`ev_control.rs`, `ev_driver.rs`, `web/ocpp_api.rs`) were copied from
Hannes Westman's fork (github.com/klaparp/local-control-for-emaldo, the
OCPP commits of 2026-12-10) and adapted: config section renamed to
`policy.ocpp_charger`, endpoint `/api/v1/ocpp`, and the meter-inclusion
question (`in_grid_meter`) added to the control math, the fuse watch and
the UI. Not yet tested on real hardware.
