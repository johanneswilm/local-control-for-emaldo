# Open issues

Only problems that are **not yet resolved** are listed here. Resolved items are
deleted: their mechanics go into the current-state docs (`EV_PROTOCOL.md`,
`REGISTERS.md`, `FINDINGS.md`, `DRIVER_OPERATION.md`) and the change history into
`CHANGES.md`.

_Last reviewed 2026-12-08._

## 1. Unvalidated fields in the 0x0FA0 gauge block
- `0x0FB2` (constant ≈ −1550, purpose unknown), `0x0FBE` (temperature-ish,
  scale unconfirmed), `0x0FA5..0x0FAD` (names unknown), and the SOC candidate
  at byte `0x36` are still unvalidated (`REGISTERS.md` checklist). None feed
  live control; battery/grid truth is CAN + b-sensor. Low priority.

## 2. EV auto modes: not yet run through a full scheduled night
- The PV-excess and cheapest-hours-to-deadline EV modes are unit-tested and
  exercised briefly, but have not yet driven a car through a complete scheduled
  overnight session. Not a defect — just awaiting the first multi-hour live run.
  Charging itself (manual, all phases, fuse limiting) is confirmed working.
