# HST2 isolated native durable result review

The actual dependent wall/window/slab native store terminal was generated
by the post-hardening native CLI SHA-256
`53de8bdb0abcd3373b18a13936e64a06430a91e27c4f581f9f6fa8e640e883d1`.
The exact terminal file SHA-256 is
`7e945bc97d85b805b8f16193a7836851c5e8b641f3a65a18be89881c96478fc6`.
It embeds the original base and request byte strings. The test reconstructs
the actual original started marker and checks its original SHA-256
`d00f3b8322d9dc18d136cea93eac8d048c942401f81fb4444a4eb7f9e2f81db2`.
This avoids storing duplicate raw source/input files.

The recorded status response was actually queried using the same durable
native implementation in a later composed local binary (SHA-256
`6aa70607aed559552022d0086656d0efba963b3c66be673f633664cd4f258ffb`).
The committed response matches the terminal; a second actual query on the
marker-only image of the same small dependent store returned unknown, no
terminal. This response was byte-identical to the actual separate 200-body
crash-before-terminal store status (process exit -9 recorded in TOMO3D
bench/HST2). The small marker-only image is not itself a second process kill.

The Rust test validates source/request/marker/status/terminal byte identities,
request-specific changed native IDs, previous snapshot and edit prefixes,
one revision, protected raw bodies and no unknown-result replay. The output
is only a review of supplied isolated native records; not an independent
geometry solver, producer authentication, a trusted live host binding,
permission to write, cross-store deduplication or power-loss proof.

The additional actual local native negative fixture
(refused-terminal.json / refused-status.json) was generated from the
same one-body original native checkpoint in a separate new isolated store
by the composed native CLI SHA-256
44943c1b00ed4254286595e66891d3f6a889bc83f6b46fb4d5023f43db20ce0a.
A zero displacement returned the real refusal "command made no edit";
the actual status and initial response were byte-identical. The real
native-review CLI test checks the refusal presentation and no retry or
write authority, distinct from Unknown.
