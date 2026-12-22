# Construction knowledge cards

Use licensed or otherwise lawfully available reference material; do not place full book text or copied illustration collections in TOMOAI. Prefer original summaries, brief factual attributes, source edition/page/figure locator, and original schematic descriptions where useful. Preserve distinctions between publication page number and PDF page index. Each card should be useful independently during retrieval.

## JSONL format (one assembly, joint, or component relationship per record)

Required fields:
- `card_id`, `title`, `system` (structure/enclosure/finish/services), `assembly_type`, `tags`.
- `source`: authors, book_title, edition, printed_page, rights_status; optional year, publisher, ISBN, figure/detail locator, and citation/link. Include pdf_page_index only with the matching actual pdf_sha256; do not obtain a complete book merely to populate optional fields. Quote only necessary short text; paraphrase otherwise.
- `application`: building typology, materials, orientation and conditions when this detail applies; explicit exclusions.
- `components`: stable roles, material, intended profile and adjustable parameters; identify exact observed dimensions versus typical ranges, design assumptions or unspecified values. All quantities include original and canonical units and evidence basis; never convert a book's general example into a named project's fact.
- `relations`: directed support/attachment/abutment/clearance/overlap relationships, required contact face or offset, datum and normal/orientation, connection type, joint/gap tolerances only if evidenced. Allow unknown relations and alternate configurations.
- `modeling_strategy`: generic precise operations or Blueprint parameters, reusable prototype/group pattern, construction order and inspection views. Do not include one-off CAD command sequence for reproducing a named building.
- `verification`: native geometric probes (bearing/interface area, support path, clear headroom, material/void, intersection, normals, section), expected limits when evidenced, and non-geometric checks for qualified review.
- `limitations`: missing detail, scale, applicability, connection/load/weather/fire/acoustic/code or engineering checks. Source and geometry verification are separate.

A card is a retrieval aid: source evidence does not confer execution authority. Store JSONL/Markdown as indexable small records, not a large monolithic prompt. Maintain deduplicated topic tags and a source index. Review descriptions against actual printing/figure pages; reject hallucinated citations. Do not store API keys or personal/project-private source files in shared examples.

## Local, pinned import batches

Deliver only original, short structured JSONL cards plus a small UTF-8 manifest, not PDFs, copied figures, or private project data. A single-batch manifest has this shape (placeholders below are not valid pins):

```json
{"schema":"tomoai.construction-knowledge-import/1","previous_library_sha256":null,"file":{"name":"cards-001.jsonl","bytes":0,"sha256":"<actual SHA-256 of selected card file>"}}
```

The operator selects the actual batch path. The manifest names no path or URL and cannot authorize transfers. For an initial library use explicit null; for append, record the prior published library's exact raw SHA-256 and independently supply the same trusted host pin. Supply actual card bytes and length, not a checksum of a JSON re-encoding.

```text
tomoai construction-knowledge-import --batch ABSOLUTE_CARDS_PATH --out NEW_ABSOLUTE_DIRECTORY < manifest.json
tomoai construction-knowledge-import --batch ABSOLUTE_NEXT_CARDS_PATH --out NEW_ABSOLUTE_DIRECTORY --previous PREVIOUS_ABSOLUTE_LIBRARY --previous-sha256 PREVIOUS_SHA256 < next-manifest.json
tomoai construction-knowledge-mcp --library NEW_ABSOLUTE_DIRECTORY/library.jsonl --library-sha256 NEW_SHA256
```

A failed, duplicate or conflicting batch never replaces the previous library. If successful, the receipt records the exact manifest and new local library digests; archive the small receipt separately. Reopen a new trusted local session after a library revision, since prior query/card handles do not transfer. A source's rights status is a supplied declaration, not a legal authentication. Cards and previews remain local data, never model instructions, execution grants or permission to send book contents remotely. Preserve complete source locator, units, applicability and limitations in a concise, operator-selected preview; exceed the bounded preview budget by selecting fewer cards, not by truncating qualifications. An empty source directory or a folder of PDFs is not an ingested knowledge library.
