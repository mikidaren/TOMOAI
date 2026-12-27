# Native DWG architectural concept

The owning host provides one explicitly selected DWG, source hash, pinned native
carrier, selected compatible provider, separate derived drawing data/image
consent and isolated-draft consent. A user can simply request modeling. The
original DWG stays local. Unitless drawings remain unitless unless the operator
supplies a nominal unit; model dimensions are adjustable assumptions, not a
survey. No public research, Mesh output fallback, or whole-file import is claimed.

`CompatibleHost::run_local_dwg_architecture_agent` uses the native source
presentation overview and actual source-space zoom candidates, preserving source
units, pixel mapping, coverage and original hashes. The existing lossless PNG
transport encoder verifies unchanged decoded pixels. The model may request a
specific source XY region through `cad_region`: `geometry` returns exact admitted
native source curve rows, `annotations` returns decoded source text/anchors, and
`visual` returns an actual native regional zoom attached to the next model request.
These are read-only observations; expanded display-only block content is not
certified as editable source geometry. Plan, elevation and section interpretation
is the model's task, not a predetermined building recipe.

For a useful architectural concept, correlate actual axes, levels and openings
across the available plan/elevation/section views, seeking a small number of
focused annotation and geometry observations where uncertain. For Unitless
drawings, a printed sheet ratio alone does not establish native model units;
a dimension label and its corresponding source-space span can support a
nominal conversion. Keep unobserved details adjustable. Distinct facades,
entrances and roof setbacks should not be replaced by a uniform generic grid.
Selecting a prepared draft only starts the isolated native build; visual
fidelity is a separate comparison with its actual native screenshot. The
current Quick drawing route can render that screenshot, but does not send it
back for automatic model review. The Professional dual-agent route currently
requires ordinary local image attachments, not a selected DWG/DXF attachment;
it does not yet perform this drawing-specific build-and-review workflow.


The same ordinary `component_layout` or `analytic_component_layout` tool and
native isolated-draft verifier create editable B-Reps, with independent components,
materials and Blocks/Groups. The original native CAD remains unchanged. The
single-DWG desktop Quick route uses this path only with explicit derived-data and
image grant; the existing exact reference import remains separately available.
A verified new source-informed concept can be previewed and may be submitted to
native owner append; it is not itself active-project Apply or surveyed geometry.

Actual opt-in synthetic local protocol/native test:
`cargo test --test agent_dwg_architecture -- --ignored --nocapture`. Required
operator paths: `TOMOAI_CAD_ARCH_NATIVE`,
`TOMOAI_CAD_ARCH_SYNTHETIC_DWG`, `TOMOAI_COMPAT_CURL`; the synthetic DWG hash is
asserted. The four fixture replies demonstrate visual zoom, annotation query,
geometry query and generic four-component native model. They do not demonstrate
remote architectural intelligence or reconstruction accuracy.

### Interrupted runs

The drawing architecture route writes a local `turn-progress/` directory inside its new output directory before any provider inference. Each numbered JSON file is published after the entire record is written and flushed. It retains the original goal, text decision frames, actual complete decisions and HTTP receipts, and local MCP requests/results. The source DWG and raw image payloads are not copied into this journal; derived annotation and geometry results can be private, so keep the run directory local and do not publish it. Transport credentials are not written.

A `provider_started` record has `state: in_flight_unknown` and null usage. Only a corresponding `provider_finished` record supplies the observed response and receipt; even that receipt can report unknown usage. The sum of reported completed usage is not the total charge if a request was interrupted. `planning_finished` is a candidate, not an executed draft. `native_started` without a subsequent `run_finished` does not establish that native execution finished or failed. A partial filename is not a published record. This journal preserves local evidence after restart; it neither grants authority nor implements automatic continuation or automatic provider replay. Existing source files and completed outputs are never overwritten by this route.

### Large analytic drafts and explicit local re-admission

Analytic drafts admit up to 2048 definition bodies and 2048 placed occurrences,
matching the current native display capacity. The host stages complete seed
command groups into native batches of at most 1024 commands, verifies each cold
checkpoint and unchanged prior seed archives, then verifies the actual authored
Block document and declared protected voids. Native checkpoint size and protected
void limits remain independent. This is not a request for the model to reduce
a building to 1024 commands; repeated Block instances should be reused when
identical. The actual opt-in generic 1104-body test passed in 112.83 s with two
batches (1024 and 80), all placed bounds verified, and zero material overlap.

An operator can explicitly re-admit an unchanged, completed model decision from
an original pre-native-refused DWG run, using the separate local example:

```
cargo run --example retained_dwg_architecture -- RUN START_SEQUENCE START_SHA FINISH_SHA SOURCE SOURCE_SHA NATIVE NATIVE_SHA NEW_OUT --allow-isolated-execution
```

All paths are absolute; `NEW_OUT` must not exist. The adjacent completed original
provider boundary records, original source, pinned native carrier, prompt binding,
and locally retained projection image bytes are checked. An unknown/interrupted or
already-started native run is refused. The original archived decision is passed
unchanged through the current local MCP compiler and selected native verifier;
new receipts distinguish this explicit local re-admission from the original run.
No new provider call is possible here. Keep both original and new local receipts
private. An authorized real retained run produced 1101 editable occurrences and
checked 24 declared voids without positive material overlap or intrusion, but
actual conceptual geometry is not architectural fidelity or surveyed accuracy.

The compatible provider's logical single-call output ceiling is configurable up
to 500,000 tokens; the actual request remains clamped to model/provider and remaining
budget, including context limits. For the current OpenCode Go DeepSeek mapping the
configured catalog output ceiling is 384,000. Neither a configured larger logical
limit nor a real local protocol regression proves remote service acceptance at that
limit. Explicit extended task budgets allow more planning turns and source queries
while respecting wall-clock and token limits.

Older CAD row pages are compacted only in the model-facing frame when the
configured context target is approached. The actual full observations, source
hashes, original receipt IDs and row indexes remain in the host journal. The
latest useful page stays available, while older pages retain navigation metadata
and a bounded index. `cad_region` with `kind: recall_observation`, an original
`receipt_id`, and optional 1-based `row_indexes` returns the same retained page or
exact selected rows without another native query. Cite the original receipt and
row index in architectural evidence, not the recall wrapper. Missing receipts
are reported as unavailable; this optional feature never certifies measurement
or determines geometric intent. Compaction statistics are serialized frame bytes,
not estimated provider tokens; actual provider usage is reported separately.

For an existing first-floor native draft whose original independent review was
refused locally by the previous reference/summary preflight, the owning host can
inspect `load_retained_floor_review` and, after a **new explicit review-only
approval**, call `CompatibleHost::review_retained_floor_once_with_selected_documentation`.
This is a new supervisor request, not source planning or builder replay. The
prior terminal receipt, original task/source, admitted provider usage,
native checkpoint, actual cumulative preview and admitted source image pins
are rechecked; an uncertain earlier supervisor transport is not eligible.
The remaining original task token/time allowance bounds the new selected
supervisor. A sibling owner claim prevents automatic duplicate requests; the
prior run and project are untouched. Its result is advisory for the retained
floor only, never an Apply authorization, a completed building, or surveyed
fidelity. It does not automatically begin the remaining floor stages.

When the user explicitly chooses another documented multimodal model for the
single new review, the host binds the exact new provider/model using
`review_retained_floor_once_with_selected_role`. The old and new supervisor
identities are separately recorded. This does not change the retained builder,
source, remaining allowance or one-request claim. Catalog context and output
limits are owner-verified advertised limits, not a live model capability probe.
If a selected provider does not advertise response-format support, it can omit
that request option while retaining strict returned JSON parsing.

For locating a drawing sheet by decoded title, `cad_region` optionally accepts
`kind: find_sheet_candidates`, `text_contains` (a nonempty local-language
substring such as plan/section/elevation), `rank_keywords` (optional), and
`region_xy` (defaults to the actual source presentation). This uses the pinned
native carrier's `--evidence-kind annotations --evidence-text-contains` filter,
not repeated model-side pagination through unrelated text. Returned annotation
rows retain actual source handles, nested paths and anchor coordinates; candidates
rank lexical matches and proximity to prior actual source-image navigation regions.
A candidate's `suggested_crop_region_xy` can be used for one subsequent `visual`
call. Association is not a verified sheet role, metric scale or registration.
Unknown/multiple candidates do not prevent an explicitly nominal concept. Older
native carriers may return unavailable; ordinary region queries still work.

`cad_region` with `kind: elevation_candidates` is an optional local summary of
already returned `source_elevations` pages. It groups exact raw label and suffix
without parsing height, counts distinct actual source path/anchor occurrences
separately from repeated query rows, and provides original receipt/index references
and anchored location examples. Optional `receipt_ids`, `offset`, `limit` and
`occurrence_limit` select retained pages and summary detail. Existing source title
lookup candidates can supply a tentative shared navigation-region association;
missing or ambiguous views remain unknown. Unlocated labels and ordinary numbers
are not silently promoted to elevation occurrences. Repeated labels, landings and
roof/parapet annotations do not establish floor count or metric scale. Use the
original pages/recall for exact evidence and keep an explicit nominal concept
buildable even when the summary is empty.

For a host-selected DWG reference workflow, call
`CompatibleHost::enable_prepare_dwg_reference_set(max_wall_time_seconds)` before
an ordinary local DWG architecture or level-schedule run. This requests the
same actual local source reference-set preparation used by the source-only
inspection action, under an explicit local work budget. Its original overview
is reused as the initial image; the model can page `cad_region` with
`reference_set_catalog` and select `reference_set_sheet` by a real sheet ID to
receive the exact retained native crop through the normal visual input path.
No model-provided local path, source rewrite, geometry or provider call is
needed for reference preparation. Previously prepared sets can be explicitly
bound by the trusted host using `enable_local_dwg_reference_set` and the exact
manifest/source/carrier pins. New independent stages must bind the same set if
they want additional by-ID views. Missing frames, title labels or registration
do not prevent ordinary CAD region/curve/annotation queries or nominal concepts.
The catalogue is an association aid, not a measured floor schedule or a verified
semantic sheet partition.
### Independent read-only reference set

Before any modeling, an owning host can call `dwg_reference_set::build_dwg_reference_set`
with the selected local DWG, exact source and native carrier pins, and a new
local output directory. It produces `reference-set.json`, native overview and
candidate crop PNGs, native receipt pins, and actual paginated source observations.
No provider inference or geometry write occurs. The time-bounded variant retains
unprocessed navigation candidates rather than silently claiming coverage.

A direct closed source rectangle is an optional frame candidate, not a
semantic sheet. Native raster navigation, title-anchored tighter native
projections, and provably blank full-axis raster gutters provide independent
candidate views. A drawing frame can contain multiple views; a smaller
detail/ROI need not itself be a sheet. The parent remains inspectable.
If an actual gutter is absent, overlapping low-density candidate ROIs can
suggest a next native query without a verified cut or automatic rendering.
Repeated actual title-block template occurrences remain in the source ledger
but do not create additional title-based sheets. Same-role, same raw-level
title occurrences can organize candidate reference groups, never verify a
physical floor assignment or registration.

A host-selected raw source subregion within an actual retained parent can
be independently projected through `project_dwg_reference_roi`; the output
retains source coordinates, actual native pixel mapping, image and receipt
pins. It is a read-only view. `compare_dwg_reference_sheets` uses the existing
actual source-curves comparison and unlabeled line-family fingerprint
evidence. A single matched axis family constrains only one direction;
along-axis translation remains unknown. Even multiple raw-coordinate
candidate transforms do not establish physical units or survey fidelity.
No reference-plane placement or building reconstruction is performed by
this stage.
### Reference navigation context and recall

The model-facing reference catalogue is a compact view of actual sheet IDs, raw source regions and lexical title/role/level hints, not a claim that a sheet role or registration was verified. Older pages retain an index; the host journal retains the exact original catalogue and source observations. Use `cad_region` with `recall_observation`, an actual prior receipt ID and optional 1-based sheet/source row indexes to recover exact original evidence without re-parsing the drawing. A nonmatching axis comparison retains source receipt IDs and counts; its complete original comparison remains recallable. Standard nested INSERT leaf geometry and annotations can be inspected in a selected ROI with their original/effective layers, handle paths and transform factors; this is read-only source expansion, not an explode/write or recovery of unsupported proprietary objects.

A local replay against the same actual CC BY 4.0 public DWG reference set (Zenodo DOI 10.5281/zenodo.15076037) completed seven localhost protocol replies, including two actual native source-curve ROI queries, a nonmatching advisory axis comparison and an exact old catalogue-row recall, in 8.70 s. The first six UTF-8 model frames were 41,325 / 60,201 / 64,397 / 80,601 / 86,985 / 88,884 bytes versus 57,062 / 124,419 / 130,779 / 146,983 / 153,369 / 170,327 bytes before the projection (47.8% smaller sixth frame); the extra recall decision frame was 94,271 bytes. This is a text-frame measurement, **not billed tokens**. The test used a 100,000-token fixture allowance, 910 reported fixture tokens, zero remote model calls, unchanged source and retained PNG/receipt bytes, and no native modeling or measurement claim. The soft history compaction target respects remaining allowance without changing the caller's task budget or the transport's existing reservation policy.
### Explicit source-reference review (no modeling)

`tomoai agent-compatible-source-review --help` exposes the same actual local DWG reference preparation and CAD MCP to one selected compatible model without authorizing a geometry draft. The command takes one host-selected SHA-pinned DWG and native carrier, a fresh evidence output directory, explicit derived text/image grants, and the operator's task token/time allowance. The original source remains local. Optional paired `--reference-set-root` / `--reference-set-sha256` explicitly reuses a previously generated same-source/native reference set; default mode generates the set from the original DWG. Existing selected-provider environment credentials, cancellation and native projection transport are reused. Source preparation time is deducted from the task-wide wall budget; an already-started native query is not promised instantaneous cancellation.

The model's `reference_review` terminal can be partial: actual catalogue sheet IDs or actual local visual ROI receipts, advisory roles and level labels, related raw source receipt IDs, actual axis comparison receipts and unresolved items. The host distinguishes an identity-bound catalogue reference from an actually provider-delivered source crop and excludes the overview from candidate-sheet coverage. Misattached visual receipts remain unresolved; absence of a usable view is incomplete, not a forced nominal building schedule. All roles, floor associations, scale and registration remain unverified; no geometry, project write or automatic replay is authorized. The full native reference manifest, original source pins, actual tool/provider receipts, selected source PNGs and reported usage are retained locally.

Actual public DWG (CC BY 4.0, Zenodo DOI 10.5281/zenodo.15076037) product CLI fixture: fresh original-source preparation + 6 localhost replies / 780 fixture tokens / 0 remote, 159.88 s total (152.337 s source preparation), actual 43 candidate regions and real source crop/2 ROI queries/axis comparison, no geometry. Separate explicit retained review of that same unchanged manifest: 7.99 s (1.764 s source preparation), same 6 replies / 780 fixture tokens, 2 actual candidate IDs referenced, 41 unreferenced, one delivered actual crop; an intentionally mismatched second sheet/visual was not bound. The nonmatch axis result remained advisory and unknown; no measured correspondence. The final mode removes unrelated modeling skill instructions. This verifies the real source-review tool/CLI route, not live LLM recognition quality or a complete set of verified sheets.
