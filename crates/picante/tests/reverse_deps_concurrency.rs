//! Concurrent updates of the reverse dependency graph.

use picante::{Dep, DynKey, Key, QueryKindId, Runtime};
use std::sync::{Arc, Barrier};

const THREADS: usize = 8;
const ROUNDS: usize = 2_000;

/// Queries sharing one input repeatedly add and drop their edge to it from
/// different threads. Emptying the input's dependent set must never discard an
/// edge another thread has just added.
#[test]
fn concurrent_edge_updates_on_one_input_keep_every_final_edge() {
    let runtime = Arc::new(Runtime::new());
    let input = Dep {
        kind: QueryKindId(1),
        key: Key::from_bytes(b"shared".to_vec()),
    };
    let barrier = Arc::new(Barrier::new(THREADS));

    let handles: Vec<_> = (0..THREADS)
        .map(|t| {
            let runtime = runtime.clone();
            let input = input.clone();
            let barrier = barrier.clone();
            std::thread::spawn(move || {
                let query = DynKey {
                    kind: QueryKindId(2),
                    key: Key::from_bytes((t as u64).to_le_bytes().to_vec()),
                };
                let with_input: Arc<[Dep]> = Arc::from(vec![input]);
                let without_input: Arc<[Dep]> = Arc::from(Vec::new());
                barrier.wait();
                for _ in 0..ROUNDS {
                    runtime.update_query_deps(query.clone(), with_input.clone());
                    runtime.update_query_deps(query.clone(), without_input.clone());
                }
                runtime.update_query_deps(query, with_input);
            })
        })
        .collect();
    for handle in handles {
        handle.join().unwrap();
    }

    let reverse = runtime.reverse_deps_snapshot();
    let input_key = DynKey {
        kind: input.kind,
        key: input.key,
    };
    let dependents = reverse.get(&input_key).map(Vec::len).unwrap_or(0);
    assert_eq!(dependents, THREADS);
}

/// Dropping a query's last edge to an input removes the input's entry.
#[test]
fn removing_last_dependent_removes_reverse_entry() {
    let runtime = Runtime::new();
    let input = Dep {
        kind: QueryKindId(1),
        key: Key::from_bytes(b"input".to_vec()),
    };
    let query = DynKey {
        kind: QueryKindId(2),
        key: Key::from_bytes(b"query".to_vec()),
    };

    runtime.update_query_deps(query.clone(), Arc::from(vec![input]));
    assert_eq!(runtime.reverse_deps_snapshot().len(), 1);

    runtime.update_query_deps(query, Arc::from(Vec::new()));
    assert!(runtime.reverse_deps_snapshot().is_empty());
}
