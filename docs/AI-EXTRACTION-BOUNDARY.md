# TOMOAI owns AI, TOMO3D owns general CAD

Confirmed user architecture on 2026-12-22: TOMOAI is the sole place for AI
goal planning, Skill/prompt, provider contracts, source acquisition, reference
perception, parametric Blueprint composition and model comparison. TOMO3D is
the general-purpose CAD host and Rust authority for exact geometry, generic
Blueprint evaluation, document graph, selection, document revisions, preview,
save/commit/history, and STEP/exchange. An AI-generated Blueprint is a normal
editable graph; the user can change controls without calling an AI model.

## Inventory at OpenRhino-RS main e76cf7a68f51c52931f9a1be90a7738223866b80

| Existing owner / code | Target |
| --- | --- |
| desktop src/ai/tomoAiEngine.ts | TOMOAI Rust planning/structured proposal/provider selection & disclosure; progressively retire in-process provider calls. Never copy credentials or old arbitrary command-string execution. |
| desktop src/ai/tomoTokenUsage.ts | Pure Rust provider usage receipt (this first migration); count cache reads/creation consistently, unknown is null, no price inferred. |
| simpleBoxIntent/drawingIntent/selectedMove/selectedExactExtrudeIntent | Language interpretation and typed intent TOMOAI; binding current model/document/selection/plane/locks is TOMO3D. |
| paired-drawing-evidence/multiview-core.mjs | Drawing semantic pairing & conflict rules TOMOAI; raw DXF framing, units and source record evidence stay tomo-cad. |
| app/aiDrawingEvidence.ts | Existing extrudeCurveMesh legacy path not exact geometry; don't migrate it as B-Rep. Preserve until a tested typed exact contract replaces it. |
| TomoAIPanel, file selection, workers, App state, aiEditTransaction/exactAiActionV2 | Keep generic thin client adapter, local confirmation, revision guard and durable native ownership. No provider implementation or linguistic policy after migration. |

Generic MCP/CLI, tomo-blueprint nodes, wasm, Tauri, kernel, 3DM/STEP/DXF/IFC,
and history are not AI code just because an agent can use them. Preserve
normal offline CAD/Blueprint use if TOMOAI is disconnected. Do not delete
Cargo.lock reqwest (Tauri transitive), historical evidence or test fixtures.

## Ordered release gates

1. Freeze native app observable behavior and expose a typed two-repo contract:
   goal text/model proposal/source receipts/Blueprint diff and intent stay in
   TOMOAI. CAD host returns capability, precise preview and changed/protected IDs.
2. Connect true desktop path: user prompt → TOMOAI native Blueprint → real host
   preview → confirmation → one guarded host transaction. No fallback to legacy
   strings. Test stale/cancel/unknown replay, user edits, protected IDs, cold
   reopen, undo/redo. Do not automatically send files, geometry, project path
   or secrets to external provider.
3. Only after migration parity, remove superseded desktop AI code and
   in-process BYOK settings via a coordinated separate PR. No direct edits to
   other DOTs' active files while they own them. Generic exact CAD tools remain
   callable independently. Full Rust/WASM, TS/Vite/Vitest/Tauri and exact-head
   platform CI, plus real desktop behavior, required before removal.

The first receipt port does not claim GUI provider extraction has already
happened. Existing runtime remains functional; actual deletion is gated on
trusted client integration, not on copying a source file. Generic wall
thickness atomic native editing is a CAD capability, not AI-specific code.

## First pure Rust consumer

`review-provider-usage` takes only a closed provider/counter packet and returns
source-declared input/output/total, null when absent or invalid. OpenAI-compatible
(DeepSeek/Magpie), Gemini and Anthropic rules match their previous desktop
accounting semantics; missing Anthropic cache entries are zero only when absent.
Provider unknown payload fields are rejected. Local planning alone returns
zero. No network/model invocation, price calculation, API key storage or CAD
authorization occurs. Two native Rust behavior tests passed (provider formats
and malformed/authority/duplicate refusal); later exact-head migration gate
covers CLI/MCP and real frontend route before old code removal.

## First unbound typed desktop route

`tomoai ask` recognizes a complete single-box request in Mandarin/English and
returns `LocalIntent::SimpleBox` (three explicit metric values), or asks about
missing dimensions/units. It consumes the whole request and does not turn a
compound edit into a partial create. Negative directives and existing global
refusals remain prior gates. `desktop-plan` / `tomoai_desktop_plan` is a
versioned transport packet containing only input and an opaque correlation ID.
The ID is not a lease, user approval or project ownership; result claims
neither native preview nor geometry.

For host integration, use the existing generic native primitive Box constructor
with host-owned fresh ID and frozen CPlane/anchor, not legacy rawArgs. Bind
project incarnation, session/document/revision, request/selection/workplane
generation and edit authority on the host. Require native candidate preview,
actual viewport paint acknowledgement and user confirmation before committing
under that same binding. One confirmed Box 3×4×5 m must add exactly one 60m³
body and one history entry; cold undo/redo and unrelated body ID/raw archives
verified. An expired/changed/unpainted/duplicate receipt or unknown transaction
outcome must not publish or auto-retry. The previous desktop text-only receipt
is not a native preview. Legacy mesh move is not an exact root move.

The [paired desktop build](RUST-EMBEDDING.md) now exposes this route as a
read-only panel action through embedded Rust/WASM. The original plan button
still uses the prior engine. Native preview, confirmation, persistence and
removal of the previous engine remain separate acceptance steps.
