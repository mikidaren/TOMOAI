# FAM1 - reusable fixed rectangular window

## Implemented scope

The indexed self-authored family fixed_rectangular_window/1 is available in window-family-catalog and as optional hosted_window_families on the existing component layout MCP. The model chooses integer-mm dimensions, material keys and wall-local-zero placements. The trusted compiler generates four separate closed wall members around a real rough aperture and five closed frame/pane members. Multiple placements share the same two definitions. One type presently uses one wall size and relative aperture; different host geometry for the same window type is a future extension.

Native draft artifacts retain the normalized family recipe and occurrence relations in agent-candidate.json, and actual instance/definition/object/BodyId bindings in agent-draft-result.json.fixed_window_family_proof. The family is not a single Boolean-cut wall and does not claim persisted native Blueprint association, live resize or atomic family editing. 3DM is never the parameter authority.

## Observed product evidence (not a case library)

* Explicit local family CLI: native checkpoint SHA256 c4e5ad4c02e289ef5b8e3b0d7a4eb2e6cf59634b51023dfdbc358c0f34f7a596; native seed revision 9, document revision 21; 9 closed seed solids, 2 shared definitions, 4 occurrences, 18 placed members, 8 protected air volumes. Integer-mm test request used 240 mm wall, 1200 x 1200 mm opening, 50 mm frame, 20 mm glazing. Independent native takeoff 9/9, seed volume 1.8616 m3. No provider invocation.
* Real user-directed remote family-selection run: carrier receipt recorded four completed HTTP 200 replies, 29,246 reported tokens and selected MCP receipt 7. The returned model plan selected family ID fixed_rectangular_window/1, 1500 x 1200 mm opening, 240 mm wall, 80 mm frame, 120 mm frame depth, 20 mm glazing; two shared definitions and four occurrences. Native checkpoint SHA256 78e6f066b956cd95b27666fe12adf3cfecf55c33b22c528962f2c5dc615c24c8; preview captured. Provider-side call accounting field remains null; HTTP receipts are the observed transport evidence. This is a new concept, not geometry measured from a real building.
* Native strictness gap: the local numeric occurrence proof at 1e-9 m passed, but independent raw dyadic analysis found 12 microscopic positive intersection pairs (maximum 1.8042e-16 m). Three of four native exact occurrence queries refused nonrepresentable composed matrices. Native 3DM export refused changing the geometry handle; no 3DM roundtrip claimed. A real BoxMm re-execution generated 9/9 byte-identical body archives; it does not solve endpoint composition. No snapping or tolerance increase was applied.

## Next bounded improvement

Offer a compact explicit family-request schema for family-specific user wishes, reusing the exact same family DTO and trusted component-layout compiler, rather than requiring empty ordinary prototypes/instances plus large generic tool fields. Keep general building layout support and unknown/source gates unchanged. Native shared-endpoint authoring and exact composed occurrence support are separate kernel work; do not claim live parameter/host resizing before actual native transaction and cold validation.

### Compact family-only request

Use the existing local native proof route or the new read-only MCP planning tool
`tomoai_prepare_family_layout`. Its exact input is `{schema:"tomoai.family-layout/1",building_key,materials,families}`.
The `families` entries are identical to `hosted_window_families`; each chooses
the indexed `fixed_rectangular_window/1` (wall, frame, glass roles), dimensions,
material keys and occurrences. The host inserts only the fixed concept transport
constants and empty ordinary prototype/instance lists; it does not choose geometry
or dimensions. The result is the same component-layout plan, not a second compiler.

An explicitly isolated fixed-window-only concept can offer just this tool;
mixed construction retains ordinary component-layout. For example, ask
“生成一个可编辑的概念模型。仅生成固定窗族，两扇同规格固定窗分别放在两面墙上。”
without providing parameter values. No source-bound rebuild or live project edit
is authorized by this shortcut. The native local command `run-window-family`
accepts either transport, but still needs pinned native tool, isolated new output,
and explicit permission. It does not change the current raw-contact, Boolean cut,
3DM, or associative resize limitations.
Local compact verification: Windows actual MCP/CLI tests passed 67 with 9
existing opt-in tests skipped. The compact and generic calls produce identical
JSON plans; unknown authorization fields and invalid parameter types were refused.
The serialized discovered tool schema measured 2,276 bytes versus 12,884 for the
generic layout (not provider tokens or latency). A fresh local compact-only
request generated a real native checkpoint in 24.02 s, SHA-256
895d60b8b2906b66cce35ca779e3ba65b4aa2999f3225dfa5de5298f8a908487.
Native cold proof: two host/window pairs, 2 shared definitions and 4 instances,
18 placed closed members; independent native takeoff of 9 definition solids
measured 2.7166400000000004 m³. This does not certify raw exact contacts,
native 3DM export, live resize, or real external-model behavior. No external model
was called for this compact verification.
## FAM2 compact transport

Exact same family compiler, fewer required transport fields. The actual first new blind attempt returned four valid model decisions (26,154 tokens, 182 s) but no native model due to unclear wall/rough-opening constraints. Actionable field diagnostics and compact-only instructions fixed that: a separate fresh analogous wish produced one HTTP 200 decision, 1,542 input + 1,223 completion = 2,765 tokens, 9.509 s model and 75.801 s end-to-end, real `family_layout` receipt 5 selected and native 1200×600 preview. Model chose 1500×1350 mm windows, 240 mm walls and 850 mm sill, two shared placements. This is not a paired performance benchmark. Native world exact contact, live resize and 3DM interchange still not certified in this branch; model chose overly deep glass as a concept assumption, motivating catalog defaults.