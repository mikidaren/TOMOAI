---
name: reference-architecture-modeling
description: Reconstruct an editable architectural CAD/B-Rep model from a natural-language building request, reference photographs, elevations, sections, plans or public sources. Choose structural and facade families, verify multiple views, and iteratively improve the actual model instead of delivering a silhouette or an AI-rendered imitation.
---

# Reference architecture modeling

Activate for reference architecture reconstruction (a named building or images/drawings of an intended building), not for ordinary single CAD edits or a site-only massing request. TOMOAI is the planning/evidence layer; TOMO3D is the geometry and document authority. The requested result is an editable model, not an AI image.

## 1. Establish the target and evidence

- Preserve the exact user goal, attachment bytes and source receipts. Identify the building, intended version/date, viewed elevation, units, and geometry scope. Treat unidentified reference views as candidates, not necessarily the same building or period.
- Compare independent photos, plan/elevation/section drawings, published dimensions and their datums. Use a near-frontal elevation for repeated bay/row structure, oblique photos for recesses and silhouettes, and sections/plans for depth and actual levels. Never average conflicting dimensions or count a facade band as a floor.
- Acquire public primary documentation only through authorized host source acquisition; keep private attachments local. Preserve raw versus derived byte provenance, rights and source locators. Ask only the highest-impact unresolved question, preferably as options. If dimensions are unknown, clearly separate a reversible conceptual assumption from a measured dimension.

## 2. Design the model before generating geometry

Build a component-family and topology manifest, not a list of unrelated boxes. Start with coarse exterior dimensions and datum; then structure/columns/cores, actual level and slab scheme, envelope walls, repeated bay families, partial bands and end walls, recessed loggias, glazing and frames, parapets/rails, shutters or fins, service bands, roof and visible secondary details. Adapt these categories to the evidence, do not insert building-specific defaults.

For every family identify host, axes, count, orientation, source spans, repetition rule, variants, exclusions/occlusions, opening clear volume and confidence class. Preserve observed instances and hypothesis repetitions separately. Do not fill occluded or other elevations from a single photo. Split double-height or mixed-height units and commercial/service bands from ordinary rows. Count columns independently from portal groups.

## 3. Build, compare and repair in bounded stages

- Plan a small representative high-detail bay first; prove its wall recess, glazing, frame and opaque/void relationships before instancing. Use certified exact TOMO3D operations and stable IDs; avoid overlapping solid substitutes or a mesh/texture masquerading as geometry.
- Generate structural frame then families in isolated native batches. Keep accepted geometry/checkpoint digests and protected objects. Never overwrite user project or commit without the trusted host's independent geometry confirmation.
- Render actual native topology from the same approximate reference cameras, with independent validation views held out. Inspect silhouette, grid alignment, number and rhythm of bays/levels, visible voids/recesses, proportions, end walls, commercial strips, columns, roof and local detail. Renderer evidence is not source survey truth.
- Rank discrepancies by structural significance and visible area. Correct structure and repeated family rules before cosmetic colors. Use source-local pixel probes only at sufficient original resolution; never infer detail from upscaling. If a family fails validation, revise that family's assumptions and regenerate changed IDs only; preserve previous checkpoint. Retest; cap iterative repair to the configured budget. Report unresolved ambiguities, measured residuals and next necessary evidence, not fabricated completion.

Read [host workflow and acceptance](references/host-workflow.md) for the concrete TOMOAI capabilities, stage gates, and test plan. Do not provide raw user imagery to an external provider without separate trusted approval.
