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
