---
title: Command line
permalink: /cli/
nav_order: 3
grapharch:
  subject: urn:inference-engine:docs:cli
---
# Infer facts from RDF files

The `inference-engine` command reads one or more RDF files, works out what follows from them under RDFS
and OWL 2 RL, and writes your facts and the new ones together. It is the same program however you
install it.

```sh
cat facts.nt | inference-engine > expanded.nq
```

For example, if the input says that every dog is an animal and that Fido is a dog, the output has both
facts, and the new one that Fido is an animal. Without file names the command reads stdin. It writes RDF
to stdout and messages to stderr. The output ends with [metadata about the run](#metadata-about-the-run).

## Install or run from source

See [Install](install.md) for uv, pip, pipx, Homebrew, standalone executables,
cargo-binstall, Cargo and npm.

From a source checkout:

```sh
cargo run --locked -- --rules rdfs-subclass schema.ttl facts.ttl
cargo install --path . --locked
```

If you only need the library, turn off the default Cargo features. Then you do not build the
dependencies of the command.

## Select rules

`--rules` selects what to infer:

| Rules | What it does |
| --- | --- |
| `owl2-rl` | [OWL 2 RL](owl2-rl.md), all 78 rules: short for `rdfs,owl-relational,owl-equality,owl-consistency,owl-lists`. The default is the same set. |
| `rdfs` | Everything that RDFS says follows from your data: the rules of `rdfs-core`, the facts that RDFS always states, datatypes and container properties. Checks for datatype errors. |
| `rdfs-subclass` | Subclasses only: a member of a class is also a member of the classes above it (`rdfs9`, `rdfs11`). |
| `rdfs-owl-common` | The RDFS rules that OWL 2 RL repeats: domain, range, subproperty and subclass (`prp-dom`, `prp-rng`, `prp-spo1`, `scm-spo`, `cax-sco`, `scm-sco`). Needs `rdfs-subclass`. |
| `rdfs-core` | Fourteen rules of RDF and RDFS, without datatypes. Needs `rdfs-owl-common`. |
| `owl-relational` | Thirty-six OWL 2 RL rules, those without lists or `owl:sameAs`: inverse, symmetric and transitive properties, equivalent classes and properties, `owl:hasValue`, `owl:someValuesFrom`, `owl:allValuesFrom` and the `scm-*` schema rules. With `rdfs` it also has the facts that OWL 2 RL always states (`prp-ap`, `cls-thing`, `cls-nothing1`, `dt-type1`) and the datatype `rdf:PlainLiteral`. Needs `rdfs-owl-common`. |
| `owl-equality` | `owl:sameAs`, by itself and from functional and inverse functional properties, restrictions to at most one value and keys: what `eq-ref`, `eq-sym`, `eq-trans`, `eq-rep-*`, `prp-fp`, `prp-ifp`, `cls-maxc2`, `cls-maxqc3`, `cls-maxqc4` and `prp-key` derive, with a check for terms that cannot be equal (`eq-diff1`). Literals with the same value are equal as well (`dt-eq`). |
| `owl-lists` | Seven OWL 2 RL rules about lists: property chains, intersections, unions and `owl:oneOf` (`prp-spo2`, `cls-int1`, `cls-int2`, `cls-uni`, `cls-oo`, `scm-int`, `scm-uni`). Needs `rdfs-owl-common`. |
| `none` | No named rules, only the [rules in SHACL](#rules-in-shacl) that the run has. It does not go together with others. |
| A file, `my-rules.srl` | The rules of the file, written in [SPARQL 1.2 RL](sparql-rl.md), and its `DATA`. A value is a file if it ends in `.srl` or has a folder in it, such as `./my-rules`. |
| `owl-consistency` | The sixteen OWL 2 RL rules that find facts that contradict each other. It reports them and adds no facts. One more rule, about datatypes, is in `rdfs`: `eq-diff1`, `eq-diff2`, `eq-diff3`, `prp-irp`, `prp-asyp`, `prp-pdw`, `prp-adp`, `prp-npa1`, `prp-npa2`, `cls-nothing2`, `cls-com`, `cls-maxc1`, `cls-maxqc1`, `cls-maxqc2`, `cax-dw`, `cax-adc`. |

Only `owl2-rl` and `rdfs` also know datatypes and the facts that RDFS always states. The other sets run
just their own rules. Of those, only `owl-equality`, `owl-consistency` and `owl-lists` also check your
data.

You can combine sets, in any order: `--rules rdfs,owl-relational` is the same as
`--rules rdfs --rules owl-relational`. Each rule runs once, also if two sets have it. A set also turns on
the sets that it needs, so `--rules owl-relational` runs the rules for domain, range, subproperty and
subclass too. The run metadata names all sets of the run.

A rule file combines in the same way: `--rules owl2-rl,my-rules.srl` runs OWL 2 RL and your own
rules until neither finds anything new, and `--rules my-rules.srl` only your own. [Run a rule
file](sparql-rl.md#run-a-rule-file) says what it can have. The whole file is read before the run
starts, and anything in it that cannot run, such as `IMPORTS`, ends the command. `--max-document-bytes`, `--base` and
`--record-paths` apply to rule files as they do to inputs. A path with a comma in it cannot be
given, because a comma separates values.

Without `--rules` the command runs `rdfs,owl-relational,owl-equality,owl-consistency,owl-lists`, which is
OWL 2 RL. If you use `--rules`, only the sets you name run, and those they need.

A list is only used if it is complete: each part has one `rdf:first` and one `rdf:rest`, and the last
`rdf:rest` is `rdf:nil`. Nothing follows from a broken list. The validation report has it as a violation
of the kind `MalformedList`, so `check` and `--strict` end with status 1. A property chain can have 32 properties. A longer one is not used either, which
is only a warning. Keys (`owl:hasKey`) are lists that `owl-equality` reads,
and `owl:AllDifferent`, `owl:AllDisjointClasses` and `owl:AllDisjointProperties` have lists
that `owl-consistency` reads.

One line on stderr says what a run with an `owl-` block is: `all rules of OWL 2 RL`, or only
selected ones. A run with all rules is still not OWL 2 RL if `--numeric-identity` or
`--ignore-datatype` change what its values mean. The line says so, and the metadata then has
the names of the five sets and not `owl2-rl`. The name `owl-horst` is refused.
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

If the report finds nothing, there can still be a contradiction. OWL can say more than the rules of
OWL 2 RL can check. See [what OWL 2 RL does and does not
do](owl2-rl.md#what-it-does-and-does-not-do).

## Check data without writing facts

`inference-engine check` runs the same rules on the same inputs, finds the same problems,
and writes only the validation report and the other [metadata](#metadata-about-the-run):

```sh
inference-engine check data.ttl --metadata-output report.ttl
```

| Exit status | Meaning |
| --- | --- |
| 0 | The data has no violation. |
| 1 | The data has at least one violation, or a result that [you do not accept](#severities), or later facts made a [`NOT`](sparql-rl.md#not-together-with-rdfs-and-owl-2-rl) of your rules wrong. |
| 2 | The check could not run or finish: wrong usage, or an input, limit or output error. |

A warning, such as a literal that is too large to check, does not change the status.
`sh:conforms` in the report is stricter: a warning makes it `false`, too. If the check passes all the
same, the command says so. [Severities](#severities) has the details, and an option to change both.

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

[Checks and findings](design/findings.md) has the details of this command.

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
| Targets | `sh:targetNode`, also with [an expression](#targets-and-exceptions-that-a-shape-calculates), `sh:targetClass`, `sh:targetSubjectsOf`, `sh:targetObjectsOf`, `sh:targetWhere`, shapes that are classes, `sh:shape` in the data |
| Paths | All: a property, `sh:inversePath`, a list of steps, `sh:alternativePath`, `sh:zeroOrMorePath`, `sh:oneOrMorePath`, `sh:zeroOrOnePath` |
| Values | `sh:class`, `sh:rootClass`, `sh:datatype`, `sh:nodeKind`, `sh:in`, `sh:hasValue`, `sh:uniqueValuesFor` |
| Number of values | `sh:minCount`, `sh:maxCount` |
| Size and text | `sh:minInclusive`, `sh:maxInclusive`, `sh:minExclusive`, `sh:maxExclusive`, `sh:minLength`, `sh:maxLength`, `sh:pattern`, `sh:singleLine`, `sh:languageIn`, `sh:uniqueLang` |
| Lists | `sh:minListLength`, `sh:maxListLength`, `sh:uniqueMembers`, `sh:memberShape` |
| Two properties | `sh:equals`, `sh:subsetOf`, `sh:disjoint`, `sh:lessThan`, `sh:lessThanOrEquals` |
| Other properties | `sh:closed`, also `sh:ByTypes`, and `sh:ignoredProperties` |
| Statements about statements | `sh:reifierShape`, `sh:reificationRequired` |
| Shapes in shapes | `sh:property`, `sh:node`, `sh:not`, `sh:and`, `sh:or`, `sh:xone`, `sh:someValue`, `sh:qualifiedValueShape` with its counts and `sh:qualifiedValueShapesDisjoint` |
| About a shape | `sh:condition`, `sh:deactivated`, `sh:severity`, `sh:message`. The last three also for [a single constraint](#say-something-about-one-constraint), and `sh:deactivated` also with [an expression](#targets-and-exceptions-that-a-shape-calculates) |
| Queries | `sh:sparql`, and constraint components of your own. See [SPARQL in shapes](#sparql-in-shapes) |
| Expressions | `sh:expression`, `sh:nodeByExpression`. See [Expressions that have to be true](#expressions-that-have-to-be-true) and [Shapes that an expression gives](#shapes-that-an-expression-gives) |
| Calculated values | `sh:values`, `sh:defaultValue`. See [Values that a shape calculates](#values-that-a-shape-calculates) |
| Inference | `sh:entailment` for RDFS and OWL 2 RL |

This is all of SHACL Core 1.0, and SHACL Core 1.2 as in the
[draft of 17 December 2026](https://www.w3.org/TR/2026/WD-shacl12-core-20261217/). `sh:expression` and
`sh:nodeByExpression` are from the
[draft about node expressions](https://www.w3.org/TR/2026/WD-shacl12-node-expr-20261116/). SHACL 1.2 is not final, so what it adds can still change.

If a shape that takes part has something else, or a shape is not well-formed or refers to itself, no shape is used, as a report
from some of them could be taken for all. `check` then ends with status 2, and so does every run with
`--shapes`, before it opens an output. A normal run with such shapes among its inputs still writes its
facts. Its report has one warning that names the shape.

A shape takes part if it has a target, or if one that takes part refers to it. So an ontology can declare
functions that you do not use, as DASH does. A shape that nothing uses and that needs something else gives a
[note](#notes-in-the-report), and the command shows it. A term that SHACL does not have is
refused on every shape, as it is likely to be misspelled. On other nodes it gives a
[note](#notes-in-the-report).

`sh:condition` and `sh:targetWhere` name shapes that say which nodes another shape is for. Such shapes can have
conditions of their own, up to 64 deep. `sh:targetWhere` looks at every node of the data, unless the shape needs a class or a
value for a property, so it is faster with one of these.

#### Values that a shape calculates

A property shape can add values to those of the data, and then checks all of them together. `sh:values` always adds
its values. `sh:defaultValue` only counts for a node that has no other value. This finds rectangles that are too large,
and tasks that need a person, where a task without a status is open:

```turtle
:RectangleShape sh:targetClass :Rectangle ;
    sh:property [
        sh:path :area ;
        sh:values [ sparql:multiply ( [ shnex:pathValues :width ] [ shnex:pathValues :height ] ) ] ;
        sh:maxInclusive 100 ;
    ] .
:TaskShape sh:targetClass :Task ;
    sh:property [ sh:path :status ; sh:defaultValue :open ; sh:in ( :done ) ] .
```

- The path has to be a single property. The values are not part of the output.
- The expressions are those that [rules](#facts-that-are-not-in-the-result) can have. A check refuses very large ones,
  with more than 30 variables in their query, that a rule still takes.
- An expression can fail, as when `:width` has two values. Then there is no report: the message names the node, and
  `check` ends with status 2. A default that no node needs cannot fail.
- An expression cannot read a property for which a shape calculates values. The command refuses that.
- Only the property shape that has `sh:values` or `sh:defaultValue` sees the values. Another shape with the same path does not,
  and neither does a query in `sh:sparql`, and nothing says so. Put the constraint into the same property shape. Or
  let [a rule](#rules-in-shacl) infer the property: a `check` then needs `sh:entailment sh:RulesEntailment` in the
  shapes, and a normal run needs `--shapes-on inferred`.
- [A query](#queries-as-expressions) can take the place of an expression.

#### Expressions that have to be true

`sh:expression` has an expression that is calculated for each value, and has to give `true`. In it,
`[ shnex:var "value" ]` is the value, and paths start from the node that is checked. This finds bank accounts whose
number does not start with the code of their country:

```turtle
ex:AccountShape sh:targetClass ex:Account ;
    sh:property [
        sh:path ex:ibanNumber ;
        sh:expression [ sparql:strstarts (
            [ shnex:var "value" ]
            [ sparql:ucase ( [ shnex:pathValues ( ex:country ex:code ) ] ) ] ) ] ;
        sh:message "The number does not start with the code of the country." ;
    ] .
```

- In a shape without a path, the value is the node itself.
- The result has to be exactly one `true`. Everything else is a result in the report: `false`, no value, and also two values.
- A variable with any other name than `value` and `focusNode` gives nothing. The report has [a note](#notes-in-the-report) that says so.
- An expression can fail, as when the country has two codes. Then there is no report: the message names the node, and
  `check` ends with status 2.
- [A query](#queries-as-expressions) can take the place of the expression. It has the value as `$value`.

#### Shapes that an expression gives

`sh:nodeByExpression` is like `sh:node`, but an expression says which shape a value has to conform to. So the data can
name the shape. Here each observation has the shape that its data set names:

```turtle
ex:ObservationShape sh:targetClass ex:Observation ;
    sh:nodeByExpression [ shnex:pathValues ( ex:dataSet ex:observationShape ) ] .
```

- Paths in the expression start from the value, and not from the node that is checked. In a shape without a path that is
  the same.
- If there are several shapes, the value has to conform to all of them. If there is none, nothing is checked.
- Each result names the shape in `sh:sourceConstraint`.
- The shape has to be in one of the files with shapes, and has to have a name. If the expression gives something else, there is
  no report, `check` ends with status 2, and the message says what it gives.
- The shapes can have such expressions of their own, up to 64 deep. A circle in the data has no end, and leaves no
  report either. The same goes for a chain that is longer than that, such as a shape that checks a list step by step.
- If the condition of [a rule](#rules-in-shacl) has such a shape, all shapes are read, since the expression can give any of them.
  So no SHACL rule runs if one of them is ill-formed, or has a query that is not supported. A shape with a
  term that is not supported yet, such as `sh:js`, is only a problem if the condition gets to it.

#### Targets and exceptions that a shape calculates

`sh:targetNode` can have an expression that gives the nodes to check. The expression has no node to start from but
the shape itself. `sh:deactivated` can have one that is calculated for each node that is checked, and says with `true`
that the shape is not for this node. This shape is for all stays, but for those that are marked as a draft:

```turtle
ex:StayShape sh:targetNode [ shnex:instancesOf ex:Stay ] ;
    sh:deactivated [ shnex:exists [ shnex:pathValues ex:draftOf ] ] ;
    sh:property [ sh:path ex:until ; sh:minCount 1 ] .
```

- A node conforms to a shape that is not for it, so `sh:not` finds it, and `sh:node` does not.
- `sh:deactivated` for [a single constraint](#say-something-about-one-constraint) can have an expression, too, and so
  can a value of `sh:sparql`.
- The result has to be one `true` or `false`. If it is something else, there is no report: the message names the node,
  and `check` ends with status 2.
- For a shape in `sh:targetWhere`, the expression has to say `true` or `false` for every node of the data, also for a
  class. `shnex:exists` always does, while the value of a property is missing for most nodes.
- A blank node about which nothing is stated is an expression that gives nothing. As a target it has no effect, and the
  report has a [note](#notes-in-the-report) that says so. More often than not, a part of the shapes is missing.
- A rule, and a shape that has rules, cannot have such targets and exceptions. The run says so, and uses no SHACL rule.
  A shape that a rule names with `sh:condition` can have exceptions.

#### Data that is checked

**Shapes are checked against the statements of the input**, not against inferred facts, unless you ask for it. Say
`ex:owner` has the range `ex:Person`, and somebody enters a building as an owner. The rule for ranges
makes the building a person, so with inferred facts a shape that requires a person would find nothing.
The only inference that always counts is the one SHACL asks for: an instance of a subclass is one of the
class, by the `rdfs:subClassOf` statements of the same graph and of the graphs with shapes.

`--shapes-on inferred` checks the statements and all that the rules of the run infer from them. Use it for
shapes that require something that only a rule derives. Equal terms (`owl:sameAs`, or `5` and `05`) are then one node, and
results have the name that stands for all of them. What RDFS says about every graph, such as that `rdf:type` is a
property, is left out, as in the output.

A shapes graph can ask for inferred facts itself:

| `sh:entailment` in the shapes graph | What the shapes see |
| --- | --- |
| `<http://www.w3.org/ns/entailment/RDFS>` | The same as with `--shapes-on inferred`. The rules have to include `rdfs`. |
| `<http://www.w3.org/ns/owl-profile/RL>` | The same. The rules have to be `owl2-rl`, which is the default. |
| `sh:RulesEntailment`, or a rule set | In a `check`, also what these [rules in SHACL](#rules-in-shacl) infer. |

The command says so. It uses no shape if the rules of the run are not enough, if you gave
`--shapes-on stated`, or if the shapes ask for something else.

#### Severities

The severity of a shape decides what a result means:

| `sh:severity` | `sh:conforms` | Status of `check` |
| --- | --- | --- |
| `sh:Violation`, the default | `false` | 1 |
| `sh:Warning`, `sh:Info` | `false` | 0 |
| `sh:Debug`, `sh:Trace` and your own | not changed | 0 |

`--conformance-disallows` names the severities that you do not accept. They then decide about both: `check` ends with
status 1 if `sh:conforms` is false.

| Option | What makes the check fail |
| --- | --- |
| `--conformance-disallows violation,warning` | A violation or a warning |
| `--conformance-disallows violation,https://example.org/Urgent` | A violation, or a severity of your own |
| `--conformance-disallows any` | Any result |

The names are `violation`, `warning`, `info`, `debug` and `trace`. The report states other severities than the first three with
`sh:conformanceDisallows`, as SHACL 1.2 says. The same ones decide whether a value conforms to a shape in `sh:node`,
`sh:or` and the like, and for which nodes a [rule with a condition](#rules-for-valid-nodes-only) runs.

This is SHACL 1.2. In SHACL 1.0 a result of any severity makes `sh:conforms` false, also `sh:Debug` or your
own. Use `any` for that.

#### Say something about one constraint

An annotation on a statement of a shape is about that constraint alone. It comes before what the shape says:

```turtle
ex:NameShape sh:path ex:name ;
  sh:minCount 1 ;
  sh:maxLength 40 {| sh:severity sh:Warning ; sh:message "A long name is cut off on labels." |} ;
  sh:pattern "^[A-Z]" {| sh:deactivated true |} .
```

#### SPARQL in shapes

A query can say what the other constraints cannot, such as how two properties belong together. It finds what is
wrong: each solution is a result. `$this` is the node that is checked.

```turtle
ex: sh:declare [ sh:prefix "ex" ; sh:namespace "https://example.org/"^^xsd:anyURI ] .

ex:StayShape sh:targetClass ex:Stay ; sh:sparql [
  sh:prefixes ex: ;
  sh:select "SELECT $this ?value WHERE { $this ex:from ?from ; ex:until ?value FILTER (?value < ?from) }" ;
  sh:message "The stay ends on {?value}, before it starts." ] .
```

| Variable of the query | What it does |
| --- | --- |
| `$this` | The node that is checked. The query starts with its value. |
| `$PATH` | Stands for the path of the shape, in a shape with `sh:path`. |
| `?value` | The value in the result |
| `?path` | The path in the result, if it is an IRI |
| `?message` | The message of this result, before any `sh:message` |
| `?failure` | If it is `true`, the query cannot tell. `check` then ends with status 2, and a normal run says that no shape was used. |

A message can have the values of all variables that the query selects, as `{?value}`.

##### Queries as expressions

A shape can calculate with SPARQL, too. `sh:select` has a query that selects one variable, and `sh:sparqlExpr` has one
expression. `$this` is the node that is checked, or for `sh:targetNode` the shape:

```turtle
ex:ChildShape sh:targetNode [ sh:prefixes ex: ;
    sh:select "SELECT ?person { ?person ex:age ?age FILTER (?age < 18) }" ] ;
  sh:property [ sh:path ex:license ; sh:maxCount 0 ] .
ex:PageShape sh:targetClass ex:Page ; sh:property [ sh:path ex:nameLength ;
    sh:values [ sh:sparqlExpr "STRLEN(STR($this))" ] ; sh:maxInclusive 80 ] .
```

They can stand where a shape has an expression, but not inside of another expression. They read the data, and not what
shapes calculate: a query that names a property for which a shape calculates values is refused. If a query has a
variable in the place of the property, it does not find the calculated values. A SPARQL error, such as a division by zero, gives no value.

**A constraint component is a query with a name and parameters**, for use in many shapes. With this one, any shape can
say `ex:mostWords 5`:

```turtle
ex:MostWords a sh:ConstraintComponent ;
  sh:parameter [ sh:path ex:mostWords ] ;
  sh:validator [ sh:prefixes ex: ;
    sh:ask "ASK { FILTER (!REGEX(STR($value), CONCAT('^([^ ]+ +){', STR($mostWords), '}[^ ]'))) }" ;
    sh:message "More than {$mostWords} words." ] .
```

An `ASK` query gets each value as `$value`, and says whether it is good. `sh:nodeValidator` and
`sh:propertyValidator` have a `SELECT` query instead, as `sh:sparql` does. If a shape has no value for a parameter
that is not `sh:optional`, the component does nothing there, and the report has a [note](#notes-in-the-report) that says so.

Queries have patterns, paths, `FILTER`, `BIND`, `OPTIONAL`, `UNION`, `VALUES`, `EXISTS`, a `SELECT` inside of the query,
`DISTINCT`, `GROUP BY`, `HAVING`, `COUNT` and the other aggregates, `ORDER BY`, `LIMIT` and `OFFSET`. Not there yet
are `GRAPH`, and the functions `RAND`, `UUID` and `STRUUID`. SHACL does not allow `MINUS` and `SERVICE`. A shape
with such a query is [refused](#check-data-against-shapes) before the run, with the line and the column.

Some things about queries can surprise:

- `LIMIT` and `COUNT` are about each node that is checked, not about all of them together.
- `COUNT(DISTINCT *)` can be higher than the number of rows of `SELECT DISTINCT *`. It also compares the blank nodes of
  the pattern and the nodes between the steps of a path such as `:p/:q`, which SPARQL replaces with variables (SPARQL 1.2,
  sections 18.3.2.2 and 18.3.2.5) and which `SELECT *` does not show (18.3.4.4). So `^:q/^:p` and
  `^(:p/:q)` find the same nodes, but only the first one has a node between its steps that counts: inside of `^`, `|`,
  `*`, `+` and `?` a sequence has only its two ends (18.5). Use `COUNT(DISTINCT ?x)` to count the values of one
  variable. The same holds in rules.
- SPARQL does not say which solutions `LIMIT` keeps without an `ORDER BY` that decides. This command always keeps
  the same ones, the first in an order of its own. Other tools can keep others. Only blank nodes that a rule makes
  can come in another order in the next run.
- A path with `*` also reaches the node where it starts, but only if some statement has that node.
- A subquery in an `EXISTS` can use the variables of the row outside, also those that it does not return, as the SPARQL 1.2
  draft says (18.3.2.7 and 18.6.2). That is still [under discussion](https://github.com/w3c/sparql-query/issues/475), and
  in other tools such a variable can have no value in the subquery. To get the same everywhere, put the condition after the subquery:
  `EXISTS { { SELECT $this ?y { ?z ex:q ?y } } FILTER (?s = ex:a) }`.
- **`$this`, `$value` and the parameters have their value everywhere in the query**, as if the value stood there. The draft
  gives it to patterns only. By its letter, the `FILTER` of
  `{ SELECT (COUNT(?x) AS ?n) { $this ex:p ?x } } FILTER (?n > $max)` has no `$max`, and the shape never finds anything.
  In four things other validators can differ:
  - `{ SELECT (COUNT(?x) AS ?n) { $this ex:p ?x } HAVING (COUNT(?x) < $min) }` also finds the nodes without any `ex:p`. SPARQL
    has one group with the count 0 for them, as it has with a number in the place of `$min`. With `GROUP BY $this` there is no group
    without solutions, and so no result.
  - A solution that does not have `$this`, because an inner `SELECT` left it out, is a result for the node that was checked.
  - `MINUS` is refused, as the draft asks. Some other validators accept it in rules. `FILTER NOT EXISTS` usually says what is meant.
  - `SELECT ($max + COUNT(?x) AS ?n)` without `GROUP BY` is refused, as SPARQL does not allow it. Some other validators accept it. Use `$max` in a `BIND` outside of that `SELECT`, or add it to `GROUP BY`.

This follows the [draft of 19 November 2026](https://www.w3.org/TR/2026/WD-shacl12-sparql-20261119/).

A result is in the report as often as SHACL counts it: once for each way in which nested shapes reach the
node, for example. After 1,000 times a [note](#notes-in-the-report) says how many there are. On stderr it is one line. `sh:uniqueLang`, `sh:closed` and `sh:qualifiedValueShapesDisjoint` are on with `true`, and not with
`"1"^^xsd:boolean`, as in the W3C tests.

Nothing is loaded that you do not give: `owl:imports` in a shapes file and `sh:shapesGraph` in the
data are not followed. The report has a [note](#notes-in-the-report) that says so.

[How shapes are checked](design/shacl-validation.md) has the details, and [ADR 0025](adr/0025-shacl-validation.md) the reasons.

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
| Queries | Patterns, [paths](#paths-in-rules), `FILTER`, `BIND`, `FILTER NOT EXISTS`, `SELECT` with `GROUP BY` and `COUNT` and the like, `GRAPH <urn:graph:base>` for the stated facts, new blank nodes. [Almost everything else](#queries-that-take-more-time) of SPARQL works too, and takes more time. |
| Names | `sh:prefixes` and `sh:declare`, also from other shapes graphs of the run |
| Facts for the run only | [Values that shapes calculate, and temporary facts](#facts-that-are-not-in-the-result) |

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
| `[ shnex:pathValues :child ]` | The values of a property of the target node, or of another node with `shnex:focusNode`, such as `[ shnex:pathValues :name ; shnex:focusNode [ shnex:pathValues :boss ] ]`. Without a start there are no values, and several starts end the run with an error. All [paths](#paths-in-rules) of SHACL are possible. |
| `[ shnex:instancesOf :Person ]` | The instances of a class and its subclasses |
| `[ shnex:count … ]` | How many nodes an expression gives, or `0`. In a list, as of `shnex:concat`, a node counts as often as it is there. With `shnex:distinct` around the list it counts once, but such a set can only have constants, or paths from the same start. |
| `[ shnex:sum … ]` | The sum of all numbers in the list, or `0`. A path gives each number once, also if several nodes have it. A value that is no number [ends the run](#triple-rules). A rule that reads its own sums also keeps those of the rounds before, as a query does. |
| `[ shnex:min … ]`, `[ shnex:max … ]` | The smallest or largest node, in the order of `ORDER BY` in SPARQL, or nothing if there is no node. This gives `0` then: `[ sparql:coalesce ( [ shnex:min [ shnex:pathValues :price ] ] 0 ) ]`. |
| `[ shnex:exists … ]` | `true` or `false` |
| `[ shnex:if … ; shnex:then … ; shnex:else … ]` | One of two expressions. The condition is a `shnex:exists` or a function of SPARQL. |
| `shnex:concat`, `shnex:distinct` | The nodes of several expressions, and each node once |
| `[ sparql:multiply ( … … ) ]` | The result of an operator or function of SPARQL, in the namespace `http://www.w3.org/ns/sparql#`. If an argument gives no node, there is no result. |
| `[ :area ( … … ) ]`, `[ :total … ]` | The result of [a function of your own](#functions-of-your-own) |

The functions are those of [SPARQL 1.2 RL](sparql-rl.md), such as `sparql:plus`, `sparql:concat` and
`sparql:less-than`, also `sparql:sameValue` and hashes such as `sparql:sha256`. Only `bound` and `rand` are refused.
`sparql:sameValue` is like `=`, but `NaN` has the same value as itself. In a query, where SPARQL does not have
`sameValue`, use `=`.

**A function that fails ends the run**, as the standard says. It fails if an argument gives several nodes, or if there
is no result, as when a text is multiplied. The error names the function and the node, and the exit status is not 0. By then a part
of the output [can be there](#direct-or-buffered-output).
The branch of a `shnex:if` that is not used is not evaluated, so it cannot fail, and neither can a `sh:defaultValue` for a
node that has a value. If some nodes should get nothing, leave out `shnex:then` or `shnex:else`.

**A path can start from the node of another expression**, but from one only. This rule gives people the name of their boss:

```turtle
:PersonShape sh:targetClass :Person ;
    sh:rule [
        a sh:TripleRule ;
        sh:predicate :bossName ;
        sh:object [ shnex:pathValues :name ; shnex:focusNode [ shnex:pathValues :boss ] ] ;
    ] .
```

Somebody without a `:boss` gets no `:bossName`. If `:ada` has two, the run ends with status 1 and this message:

```text
a rule of shape <http://example.org/PersonShape>: <http://www.w3.org/ns/shacl-node-expr#focusNode> fails: a path has to start from one node, and here are several, for <http://example.org/ada> in the default graph
```

A path such as `( :boss :name )` gives the names of all of them. In a constraint, such as `sh:values` or `sh:expression`, the
same failure is no violation: `check` writes no report, and ends with status 2 and a message with the node. A normal run goes
on without the shapes, and says so in a warning.

`sparql:coalesce`, `sparql:if`, `sparql:logical-and` and `sparql:logical-or` can have a result although an argument has
none. This gives a person the full name, or else one that is made of two parts, or else `"unknown"`:

```turtle
sh:values [ sparql:coalesce (
    [ shnex:pathValues :fullName ]
    [ sparql:concat ( [ shnex:pathValues :first ] " " [ shnex:pathValues :last ] ) ]
    "unknown"
) ]
```

| Function | What it does with an argument that fails, that gives no node, or that gives several |
| --- | --- |
| `sparql:coalesce` | Goes on to the next one |
| `sparql:if` | Ignores it, if it is the branch that is not used |
| `sparql:logical-and` | Is `false` if the other one is |
| `sparql:logical-or` | Is `true` if the other one is |

In all other cases the function itself fails. A person with two full names gets the made one here, so check with
`sh:maxCount` if there can be only one.

Each `sparql:uuid`, `sparql:struuid` and `sparql:bnode` without an argument makes one new term for each focus node, and in
`sh:expression` for each value. All subjects of a triple rule get the same one. A check has only `sparql:bnode` of these three.

Other expressions are [refused](#what-is-refused), such as `shnex:orderBy` and `shnex:filterShape`.
So is one that the standard says must always fail, such as a path that starts from two nodes.

#### Functions of your own

A function gives an expression a name, so that shapes and rules can share it. Its body is the value of
`sh:bodyExpression`, and `shnex:arg` stands for an argument. There are two kinds. This one takes a list:

```turtle
@prefix sparql: <http://www.w3.org/ns/sparql#> .

:area a sh:ListParameterExpressionFunction ;
    sh:bodyExpression [ sparql:multiply ( [ shnex:arg 0 ] [ shnex:arg 1 ] ) ] .

:RoomShape sh:targetClass :Room ;
    sh:property [
        sh:path :area ;
        sh:values [ :area ( [ shnex:pathValues :width ] [ shnex:pathValues :depth ] ) ] ;
    ] .
```

The other kind has named parameters. The key parameter says which function an expression calls:

```turtle
:Total a sh:NamedParameterExpressionFunction ;
    sh:parameter [ sh:path :total ; sh:keyParameter true ] ;
    sh:bodyExpression [ shnex:count [ shnex:arg :total ] ] .

:TeamShape sh:targetClass :Team ;
    sh:property [ sh:path :size ; sh:values [ :total [ shnex:pathValues :member ] ] ] .
```

| | With a list | With named parameters |
| --- | --- | --- |
| An argument is | One node, which is calculated once. Several nodes [end the run](#triple-rules). | An expression, which can give any number of nodes |
| If an argument gives nothing | There is no result | `shnex:arg` gives nothing, and the body goes on |
| The result is | One node at most. Several nodes end the run. | All nodes of the body |
| An argument can use `[ shnex:var "value" ]` | Yes | No, it gives nothing there |

The focus node of the body is that of the caller. A list function can also be called with one node instead of a list, and
`()` means no arguments. An argument that the body does not use still counts: without a node there is no result.

**Functions can call each other, but none can lead back to itself.** Such a circle is an error that names all functions
on the way. A chain of calls can be up to 64 deep, and `shnex:arg` in an argument for a named
parameter gives nothing, as the standard says, also inside of another function.

A function that an expression calls has to be well-formed. One that nothing calls gives a
[note](#notes-in-the-report). So does a function of SHACL or SPARQL that somebody defines again, which keeps its meaning. A
function without a body is only documentation. Two functions cannot have the same key parameter.
The constraints and default values of parameters are documentation, too.

A body with a query, `sh:select` or `sh:sparqlExpr`, is refused for now, and queries cannot call these functions yet.

#### Paths in rules

A path in a query can repeat a property. This rule gives each person all descendants:

```turtle
:PersonShape sh:targetClass :Person ;
    sh:rule [
        a sh:SPARQLRule ;
        sh:construct "CONSTRUCT { $this :descendant ?d } WHERE { $this :child+ ?d }" ;
    ] .
```

| Path | Where it leads |
| --- | --- |
| `:child*`, `:child+`, `:child?` | Any number of steps, at least one, or at most one. Each node comes once, also if several ways lead there. A cycle in the data is no problem. |
| `:child/:name`, `^:child` | One step after the other, and a step backwards |
| `:son\|:daughter`, `!:child` | A step with one of several properties, or with any other property |

`*` and `?` also lead from a node to itself. A variable stands for a subject or object of the graph, and `$this` and the
parameters of a rule template are variables too. So `$this :child* ?d` gives nothing for a target node that no statement has.
A term that the query names at an end of the path leads to itself, even if no statement has it. In a sequence such as `:child*/:friend?` that
is not so, as there is a variable between its steps.

Inside `*`, `+` and `?` everything can be combined, as in `(:son|^:father)+`. Outside of them, a query with `|` or `!` is
fast if it has different properties in one direction. Others, such as `:child|^:parent`, [take more
time](#queries-that-take-more-time), and are refused in a triple rule. There, `sh:zeroOrMorePath`
and `sh:oneOrMorePath` work the same way.

**A path starts at an end that has a value.** So `$this :child+ ?d` for one target node reads only the descendants
of that node. If neither end has a value, as in `?a :child+ ?b`, the run finds all pairs of the whole graph, and on a long
chain these are many. Each round leads one step further, so a chain of 10,000 nodes needs 10,000 rounds, and
`--max-rounds` counts them. A tree needs only as many as it is deep.

#### Values that cannot be calculated

`BIND` can fail for some solutions, for example if it adds one to a text. As SPARQL says, the solution then goes on without the
value, and only the triples that need it are left out:

```turtle
:ItemShape sh:targetClass :Item ;
    sh:rule [
        a sh:SPARQLRule ;
        sh:construct """CONSTRUCT { $this a :Checked ; :total ?total }
            WHERE { $this :price ?p ; :amount ?n BIND (?p * ?n AS ?total) }""" ;
    ] .
```

An item with the price `"unknown"` is `:Checked`, and has no `:total`. With `FILTER (BOUND(?total))` in the query it would
get neither. `BOUND` and `COALESCE` can also be used to give such an item something else.

A variable of the template that nothing in the query can give a value is most often a spelling mistake. The rule runs
without the triples that need it, and the command says which one it is:

```text
rule <https://example.org/NameRule>: ?nmae is in the template, but no pattern gives it a value, so its triple is never made
```

With more than about four such variables, or if a value can be missing inside a `SELECT`, such as the `SUM` of texts, the query
[takes more time](#queries-that-take-more-time), unless every triple needs the value or a `FILTER` tests it.

#### Queries that take more time

A query with one of these parts works, and can make its `sh:layer` much slower:

- `OPTIONAL`, `UNION` and `VALUES`
- `MINUS`, in a rule without a shape
- `ORDER BY`, `LIMIT`, `OFFSET` and `HAVING`
- `FILTER EXISTS`, and a `FILTER NOT EXISTS` with more than patterns and `FILTER`
- `GRAPH <urn:graph:base>`, unless it is around the whole pattern or around that of a `FILTER NOT EXISTS`
- a `SELECT` inside of the query, unless it is `DISTINCT` or has a `COUNT` or the like, and the aggregates `AVG`, `SAMPLE` and `GROUP_CONCAT`
- the paths and the missing values that the sections before this one send here

This rule keeps the three lowest offers of each product:

```turtle
:ProductShape sh:targetClass :Product ;
    sh:rule [
        a sh:SPARQLRule ;
        sh:construct """CONSTRUCT { $this :goodOffer ?offer }
            WHERE { ?offer :product $this ; :price ?p } ORDER BY ?p LIMIT 3""" ;
    ] .
```

**Why a run is slow.** Most rules read only the facts that are new since they last ran. A query with one of these parts is
evaluated from the start in every round, over all facts and all target nodes. That is no problem if the layer needs few
rounds. It is one in a rule that uses its own results step by step: along a chain of 10,000 nodes, an `OPTIONAL` made a run take
113 seconds instead of 3.
The other rules of its layer still read only what is new, but they [wait for each other](#the-order-of-rules-in-shacl), as
the order counts then.

What helps:

- **Write a rule that uses its own results without these parts**: two rules in place of a `UNION`, or a second rule for
  what an `OPTIONAL` adds.
- **Give the slow rule a higher `sh:layer`** than the rules that it does not have to feed. Beside 20 ordinary rules, a rule with an
  `OPTIONAL` made a run take 6.9 seconds instead of 1.1, and 1.7 in a layer of its own. `sh:order` does not help, as
  the rules of a layer still wait for each other.

`LIMIT` without a complete `ORDER BY` always leaves the same solutions for the same facts, and another engine can
leave others. `$this` and the parameters of a template [have their value everywhere](#sparql-in-shapes), also if an
inner `SELECT` leaves them out. In a query of a shape, `MINUS` cannot be used, nor can `VALUES` or `AS` give `$this` a value; the standard forbids both.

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
also a class stands for the shapes of its superclasses, too. A result counts if its
[severity](#severities) does. A rule without a shape has no target nodes, so a condition changes nothing there.

**A condition has to be described.** If it names a shape about which the shapes graph says nothing, no rule runs. By the standard every
node conforms to such a shape, so a wrong name would let the rule run for all of its nodes. This is on purpose, and differs
from the standard.

#### Facts that are not in the result

Some facts are only there to help the rules. The output, the counts and the findings do not have them.

**A shape can say how to calculate a property**, with `sh:values`, or with `sh:defaultValue` if there is no other
value. A rule that needs these values names the property with `sh:expectedPredicate`:

```turtle
@prefix sparql: <http://www.w3.org/ns/sparql#> .

:RectangleShape sh:targetClass :Rectangle ;
    sh:property [
        sh:path :area ;
        sh:values [ sparql:multiply ( [ shnex:pathValues :width ] [ shnex:pathValues :height ] ) ] ;
    ] ;
    sh:rule [
        a sh:SPARQLRule ;
        sh:expectedPredicate :area ;
        sh:construct "CONSTRUCT { $this a :SmallRectangle } WHERE { $this :area ?a FILTER (?a < 100) }" ;
    ] .
```

The values are calculated once, when the `sh:layer` of the rule starts, and all rules of that layer see them. After the
layer they are gone, unless a rule inferred the same fact.

The same shapes also [check data](#values-that-a-shape-calculates).

**A rule can mark a fact as temporary**, with a reifier that has `sh:tempTriple true`:

```sparql
CONSTRUCT {
  ?x :step ?y .
  _:r rdf:reifies <<( ?x :step ?y )>> ; sh:tempTriple true .
} WHERE { ?x :knows ?y }
```

All rules of this and later layers see `:step`. At the end it is gone, with everything that rules said about its reifier.
A statement of the input is never temporary.

What a SHACL rule infers from such a fact stays. What `--rules` infers from it goes too, unless it also follows
from facts that stay. If `owl:sameAs` or another rule for equal terms joins two terms only because of such a fact,
the run ends with an error, as this is not supported yet.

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
refused if there is none. So it refuses `CONSTRUCT { $this a :Alone } WHERE { FILTER NOT EXISTS { $this :next* ?y } }`
with `sh:targetNode :a`, as its own result makes `:a` a node of the graph, from which `:next*` leads to itself; without `"SRL"` this rule runs.
Facts that RDFS or OWL 2 RL infers later can make a `NOT EXISTS` of a
SHACL rule wrong. That is a violation in the report, and the graph gets no conclusions of the SHACL rules,
[as with a rule file](sparql-rl.md#not-together-with-rdfs-and-owl-2-rl).

**A new blank node is made once** for a rule, a target node and a solution of its query, however often the
rule runs. The draft makes another one each time, so that such a rule never ends without `sh:runOnce`.
If an `OPTIONAL` finds a value only in a later round, that is another solution: it gets a second node, and the first one stays.

**Some rules never end.** A rule that makes new target nodes for itself never does, and neither does one that counts its own results:

```turtle
:CountRule a sh:SPARQLRule ;
    sh:construct "CONSTRUCT { ?x :size ?n } WHERE { SELECT ?x (COUNT(*) AS ?n) { ?x ?p ?y } GROUP BY ?x }" .
```

Each new `:size` is one more statement about `?x`, so there is a new number again. The command warns about such rules before they run:

```text
rule <https://example.org/CountRule> can give itself new values again and again, so the run may not end; --max-rounds limits it
```

If several rules do this together, one warning names them all. To repair it, name the properties to count, add
`FILTER (?p != :size)`, or give the rule `sh:runOnce true`.

A rule that counts with integers up to a limit, such as `BIND (?n + 1 AS ?m)` with `FILTER (?n < 10)`, has an
end and gives no warning. The same holds for `?n - 1` with `?n > 0`, and for a limit of `?m`.

It is a warning and no error, as other rules can have an end too: a sum along a tree stops at its root, and
`?n * 2` stops with `FILTER (?n < 10)`. With `--max-rounds` it is only in the report, as a [note](#notes-in-the-report).

No warning does not mean that there is an end. These are not checked:

- [queries that take more time](#queries-that-take-more-time)
- circles that lead through RDFS, OWL 2 RL or N3 rules, or through values that shapes calculate
- terms inside a triple term, which a rule can put into another one again and again
- a layer with so many rules that the check itself would take long

**`NOW()` is one time for the whole run**, so every rule and every solution has the same value. That is also so in
queries of shapes. `BNODE("x")` gives one new blank node for each text and solution.
Expressions that follow each other are for the same solutions, and so are those of a `SELECT` without groups and the end of its
pattern. A pattern in between makes other solutions, also if it gives no variable a value. So
`BIND(BNODE("x") AS ?a) $this ex:p ?y BIND(BNODE("x") AS ?b)` makes one node for `?a`, and another one for each value of `?y`.

#### What is refused

**All rules run or none.** If one of them needs something else, no SHACL rule runs. That is so for
other node expressions, such as `shnex:orderBy`, and in queries for `GRAPH`, unless it is `GRAPH <urn:graph:base>`,
for `SERVICE` and `RAND`, for `UUID` and `STRUUID` in a [query that takes more
time](#queries-that-take-more-time), for functions that are not part of SPARQL, also [your own](#functions-of-your-own), and
for more than about 30 variables together. If only some uses of a property are refused, the message says which. A run with `--shapes`, or a `check`
that asks for the rules, ends with status 2. A normal run with such rules among its inputs writes its other
facts, and its report has one warning that names the rule. SHACL rules and an `.srl` file
do not run together, as nothing says which come first.

[How rules in SHACL run](design/shacl-rules.md) has the details, and [ADR 0026](adr/0026-shacl-inference-rules.md) the reasons.

### Statements that the rules do not use

The rules read a part of OWL. A run that checks data, with or without `check`, counts the
statements with a term of OWL that no selected rule reads:

```text
4 OWL statements are not used by the selected rules
  2 with owl:hasSelf
  1 with owl:TransitiveProperty, which --rules owl-relational reads
  1 with owl:imports; imported documents are not loaded
```

The report has one [note](#notes-in-the-report) for each term and graph, with the kind
`StatementWithoutEffect`. It never changes the exit status or `sh:conforms`, also not with
`--strict`. A maximum cardinality is counted if its value is not 0 or 1, as no rule reads
other values. How the number is written makes no difference, but `"1"^^xsd:double` is another
number than 1 unless `--numeric-identity exact-number` is given. Declarations, ontology headers and annotations are not counted.

A misspelled term, such as `owl:transitiveProperty`, is counted as well. A report without
such notes does not mean that every statement had an effect: a rule can read a term, but
not where the statement has it, such as `owl:someValuesFrom` in a superclass.

`--quiet` leaves out the lines on stderr.
[Checks and findings](design/findings.md#statements-that-the-rules-do-not-use) has the details.

### Notes in the report

The report also says what a check did not do: statements that no rule uses, files that are not loaded, and terms of
SHACL that have no effect where they are. It also warns if the metadata of the run holds personal data, such as
an account name in a path; stderr has a line about that, also with `--quiet`. These are notes. They are no mistakes in your data, so they are not among the
results, have no severity, and change neither `sh:conforms` nor the exit status.

If a shape refers to another one, and nothing is stated about that one, a note names both. The name may be
misspelled, or the shapes import a vocabulary that you have to add. Such a value of `sh:property` ends the run with
an error once a node has to be checked with the shape. Other references are to a shape that every node conforms to, as
SHACL says. [How shapes are checked](design/shacl-validation.md#shapes-that-nobody-describes) has the details.

A note is an `ekg-data-quality:Note` of the
[Data Quality Ontology](https://github.com/EKGF/ekg-ontologies/blob/main/docs/data-quality.md), and
`ekg-data-quality:note` leads to it from the report. This query lists them:

```sparql
PREFIX sh: <http://www.w3.org/ns/shacl#>
PREFIX ekg-data-quality: <https://ekgf.org/ontology/data-quality#>
SELECT ?about ?message WHERE {
  GRAPH ?run {
    ?report ekg-data-quality:note ?note .
    ?note sh:focusNode ?about ; sh:resultMessage ?message .
  }
}
```

[ADR 0028](adr/0028-shacl-reports.md) has the reasons.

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
[the design page](design/equality.md#equal-values) the details.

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
[The design page](design/equality.md#equalities-that-cannot-be) has the details.

## The RDFS closure

```sh
inference-engine schema.ttl facts.ttl -o closed.nq
```

Your data together with everything that follows from it is called the closure. Each graph gets its own.

The output leaves out what is true in every graph, such as `rdf:type rdf:type rdf:Property`. It also
leaves out blank nodes with labels such as `_:rdfs…`, which the standard requires as members of some
classes. The rules still use both. Use `--include-axioms` to see them.

Every [supported XSD datatype](numeric-datatypes.md), `rdf:JSON` and
`rdf:XMLLiteral` are recognized. To leave some out, name each by its `xsd:` or
`rdf:` name or its full IRI, or use `all`:

```sh
inference-engine --ignore-datatype xsd:date --ignore-datatype xsd:gYear facts.ttl
inference-engine --ignore-datatype all facts.ttl
```

Literals with an ignored or unknown datatype stay as they are and are not checked. You cannot ignore
`xsd:string`, `rdf:langString` and `rdf:dirLangString`. [ADR 0014](adr/0014-command-line-defaults.md)
has the reasons for the defaults.

### Datatype errors

Errors in your data do not stop the run. A literal such as `"abc"^^xsd:integer` stays in the output, but
it has no value, so nothing follows from its value. Everything else works as usual. The same goes for:

- a literal that does not fit the range of its property,
- something that is in two datatypes that share no values,
- wrong statements about the datatypes themselves.

[Datatype errors](design/datatype-errors.md) says for each case which facts you get and which you do not.

Each error is one result in the [validation report](#metadata-about-the-run) at
the end of the output, and stderr shows the number of errors of each kind. The
exit status is 0, so pipes keep working. Use [`check`](#check-data-without-writing-facts)
to fail with a report of every error, or `--strict` to stop with status 1 at the first. Add `--buffer-output` if you do not
want an incomplete output on stdout in that case.

### What the output cannot have

Three kinds of facts are left out:

- RDFS has facts about `rdf:_1`, `rdf:_2` and so on, without end. With `--include-axioms` you get those
  for `rdf:_1` and for the ones in your data.
- That a triple term is an `rdfs:Proposition`. RDF does not allow a triple term as a subject.
- Facts that you only find by trying each value of a small datatype, such as `xsd:byte`. The same goes for
  contradictions of this kind. The command prints a note if this can matter for your data.

[RDFS closure](design/rdfs-closure.md) has the exact definition.

## Read files or stdin

You can mix Turtle (`.ttl`), TriG (`.trig`), N-Triples (`.nt`) and N-Quads (`.nq`).
The extension of a file says which format it has. `--input-format` overrides that.

A relative IRI such as `<#me>` needs a base. If a Turtle or TriG file does not set its own, the base is
`file:///` with the name of the file. So `<#me>` in `r.ttl` becomes `<file:///r.ttl#me>`:

- **Your folders stay private.** The IRI never has your home folder, your account name or the folders that
  all inputs share.
- **Several folders.** If the inputs are in different folders, the IRI has the part of the path that
  differs. To avoid this, run each file by itself or give it an `@base`.
- **Nothing in common.** Inputs in different home folders, or different folders at the top of the disk,
  get a number, in the order of the command line. `/tmp/x/a.ttl` and `/Users/alice/r.ttl` become
  `file:///1/a.ttl` and `file:///2/r.ttl`.
- **Your own base.** `--base <IRI>` replaces `file:///`. It must end with `/`. For stdin it is the whole
  base. Without it, stdin has none.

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

Stdin is N-Quads, which includes N-Triples. For Turtle or TriG on stdin, add `--input-format ttl` or
`--input-format trig`. The command does not guess. Use `-` only once. Folders, gzip files and other RDF
formats do not work yet.

A file, or stdin, can start with a UTF-8 byte order mark, which is skipped. Anywhere else between statements
it is an error.

A blank node belongs to its own file: `_:a` in two files is two different nodes. The output can have other
labels for them, and the facts can come out in any order.

Literals stay as you wrote them. `"+01"^^xsd:integer` and `"1"^^xsd:integer` are two different terms that
[have the same value](#equal-terms).

All formats are read as RDF 1.2, also if a file announces another version. The parsers are
`rdf-line-codec` and `rdf-turtle-codec`.

## Named graphs

Turtle and N-Triples files all go into the default graph, so you can keep a schema and its data in
separate files.

Each named graph is worked out by itself. A fact in one graph has no effect in another, and a new fact is
in the graph that it follows from. The default graph is separate too. The command never combines graphs by
itself.

## Choose the output

The output on stdout is N-Quads. Use `--output-format nt` for a tool that only reads N-Triples. Counts,
notes and errors go to stderr, so you can pipe stdout into another tool.

```sh
inference-engine --rules rdfs-subclass schema.ttl facts.ttl -o expanded.nq
inference-engine --rules rdfs-subclass schema.ttl facts.ttl --emit inferred -o inferred.nt
inference-engine --rules rdfs-subclass data.trig --output-format trig
```

`--emit all` writes everything, and is the default. `--emit inferred` writes only new facts, and
`--emit asserted` only your own. Each fact is in a graph once. A fact that you stated and that also
follows counts as yours.

The extension of the output file says which format to write, or use `--output-format nt|nq|ttl|trig`.
Turtle is written one fact per line, without prefixes. N-Triples and Turtle have no named graphs. If your
result has them, the command stops with an error. Use N-Quads or TriG instead.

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

The validation report has a note if the metadata that the run writes holds a
local account name in a path, the host name, an e-mail address or a credential
in a URL. The note names the kind, never the value.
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
[Run metadata](design/run-metadata.md) defines every term and identifier.

## Facts that RDF cannot write

Some conclusions are true but not valid RDF, such as "`5` is an integer", which would have a literal as
its subject. The rules of RDFS and OWL use them, as other facts can follow from them. They are not in the
output, and stderr says how many there were, unless you use `--quiet`. Your own rules, in SPARQL 1.2 RL or
in SHACL, neither see nor make them.

## Direct or buffered output

The command writes as soon as it can. Your own facts come out while it still reads the input. The new
facts need the complete input, and come out in rounds. If your data has names that can be
[equal](equal-terms.md), the new facts of a graph come out together at the end, because a later round can
still change the name they are written with. If the next program in the pipe is slow, the command waits
for it. The order of the facts can be different each time.

```sh
cat facts.nt | inference-engine | another-rdf-tool
cat facts.nt | inference-engine --output-format nt > expanded.nt
```

If something goes wrong, the exit status is not 0. A file that you name with `-o` or `--metadata-output` then
still has its old content, or is not there if it is new. On stdout, a part of the result can already have come out.
In a pipe, most shells only report the status of the last command. Turn on `pipefail` to see an error of an
earlier one.

| Option | A file of `-o` or `--metadata-output` | Stdout, a pipe or a device |
| --- | --- | --- |
| None | Changes when the result is complete | Gets the result while the command works |
| `--buffer-output` | The same | Gets the result when it is complete |
| `--direct-output` | Is emptied at the start and filled while the command works | Gets the result while the command works |

```sh
inference-engine schema.ttl facts.ttl -o expanded.nq
cat facts.nt | inference-engine --buffer-output | another-rdf-tool
```

Use `-o` and not `>` to keep an old result when something fails, because the shell empties the file before the
command starts. The output cannot be one of the input files. With `--buffer-output`, an error while the finished
result is copied to stdout can still leave a part of it.

Use `--direct-output` to read the file while the command works, or if the disk has no room for the old and the new
result together.

### How a file is replaced

The new result is kept in the folder of the output and takes space there, though `ls` does not show it. If the
command is stopped, also with `kill -9`, the system removes it. When all outputs are complete, each replaces its old file in
one step, except in the cases below.

Some systems cannot keep a file without a name: Windows, the own file layer of a container, and disks such as
exFAT. There the result has a name such as `.expanded.nq.a1B2c3.partial` from the start. Such a file can stay after an
interruption, and you can delete it. On macOS, an interruption right at the start can leave a copy of the old file that
ends in `.old`.

**In some cases the result is copied into the old file instead**, so that nobody gets more
rights to it than before. That happens at the end too, but a full disk or an interruption during that copy leaves an
incomplete file. The complete result is then beside it, in a file such as
`.expanded.nq.a1B2c3.partial`, and in the scratch folder if the folder of the output takes no new files. An error message
names that file. The result is copied if:

- the file has other names (hard links), so that all of them get the new content,
- its owner or group cannot be kept,
- it is on Windows, where every existing file is copied into and keeps its access control list,
- it has an access control list or other extra attributes that a new file would not get (on Linux), or it is on a
  disk of macOS that cannot clone files, such as HFS+ or exFAT,
- on macOS, you may write the file but not read it, or its access control list does not let you delete it,
- the system does not allow the replacement. Examples are a folder that takes no new files, and a single file that is
  mounted into a container.

What else happens to the file:

- **Mode**: an existing file keeps its mode, and a new file gets the usual one. Until the result is complete,
  only you can read it.
- **Access control list** and other extra attributes: an existing file keeps them.
- **Symbolic link**: the link stays, and the file that it points to is replaced, or made if it is absent.

The command stops before it reads any data if you cannot write the file.

You get the same facts either way.

## Working storage and limits

The command keeps terms and facts in memory as long as its budget has room, and
moves them to scratch files when it has not. An input of any size runs without
options, as long as the disk has room. [Storage of a run](design/storage.md)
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

The command reads the input piece by piece: one line at a time for N-Triples and N-Quads, and 64 KiB at a
time for Turtle and TriG. It stops reading while the rest of the program catches up.

Two limits are always on, so that a single huge term cannot fill the memory:

| Option | Default | Limits |
| --- | --- | --- |
| `--max-term-bytes` | 16 MiB | One term, as text. For N-Triples and N-Quads, a line can be 16 times as long. |
| `--max-depth` | 64 | Nesting of triple terms. It can be set to 128 at most. |

In Turtle and TriG, `[ … ]` and `( … )` can be 10,000 levels deep.

The others are off until you set them:

| Option | Limits |
| --- | --- |
| `--max-input-bytes` | Bytes read from all inputs together. |
| `--max-document-bytes` | Bytes read from each input. |
| `--max-inferred` | Facts inferred in all graphs together. |
| `--max-rounds` | Rounds of each run of the rules. The `rdfs` profile can run its rules more than once for a graph. |
| `--max-steps` | Work steps of all graphs together, about one for each row that is looked at. The number of a run can differ a little with `--workers`, so leave some room. |
| `--max-scratch-bytes` | Size of all scratch files together. A run that fits in memory uses none. |
| `--max-output-bytes` | Bytes written to the output. |

A run that reaches a limit ends with an error. It never gives a shorter result as if that were all. If an
input is too long, the error has its name, the limit and the option. An input that has exactly as many bytes
as the limit is not too long.

`--quiet` turns off the counts and the notes, such as those about
[names that were combined](equal-terms.md#names-that-were-combined) and
[values with several spellings](equal-terms.md#values-that-are-written-in-several-ways). You still see
errors and problems in your data.
