//! Memory footprint of the reverse dependency graph.
//!
//! Kept in its own test binary with a single test so the counting allocator
//! only sees this test's allocations.

use picante::{Dep, DynKey, Key, QueryKindId, Runtime};
use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::Arc;
use std::sync::atomic::{AtomicIsize, Ordering};

struct Counting;

static LIVE_BYTES: AtomicIsize = AtomicIsize::new(0);

unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        LIVE_BYTES.fetch_add(layout.size() as isize, Ordering::Relaxed);
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        LIVE_BYTES.fetch_sub(layout.size() as isize, Ordering::Relaxed);
        unsafe { System.dealloc(ptr, layout) }
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        LIVE_BYTES.fetch_add(
            new_size as isize - layout.size() as isize,
            Ordering::Relaxed,
        );
        unsafe { System.realloc(ptr, layout, new_size) }
    }
}

#[global_allocator]
static GLOBAL: Counting = Counting;

const INPUTS: usize = 10_000;

fn input_key(i: usize) -> Key {
    Key::from_bytes((i as u64).to_le_bytes().to_vec())
}

/// Many inputs that each have a single dependent must not each pay for a
/// sharded concurrent set.
#[test]
fn reverse_dep_per_input_with_one_dependent_stays_small() {
    let runtime = Runtime::new();
    let input_kind = QueryKindId(1);
    let query_kind = QueryKindId(2);

    // Keys and dependency lists are built before measuring so only the graph's
    // own allocations are counted.
    let edges: Vec<(DynKey, Arc<[Dep]>)> = (0..INPUTS)
        .map(|i| {
            let query = DynKey {
                kind: query_kind,
                key: input_key(i),
            };
            let deps: Arc<[Dep]> = Arc::from(vec![Dep {
                kind: input_kind,
                key: input_key(i),
            }]);
            (query, deps)
        })
        .collect();

    let before_graph = LIVE_BYTES.load(Ordering::Relaxed);
    for (query, deps) in &edges {
        runtime.update_query_deps(query.clone(), deps.clone());
    }
    let graph_bytes = LIVE_BYTES.load(Ordering::Relaxed) - before_graph;

    let per_input = graph_bytes as usize / INPUTS;
    eprintln!(
        "reverse+forward dependency graph: {graph_bytes} bytes for {INPUTS} inputs \
         ({per_input} bytes per input with one dependent)"
    );

    let reverse = runtime.reverse_deps_snapshot();
    assert_eq!(reverse.len(), INPUTS);
    assert!(reverse.values().all(|dependents| dependents.len() == 1));

    // A nested `DashSet` costs kilobytes per key (one shard per CPU-scaled
    // shard count); a compact set with one entry costs a few hundred bytes.
    assert!(
        per_input < 1024,
        "dependency graph uses {per_input} bytes per input with one dependent"
    );
}
