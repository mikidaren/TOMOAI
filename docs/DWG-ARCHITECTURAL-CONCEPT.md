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
