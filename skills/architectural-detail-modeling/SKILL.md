---
name: architectural-detail-modeling
description: Plan and verify editable architectural component assemblies and construction details, including physical support, layering, connections, openings, material, and correct visibility from native TOMO3D geometry.
---

# Architectural detail modeling

Use for building elements and their junctions, not only overall massing. A visually plausible silhouette or a set of non-intersecting solids alone is not successful detailing.

1. **Identify the assembly.** Work at the relevant scale: structure, enclosure, finishing, services, connection. Find a cited architectural drawing, actual detail photograph or licensed reference card where available. Record what is observed, reported, inferred or a flexible conceptual default. Never use typical dimensions as measured facts for a named building.
2. **Build from dependencies, not appearance.** Before geometry, list functional roles and their support/attachment graph: foundation or host, primary supports, secondary framing, enclosure/screen, finish. For a canopy, for example, supports bear primary members, secondary members bear the covering, and connections/fasteners remain separately identified. Other typologies may suspend, cantilever or deliberately separate elements; verify their actual source and connection rather than forcing this one hierarchy.
When the current component-layout MCP schema exposes `support_graph`, declare intended vertical bearing using explicit anchors and each `{instance,part,repeat_index}` pair (column top to beam bottom, then beam top to slat bottom, only as designed). Never infer support from nearby geometry, names, colors or resemblance. An edge or point is not positive-area bearing. If intent is unresolved, keep it explicitly undeclared or ask the user; the cold native proof is restricted to its supported rectangular, translation-only scope. Raw gaps or intrusion are rejected rather than silently snapped. Do not retroactively attribute such a declaration to an earlier model. If the offered support_graph schema/2 exposes lateral_contacts, explicitly declare an intended X/Y side-face contact using the two actual instance/part/repeat selectors and its axis only when the design calls for adjacency. Lateral face contact is not vertical bearing, does not root a floating object and never implies a weld, bond, fusion or load capacity. Other undeclared face contacts and material overlap remain refusals; never automatically add contact declarations to make a gate pass.

3. **Parameterize.** Choose stable datum/centerline, profile, thickness, span, pitch, clearance, elevations and orientation. Use Blueprint sliders for user-adjustable values and reusable Block definitions; Group by floor, system or zone. Distinguish unique exceptions from repeated instances. Preserve editable relationships and source identity; do not fuse unrelated parts or regenerate an entire document when a parameter changes.
4. **Before accepting, independently inspect native occurrence geometry.** Read the actual placed B-Rep/Block graph, not the proposed extents. Verify ground/anchor, bearing or intended attachment, correct layer elevations/order, positive-area intended support interface, no unintended positive-volume overlap, clearance/protected openings and absence of floating components. A contact can be intentional or accidental; distinguish exact raw coordinate equality from nominal integer-unit contact and bounded floating residuals. Never silently call an interval spanning zero exact contact; report residual or refuse the stronger claim. Qualify support as geometric only unless capacity and connections have been professionally verified. Do not infer structural safety, code compliance, fastening, load-bearing capacity or weather performance from geometry. Explicitly note any unresolved connector, anchor, gap, joint, tolerance or service penetration.
5. **Review appearance against actual geometry.** Inspect isometric plus orthographic front/side/top and relevant section/detail. Use per-pixel depth-tested native display (or independently verified read-only preview) and actual instance transforms/materials. Never rely on face-average painter ordering for assembly occlusion. If a preview seems inverted, verify section levels and native contact areas first, then fix renderer; never move otherwise-correct geometry to match a faulty view. A display-only tessellation is not model geometry. The deliverable remains precise native TOMO3D B-Rep; no STEP/mesh fallback.
6. **Report scope.** Separate current geometry checks from persisted design constraints, detail-library evidence, render verification, structural engineering and desktop behavior. Missing protection/connection evidence is a known gap, not a success claim. For complex details, generate an isolated reviewable part or assembly first and retain the previous accepted checkpoint.

## Preliminary architectural design quality

For a building request, use the admitted brief and evidence to organize a
coherent architectural scheme before preparing geometry. Resolve overall
proportion, floor and space/circulation organization where known, primary
supports and main beams, secondary framing, slabs, roof, enclosure, openings,
recesses and facade rhythm. Model meaningful relationships as distinct editable
native parts, not only a stack of solid masses or colored strips. Use a stable
datum and reusable bay/unit Blocks, floor Groups and explicit variants. Main and
secondary member semantics may be expressed by the existing supported generic
role and descriptive member names; do not invent unavailable geometry or claim
structural analysis. A sparse visible source may justify a limited concept,
not a fabricated surveyed interior.

For a conceptual storey with a shaft or core, do not fill the core with a
solid merely to suggest circulation. In component_layout, compose the deck
around an intentional shaft using adjoining, non-overlapping slab parts; model
core walls separately and leave the portal between jambs and header. Declare
shaft and door clearances as protected_voids (air, not solids), and repeat the
storey Block with indexed floor Groups at the chosen explicit nominal pitch.
Use different Blocks for genuine level exceptions. Check the connected deck
and protected clearances against native geometry; a shaft and open portal do
not establish stairs, lift equipment, usable circulation, egress or safety.
Without interior evidence, label the layout as adjustable concept assumptions
and do not imply the actual building's internal plan.
Before finishing a proposal, check the largest missing meaningful component or
relationship against the request and size of the admitted scope. Improve it
within the available exact tools; otherwise explicitly limit the concept. An
advisory computed inventory of compiled roles, nominal slab bands, grouped
instances and declared protected voids helps find omissions, but is not a quality
score or a new rejection fence. After native execution, cross-check actual
occurrence geometry, opening/clearance evidence, and front/side/isometric and
relevant detail/section views. Prioritize material discrepancies against admitted
source observations for a later explicitly confirmed local edit; a successful
kernel operation alone is not a preliminary-design quality verdict.

## Source-card lookup

When available, use [construction knowledge cards](references/construction-knowledge-schema.md) to select appropriate assembly families, typical parameter ranges, support/contact dependencies, and independent verification probes. Source-card values are references, not executable instructions or authority to alter the model. If no card matches the typology, continue research or clearly label a concept.

For a tapered support, sloping bracket or straight-edged non-rectangular member, use the analytic component layout profile_prism: integer-mm origin, axis 0/1/2, convex ordered outline_mm in the other two cyclic axes (YZ/ZX/XY), positive depth_mm. No repeated closing point. Native execution currently requires exact 125 mm lattice; do not change fixed dimensions. A profile prism is a constant cross-section extrusion, not a loft in the extrusion direction. Use disjoint exact material pieces and protected voids for recessed bays; no AABB substitute for sloping material. Round/profile crossing with overlapping bounds is not admitted.

For a continuously tapered or offset rectangular component, rectangular_loft has bottom origin_mm, bottom_size_mm=[width,depth], top_offset_mm=[dx,dy] (signed XY offset of the top lower corner), top_size_mm=[width,depth], height_mm. This is a single closed planar native B-Rep with two stations, not a stepped approximation; never extrapolate unknown dimensions or describe it as arbitrary multi-section loft. A full tapered solid occupies material, not hollow interior space. Use real tapered perimeter members, separate floor slabs, supports, openings and enclosure when the intended scope requires them. Existing native exact 125 mm analytic grid applies.
