use super::{Data, node, prepared, read, triples, variables};
use crate::{
    engine::Settings,
    sparql_syntax::{SyntaxLimits, query::Prebound},
};

/// Groups in groups, and paths in paths, do not need more and more of a stack, which would end the
/// whole process.
#[test]
fn groups_and_paths_can_be_nested_as_deep_as_a_text_allows() {
    let mut runtime = tokio::runtime::Builder::new_multi_thread();
    let runtime = runtime.worker_threads(2).enable_all().build().unwrap();
    runtime.block_on(async {
        let prebound = Prebound {
            columns: variables(&["this"]),
            ..Prebound::default()
        };
        let data = Data::load(Settings::default(), &triples(":a :p :b .")).await;
        for (begin, end) in [
            ("$this :p ?v FILTER NOT EXISTS {", "}"),
            ("$this :p ?v OPTIONAL {", "}"),
            ("{", "} UNION { $this :p ?v }"),
        ] {
            // An `EXISTS` counts as two levels.
            let depth = SyntaxLimits::MAX_NESTING / 2 - 1;
            let (begin, end) = (begin.repeat(depth), end.repeat(depth));
            let plan = prepared(&format!("ASK {{ {begin} $this :p ?v {end} }}"), &prebound);
            let plan = plan.unwrap();
            data.ask(&plan, 1, &[vec![node(":a")]]).await;
        }
        for (begin, end) in [
            ("(", ")*"),
            ("(", ")?"),
            ("(", "|:q)"),
            ("(", "/:q)*"),
            ("(:q|", ")*"),
            ("(^(:q/", "))?"),
        ] {
            let nested = (1..=SyntaxLimits::MAX_NESTING).rev().find_map(|depth| {
                let (begin, end) = (begin.repeat(depth), end.repeat(depth));
                let query = format!("ASK {{ $this {begin}:p{end} ?v }}");
                read(&query, &prebound).ok().map(|_| (depth, query))
            });
            let (depth, query) = nested.expect("some depth can be read");
            assert!(depth * begin.matches('(').count() > SyntaxLimits::MAX_NESTING - 4);
            let plan = prepared(&query, &prebound).unwrap();
            data.ask(&plan, 1, &[vec![node(":a")]]).await;
        }
    });
}
