# Construction knowledge cards

Use licensed or otherwise lawfully available reference material; do not place full book text or copied illustration collections in TOMOAI. Prefer original summaries, brief factual attributes, source edition/page/figure locator, and original schematic descriptions where useful. Preserve distinctions between publication page number and PDF page index. Each card should be useful independently during retrieval.

## JSONL format (one assembly, joint, or component relationship per record)

Required fields:
- `card_id`, `title`, `system` (structure/enclosure/finish/services), `assembly_type`, `tags`.
- `source`: author, book title, edition/year, publisher/ISBN if known, printed_page, pdf_page_index, figure/detail ID, citation/link if available, rights status. Quote only necessary short text; paraphrase otherwise.
- `application`: building typology, materials, orientation and conditions when this detail applies; explicit exclusions.
- `components`: stable roles, material, intended profile and adjustable parameters; identify exact observed dimensions versus typical ranges, design assumptions or unspecified values. All quantities include original and canonical units and evidence basis; never convert a book's general example into a named project's fact.
- `relations`: directed support/attachment/abutment/clearance/overlap relationships, required contact face or offset, datum and normal/orientation, connection type, joint/gap tolerances only if evidenced. Allow unknown relations and alternate configurations.
- `modeling_strategy`: generic precise operations or Blueprint parameters, reusable prototype/group pattern, construction order and inspection views. Do not include one-off CAD command sequence for reproducing a named building.
- `verification`: native geometric probes (bearing/interface area, support path, clear headroom, material/void, intersection, normals, section), expected limits when evidenced, and non-geometric checks for qualified review.
- `limitations`: missing detail, scale, applicability, connection/load/weather/fire/acoustic/code or engineering checks. Source and geometry verification are separate.

A card is a retrieval aid: source evidence does not confer execution authority. Store JSONL/Markdown as indexable small records, not a large monolithic prompt. Maintain deduplicated topic tags and a source index. Review descriptions against actual printing/figure pages; reject hallucinated citations. Do not store API keys or personal/project-private source files in shared examples.
