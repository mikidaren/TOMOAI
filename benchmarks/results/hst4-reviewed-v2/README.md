# HST4 reviewed native DXF evidence binding

Frozen real TOMO3D CLI v2 reviewed-partial result (candidate native binary
SHA-256 `55f3061abf1c7c97e7c4e24c2176df19abaffb7906b13593c423cda199e5ca3d`).
The CC0 DXF, exact traversal and source audit already live in this repository.
The native delta retains the actual checkpoint string, entity IDs, source
bindings, excluded-block records and review omissions; it does not duplicate
the original source UTF-8, source records, or source audit. The default Rust
test restores those three fields from the existing exact fixtures and verifies
the entire original producer wire SHA-256
`3a308f3a5a9065e0ad3a3261d5f87bae4785591e746b1f988f33438ab559c285` before
validating its actual geometry and source mapping.

Actual result: 441 unique native curve IDs (438 lines, 3 circles); 442 exact
fragments incl. one explicitly omitted ellipse; 67 distinct source omissions;
15 attributed root INSERTs and 21 model-space reachable annotation records.
291 root fragments, 150 nested occurrence fragments. The independent
ezdxf 1.4.5 parse reported zero audit errors/fixes. Native cold undo/redo
restored 441→0→441 raw entities. Strict import refused and made no output
file. This is a read-only evidence binding, not a complete drawing, producer
authentication, native import authority or permission to edit. Excluded-block
contents and typed annotation semantics are not independently certified by the
consumer. Source SHA, bundle SHA, and per-entity occurrence path remain bound.

An opt-in actual-carrier test can additionally use the original full native
bundle and separate raw reports via TOMOAI_HST4_PROOF, TOMOAI_HST4_SOURCE
and TOMOAI_HST4_AUDIT:
`cargo test --locked --offline cad_reviewed_evidence -- --ignored`.
Missing actual inputs fail these opt-in tests, not silently pass.

Follow-up source verification: the Rust consumer also indexes the physical
ENTITIES/BLOCKS declarations from the unchanged original UTF-8 bytes. Each
admitted fragment's physical line, kind, canonical handle, model-space
root, ordered INSERT target/containing block and inherited layer-0 effective
layer must match the actual raw source, independently of supplied exact
report row IDs. Each explicitly listed excluded block's physical declaration
set must also match the raw block. The actual sample retains 441 matches
(291 model-space roots, 150 nested occurrences), 111 physical declarations
in 17 reported excluded blocks. This is **not** a claim that every omitted
source record was independently decoded geometrically or that the list of
excluded blocks covers an arbitrary entire drawing. Source geometry remains
native-kernel owned and typed annotation semantics remain uncertified.
