# Desktop session/1: native owner handoff

`desktop-plan/1` remains prompt-only. `desktop-session/1` accepts a locally
reported Capability, Snapshot and selection/layer state, producing a typed
ArrayLinear, Move, independent Box or closed rectangular window proposal. Array spacing and move distances accept explicit metres, centimetres or millimetres. CLI: `tomoai desktop-session`. Embedded Rust
uses the same 16 KiB buffer and `tomoai_session_review_v1`. No model, CAD
operation, native lease or write authority comes from this bridge.

Only `proposal.kind == "host_preview_required"` is an actionable candidate.
Dispatch by `proposal.intent.operation`: array and move payloads use `proposal.intent.intent`; simple box and opening payloads use `proposal.intent` itself. A refusal, clarification,
or review-only result must not execute, even if transport succeeded.
`requires.single_undo` is a requirement, not proof of actual Undo.
Edits currently target one loose exact body; creation uses an empty independent default selection. Authored Block/Group/layer edits, hidden, locked and unknown selections are not admitted.

## Native owner integration (not yet connected)

The host binds actual selection/context, uses the same owner File preview and confirmation,
and validates real saved revisions and one-step Undo. See [native owner handoff](NATIVE-OWNER-DESKTOP.md)
for current API, missing integration and actual desktop acceptance. This planning bridge
does not authorize a CAD operation, even on successful transport.

## Independent box and rectangular window proposals

- `simple_box`: requires a reported `simple_box` capability, empty actual selection, independent default target (no authored layer graph), one new entity budget and preview/undo support. Dimensions are metres; placement is intentionally absent and must be chosen/confirmed in the actual owner CPlane. The existing SI adapter `apps/desktop/src/ai/exactBoxPlanV2.ts::prepareAiBoxMetresV2` can consume dimensions; its Run action alone is not proof of a prepared native lease.
- `create_planar_wall_opening_mm`: one reported loose exact selected wall, `cut_planar_wall_opening_mm` capability, explicit positive integer-mm left/bottom offsets and width/height, all relative to the **host-selected entry face** left/bottom frame. The host must bind actual opposed FaceIds, profile and fresh rim ID after checking the actual cardinal planar wall and reversible millimetre grid; invoke the existing native `CutPlanarWallOpeningMm` command and show its actual preview. No new body, no movement of an existing opening, no floor-touching door. A door that touches the bottom boundary requires a distinct certified native operation. The four-label Chinese input accepts explicit metres, centimetres and millimetres when the values convert to whole millimetres exactly, without rounding. It never inserts dimensions or a sill by assumption; missing fields are questions.
- Neither proposal verifies geometry from a supplied context, authorizes execution, or asserts the native owner adapter or single-undo transaction is already connected. The host must recheck the actual geometry, selection, placement and capability, show a real preview, and persist only after explicit confirmation.
