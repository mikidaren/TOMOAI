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


## Optional source-family approval

Set `review_source_families: true` to expose actual registered stair and
railing candidates through the local host MCP. If a mapped candidate is
available, the case pauses with its existing native head and
`family-review/catalog.json`. The owner may resume the same case with
`family_decision` containing that catalog's SHA-256 and either
`skip: true` or `isolated_draft_approved: true` plus the ordinary typed
`registered_source_families` prepare arguments. Local source paths are
owned by the host, not supplied as tool arguments. This authorization is
only for an isolated native draft; no active project Apply happens.

A known failed family receipt may be explicitly resumed with
`retry_failed_family_receipt: true` using the retained native result and
the actual original MCP preparation. Where an already verified planar
family received the wrong exchange profile, an explicit
`retry_family_exchange_profile: true` rebinds only that profile from the
same actual native receipt: every other field, occurrence identity,
source collection, and checkpoint pin must remain unchanged. It retains
the old failed exchange and creates a new export receipt. No geometry
fallback or arbitrary profile relaxation is provided. Independent
cold-read is separate from successful native exchange.
