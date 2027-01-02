---
title: Values of datatypes
permalink: /numeric-datatypes/
parent: Rust library
nav_order: 7
grapharch:
  subject: urn:inference-engine:docs:numeric-datatypes
---
# Values of datatypes

`"+001"^^xsd:integer` and `"1.00"^^xsd:decimal` are two different terms in RDF, but they are the same number. The
Rust library can take that into account when you ask whether a graph follows from another. This page is about that
part of the library. The [command](cli.md#equal-terms) compares values by itself.

You choose which datatypes count, from the 41 in `rdf_reasoning::RdfSelectedDatatype::ALL`: all of XSD 1.1 that
RDF 1.2 names, `rdf:XMLLiteral` and `rdf:JSON`. Many names in the API start with "Numeric", but they work for all
41. If you do not choose a datatype, its literals are only equal if they are written in the same way.

The literals themselves never change. Your data keeps `"+001"`.

## Which values are the same

Values are exact, as XSD 1.1 defines them.

**Numbers**

- `xsd:byte`, `xsd:int`, `xsd:integer`, `xsd:decimal` and the others of that family share their numbers. So
  `"01"^^xsd:byte` is `"1"^^xsd:integer`, and `"+003"^^xsd:int` is `"3.00"^^xsd:decimal`.
- `xsd:float`, `xsd:double` and `xsd:decimal` do not share any. `1` is a different value in each.
- A float or double is rounded to the nearest number it can have. So `"16777206.5"` and `"16777205.5"` are the same
  float, and `"16777207.5"` is another one. A number that is too large, such as `"1E400"`, is infinity.
- `0` and `-0` are different floats. `NaN` is the same as `NaN`. `INF`, `+INF` and `-INF` are valid.

**Dates and times**

- A time zone is part of the value. `12:00:00Z` and `13:00:00+01:00` are the same moment, but two values. A time with
  a zone is never the same as one without.
- As part of an `xsd:dateTime`, `24:00:00` is midnight of the next day. As an `xsd:time` it is `00:00:00`.
- `P1Y` is `P12M`, but `P1M` is not `P30D`. An `xsd:yearMonthDuration` and an `xsd:dayTimeDuration` are only the same if
  both are zero.

**Text and other values**

- `"a"^^xsd:token` is `"a"^^xsd:NCName`. It is also the plain text `"a"`, if you chose a datatype that comes from
  `xsd:string`.
- An `xsd:anyURI` is not a text, and an `xsd:boolean` is not a number. `xsd:hexBinary` and `xsd:base64Binary` never
  have the same value.
- In `rdf:JSON` the order of the members of an object does not matter. `0` and `-0` are different.
- In `rdf:XMLLiteral`, `<a b='1' c='2'/>` is `<a c='2' b='1'></a>`.

**Wrong values**: `"128"^^xsd:byte`, `"2001-02-29"^^xsd:date`, `" 3 "^^xsd:int` (no spaces allowed), an
`xsd:dateTimeStamp` without a time zone, and `"<"^^rdf:XMLLiteral` have no value at all.

## Which function to use

| You want to | Use | Possible answers |
| --- | --- | --- |
| Prove that a graph follows | `NumericProofSearch::check` | `Proved`, or `Unsupported` if it found no proof. That does not mean no. |
| Find out that it does not follow | `Rdfs12FragmentEntailment::check_numeric` | `NotEntailed`, for the graphs that [this page](rdfs-ground.md) describes |
| Find out whether your data has a contradiction | `Rdfs12SchemaEntailment::check_numeric_consistency` | `Consistent`, `Inconsistent` or `Unsupported` |
| Prepare data that the one above does not support | `Rdfs12NumericSource` | `Prepared` or `Conflicting` |
| Add the types of literals | `NumericLiteralTyper` | New facts |
| Find something in two datatypes that share no values | `NumericDatatypeConflictChecker` | Each problem, with the two facts |

All of them take a `LiteralRuleSelection` with your datatypes, or a list such as `&[RdfSelectedDatatype]`. Add one
with `LiteralRuleSelection::with`. A datatype that appears in your data is never turned on by itself.

If you check RDFS, also do [source preparation](rdfs-source.md) and check for contradictions. From data with a
contradiction, everything follows.

### Say that a graph does not follow

`check_numeric` allows literals of the datatypes that you chose as the object of a triple. For example,
`"0"^^xsd:float` does not give you `"-0"^^xsd:float`. The answer is `Unsupported` for all other literals, and for
literals inside a triple term. A literal with a wrong value gives `IllTypedLiteral`, and never a "no".

### Find contradictions

`check_numeric_consistency` works for the graphs that [this page](rdfs-schema.md) describes. They can also have
`rdfs:subClassOf` between two of the datatypes that you chose, if all values of the first are values of the second, such as from
`xsd:byte` to `xsd:integer`. If a domain
or range is one of these datatypes, the answer is `Unsupported`. `Rdfs12SchemaEntailment::run_selected`, which decides
whether a graph follows from another, takes those too.

`Rdfs12NumericSource` takes more graphs, but says less. It finds, for example, a text where the range is
`xsd:integer`, or a decimal where the range is `xsd:float`. `Prepared` means that it found no such problem. There can
still be others. For example, it does not see that `1.5` is wrong where the range is `xsd:integer`. Give it only your
own facts and an empty place for the new ones. Add the [context for a question](rdfs-context.md) afterwards.

## Memory, limits and errors

- Your data is read as a stream and must not change during the call. Two values at most are in memory at once, and one
  value can be 1 MiB at most.
- You set limits for the steps and for the bytes of all literals together. A literal that is read twice counts twice.
- A value is only used if it was read to the end. A failed read, a wrong value that you did not expect, a cancelled call
  and a limit are errors. Then there is no answer.
- Your storage needs its own limits for memory.
- Choose yourself which graphs belong to the question: one, or several together.

[Literal values](design/numeric-values.md) explains the design. The tests are in
`tests/xsd_datatype_entailment.rs` and `tests/numeric_entailment_disk.rs`.

## Not there yet

The library cannot always say that a graph does not follow if values matter. The command uses its own way to work with
datatypes, which finds all facts and does not answer single questions.
