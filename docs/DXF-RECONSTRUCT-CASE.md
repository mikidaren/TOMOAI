# Reconstruct a local DXF case

Use the local native carrier and a separate writable output directory. The
input case contains `input/architecture.dxf`, `input/structure.dxf` and
`instruction.md` (a flat case directory is also accepted by intake). The
instruction supplies the architect's declared units, origin, axes and any
explicit finished levels. Structural level spans come from actual source
level tables, not invented heights or IFC values.

```sh
tomoai dxf-reconstruct-case < request.json
```

```json
{
  "schema": "tomoai.dxf-reconstruct-case-request/1",
  "case_root": "/absolute/case-directory",
  "out": "/absolute/isolated-output",
  "native": "/absolute/tomo3d",
  "native_sha256": "<actual SHA-256>",
  "axis_match_tolerance_mm": 1,
  "allow_isolated_draft": true
}
```

If the verified source and IFC carriers differ, supply both
`export_native` and `export_native_sha256`. Optional
`prepared_sources` uses the existing pinned prepared-page DTO. An owner
may explicitly request a separate adjustable window sill concept with
`adjustable_window_sill_concept_mm`; that proposal is **not** appended.

Stages retain source, nominal registration, structural/architectural datum,
typed vertical/horizontal/envelope plans, isolated native drafts, verified
checkpoint appends, actual host correction, and standard native IFC exchange.
They do not write back to the input drawings, apply anything to an active
desktop project, or call a provider. A completed stage stores a durable
receipt; repeating exactly the same case verifies its retained pins and
does not regenerate it. An interrupted uncommitted stage is shown as such.

To pause a new run at a committed stage, supply `stop_after_stage` (for
example, `sources` or `vertical-append`). Resume with the same request
without that temporary option. A known terminal local IFC error may receive
one explicit `retry_failed_ifc: true` continuation; the old failed stage is
preserved and only the IFC stage runs on the same native checkpoint.

The final summary is an isolated **source-bound candidate**. A successful
IFC exchange does not assert complete source coverage, surveyed registration,
engineering acceptance, or an evaluation score. Horizontal/vertical and
envelope states can remain unresolved; the corresponding actual evidence
and any independent concept proposal remain available as stage receipts.
A final native head is still retained if exchange fails. Inspect the
summary and the native/IFC receipts before any external delivery.
