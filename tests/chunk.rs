//! Host tests of the chunk loader's ownership: reference counts, the administrator's own
//! `/forceload`, the bounded release queue and the load-time reconciliation. No Horizon type.

#[path = "../src/chunkload/core.rs"]
mod core;

use core::{owner_of, Registry};
use std::collections::BTreeSet;

fn set(chunks: &[[i32; 2]]) -> BTreeSet<[i32; 2]> {
    chunks.iter().copied().collect()
}

#[test]
fn owner_of_is_one_value_per_block() {
    assert_eq!(owner_of([0, 0, 0]), 0);
    assert_eq!(owner_of([1, 2, 3]), (1 << 64) | (2 << 32) | 3);
    assert_ne!(owner_of([1, 2, 3]), owner_of([1, 3, 2]));
    assert_ne!(owner_of([-1, 0, 0]), owner_of([1, 0, 0]));
}

#[test]
fn claim_forces_only_new_chunks_and_answers_a_second_time_until_forced() {
    let mut registry = Registry::new();
    let forced = set(&[]);
    let wanted = set(&[[0, 0], [1, 0]]);
    assert_eq!(registry.claim(1, &wanted, &forced).0, vec![[0, 0], [1, 0]]);
    assert_eq!(registry.claim(1, &wanted, &forced), (Vec::<[i32; 2]>::new(), false),
               "the same demand is no work");
    assert_eq!(registry.claim(1, &wanted, &set(&[[0, 0], [1, 0]])).0, Vec::<[i32; 2]>::new(),
               "both are forced now");
    assert!(registry.is_ours([0, 0]));
    assert_eq!(registry.owner_count([0, 0]), 1);
}

#[test]
fn a_chunk_lives_until_its_last_owner_releases_it() {
    let mut registry = Registry::new();
    let shared = set(&[[2, 3]]);
    registry.claim(1, &shared, &set(&[]));
    registry.claim(2, &shared, &set(&[]));
    assert_eq!(registry.owner_count([2, 3]), 2);
    registry.release(1);
    assert_eq!(registry.owner_count([2, 3]), 1);
    assert_eq!(registry.take_releases(16), Vec::<[i32; 2]>::new(), "the second owner still wants it");
    registry.release(2);
    assert_eq!(registry.take_releases(16), vec![[2, 3]]);
    assert_eq!(registry.take_releases(16), Vec::<[i32; 2]>::new(), "a chunk is queued once");
    registry.released([2, 3], true);
    assert!(!registry.is_ours([2, 3]));
}

#[test]
fn an_administrators_forceload_is_never_released() {
    let mut registry = Registry::new();
    let chunk = [4, 4];
    assert!(registry.claim(1, &set(&[chunk]), &set(&[chunk])).0.is_empty(),
            "the administrator had forced it before us");
    assert!(registry.held_before(chunk));
    registry.release(1);
    assert_eq!(registry.take_releases(16), Vec::<[i32; 2]>::new());
    assert!(!registry.is_ours(chunk), "forgotten without touching the world");
    assert!(!registry.held_before(chunk));
}

#[test]
fn changing_what_an_owner_wants_releases_the_rest() {
    let mut registry = Registry::new();
    registry.claim(1, &set(&[[0, 0], [1, 0], [2, 0]]), &set(&[]));
    registry.claim(1, &set(&[[1, 0]]), &set(&[]));
    assert_eq!(registry.take_releases(16), vec![[0, 0], [2, 0]]);
    assert_eq!(registry.owner_count([1, 0]), 1);
}

#[test]
fn releases_are_bounded_a_tick() {
    let mut registry = Registry::new();
    let many: Vec<[i32; 2]> = (0..40).map(|x| [x, 0]).collect();
    registry.claim(1, &set(&many), &set(&[]));
    registry.release(1);
    let first = registry.take_releases(16);
    assert_eq!(first.len(), 16);
    let second = registry.take_releases(16);
    assert_eq!(second.len(), 16);
    assert_eq!(registry.take_releases(16).len(), 8);
    assert_eq!(first.iter().chain(&second).count(), 32);
}

#[test]
fn a_refused_unforce_is_tried_again() {
    let mut registry = Registry::new();
    registry.claim(1, &set(&[[5, 5]]), &set(&[]));
    registry.release(1);
    assert_eq!(registry.take_releases(16), vec![[5, 5]]);
    registry.released([5, 5], false);
    assert_eq!(registry.take_releases(16), vec![[5, 5]], "the chunk is still ours");
    registry.released([5, 5], true);
    assert!(!registry.is_ours([5, 5]));
}

#[test]
fn a_claim_after_a_queued_release_keeps_the_chunk_and_forces_it_again() {
    let mut registry = Registry::new();
    let chunk = [2, 2];
    registry.claim(1, &set(&[chunk]), &set(&[]));
    registry.release(1);
    assert!(registry.has_releases());
    // Reclaimed before the release tick ran, and the world no longer has it forced.
    let (force, changed) = registry.claim(2, &set(&[chunk]), &set(&[]));
    assert!(changed);
    assert_eq!(force, vec![chunk], "it is forced again");
    assert!(!registry.has_releases(), "the queued release is cancelled");
    assert_eq!(registry.take_releases(16), Vec::<[i32; 2]>::new(), "and never runs");
    assert_eq!(registry.owner_count(chunk), 1);
    registry.release(2);
    assert_eq!(registry.take_releases(16), vec![chunk]);
}

#[test]
fn reconciliation_releases_orphans_and_keeps_administrator_chunks() {
    let mut registry = Registry::new();
    registry.add_orphan([7, 7]);
    let mut admin = Registry::new();
    admin.claim(1, &set(&[[8, 8]]), &set(&[[8, 8]]));
    admin.release(1);
    assert!(!admin.is_ours([8, 8]), "released at once, no orphan");

    assert_eq!(registry.reconcile(), 1);
    assert_eq!(registry.take_releases(16), vec![[7, 7]]);
    registry.released([7, 7], true);
    assert!(!registry.is_ours([7, 7]));

    // A record of a chunk the administrator had forced is not ours to release; reconciliation
    // just forgets it.
    let mut kept = Registry::new();
    kept.claim(1, &set(&[[9, 9]]), &set(&[[9, 9]]));
    let bytes = kept.encode();
    let mut reopened = Registry::decode(&bytes);
    assert!(reopened.held_before([9, 9]), "the saved file keeps it");
    assert_eq!(reopened.reconcile(), 0, "not an orphan to release but to forget");
    assert!(!reopened.is_ours([9, 9]));
}

#[test]
fn a_saved_registry_round_trips() {
    let mut registry = Registry::new();
    registry.claim(1, &set(&[[1, 2], [3, 4]]), &set(&[]));
    registry.claim(2, &set(&[[5, 6]]), &set(&[[5, 6]]));
    let bytes = registry.encode();
    let loaded = Registry::decode(&bytes);
    assert!(loaded.is_ours([1, 2]) && loaded.is_ours([3, 4]) && loaded.is_ours([5, 6]));
    assert!(loaded.held_before([5, 6]) && !loaded.held_before([1, 2]));
    assert_eq!(loaded.owner_count([1, 2]), 0, "owners are this run's, not the file's");
    assert_eq!(loaded.chunks(), vec![([1, 2], false, 0), ([3, 4], false, 0), ([5, 6], true, 0)]);
    assert!(Registry::decode(b"BCL1").chunks().is_empty(), "a truncated file is refused");
    assert!(Registry::decode(b"nope1234").chunks().is_empty(), "another file is refused");
}

#[test]
fn cancel_during_generation_does_not_force_a_stale_request() {
    let mut registry = Registry::new();
    let chunk = [7, -3];
    let wanted = set(&[chunk]);
    registry.claim(1, &wanted, &set(&[]));
    registry.claim(2, &wanted, &set(&[]));
    registry.release(1);
    assert!(registry.needs_force(chunk));
    registry.release(2);
    assert!(!registry.needs_force(chunk));
    assert_eq!(registry.take_releases(2), [chunk]);
    registry.released(chunk, true);
    assert!(!registry.needs_force(chunk));
    registry.add_orphan(chunk);
    assert!(registry.needs_force(chunk));
    registry.reconcile();
    assert!(!registry.needs_force(chunk));
}
