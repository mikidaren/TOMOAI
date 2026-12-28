# CAD2BIM: source-bound, editable native reconstruction

This workflow is local and deterministic. It reconstructs an **adjustable native
concept** from actual drawing evidence; it does not certify measured/as-built
geometry, structural safety, accessibility, or completeness. Source ambiguity
is recorded alongside the accepted material instead of guessing or dropping
unrecognized records. No model provider is required for these source tools.

## Input, source identity and nominal registration

1. Copy the architectural/structural DXFs into an owner-controlled input
   directory. Read the drawing's declared units or use the owner's explicit
   unit assumption. Keep the drawings immutable.
2. Prepare each drawing once with the pinned native carrier:
   `tomo3d kernel dxf-prepare-source-pages INPUT --units mm --out NEW_DIR --limit 256 --expect-source-sha256 SHA`.
   Choose the actual unit (the example uses millimetres). Each geometry/label
   page and the index is content-pinned. Existing prepared pages can be reused.
3. Feed a `tomoai.dxf-semantic-inventory-request/1` JSON object to
   `tomoai dxf-semantic-inventory`. Supply each actual source ID, source file and
   SHA, native executable and SHA, prepared page pin, unit assumption, fresh
   output, and owner anchor hints only when explicitly known. The result
   contains actual source records/handles, native line or curve evidence,
   located labels and nominal grid-scope candidates. A source layer or symbol
   name alone is not a building component.
4. `tomoai dxf-sheet-registration` accepts
   `tomoai.dxf-sheet-registration-request/1`: the native pin, the prior
   `InventoryPin` rows, a reference source and optional actual reference scope,
   and nominal axis match tolerance. An `InventoryPin` contains
   `source_id,drawing,source_sha256,inventory,inventory_sha256,unit_assumption`;
   separately pinned source-native path/SHA can be supplied together when the
   cached native carriers differ. Only unique nominal same-axis mappings are
   admitted. Ambiguous drawings remain review candidates; the workflow does
   not guess a common world origin, rotation or scale. Disconnected labelled perimeter axes can provide an actual frame candidate, and independently located same-name axis labels can resolve an otherwise symmetric nominal alignment. For multiple owner-compatible frames, an explicit reference-plan instruction and actual title association may select one; unresolved competing titles stay unresolved.
5. `tomoai dxf-source-level-tables` reads
   `tomoai.dxf-source-level-table-request/1` with the pinned inventory and
   native carrier. It returns actual structural/finished table roles, explicit
   ordinal intervals and related row evidence. Owner nominal level and
   structural material bottom/top are separate. Explicit continuous column-plan title spans can supplement structural level evidence; unresolved foundation/roof limits are not silently extended. Source-only closed planar SOLID/3DFACE outlines retain their own native record evidence (not strict-import curve receipts) and can become nominal component candidates when the class and dimension are independently supported.

All TOMOAI source commands below read request JSON from standard input, write
into a **fresh output directory**, and return a structured receipt. Paths refer
to actual local source/revision artifacts, not files produced by the model.

## Source planning without model calls

For already pinned source inventories and registration, the following read-only
planning steps prepare requests to the same native component-draft compiler:

- `dxf-source-vertical-datums`: reconciles actual architectural marker
  columns and finished-level labels with structural table rows, preserving
  separate datum meanings, actual source references and unresolved conflicts.
- `dxf-case-horizontal-plan`: creates beam/slab requests from actual
  localized sheet roles, structural intervals and source datum notes.
- `dxf-case-envelope-plan`: creates separate source-supported envelope
  requests, and optional explicit concept-sill window proposals. A proposal
  does not mean an opening has been accepted.

These steps are not a claim of complete unattended model generation. Each
result retains source receipt identity and an explicit unresolved scope.
The user or agent can accept the appropriate next stages in the same
progressive native document.

## Native source stages

| Command | Request schema | Actual result |
| --- | --- | --- |
| `dxf-component-draft` | `tomoai.dxf-component-draft-request/1` | Selected registered sheet and component classes, actual localized dimensional evidence, nominal level basis and optional actual structural interval, explicit concept defaults where evidence is absent. Isolated `native/document/master.checkpoint.json` and `component-draft.json`. |
| `dxf-progressive-append` | `tomoai.dxf-progressive-component-draft-request/1` | Ordered, immutable stage receipts/CP pins with actual logical occurrence bindings; append to a prior accumulated receipt or create one from stages. Native history and unselected bodies/instances are checked. |
| `dxf-source-wall-hosts` | `tomoai.dxf-source-wall-hosts-request/1` | From a pinned prior progressive receipt, actual source jamb pairs and unique neighboring native wall material can define a continuous BRep with an actual rough aperture. Previous material cells are retained in the host/remainder products; source evidence, native aperture loops and logical replacement lineage are recorded. |
| `dxf-source-roof` | `tomoai.dxf-source-roof-draft-request/1` | Actual registered roof line graph, bounded faces and located elevation symbols/labels provide nominal roof planes. Explicit structural local thickness labels or adjustable nominal vertical thickness are retained. Shared nominal edges persist; rounding-induced subdivisions remain exact closed native material parts, not meshes. |
| `dxf-roof-columns` | `tomoai.dxf-roof-column-draft-request/1` | Actual closed source column profiles, source lower structural datum and actual native roof receiving top at source footprint corners. Optional pinned native receiving beam drafts can establish a higher top **only** with actual local explicit upstand top datum and material contact; a generic conditional note or a roof beam name is not proof. |

For source-bound roof beams, `dxf-roof-beams` reads
`tomoai.dxf-roof-beam-draft-request/1` with the pinned structural inventory,
registration and actual roof draft. It retains localized beam sections,
real width evidence, candidate spans and unknowns. An explicit
`allow_nominal_slope_top` permits an adjustable roof-contact top, not
a verified upstand. `dxf-roof-beam-material` consumes the pinned evidence
with `tomoai.dxf-roof-beam-material-request/1` and writes closed native beam
material only for locally supported spans; the logical roof level remains
separate from each actual sloped top. Unsupported ridge crossings or missing
source depth remain unresolved.

Stair and railing source evidence remains a separate evolving source-family route. The source-stage commands above do not claim automatic ascent, stair rise, upper slab opening, or railing placement from incomplete plan marks.

A draft's `accepted_component_candidates` contains stable logical source IDs,
actual `native_occurrences` (body/object/definition/instance path and native
transform), explicit nominal level, and source record/evidence references. A
logical product can have several material parts; do not count each part as a
full window, wall, stair or roof. `unresolved_component_candidates` is not a
claim that nothing was drawn. The public body/archive remains exact native
BRep authority; the semantic receipt is a provenance/intent binding.

A new independent floor or source stage uses the actual source namespace for
new native IDs. To append, supply the pinned `component-draft.json`, actual
checkpoint path/SHA and optional prior progressive receipt path/SHA. The
result is a real native transaction, not a JSON rekey or a reconstructed
copy of unaffected models. Explicit source reclassification/retirement
corrections are recorded with the exact native removal commands and the
previous body/root identities. Automatic source wall replacement is only
admitted when every original material cell is accounted for; no blanket
deletion of unrelated walls is permitted.

## Review and interchange

Review the actual cumulative checkpoint and native preview. A named or
nominally associated sheet does not establish a surveyed registration. A
valid BRep aperture does not imply design approval or verification of every
remaining door/window. The actual native source model remains immutable
during an independent standard IFC exchange. IFC product mapping consumes the
pinned logical/native bindings; where a host/cutter/fill relationship is not
verified, the valid material product is exported without inventing the
relation. Keep raw source, stage receipts and exact native checkpoint for
editable future revisions and independent audit.

## Generic regression

The local native proof tests use independently authored generic source DXFs,
not benchmark answers or private drawings. With a verified native executable
in the environment, run:

```
cargo test --locked --offline --test dxf_prepared_sheet_native \
  -- --ignored --nocapture
cargo test --locked --offline --test dxf_source_wall_hosts_native \
  -- --ignored --nocapture
cargo test --locked --offline --test dxf_source_roof_native \
  -- --ignored --nocapture
```

Set `TOMOAI_CAD_ARCH_NATIVE` to the actual supported carrier. These tests
exercise source cache/registration, source schedule and native aperture
transaction, and source roof/structural column receiving geometry. They do not
assert a competition score, and do not contact remote models.
