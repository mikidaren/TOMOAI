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
   ordinal intervals and related row evidence. Architectural finished-floor elevation (FFL) governs door/window sill and head placement, while wall material extends continuously down to the actual supporting structural slab, beam, or lower wall top and up to the upper structural soffit—never leaving artificial 50/100 mm horizontal floor gaps. Explicit continuous column-plan title spans and general-note defaults can supplement structural level and slab thickness evidence; only explicit marked openings remain void. Source-only closed planar SOLID/3DFACE outlines retain their own native record evidence (not strict-import curve receipts) and can become nominal component candidates when the class and dimension are independently supported.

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

## Faithful drawing continuity and runtime efficiency

CAD2BIM reconstruction reproduces the authored construction drawings faithfully rather than inventing unauthored gaps or design changes:

- **Zero artificial horizontal floor gaps**: When architectural FFL and structural slab/beam top differ by a finish build-up (typically 50–100 mm), extend wall bottoms down to meet the actual supporting structural top and wall tops up to the upper structural soffit while keeping door/window elevations anchored to FFL.
- **Zero unauthored vertical seams**: Continuous walls on the source drawings must stay continuous in the reconstructed model; do not leave vertical gaps from layer splits, chunk boundaries, or centerline-vs-face alignment offsets unless an expansion/seismic joint is explicitly authored on the drawing.
- **General-note defaults**: Unmarked enclosed structural bays inherit general-note default slab/wall thickness and storey heights unless explicitly marked as an opening/void.
- **Lean provenance**: Maintain verifiable source identity on the input DXF files and final output IFC/checkpoint without multiplying redundant intermediate disk directories or repeated SHA-256 re-pinning per planning step.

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

## Explicit source alternative review

When a different source-supported outline conflicts with an existing component,
generate one independent native alternative stage with `native_append_stage: true`
in the component draft request. Keep the original cumulative model and source
receipts. Do not append unselected alternatives.

- `dxf-source-replacement-prepare` accepts
  `tomoai.source-replacement-prepare-request/1`, with `out` and a
  `selection` containing the pinned prior progressive receipt, pinned
  independent replacement stage (component draft and checkpoint paths/SHA256),
  the old and alternative logical IDs, and the review reason. Its read-only
  review receipt includes both source/native component bindings, current
  checkpoint hash/revision and the expected two native undo steps.
- After the owner chooses that exact alternative,
  `dxf-source-replacement-apply` accepts
  `tomoai.source-replacement-apply-request/1` with the review path/SHA256,
  current checkpoint SHA256/revision, the same old and replacement logical IDs,
  explicit `owner_confirmed: true`, pinned native executable and fresh output.
  This confirmation is a trusted host/operator action, not a model permission.
  A stale or different selection cannot be applied.

The existing native retirement and append transactions create an isolated
successor, preserving unselected native IDs, original history and the retired
logical/source lineage. The old checkpoint is unchanged. The current native
implementation requires **two Undo operations**, not a single native edit; the
successor is not automatically written to an open project. This initial route
accepts one logical alternative per stage. Multiple alternative candidates must
be prepared separately, rather than silently appending unapproved products.

For several independent alternative stages, use
`dxf-source-replacement-catalog-prepare` with
`tomoai.source-replacement-catalog-prepare-request/1`, a list of the same
typed selections (all sharing one pinned prior receipt), and a fresh `out`.
The resulting `source-replacement-catalog.json` has an actual review ID for
each alternative. Display them together for inspection without editing either
the current model or any candidate.

Use `dxf-source-replacement-catalog-apply` with
`tomoai.source-replacement-catalog-apply-request/1`, the catalog path and SHA,
one explicit `selected_review_id`, current checkpoint SHA/revision, trusted
`owner_confirmed: true`, native path/SHA and fresh output. Only that alternative
is applied. The catalog and chosen review identity are retained in the
retirement lineage. After a successful replacement, remaining alternatives
must be reviewed against the new head; this route intentionally does not
promise an atomic multi-choice transaction.

For an already reconstructed case, the confirmed successor can be re-exported
without running the source/modeling pipeline again:

`dxf-source-replacement-case-export` uses
`tomoai.source-replacement-case-export-request/1` with
`prior_summary`, `prior_summary_sha256` (the previously completed case
summary), `successor: {receipt_path, receipt_sha256}` (the newly confirmed
progressive receipt), `export_native`, `export_native_sha256`, and a fresh
`out`. It validates the prior native head and the actual single-choice
two-revision correction/append lineage, then invokes the same standard
progressive IFC export boundary as the case orchestrator. It never replays
source preparation, modeling or the old case journal. A returned
`case-successor.json` identifies the new native head and IFC result while the
old case stays immutable. Unapproved original heads or stale summary pins
are not accepted as corrected successors. Subsequent host actions can
consume that pinned new head instead of reconstructing the case.

### Host-bound natural-language review

The local agent host can open `SourceReplacementSession` from the pinned
catalog and trusted current native checkpoint hash/revision, then bind it
with `LocalAgentMcp::with_source_replacements`. Only that host-bound
session exposes `tomoai_review_source_replacements`:

- `catalog` enumerates compact old/new candidate identities and bounds.
- `inspect` rechecks the selected review ID and returns actual source/native
  occurrence evidence, without exposing local source paths.
- `prepare` rechecks one chosen review ID and returns an explicit
  `awaiting_explicit_owner_confirmation` result. No source or native write
  occurs. The host consumes the local typed pending approval once through
  `take_pending_source_replacement`; only the host knows the catalog path.

The actor cannot supply a path, approval, native command, or Apply argument.
After genuine owner confirmation, the host can use the pending catalog pin,
selected review ID and current checkpoint pin/revision with the existing
catalog-apply request, followed by the corrected-case IFC export if wanted.
The pending selection alone never authorizes that execution. The actual
local JSON-RPC proof uses independent generic native source proposals, not a
live model or provider.

The compatible local model host uses
`CompatibleHost::run_source_replacement_review(prompt, catalog, catalog_sha,
current_checkpoint_sha, current_revision, allow_derived_local_source_text)`.
The configured loopback provider and explicit source-text grant are required.
It shares the existing source-family review transport/decision loop, offers
only the bound replacement tool, and returns a review receipt plus an owned
`SourceReplacementReview::into_pending()` handoff. The host can persist that
pending DTO and display its source evidence; an actual owner decision must
supply explicit confirmation and the still-current head to catalog-apply.
No provider decision can execute the native transaction. Both family and
replacement paths have been exercised through real local HTTP/MCP protocol
fixtures, not through a live inference provider.

### Shared elevations and isolated alignment review

A shared structural plan title that explicitly lists multiple elevations can
now bind each nominal datum to a matching nearby role-specific source note
with explicit units. The individual values are not an inferred continuous
interval, and they do not establish measured or finished-floor elevations.
The level-table receipt includes `explicit_shared_structural_plan_elevation_candidates`.

For a scoped component draft, an optional selection field
`nominal_component_regions_mm` accepts a list of nominal XY rectangles
`[[xmin,ymin],[xmax,ymax]]`. Each complete source component must fit one
region; crossing or outside components remain unresolved rather than being
clipped. Omit the field for ordinary whole-sheet processing.

`scoped_registration.review_alignment_proposals` optionally lists explicit
review hypotheses, each with `source_id`, `sheet_grid_candidate_id`, a signed
cardinal `linear_matrix`, `translation_m`, and `evidence: {path,sha256}`. Only
an actual unresolved scope is eligible; an already resolved mapping cannot be
replaced. These hypotheses require architect confirmation and must remain
isolated drafts (`native_append_stage: false`). They never prove physical
registration. Different alternatives must remain distinct native drafts.

Observed-width beam edges can include explicitly named dashed beam source
layers; the actual paired edges and observed section width remain required.
Local slab thickness marks/defaults require source sheet and unit context;
beam reinforcement is not slab field evidence. Adjustable window concepts can
use `adjustable_window_sill_actual_jamb_only: true` to restrict proposals to
actual source jamb pairs; a sill above the nominal structural top remains
unresolved. The ordinary omitted-option paths are preserved.

### Supplemental jamb-anchored wall faces

An explicit wall-only selection may set
`derive_source_opening_adjacent_wall_faces: true` to recover finite material
bands adjacent to actual source rough-opening jambs. It replaces the ordinary
wall-selection candidates for that selection only. The two local wall edges
must meet the same actual jamb and provide one unambiguous finite overlap;
source edges are never extended. Coincident wall rectangles shared by two
openings are retained once, with the individual aperture source candidate IDs.
Ambiguous competing spans stay unresolved. The result remains an isolated
native source-derived draft, not an automatic Apply or a proven load-bearing
wall. Use the existing prior-support trimming, progressive append and native
wall-host/aperture path where actual source and native evidence permit; the
option does not by itself certify a void/fill relationship.
