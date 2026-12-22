# Actual native CLI / stdio MCP explicit-context witness

The frozen Marseille concept checkpoint SHA in `receipt.json` was passed
unchanged to an actual native TOMO3D candidate built from #866 plus the
unreleased HST1 context query. Both subprocesses returned the same typed
data at revision 1, one body, metre geometry, unknown document incarnation,
selection, display units and working plane. The exact input file was
unchanged. The real MCP frame duplicates structured data as text; the Rust
consumer requires these two views to agree.

This establishes only explicit checkpoint-query interoperability. It
does not establish a live host session, real selection, trusted preview
or permission to write. The production adapter is pending upstream release.
