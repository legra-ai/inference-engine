# W3C tests for SHACL Inference Rules

The folder `inference-rules` of the W3C suite for SHACL 1.2, unmodified, in `tests`.
`provenance.json` has its source. They are draft test evidence, and no W3C certification.

`later.txt` is ours. It has each case that needs something the engine does not have yet: the case,
the number of a group, and what is missing. A case that passes must not be on it. A
case that expects a failure passes only if the engine fails for the reason that the test is about.
