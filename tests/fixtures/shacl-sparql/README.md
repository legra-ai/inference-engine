# W3C test suites for SHACL SPARQL

The folders `sparql` of the W3C suites for SHACL 1.0 and 1.2, unmodified. `provenance.json` has their
source. They are draft test evidence, and no W3C certification.

These files are ours:

- `later.txt` has each case that needs something the engine does not have yet: the case, the slice of
  ADR 0025 that brings the first such construct, and that construct. A case that passes must not be
  on it.
- `changed.txt` has the cases for SHACL 1.0 that SHACL 1.2 decides in another way: they want a failure
  for a query that has a meaning now, or use `$shapesGraph`, which is gone. The engine does what SHACL
  1.2 says.
