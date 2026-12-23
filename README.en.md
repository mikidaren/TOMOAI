# TOMO AI

<p align="center"><a href="README.md">简体中文</a> · <strong>English</strong></p>

**TOMOAI plans architectural edits. TOMO3D owns the document. The architect decides what to apply.** The first workflow takes one selected column through array preview, local parameter changes, a single undoable commit and independent verification.

[![Architecture v0.3](https://img.shields.io/badge/Architecture-v0.3-111111)](ARCHITECTURE.md)
[![Pilot Suite](https://img.shields.io/badge/Pilot_Cases-12_JSON-0ea5e9)](benchmarks/pilot/TOMO-AI-pilot.json)
[![Kernel Baseline](https://img.shields.io/badge/Upstream_Kernel-OpenRhino--RS%20%40%20661abd7-444444)](https://github.com/mikidaren/OpenRhino-RS/tree/661abd72a8a7d9f336d8f2422757348b33c1ed78)
[![Status](https://img.shields.io/badge/Status-Design_%26_Spec-555555)](docs/REVIEW-AND-PILOT.md)

**Rust-first development.** [Agent responsibilities](AGENTS.md) · [Architecture v0.3](ARCHITECTURE.md) · [12 pilot cases](benchmarks/pilot/TOMO-AI-pilot.json). The v0.1 diagram illustrates the workflow. Live desktop host integration remains unverified; see the status board for actual isolated kernel evidence.

---

## 1. System Architecture

![TOMO AI System Architecture](docs/assets/architecture-en.svg)

---

## 2. Four Core Competitive Moats

1. **Design in Architectural Language**: Lightweight semantics (levels, grids, walls, columns, openings, curtain wall bays) replace raw coordinates and low-level primitives.
2. **Persistently Editable Outputs**: One LLM reasoning step saves design parameters and dependency links for continued editing via natural language, sliders, grips, or Blueprint.
3. **Incremental Local Compute & Display**: A shared revision diff receipt drives incremental viewport buffer reuse, spatial indices, tiered AI context summaries, drawings, and takeoffs.
4. **Independently Verifiable & Undoable**: 4-layer independent verification (parameters, B-Rep geometry, architectural relations, design intent) paired with revision locks, idempotent atomic commit, and 1-step Undo.

---

## 3. Documentation & Artifacts

| Path | Description |
| --- | --- |
| [DOT playbook](docs/DOT-PLAYBOOK.md) · [Status](docs/STATUS.md) | Current acceptance case, ownership, evidence and recovery |
| [Paired desktop build](docs/RUST-EMBEDDING.md) | Check local Rust planning in the TOMO3D panel. This action cannot read a selection, preview geometry or write to the project. |
| [`AGENTS.md`](AGENTS.md) | Development responsibilities, cross-repository handoffs and evidence requirements |
| [`ARCHITECTURE.md`](ARCHITECTURE.md) | System boundaries, proposed host protocol, recovery, persistent editing and M0–M4 delivery criteria |
| [`docs/REVIEW-AND-PILOT.md`](docs/REVIEW-AND-PILOT.md) | Engineering review & 5-stage pilot delivery plan referencing `TOMO-AI-pilot.json` |
| [`docs/EVIDENCE-AND-BENCHMARKS.md`](docs/EVIDENCE-AND-BENCHMARKS.md) | Neon report scorecard, Rhino 9 & ALPA empirical check, citation corrections, `TOMO-AgentBench` matrix (A–F + replay) & H1–H3 hypotheses |
| [`benchmarks/pilot/TOMO-AI-pilot.json`](benchmarks/pilot/TOMO-AI-pilot.json) | 12 machine-readable pilot acceptance cases (`C1–C5`, `N1–N5`, `W1–W2`) |
| [`docs/assets/architecture-en.svg`](docs/assets/architecture-en.svg) | OpenRhino-style monochrome SVG architecture diagrams ([ZH](docs/assets/architecture-zh.svg) · [generator](tools/generate_architecture_svg.mjs)) |

> This repository hosts TOMO AI's standalone top-level architecture, engineering specs, and benchmark definitions. The pure-Rust exact geometry kernel lives upstream in [`OpenRhino-RS`](https://github.com/mikidaren/OpenRhino-RS).

## Development

Rust is the default TOMOAI implementation language, aligned with TOMO3D. Run `cargo test --locked`. The historical Node/TypeScript code is a reference and real WASM host-test carrier, not a second production planner. See [status](docs/STATUS.md) for actual acceptance boundaries.

Read-only architectural wish intake: send `{"input":"Build a site massing model using OSM data"}` to `cargo run --locked -- goal`; `cargo run --locked -- mcp` exposes `tomoai_plan` and `tomoai_goal_intake`. Neither tool retrieves external data, edits CAD, or calls a model.

The `move` command and `tomoai_move` MCP tool generate a read-only selected-body displacement proposal using caller-declared context. Actual host binding and commit remain separate.

`tomoai opening` and MCP `tomoai_opening_check` describe an existing-opening relocation and optionally check declared integer-mm evidence. They never perform CAD execution; real opening binding is currently unsupported. See [host integration gaps](docs/HOST-INTEGRATION-GAPS.md).

The read-only `workflow` command and `tomoai_goal_workflow` produce bounded stages and missing evidence from a wish and optional caller-supplied reference dimensions. See the [actual native conceptual nominal-envelope witness and FreeCAD readback](benchmarks/results/marseille-nominal-envelope/README.md), [real OSM source sample](docs/REAL-SITE-PILOT.md), and [original public CAD diagnostic](benchmarks/wish/public-cad/SOURCE.md). The nominal envelope is not a full building reconstruction.

Read-only source tools: pipe OSM XML to `tomoai osm-inventory`, an actual native inspection JSON to `tomoai cad-diagnostic`, or a declared source receipt to `tomoai source-receipt`. `tomoai report` / MCP `tomoai_delivery_report` derive limited declared status, not verified geometry or authorization.

A novice can start anywhere with natural-language stdin: `tomoai ask` (MCP `tomoai_ask`). Explicit one-axis column width/count/clearance constraints go to `tomoai optimize`, producing a read-only [conceptual comparison](benchmarks/results/optimization-column-grid/README.md). No existing-project editing or compliance claim.
