# TOMOAI

<p align="center"><a href="README.md">简体中文</a> · <strong>English</strong></p>

**TOMOAI understands architectural intent. TOMO3D owns the exact model and revision history. The architect decides what to apply.**

A **pure-Rust AI-native architectural planning engine** uniting natural-language wishes, local DWG/DXF/PDF/photo evidence, 568 structured construction knowledge cards, and dual-agent independent preview review — delivering editable, undoable parametric proposals to [TOMO3D](https://github.com/mikidaren/OpenRhino-RS) via typed MCP.

[![Host: TOMO3D](https://img.shields.io/badge/Host-TOMO3D%20v0.3.4-0D0D0D)](https://github.com/mikidaren/OpenRhino-RS)
[![Core: Pure Rust](https://img.shields.io/badge/Core-Pure%20Rust%20(295%2B%20.rs)-D92626)](rust/src/lib.rs)
[![Architecture v0.3](https://img.shields.io/badge/Architecture-v0.3-444444)](ARCHITECTURE.md)
[![Knowledge Base](https://img.shields.io/badge/Knowledge-568%20Cards-444444)](docs/STATUS.md)
[![Pilot Suite](https://img.shields.io/badge/Pilot_Cases-12%20JSON-444444)](benchmarks/pilot/TOMO-AI-pilot.json)

---

## System Architecture (Top-to-Bottom: Inputs → Gate → Core → Controlled Delivery)

![TOMOAI System Architecture](docs/assets/architecture-en.svg)

> Core boundary: **TOMOAI proposes structured edits and never writes directly to CAD project files.** All geometric truth, revision locks, ghost previews, user confirmation, and 1-step Undo live inside [TOMO3D](https://github.com/mikidaren/OpenRhino-RS).

---

## Capabilities & Verified Boundaries

| Area | Implemented Capability | Current Verification Boundary |
| --- | --- | --- |
| **Quick / Professional Dual-Agent** | Single-agent `agent-compatible-build` and dual-agent `agent-compatible-dual-build`: Builder invokes MCP for drafts; independent Supervisor inspects native PNG previews and suggests local same-history revisions | Verified end-to-end on local localhost protocol + real TOMO3D native host; live multi-modal remote-model fidelity remains active work |
| **Multi-Source Evidence & Alignment** | Read-only DWG, DXF, PDF, and photo intake, zoomed region crops (`cad_region`), elevation/annotation decoding, and floor coordinate registration while originals stay strictly local | Technical pipeline verified on synthetic & private drawings; drawings without units remain unknown or explicit nominal assumptions (**not survey/structural certification**) |
| **Knowledge Base & Skills** | 20-book / 568-card structured local construction catalog (24 with 3DM bindings) plus 3 architectural modeling skills; no silent outbound upload | Explicit user card-selection gate preserved; formal ingestion/rights metadata still tracked |
| **OpenAI-Compatible Providers & Guardrails** | Supports OpenCode Go, DeepSeek, and custom OpenAI-compatible endpoints with explicit outbound consent, token/time caps, sequential crash logs, and ask-never-guess stops | High per-turn output caps respect server ceilings; interrupted runs record facts without auto-replaying paid requests |
| **Unidirectional Host Embedding** | Native CLI, typed MCP (`tomoai mcp`), and `desktop-session/1` WASM embed; outputs editable native entities (B-Rep / Block / Group), never Mesh stand-ins | Live desktop UI integration and architectural fidelity continue advancing; see [status board](docs/STATUS.md) |

---

## Quick Start & CLI / MCP Entry Points

Requires Rust (CI runs `cargo test --locked` and WASM parity on both Ubuntu and Windows):

```sh
# 1. Run default Rust gate tests
cargo test --locked

# 2. Natural-language read-only entry (no network, no CAD writes)
printf '%s\n' 'Plan a massing and site workflow for a modern apartment block' | cargo run --locked -- ask

# 3. Start the typed MCP server
cargo run --locked -- mcp
```

Key commands:

| Command / MCP Tool | Purpose |
| --- | --- |
| `tomoai ask` / `tomoai_ask` | Unified NL router: dispatches to local proposal, bounded workflow, or clarification |
| `tomoai goal` / `tomoai_goal_intake` | Extracts architectural intent and missing evidence list (read-only) |
| `tomoai workflow` / `tomoai_goal_workflow` | Produces bounded stages from wish + optional caller reference dimensions |
| `tomoai plan` / `tomoai_plan` | Generates local parametric array proposals from selected bodies |
| `tomoai move` / `tomoai_move` | Generates read-only local displacement proposals (requires host declaration) |
| `tomoai opening` / `tomoai_opening_check` | Describes opening relocation & checks declared evidence (host binding pending) |
| `tomoai optimize` / `tomoai_optimize_column_grid` | Compares conceptual one-axis column layouts under explicit constraints |
| `tomoai osm-inventory` / `cad-diagnostic` / `report` | OSM XML inventory, native CAD diagnostics, and bounded delivery reports |
| `agent-compatible-build` / `agent-compatible-dual-build` | Explicitly authorized Quick single-agent / Professional dual-agent builds |

---

## Documentation & Benchmarks

| Path | Description |
| --- | --- |
| [`ARCHITECTURE.md`](ARCHITECTURE.md) | Dual-repo split, intent contract, host protocol, recovery, and M0–M4 criteria |
| [`docs/DUAL-AGENT.md`](docs/DUAL-AGENT.md) | Quick vs. Professional dual-agent protocol and local end-to-end verification |
| [`docs/DWG-ARCHITECTURAL-CONCEPT.md`](docs/DWG-ARCHITECTURAL-CONCEPT.md) | DWG concept extraction and `cad_region` interaction contract |
| [`docs/REVIEW-AND-PILOT.md`](docs/REVIEW-AND-PILOT.md) | Engineering review and 5-stage pilot delivery plan |
| [`docs/EVIDENCE-AND-BENCHMARKS.md`](docs/EVIDENCE-AND-BENCHMARKS.md) | Competitive review, citation audit, and `TOMO-AgentBench` matrix |
| [`docs/HOST-INTEGRATION-GAPS.md`](docs/HOST-INTEGRATION-GAPS.md) | Active host integration gaps between TOMOAI and TOMO3D |
| [`benchmarks/pilot/TOMO-AI-pilot.json`](benchmarks/pilot/TOMO-AI-pilot.json) | 12 machine-readable pilot cases (`C1–C5`, `N1–N5`, `W1–W2`) |
| [`benchmarks/results/marseille-nominal-envelope/README.md`](benchmarks/results/marseille-nominal-envelope/README.md) | Marseille nominal-envelope native CAD/FreeCAD readback evidence |
| [`benchmarks/results/optimization-column-grid/README.md`](benchmarks/results/optimization-column-grid/README.md) | Isolated native-kernel column grid optimization evidence |
| [`docs/REAL-SITE-PILOT.md`](docs/REAL-SITE-PILOT.md) · [`benchmarks/wish/public-cad/SOURCE.md`](benchmarks/wish/public-cad/SOURCE.md) | Real OSM site sample and public DXF diagnostic |
| [`AGENTS.md`](AGENTS.md) · [`docs/STATUS.md`](docs/STATUS.md) · [`docs/DOT-PLAYBOOK.md`](docs/DOT-PLAYBOOK.md) | Repository rules, current handoff checkpoint, and continuous dev playbook |
| [`docs/assets/architecture-en.svg`](docs/assets/architecture-en.svg) · [`ZH`](docs/assets/architecture-zh.svg) | Top-to-bottom B&W+Red architecture diagrams (SVG / PNG) |

---

## Companion Repository

- **Host & Exact Geometry Kernel**: [mikidaren/OpenRhino-RS (TOMO3D)](https://github.com/mikidaren/OpenRhino-RS) — Pure-Rust exact B-Rep kernel, `TOMO.BREP/2` snapshots, Tauri desktop app, and Web Studio.
- **Note on Node/TypeScript**: `src/` and `tests/*.test.ts` remain only as historical M0 references and real WASM host-test carriers. All production AI development lives in `rust/`.
