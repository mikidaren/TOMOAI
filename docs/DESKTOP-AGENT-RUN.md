# Desktop Agent background execution

Keep the existing native project owner responsible for selection, preview lease,
confirmation, persistence, and history. For a concept-building request, the
host can start the real compatible Agent CLI in a new isolated workspace instead.

- Use `desktop_agent_run::DesktopAgentConfig` with the installed CLI, native
  renderer/CLI, curl, and requested provider/model; supply hashes from the
  installation configuration, not model output. The host owns the private run
  directory and its access permissions. On Windows the host must manage its ACL.
- Build `DesktopAgentGrant` from the actual user's choices: public text, public
  research, explicitly permitted researched concept, isolated draft, local preview.
  Do not infer these from a model's reply. Configure the service credential in the
  operator environment, never in the prompt or project.
- `DesktopAgentRun::start(config, grant, new_root, original_prompt)` launches the
  existing verified CLI on a worker thread. Poll during UI updates. `cancel()`
  signals the same run. On loss of process/report, no automatic repeat; an
  already-sent model request can have unconfirmed billing or outcome.
- Display the returned outcome and fault directly: not-yet-generated is different
  from result-unknown. Show reported usage as partial/unavailable when appropriate;
  loopback response is not proof of remote inference.
- Only an actual verified draft enables **Open new draft**; the returned fixed
  checkpoint leaf is under the new run root. A captured local preview can be
  shown independently. A PNG failure doesn't discard a verified native draft.
  Never treat an isolated draft as a modification of the active project.
- A source-clarification question shows actual MCP candidates as unverified
  candidates. User can identify the building or add its city in a fresh
  authorized request. Do not pass an old candidate ID as a new-session receipt.

Acceptance: run one two-storey concept from the host, show a real native draft and
four-view preview, cancel an actual in-progress request, and make the active
project's native revision unchanged. Compare the existing CLI and the desktop
runner with the same controlled local provider fixture. This is a software
transport test, not an external model benchmark. Then verify in the actual
desktop and configured provider. No mock GUI or simulated model is live evidence.


## Embedded native sidebar entry

The product entry is `desktop_agent_embedded::EmbeddedDesktopAgentRun`. The trusted
native owner supplies pinned kernel/curl carriers, selected credential configuration,
actual document snapshot, explicit attachment paths and byte pins, and user grants.
No external TOMOAI CLI process is launched. The existing CLI remains a compatibility
adapter to the same Rust professional orchestration. The worker returns a pinned
isolated native result/preview, not a replacement active document. The native owner
may continue editing during the run; compare the actual current snapshot before any
new native preview transaction. Selected existing-geometry requests are not routed
to isolated draft generation: use the typed desktop-session proposal and native owner
preview/confirm mechanism. Open new draft, only by user action, remains distinct from
applying geometry to the current document. Full assembly append/application requires
the native owner transaction, not checkpoint substitution.

Quick and professional modes are both explicit. Professional additionally selects a
supervisor and budget; it uses the identical in-process #137 implementation, with
cancel signal checked by that loop. Local PDF/DWG recognition remains a separate
source admission; unrecognized raw attachments are refused instead of silently
ignored. Tests use real local endpoint fixtures and pinned native B-Rep/PNG evidence,
not live remote-model or actual desktop UI inference claims.
The typed `start_selected` route accepts the exact host-owned `desktop-session/1`
packet and snapshot; the provider receives only the constrained planning frame.
A `selected_proposal_ready` status is a request for actual native owner preview,
not execution. Selection, plane and revision must still be checked at confirmation.

Quick supports one explicitly selected PDF page (`PdfPage`, supplied nominal
scale and pinned local Poppler tools) or DWG (`DwgReference`, declared or explicit
units). `inspect_pdf_page_count` can resolve a single page before selection.
The owner grants only derived drawing observations; raw source bytes and local
paths stay local. The PDF result is editable native reference lines, not a 3D model.
DWG supports the admitted exact curve subset and the typed extrusion operation;
unsupported entities remain reported, not silently imported. A verified authored
reference checkpoint includes `append_eligible: true`; a loose verified result
cannot enable live Apply. Actual append, preview, revision and Undo remain the
native owner's transaction, separate from the isolated authoring history.

The desktop timeout is a total task wall budget. A provider-specific per-call
ceiling is selected within that budget; the worker cancels further provider
activity at expiration, but an already-started isolated native operation may
finish. The terminal status retains any actually verified artifact and identifies
`deadline_reached`; it does not silently retry. Professional uses the shared
builder/supervisor deadline and exposes actual role receipt modes and attempts.
For a scanned PDF, vector extraction can report no admitted lines. An explicit
image-recognition grant on the selected page enables only the actual locally
rendered page PNG as model input; the resulting native model is an adjustable
visual concept, not surveyed or vector-extracted geometry. Without that grant,
no model call is started for the scan.
