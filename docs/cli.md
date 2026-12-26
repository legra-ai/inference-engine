---
title: Command line
permalink: /cli/
nav_order: 3
grapharch:
  subject: urn:inference-engine:docs:cli
---
# Infer facts from RDF files

The `inference-engine` command reads one or more RDF files, infers what follows
under RDFS and OWL 2 RL and writes the asserted and inferred facts together. It uses the same
Rust executor as the library, including when installed through Python or npm.

```sh
cat facts.nt | inference-engine > expanded.nq
```

For example, if the input says every Dog is an Animal and Fido is a Dog, the
output includes those assertions and the inferred fact that Fido is an Animal.
With no file arguments, the command reads stdin. It writes RDF to stdout and
diagnostics to stderr. The output ends with [metadata about the run](#metadata-about-the-run).

## Install or run from source

See [Install](install.md) for uv, pip, pipx, Homebrew, standalone executables,
cargo-binstall, Cargo and npm. Every distribution uses the same Rust executor.

From a source checkout:

```sh
cargo run --locked -- --rules rdfs-subclass schema.ttl facts.ttl
cargo install --path . --locked
```

The `cli` Cargo feature is enabled by default. Library-only consumers can disable
default features to omit the command's parsing and storage dependencies.

## Select rules

`--rules` selects what to infer:

| Rules | Execution |
| --- | --- |
| `owl2-rl` | [OWL 2 RL](owl2-rl.md), all 78 rules: short for `rdfs,owl-relational,owl-equality,owl-consistency,owl-lists`. The default is the same set. |
| `rdfs` | The finite RDFS closure: axioms, the `rdfs-core` clauses, datatypes and container properties, with checks for datatype errors. |
| `rdfs-subclass` | Subclass chains and inherited class membership: `rdfs9`, `rdfs11`. |
| `rdfs-owl-common` | The RDFS rules that OWL 2 RL repeats: domain, range, subproperty and subclass (`prp-dom`, `prp-rng`, `prp-spo1`, `scm-spo`, `cax-sco`, `scm-sco`). Needs `rdfs-subclass`. |
| `rdfs-core` | The fourteen shared RDF/RDFS structural clauses. Needs `rdfs-owl-common`. |
| `owl-relational` | The thirty-six OWL 2 RL clauses without lists or `owl:sameAs`: inverse, symmetric and transitive properties, equivalent classes and properties, `owl:hasValue`, `owl:someValuesFrom`, `owl:allValuesFrom` and the `scm-*` schema rules. With `rdfs` it also has the facts that OWL 2 RL states (`prp-ap`, `cls-thing`, `cls-nothing1`, `dt-type1`) and the datatype `rdf:PlainLiteral`. Needs `rdfs-owl-common`. |
| `owl-equality` | `owl:sameAs`, by itself and from functional and inverse functional properties, restrictions to at most one value and keys: what `eq-ref`, `eq-sym`, `eq-trans`, `eq-rep-*`, `prp-fp`, `prp-ifp`, `cls-maxc2`, `cls-maxqc3`, `cls-maxqc4` and `prp-key` derive, with a check for terms that cannot be equal (`eq-diff1`). Literals with the same value are equal as well (`dt-eq`). |
| `owl-lists` | Seven OWL 2 RL rules about lists: property chains, intersections, unions and `owl:oneOf` (`prp-spo2`, `cls-int1`, `cls-int2`, `cls-uni`, `cls-oo`, `scm-int`, `scm-uni`). Needs `rdfs-owl-common`. |
| `none` | No named rules, only the [rules in SHACL](#rules-in-shacl) that the run has. It does not go together with others. |
| A file, `my-rules.srl` | The rules of the file, written in [SPARQL 1.2 RL](sparql-rl.md), and its `DATA`. A value is a file if it ends in `.srl` or has a folder in it, such as `./my-rules`. |
| `owl-consistency` | The sixteen OWL 2 RL rules that conclude `false`, all but the one about datatypes, which `rdfs` has. It derives nothing and reports facts that contradict each other: `eq-diff1`, `eq-diff2`, `eq-diff3`, `prp-irp`, `prp-asyp`, `prp-pdw`, `prp-adp`, `prp-npa1`, `prp-npa2`, `cls-nothing2`, `cls-com`, `cls-maxc1`, `cls-maxqc1`, `cls-maxqc2`, `cax-dw`, `cax-adc`. |

Except for `owl2-rl` and `rdfs`, the blocks run only their rules, without axioms or datatypes.
Of these, only `owl-equality`, `owl-consistency` and `owl-lists` check anything.

Rule sets combine. `--rules rdfs,owl-relational` and `--rules rdfs --rules
owl-relational` run the same union of rules, in any order; a set that another
already holds changes nothing, and each rule runs once. A block brings the blocks
it needs: `--rules owl-relational` alone also runs domain, range, subproperty and
subclass, but no RDFS axioms, `rdfs:Resource` typing, container membership or
RDFS datatype rules. The run metadata names every selected block.

A rule file combines in the same way: `--rules owl2-rl,my-rules.srl` runs OWL 2 RL and your own
rules until neither finds anything new, and `--rules my-rules.srl` only your own. [Run a rule
file](sparql-rl.md#run-a-rule-file) says what it can have. The whole file is read before the run
starts, and anything in it that cannot run, such as `IMPORTS`, ends the command. `--max-document-bytes`, `--base` and
`--record-paths` apply to rule files as they do to inputs. A path with a comma in it cannot be
given, because a comma separates values.

Without `--rules` the command runs every block that is complete and cannot grow
quadratically: today `rdfs,owl-relational,owl-equality,owl-consistency,owl-lists`, which is
OWL 2 RL. Any `--rules` replaces this default.

A list is only used if it is well formed: each cell has one `rdf:first` and one `rdf:rest`,
and the last rest is `rdf:nil`. Nothing is derived from others. Each of them is a finding of the
kind `MalformedList` in the validation report, and a violation: `check` and `--strict` end with
status 1. A property chain or a key can have 32 properties. A longer one is not used either, which
is only a warning. Keys (`owl:hasKey`) are lists that `owl-equality` reads,
and `owl:AllDifferent`, `owl:AllDisjointClasses` and `owl:AllDisjointProperties` have lists
that `owl-consistency` reads.

One line on stderr says what a run with an `owl-` block is: `all rules of OWL 2 RL`, or only
selected ones. A run with all rules is still not OWL 2 RL if `--numeric-identity` or
`--ignore-datatype` change what its values mean. The line says so, and the metadata then has
the names of the five blocks and not `owl2-rl`. The name `owl-horst` is refused.
[Rules in SHACL](#rules-in-shacl) need no option.
See [Current capabilities](alpha-scope.md) and [Rule sets](rdfs-subclass.md).

## Facts that contradict each other

`owl-consistency`, which is on by default, reports facts that cannot all be true:

```turtle
ex:Cat owl:disjointWith ex:Dog .
ex:Kitten rdfs:subClassOf ex:Cat .
ex:tom a ex:Kitten, ex:Dog .
```

This is one finding: `ex:tom` is in `ex:Cat`, by inference, and in `ex:Dog`. All facts
stay in the output with everything that follows from them, because the rules cannot tell
which one is wrong. The findings are in the validation report of the
[metadata](#metadata-about-the-run), and the summary on stderr counts them. With
`--strict` the run prints the first of them, says whether there are more, and exits with
status 1.

| Finding | Name in the report | Rules |
| --- | --- | --- |
| A term is related to itself by an `owl:IrreflexiveProperty`. | `IrreflexivePropertyWithSelf` | `prp-irp` |
| A statement holds in both directions with an `owl:AsymmetricProperty`. | `AsymmetricPropertyBothWays` | `prp-asyp` |
| A statement also holds with a property that is `owl:propertyDisjointWith` its own, or in one `owl:AllDisjointProperties` with it. | `DisjointPropertiesSharePair` | `prp-pdw`, `prp-adp` |
| A term is in two classes that are `owl:disjointWith` each other, or in one `owl:AllDisjointClasses`. | `MemberOfDisjointClasses` | `cax-dw`, `cax-adc` |
| A term is in a class and in its `owl:complementOf`. | `MemberOfClassAndComplement` | `cls-com` |
| A term is in `owl:Nothing`. | `MemberOfNothing` | `cls-nothing2` |
| A statement is denied by an `owl:NegativePropertyAssertion`. | `DeniedStatementHolds` | `prp-npa1`, `prp-npa2` |
| A term has a value where `owl:maxCardinality` or `owl:maxQualifiedCardinality` is 0. | `ValueWhereNoneAllowed` | `cls-maxc1`, `cls-maxqc1`, `cls-maxqc2` |
| Two terms are equal and stated to be different, by `owl:differentFrom` or in one `owl:AllDifferent`. With `owl-equality` they are not made equal. | `SameAndDifferent` | `eq-diff1`, `eq-diff2`, `eq-diff3` |

The names are terms of the EKGF
[Data Quality Ontology](https://github.com/EKGF/ekg-ontologies/blob/main/docs/data-quality.md),
which explains each of them: `https://ekgf.org/ontology/data-quality#MemberOfDisjointClasses`,
for example. The report has them as `sh:sourceConstraintComponent`.

The number 0 can have any spelling and any datatype derived from `xsd:decimal`. Equal
terms are checked as one, so a contradiction about them is one finding, under the name
that stands for them. A term that is in several classes of one `owl:AllDisjointClasses` is
one finding for each of them but the last, together with the next one of the list. The same
goes for the properties of an `owl:AllDisjointProperties`. The only other rule of OWL 2 RL of
this kind is `dt-not-type`, for literals outside a datatype, which `rdfs` applies.

A report without findings is no proof that the data is consistent. OWL 2 RL has rules for
a part of what OWL can say, and what follows by other means can contradict something. See
[what is claimed](owl2-rl.md#what-is-claimed).

## Check data without writing facts

`inference-engine check` runs the same rules on the same inputs, finds the same problems,
and writes only the validation report and the other [metadata](#metadata-about-the-run):

```sh
inference-engine check data.ttl --metadata-output report.ttl
```

| Exit status | Meaning |
| --- | --- |
| 0 | The data has no violation. |
| 1 | The data has at least one violation. |
| 2 | The check could not run or finish: wrong usage, or an input, limit or output error. |

A warning, such as a literal that is too large to check, does not change the status.
`sh:conforms` in the report is `false` with any violation or warning. The report states
so with `sh:conformanceDisallows`.

`check` has to be the first argument. A file with that name is `./check`. Options that
select or shape facts, or that leave out the report, are refused: `--emit`, `--same-as`,
`--include-axioms`, `--strict`, `--no-quality` and `--no-metadata`. So are `--rules` that
check nothing, such as `rdfs-core`, unless there are [shapes](#check-data-against-shapes).

With or without `check`, stderr lists the first 10 problems after the counts, violations
before warnings:

```text
- Invalid literal: <https://example.org/Fido> <https://example.org/age> "seven"^^<http://www.w3.org/2001/XMLSchema#integer>
```

Logs are often read by more people than the data. A term with an account name in a path,
the name of this computer, an e-mail address or a credential in a URL is therefore
replaced, as in `(withheld: e-mail address)`. Other personal data, such as the name of a
person, is not recognized. `--quiet` leaves out the list. The report always has the values.

[ADR 0019](adr/0019-check-command.md) states the command exactly.

### Check data against shapes

Shapes say what data has to look like, in the W3C language
[SHACL](https://www.w3.org/TR/shacl12-core/). Shapes among the inputs are used, with `check` and
in a normal run:

```sh
inference-engine check data.ttl shapes.ttl
```

It does not matter which file or named graph has them: all together apply to the data of each graph.
Each graph is checked by itself, so a shape with `sh:targetNode` requires its node in every graph.

An input is also data. `--shapes FILE` reads shapes that are not, and can be repeated. Then only the
shapes in these files count. Use it to keep the shapes out of the output, or if the data comes from
somebody who could switch your shapes off.

[Shapes to copy](guides/shape-examples.md) has complete examples.

| Part of SHACL | What is supported |
| --- | --- |
| Targets | `sh:targetNode`, `sh:targetClass`, `sh:targetSubjectsOf`, `sh:targetObjectsOf`, shapes that are classes, `sh:shape` in the data |
| Paths | One property |
| Values | `sh:class`, `sh:datatype`, `sh:nodeKind`, `sh:in`, `sh:hasValue` |
| Number of values | `sh:minCount`, `sh:maxCount` |
| Size and text | `sh:minInclusive`, `sh:maxInclusive`, `sh:minExclusive`, `sh:maxExclusive`, `sh:minLength`, `sh:maxLength`, `sh:pattern` |
| Shapes | `sh:property`, `sh:deactivated`, `sh:severity`, `sh:message` |

If a shape has something else, is not well-formed or refers to itself, no shape is used, as a report
from some of them could be taken for all. `check` then ends with status 2, and so does every run with
`--shapes`, before it opens an output. A normal run with such shapes among its inputs still writes its
facts. Its report has one warning that names the shape.

**Shapes are checked against the statements of the input**, not against inferred facts. Say
`ex:owner` has the range `ex:Person`, and somebody enters a building as an owner. The rule for ranges
makes the building a person, so with inferred facts a shape that requires a person would find nothing.
A `check` whose shapes ask for [rules in SHACL](#rules-in-shacl) sees what these infer too.
The only other inference that counts is the one SHACL asks for: an instance of a subclass is one of the
class, by the `rdfs:subClassOf` statements of the same graph and of the graphs with shapes.

The severity of a shape decides what a result means:

| `sh:severity` | `sh:conforms` | Status of `check` |
| --- | --- | --- |
| `sh:Violation`, the default | `false` | 1 |
| `sh:Warning` | `false` | 0 |
| `sh:Info` and all others | not changed | 0 |

In SHACL 1.0 a result of any severity makes `sh:conforms` false. SHACL 1.2 lets the report say which
ones do, with `sh:conformanceDisallows`.

A result is in the report once. SHACL counts it once for each way in which nested shapes reach the
node.

Nothing is loaded that you do not give: `owl:imports` in a shapes file and `sh:shapesGraph` in the
data are not followed. The report has an `sh:Info` that says so.

[ADR 0025](adr/0025-shacl-validation.md) has the reasons, and what comes next.

### Rules in SHACL

A shapes graph can also have rules that infer facts:
[SHACL 1.2 Inference Rules](https://www.w3.org/TR/shacl12-inference-rules/), which is a draft. A rule is a SPARQL
`CONSTRUCT` query, or it says what the subject, predicate and object of new facts are. It belongs to a
shape, and then `$this` is each target node of the shape, or it stands alone. [Rules to copy](guides/rule-examples.md#write-the-rule-in-shacl) has an example.

A normal run uses the rules among its inputs, together with those of `--rules`:

```sh
inference-engine data.ttl shacl-rules.ttl
```

`--rules none` runs the SHACL rules alone. `--shapes FILE` reads rules as well as shapes, and rules
among the inputs are then only data. If `sh:entailment` names rule sets, only their rules run.

`check` runs SHACL rules only if the shapes graph asks for them, as the standard says: with
`sh:entailment sh:RulesEntailment` for all, or with the name of a rule set. The shapes are then checked
against the statements of the input and what these rules infer.

| Part of SHACL rules | What is supported |
| --- | --- |
| Rules | `sh:SPARQLRule` and [`sh:TripleRule`](#triple-rules), alone or with `sh:rule`; rule templates; `sh:RuleSet`; `sh:deactivated` |
| Targets | The same as for shapes. A node that a rule makes an instance of the class is a target too. |
| Order | `sh:layer`: a layer starts when the ones before it have nothing new. In a layer, `sh:order` and `sh:runOnce`, see [below](#the-order-of-rules-in-shacl). |
| Queries | Patterns, paths with `/` and `^`, `FILTER`, `BIND`, `FILTER NOT EXISTS`, `SELECT` with `GROUP BY` and `COUNT` and the like, `GRAPH <urn:graph:base>` for the stated facts, new blank nodes |
| Names | `sh:prefixes` and `sh:declare`, also from other shapes graphs of the run |

#### Triple rules

A `sh:TripleRule` needs no SPARQL. This one writes how many children each person has:

```turtle
@prefix shnex: <http://www.w3.org/ns/shacl-node-expr#> .

:PersonShape sh:targetClass :Person ;
    sh:rule [
        a sh:TripleRule ;
        sh:predicate :childCount ;
        sh:object [ shnex:count [ shnex:pathValues :child ] ] ;
    ] .
```

The subject is left out here, so it is the target node. If an expression gives several nodes, there is a
fact for each combination. What RDF does not allow, such as a literal as subject, is left out.

| Node expression | What it gives |
| --- | --- |
| An IRI, a literal, or a list such as `( :a :b )` | These nodes |
| `[ shnex:var "focusNode" ]`, or `sh:this` as in SHACL 1.0 | The target node |
| `[ shnex:pathValues :child ]` | The values of a property of the target node, or of another node with `shnex:focusNode`. Paths can have sequences, `sh:inversePath`, `sh:alternativePath` and `sh:zeroOrOnePath`. |
| `[ shnex:instancesOf :Person ]` | The instances of a class and its subclasses |
| `[ shnex:count … ]` | How many nodes a path or a class gives, or `0` |
| `[ shnex:exists … ]` | `true` or `false` |
| `[ shnex:if … ; shnex:then … ; shnex:else … ]` | One of two expressions. The condition is a `shnex:exists`. |
| `shnex:concat`, `shnex:distinct` | The nodes of several expressions, and each node once |

Other expressions are [refused](#what-is-refused), such as `shnex:sum`, `shnex:filterShape` and the
functions of SPARQL. So is one that the standard says must fail, such as a path that starts from two nodes.

#### Rules for valid nodes only

With `sh:condition`, a rule runs only for the target nodes that conform to a shape. Here a rectangle without
a height gets no area:

```turtle
:Complete a sh:NodeShape ;
    sh:property [ sh:path :width ; sh:minCount 1 ], [ sh:path :height ; sh:minCount 1 ] .
:RectangleShape sh:targetClass :Rectangle ;
    sh:rule [
        a sh:SPARQLRule ;
        sh:condition :Complete ;
        sh:construct "CONSTRUCT { $this :area ?a } WHERE { $this :width ?w ; :height ?h BIND (?w * ?h AS ?a) }" ;
    ] .
```

A rule with several conditions needs all of them. They can have the constraints that
[shapes](#check-data-against-shapes) can have, and see the facts that were inferred by then. A shape that is
also a class stands for the shapes of its superclasses, too. Constraints with `sh:severity sh:Info` do
not count. A rule without a shape has no target nodes, so a condition changes nothing there.

#### The order of rules in SHACL

The rules of a layer run again and again, until none of them has something new. In each round, those with
the lowest `sh:order` go first, and the next ones see what they inferred. Rules with the same `sh:order` do
not see each other's facts before the next one. A rule with `sh:runOnce true` runs only in the first round,
before all others of its layer.

**A fact stays, also if its reason does not.** A rule with `FILTER NOT EXISTS` or `COUNT` looks at the facts
of that moment. If a later rule adds the fact that was missing, or one more to count, the earlier result
stays beside the new one. This is what the standard says. To count or to use `NOT` only when all facts are
there, give the rule a higher `sh:layer`:

```turtle
:Known a sh:SPARQLRule ;
    sh:construct "CONSTRUCT { ?x a :Known } WHERE { ?y :knows ?x }" .
:Unknown a sh:SPARQLRule ;
    sh:layer 1 ;
    sh:construct "CONSTRUCT { ?x a :Unknown } WHERE { ?x a :Person FILTER NOT EXISTS { ?x a :Known } }" .
```

The rules of `--rules` have nothing new to add when the rules of an `sh:order` start.

A rule set with `sh:ruleProcessor "SRL"` finds that order itself, as [SPARQL 1.2 RL](sparql-rl.md) does, and is
refused if there is none.

**A new blank node is made once** for a rule, a target node and a solution of its query, however often the
rule runs. The draft makes another one each time, so that such a rule never ends without `sh:runOnce`.
A rule that makes new target nodes for itself, or that counts its own results, still never ends;
`--max-rounds` stops it.

#### What is refused

**All rules run or none.** If one of them needs something else, such as `sh:expectedPredicate`,
`shnex:sum` or `OPTIONAL`, no SHACL rule runs. A run with `--shapes`, or a `check`
that asks for the rules, ends with status 2. A normal run with such rules among its inputs writes its other
facts, and its report has one warning that names the rule. SHACL rules and an `.srl` file
do not run together, as nothing says which come first.

[ADR 0026](adr/0026-shacl-inference-rules.md) has the reasons, and what comes next.

### Statements that the rules do not use

The rules read a part of OWL. A run that checks data, with or without `check`, counts the
statements with a term of OWL that no selected rule reads:

```text
4 OWL statements are not used by the selected rules
  2 with owl:hasSelf
  1 with owl:TransitiveProperty, which --rules owl-relational reads
  1 with owl:imports; imported documents are not loaded
```

The report has one result for each term and graph, with severity `sh:Info` and the kind
`StatementWithoutEffect`. It never changes the exit status or `sh:conforms`, also not with
`--strict`. A maximum cardinality is counted if its value is not 0 or 1, as no rule reads
other values. Declarations, ontology headers and annotations are not counted.

A misspelled term, such as `owl:transitiveProperty`, is counted as well. A report without
such results does not mean that every statement had an effect: a rule can read a term, but
not where the statement has it, such as `owl:someValuesFrom` in a superclass.

`--quiet` leaves out the lines on stderr.
[ADR 0020](adr/0020-statements-without-effect.md) has the details.

## Equal terms

With `owl-equality`, which is on by default, terms are equal if `owl:sameAs` says so,
if they are values of a functional property for the same subject, or if they have the
same value of an inverse functional property. The same goes for the values of a member of a
class that allows at most one (`owl:maxCardinality` or `owl:maxQualifiedCardinality` 1),
and for members of a class that have the same key (`owl:hasKey`). Every fact about one of them then holds
for the others. [Equal terms](equal-terms.md) explains with examples what that does to
the output and how to query it.

`--same-as` selects how equal terms are written:

| Form | Output |
| --- | --- |
| `linked`, the default | The statements of the input as they are, all facts under one of the equal names, and one `owl:sameAs` link from each other name to it. |
| `compact` | Each fact once, under the one name, and the links. Statements of the input are written with that name too, so nothing is written before reasoning ends. |
| `expanded` | Each fact for each name: `n` equal terms have `n²` `owl:sameAs` facts, and `n` copies of each other fact. A class of 3,000 terms gives 9 million facts, and one of a million a trillion. `--max-inferred` ends such a run with an error. |

The first two grow with the input and not with the square of a class, and any OWL 2 RL
reasoner derives the third from them. The name is an IRI if there is one, and does not
depend on the order of the statements.

Literals with the same value, such as `1` and `01`, are one term for the rules.
`--numeric-identity` selects which numbers are the same:

| Policy | The same number |
| --- | --- |
| `xsd-strict` | The same value and the same datatype: `1` and `01` as `xsd:integer`. |
| `xsd-value-spaces`, the default | The same value in XSD 1.1: also `1.0` as `xsd:decimal`. `xsd:float` and `xsd:double` have numbers of their own. |
| `exact-number` | The same exact number in any datatype: also `1` as `xsd:double`. The run is then not OWL 2 RL. |

The check that two literals cannot be equal uses the same policy, `check` has the option too,
and the run metadata names the policy. The `linked` and `compact` forms keep the spelling of
each statement of the input, and write an inferred fact with one spelling, or not at all if
the input has it with another. The `expanded` form has every spelling. No form states that
two literals are different: that would be a fact for each two values, which already say so
themselves. A finding can show a value in another spelling of the input.
[Equal terms](equal-terms.md#values-that-are-written-in-several-ways) has examples, and
[ADR 0021](adr/0021-equal-literal-values.md) the details.

If the input has none of the terms `owl:sameAs`, `owl:differentFrom`,
`owl:FunctionalProperty`, `owl:InverseFunctionalProperty`, `owl:maxCardinality`,
`owl:maxQualifiedCardinality` and `owl:hasKey`, only literals can be equal. If there are no
two literals with one value either, or no rule can tell them apart, the default form has the
same output as a run without `owl-equality`. It takes no more time if no rule can tell.

Some terms cannot be equal: those that `owl:differentFrom` separates, literals
of recognized datatypes with different values, such as two numbers as values of a
functional property, and two names of RDF itself, such as `xsd:integer` and
`xsd:string`. The command reports each statement that would make them equal, and
goes on without it. With `--strict` it stops with status 1.
When statements contradict each other, those that come first in the input
mostly win; the result does not depend on the number of workers. To choose, the command
holds one set of contradicting terms in memory. If it does not fit, it makes none
of these terms equal, and reports that once; more `--max-memory` avoids it. At least
57,344 terms fit.
[ADR 0017](adr/0017-owl2-rl-beyond-the-relational-core.md) has the details.

## The RDFS closure

```sh
inference-engine schema.ttl facts.ttl -o closed.nq
```

Each graph is closed separately. The output has everything that follows for the
terms of the input. It leaves out what holds in every graph, such as
`rdf:type rdf:type rdf:Property`, and the blank nodes, labelled `_:rdfs…`, that the
standard requires as members of some classes. They are still used for reasoning.
Use `--include-axioms` to write them too.

Every [supported XSD datatype](numeric-datatypes.md), `rdf:JSON` and
`rdf:XMLLiteral` are recognized. To leave some out, name each by its `xsd:` or
`rdf:` name or its full IRI, or use `all`:

```sh
inference-engine --ignore-datatype xsd:date --ignore-datatype xsd:gYear facts.ttl
inference-engine --ignore-datatype all facts.ttl
```

Literals of an ignored or unknown datatype are kept as they are, and their lexical
forms are not checked. `xsd:string`, `rdf:langString` and `rdf:dirLangString` are
always recognized. [ADR 0014](adr/0014-command-line-defaults.md) states the
defaults exactly.

### Datatype errors

Data errors do not stop the run. A literal such as `"abc"^^xsd:integer` stays in
the output unchanged and is treated as having no value: nothing is derived from a
value it does not have. Everything else is inferred as usual. The same holds for
a literal outside a datatype that a property range requires, for a resource in
two disjoint datatypes and for false statements about the datatypes themselves.
[ADR 0012](adr/0012-datatype-errors.md) states for each case what is withheld and
what is kept.

Each error is one result in the [validation report](#metadata-about-the-run) at
the end of the output, and stderr shows the number of errors of each kind. The
exit status is 0, so pipes keep working. Use [`check`](#check-data-without-writing-facts)
to fail with a report of every error, or `--strict` to stop with status 1 at the first. Add `--buffer-output` to withhold the partial output that was
already written.

The closure is finite, and the command reports what that leaves out:

- With `--include-axioms`, the axioms of container properties cover `rdf:_1` and those that occur in the
  graph. RDFS has them for every `rdf:_n`.
- Triple terms are not typed as `rdfs:Proposition`. RDF output cannot hold such
  triples, because a triple term cannot be a subject.
- Facts that hold only by checking each value of a small datatype, such as
  `xsd:byte`, are not included. The command prints a note when a graph has
  resources to which this applies. An inconsistency that depends on such a check
  is not detected either.

[ADR 0009](adr/0009-rdfs-closure.md) states exactly what the closure contains.

## Read files or stdin

Inputs may mix Turtle (`.ttl`), TriG (`.trig`), N-Triples (`.nt`) and N-Quads (`.nq`).
The extension selects the parser unless `--input-format` explicitly overrides it.
Relative IRIs in a Turtle or TriG file resolve against `file:///` and the file's
path below the deepest folder that it shares with the other inputs in the same
home folder, or else below the same top folder, unless the file sets its own
base: one input `r.ttl` gives `<#me>` the IRI `<file:///r.ttl#me>`. No home
folder, account name or folder above that shared folder shows. Inputs in
different homes or top folders are numbered groups, in the order the command
line first names them: `/tmp/x/a.ttl` and `/Users/alice/r.ttl` give
`file:///1/a.ttl` and `file:///2/r.ttl`. Folder names below the shared folder
do show when several inputs are in different folders; run each input on its
own or give it an `@base` to avoid that. `--base <IRI>` takes the place of
`file:///`; it must end with `/`. Stdin has `--base` as its base, and none
without it.

```sh
inference-engine r.ttl                                    # <file:///r.ttl#me>
inference-engine --base https://example.org/data/ a/r.ttl b/r.ttl
# <https://example.org/data/a/r.ttl#me>, <https://example.org/data/b/r.ttl#me>
```

```sh
cat facts.nt | inference-engine
cat facts.ttl | inference-engine --input-format ttl
inference-engine schema.ttl - < facts.nt
```

Stdin defaults to N-Quads, which also accepts N-Triples. Turtle and TriG on
stdin require `--input-format ttl` or `--input-format trig`; there is no format
guessing. Use `-` at most once. Directories, gzip and other RDF syntaxes are not accepted
by this first command-line slice.

Blank-node labels are scoped separately for each input document. The same label
in two files does not identify the same node. Labels may change on output;
output order is not a canonicalization guarantee.

N-Triples and N-Quads use the shared `rdf-line-codec` with RDF 1.2 grammar.
Its version announcements are document hints, rather than an implicit change
to the selected grammar. Literal lexical forms are preserved: for example,
`"+01"^^xsd:integer` and `"1"^^xsd:integer` remain distinct RDF terms, which
[have the same value](#equal-terms).
Turtle and TriG input uses `rdf-turtle-codec`.

## Graph boundaries

Ordinary Turtle and N-Triples inputs share the default graph, so a schema file
and a data file can contribute to the same inference run.

Named graphs are preserved and reasoned over separately. An assertion in one
named graph does not supply a premise in another graph, and an inferred quad
keeps the graph in which it was derived. The default graph is separate from
named graphs too. There is no implicit union-dataset inference mode.

## Choose the output

Stdout defaults to N-Quads. Give `--output-format nt` for a tool that reads only
N-Triples. The selected profile's exclusions, statistics and errors
go to stderr, so stdout can feed another RDF tool.

```sh
inference-engine --rules rdfs-subclass schema.ttl facts.ttl -o expanded.nq
inference-engine --rules rdfs-subclass schema.ttl facts.ttl --emit inferred -o inferred.nt
inference-engine --rules rdfs-subclass data.trig --output-format trig
```

`--emit all` is the default; `inferred` and `asserted` select just one contribution.
Duplicate facts are emitted once per graph, and an assertion wins an identical
inferred fact. Output format follows the destination extension or an explicit
`--output-format nt|nq|ttl|trig`. Turtle output uses the N-Triples-compatible form.
N-Triples and Turtle cannot preserve named graphs, so the command rejects them
when selected output contains named graphs. Use N-Quads or TriG for a dataset.

## Metadata about the run

After the facts, the command writes what it knows about the run itself:

- **Quality**: a SHACL validation report with one result for each data error. Only
  `rdfs`, `owl-equality`, `owl-consistency`, `owl-lists` and shapes check data, so only runs with
  one of them write a report.
- **Provenance**: a PROV description of the run, with its times, version, profile
  and inputs.
- **Distribution**: a DCAT description of each input, with its media type, size and
  SHA-256 checksum. A file also has its name and time of change, and in a Git work
  tree its commit, path, blob id and whether it is modified; stdin has none.

In N-Quads and TriG the metadata is in a named graph of its own. N-Triples and
Turtle cannot name a graph, so there it is merged with the facts.

With a report, the graph is a `dqv:QualityMetadata`, and the data it is about
points to it with `dqv:hasQualityMetadata`: the input when there is one, or else
a `dcat:Dataset` whose `dcat:distribution`s are the inputs. `check` states the
same. A run that writes facts also links its output dataset. The graph IRI is the
same when `--metadata-output` writes it to another file.

| Option | Effect |
| --- | --- |
| `--no-quality` | Leave out the validation report. |
| `--no-provenance` | Leave out the description of the run. |
| `--no-distribution` | Leave out the descriptions of the inputs. |
| `--no-metadata` | Write facts only. |
| `--metadata-output <FILE>` | Write the metadata to this file and only facts to the output. Its extension selects the format. |
| `--distribution <PATH>=<IRI>` | Give the input at `PATH`, as given among the inputs or `-` for stdin, this absolute IRI instead of the UUIDv8 of its checksum. Repeatable. The path is not in the output. |
| `--record-paths[=full\|hash]` | Record the local path of each input file: `full`, the default of the bare option, as a `file:` IRI; `hash` as the SHA-256 of the path. No effect with `--no-distribution` or on stdin. |

### Local paths and Git

Output is often shared, so by default it contains no local path: a path such as
`/Users/<name>/Work/clients/<client>/export.ttl` reveals a user, a client and
folders. `--record-paths` records it for forensic or audit use. The `hash` mode is
an unsalted SHA-256 of the canonical path; whoever can guess the path, for example
from user and client names, can confirm it, so it hides paths from casual readers
only.

A file in a Git work tree states its commit, its path in the repository, its Git
blob id and whether it differs from `HEAD`, when the default remote is one that
others can reach. The remote is stated without user name or password. A remote
that is a local folder is left out unless `--record-paths=full`. An unmodified
file on GitHub, GitLab, Codeberg or Bitbucket also gets a `dcat:downloadURL` that
is pinned to the commit.

With the `rdfs` profile, the validation report warns when the metadata that the
run writes holds a local account name in a path, the host name, an e-mail
address or a credential in a URL. The warning names the kind, never the value.
It is left out when the input marks a dataset with
`dprod:informationSensitivityClassification` or `dpv:hasPersonalDataCategory`.

Relative IRIs never resolve against the download URL, which changes with every
commit. With `--record-paths=full` and no `--base` they resolve against the
file's absolute path.

```sh
inference-engine --distribution data.ttl=https://data.example/2026/data data.ttl
inference-engine data.ttl                      # no local path
inference-engine --record-paths data.ttl       # prov:atLocation <file:///…/data.ttl>
inference-engine --record-paths=hash data.ttl  # prov:atLocation <urn:uuid:…>
```

Commands can be piped into each other. A later run passes on the metadata of
earlier ones without inferring anything from it, and adds its own:

```sh
inference-engine < a.nq | inference-engine > b.nq
```

This needs the separate graph, so use N-Quads or TriG between runs.
[ADR 0013](adr/0013-run-metadata.md) defines every term and identifier.

## Generalized internal facts

Some rules can derive tuples outside standard RDF syntax. For example,
`rdfs-core` and `rdfs` can give a literal a type, producing a tuple with a literal subject.
Such tuples are retained during inference because later rules may need them. Your own rules, in
SPARQL 1.2 RL or in SHACL, neither see nor make them: they work on RDF graphs.

The output has no such tuples, since it is RDF, and stderr says how many conclusions were
left out, unless `--quiet` is given. This affects serialization only; it does not
discard premises while rules are running. There is no need for an `--rdf-only`
switch. This output is RDF, rather than a serialization of every internal tuple.

## Direct or buffered output

Direct output is the default. Assertions are written while the input is parsed: a
group of statements is stored when it is large enough or when no more input arrives
for 20 ms. After all input has arrived, the engine derives facts in rounds and writes
the new facts of a round when the round is complete. If terms of the input can be
[equal](equal-terms.md), the inferred facts of a graph wait until its last round, as a
later one can still change the name they are written with. A slow downstream reader
provides backpressure; no output-sized memory queue is used. Facts can come out in
another order each time.

```sh
cat facts.nt | inference-engine | another-rdf-tool
cat facts.nt | inference-engine --output-format nt > expanded.nt
```

A late parse, inference or write error, or an inconsistent graph with `--strict`, returns a nonzero exit status. In direct
mode, stdout or the destination file can already contain a partial result; direct
file output truncates the previous file when opened. Shell pipelines normally
report the last command's status; enable your shell's pipeline error checking
when the inference command is upstream of another tool.

Use `--buffer-output` when you want data withheld until parsing, inference and
serialization succeed:

```sh
cat facts.nt | inference-engine --buffer-output > expanded.nq
inference-engine --buffer-output schema.ttl facts.ttl -o expanded.nq
```

Buffered output is staged on disk. With `-o`, the staging file is in the
destination directory and replaces the previous file atomically on success.
For stdout, successful staging is copied to the pipe; a failure during that copy
can still leave partial output. Shell redirection (`>`) opens or truncates its
file before the command starts, so use `-o` with buffering to preserve an existing
result on failure. Output must not replace an input file.

Both modes produce the same facts, with duplicates emitted once.
Assertions win identical inferences because inference starts after input EOF.
`--emit inferred` consequently produces no data during parsing. This is streamed
I/O around a reasoner that needs the complete input; inference before stdin EOF is a separate
capability. Buffering changes publication behavior, not completeness or the chosen
rule profile.

## Working storage and limits

The command keeps terms and facts in memory as long as its budget has room, and
moves them to scratch files when it has not. An input of any size runs without
options, as long as the disk has room. [ADR 0015](adr/0015-sorted-column-runs.md)
describes how.

| Option | Default |
| --- | --- |
| `--max-memory <MIB>` | Half of the memory of the machine, or 75% of the limit of a Linux container. |
| `--workers <COUNT>` | Every processor that the machine or container allows, but at most one for each 32 MiB of memory. |
| `--scratch-dir <DIR>` | The temporary directory of the system. |

Set `--max-memory` on a machine that other programs need too, and in a Windows job
object, whose limit is not detected. It is a budget for the whole process, which can
exceed it, so leave a margin below a limit that is enforced. macOS can also show
up to twice as much, because it counts freed memory that it has not taken back yet.
With very little memory the command is slower but still completes: a Linux container
with 64 MiB is enough for a million varied triples.

```sh
inference-engine --max-memory 1024 --workers 4 large.nt -o closed.nq
```

Scratch files have no name, except on Windows, and disappear with the process however
it ends. No later run reads them. When a run
used them, stderr has their largest total size. The run stops with an error when
less than 5% of the scratch volume, or 10 GiB if that is less, is free. It first looks
after writing 64 MiB, so small runs are never affected. The volume of the output is
not watched.

A directory that you name must be usable. If the default one is not, or if the disk
is full, everything stays in memory. The run then stops with an error when the
budget is used up, before the system ends the process.

For N-Triples and N-Quads, the shared codec retains one physical record, with
8 KiB of read-ahead. A record can have 16 times the bytes of the largest term. For Turtle and
TriG the codec reads 64 KiB ahead, and keeps the prefixes and the open brackets.
A full queue of parsed statements suspends the parser, and a full output queue
suspends the workers. Blocking OS I/O runs on the command's own threads, including
when Python or Node embeds the command.
Blank labels are qualified by document, so labels from separate inputs remain
distinct.

Two limits always apply, because they bound memory whatever the size of the input:

| Option | Default | Limits |
| --- | --- | --- |
| `--max-term-bytes` | 16 MiB | One serialized term. |
| `--max-depth` | 64 | Nesting of triple terms. It can be set to 128 at most. |

In Turtle and TriG, `[ … ]` and `( … )` can be 10,000 levels deep.

The others are off until you set them:

| Option | Limits |
| --- | --- |
| `--max-input-bytes` | Bytes read from all inputs together. |
| `--max-document-bytes` | Bytes read from each input. |
| `--max-inferred` | Facts inferred in all graphs together. |
| `--max-rounds` | Rounds of each run of the rules. The `rdfs` profile can run its rules more than once for a graph. |
| `--max-steps` | Work steps of all graphs together. |
| `--max-scratch-bytes` | Size of all scratch files together. A run that fits in memory uses none. |
| `--max-output-bytes` | Bytes written to the output. |

Exceeding a cap is an error,
not a truncated successful result. `--quiet` suppresses successful-run statistics, the
notice about [names that were combined](equal-terms.md#names-that-were-combined), the count of
[values with several spellings](equal-terms.md#values-that-are-written-in-several-ways) and the
number of conclusions that RDF cannot have; errors and data quality findings remain visible.
