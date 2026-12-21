# TOMO AI

<p align="center"><a href="README.md">简体中文</a> · <strong>English</strong></p>

An **AI-native architectural design and exact modeling system** designed to let architects complete accurate, editable, traceable, and undoable complex architectural modeling with minimal natural-language turns — while keeping compute cost proportional to the local edit rather than total scene size.

[![Architecture v0.1](https://img.shields.io/badge/Architecture-v0.1-111111)](ARCHITECTURE.md)
[![Pilot Suite](https://img.shields.io/badge/Pilot_Cases-12_JSON-0ea5e9)](benchmarks/pilot/TOMO-AI-pilot.json)
[![Kernel Baseline](https://img.shields.io/badge/Upstream_Kernel-OpenRhino--RS%20%40%2055c9a18-444444)](https://github.com/mikidaren/OpenRhino-RS/tree/55c9a1891c970dde0e1a31ab4b8e435bf0ed5047)
[![Status](https://img.shields.io/badge/Status-Design_%26_Spec-555555)](docs/REVIEW-AND-PILOT.md)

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
| [`ARCHITECTURE.md`](ARCHITECTURE.md) | Top-level architecture design (ZH): goals, 5 design boundaries, 5 `OpenRhino-RS@55c9a18` source findings, 6 architectural pillars, Token optimization & 7-stage roadmap |
| [`docs/REVIEW-AND-PILOT.md`](docs/REVIEW-AND-PILOT.md) | Engineering review & 5-stage pilot delivery plan referencing `TOMO-AI-pilot.json` |
| [`docs/EVIDENCE-AND-BENCHMARKS.md`](docs/EVIDENCE-AND-BENCHMARKS.md) | Neon report scorecard, Rhino 9 & ALPA empirical check, citation corrections, `TOMO-AgentBench` matrix (A–F + replay) & H1–H3 hypotheses |
| [`benchmarks/pilot/TOMO-AI-pilot.json`](benchmarks/pilot/TOMO-AI-pilot.json) | 12 machine-readable pilot acceptance cases (`C1–C5`, `N1–N5`, `W1–W2`) |
| [`docs/assets/architecture-en.svg`](docs/assets/architecture-en.svg) | OpenRhino-style monochrome SVG architecture diagrams ([ZH](docs/assets/architecture-zh.svg) · [generator](tools/generate_architecture_svg.mjs)) |

> This repository hosts TOMO AI's standalone top-level architecture, engineering specs, and benchmark definitions. The pure-Rust exact geometry kernel lives upstream in [`OpenRhino-RS`](https://github.com/mikidaren/OpenRhino-RS).
