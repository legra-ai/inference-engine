use super::{
    Pattern, Slot,
    join_test_support::{Control, Rows},
};
use crate::reasoning::{Limit, ReasoningError, joins::JoinCursor};
use std::num::NonZeroU64;

#[tokio::test]
async fn backtracking_keeps_one_shared_substitution_and_exact_ordered_premises() {
    let source = Rows([
        [1, 10, 2],
        [1, 10, 3],
        [2, 11, 4],
        [2, 11, 5],
        [3, 11, 6],
        [4, 12, 1],
        [5, 12, 7],
        [6, 12, 1],
    ]);
    let patterns = [
        Pattern([Slot::Variable(0), Slot::Constant(10), Slot::Variable(1)]),
        Pattern([Slot::Variable(1), Slot::Constant(11), Slot::Variable(2)]),
        Pattern([Slot::Variable(2), Slot::Constant(12), Slot::Variable(0)]),
    ];
    let mut rows = JoinCursor::new(&source, &patterns);
    let mut control = Control::new();
    let mut work = 0;
    let limit = NonZeroU64::new(7).unwrap();
    assert!(rows.next(&mut control, &mut work, limit).await.unwrap());
    assert_eq!(rows.bindings()[..3], [Some(1), Some(2), Some(4)]);
    assert_eq!(rows.premises::<3>(), [[1, 10, 2], [2, 11, 4], [4, 12, 1]]);
    assert!(rows.next(&mut control, &mut work, limit).await.unwrap());
    assert_eq!(rows.bindings()[..3], [Some(1), Some(3), Some(6)]);
    assert_eq!(rows.premises::<3>(), [[1, 10, 3], [3, 11, 6], [6, 12, 1]]);
    assert!(!rows.next(&mut control, &mut work, limit).await.unwrap());
    assert_eq!(
        work, 7,
        "an exact row budget can still exhaust every cursor"
    );
}

#[tokio::test]
async fn repeated_variables_are_a_binding_constraint_not_a_backend_probe_error() {
    let source = Rows([[8, 13, 9], [9, 13, 9]]);
    let patterns = [Pattern([
        Slot::Variable(0),
        Slot::Constant(13),
        Slot::Variable(0),
    ])];
    let mut rows = JoinCursor::new(&source, &patterns);
    let mut control = Control::new();
    let mut work = 0;
    let limit = NonZeroU64::new(2).unwrap();
    assert!(rows.next(&mut control, &mut work, limit).await.unwrap());
    assert_eq!(rows.bindings()[0], Some(9));
    assert_eq!(rows.premises::<1>(), [[9, 13, 9]]);
    assert!(!rows.next(&mut control, &mut work, limit).await.unwrap());
    assert_eq!(
        work, 2,
        "rejected repeated-variable candidates consume work"
    );
}

#[tokio::test]
async fn an_existing_work_prefix_cannot_reset_or_bypass_the_shared_budget() {
    for prefix in [1, 2] {
        let source = Rows([[1, 10, 2]]);
        let patterns = [Pattern([
            Slot::Variable(0),
            Slot::Constant(10),
            Slot::Variable(1),
        ])];
        let mut rows = JoinCursor::new(&source, &patterns);
        let mut work = prefix;
        assert!(matches!(
            rows.next(&mut Control::new(), &mut work, NonZeroU64::new(1).unwrap())
                .await,
            Err(ReasoningError::LimitExceeded(Limit::Matches))
        ));
        assert_eq!(work, prefix);
    }
}
