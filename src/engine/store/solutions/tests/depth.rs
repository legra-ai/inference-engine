use super::{Data, node, prepared, triples, variables};
use crate::{
    engine::Settings,
    sparql_syntax::{SyntaxLimits, query::Prebound},
};

/// Groups in groups do not need more and more of a stack, which would end the whole process.
#[test]
fn groups_can_be_nested_as_deep_as_a_text_allows() {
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
    });
}
