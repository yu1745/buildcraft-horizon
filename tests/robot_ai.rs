#[path = "../src/robotics/ai/mod.rs"]
mod ai;
use ai::*;

struct Blocks(Vec<Pos>);
impl World for Blocks {
    fn candidate(&self, p: Pos) -> Option<u16> {
        self.0.contains(&p).then_some(3)
    }
    fn open(&self, p: Pos) -> bool {
        !self.0.contains(&p) && distance([3, 0, -1], p) != 1
    }
}
fn input(id: u32, at: Pos) -> Input {
    Input {
        id,
        home: [0; 3],
        energy: 100000,
        return_threshold: 20000,
        at,
        docked: at == [0; 3],
        flying: false,
    }
}
#[test]
fn unreachable_released_then_harvest_and_return() {
    let w = Blocks(vec![[3, 0, -1], [6, 0, 2], [9, 0, -4]]);
    let mut a = Worker::default();
    let mut j = Job::default();
    let mut leases = Leases::default();
    let mut at = [0; 3];
    let mut harvest = None;
    for tick in 0..180 {
        match a.tick(&w, &mut leases, &mut j, input(1, at)) {
            Action::Move(p) => {
                assert_eq!(distance(at, p), 1);
                assert!(w.open(p));
                at = p
            }
            Action::Harvest(p) => {
                assert_eq!(distance(at, p), 1);
                harvest = Some(p)
            }
            Action::Dock => {
                assert_eq!(a.failures, 1);
                assert_eq!(a.last_visited, 512);
                assert!(tick >= 64);
                assert_eq!(harvest, Some([6, 0, 2]));
                assert_eq!(at, [0; 3]);
                assert!(leases.acquire(2, [3, 0, -1]));
                return;
            }
            Action::Wait => {}
            Action::Stop => panic!(),
        }
    }
    panic!("没有回站")
}
#[test]
fn two_robots_only_one_claim_then_unload() {
    let p = [5, 0, 1];
    let w = Blocks(vec![p]);
    let mut workers = [Worker::default(), Worker::default()];
    let mut jobs = [Job::default(); 2];
    let mut leases = Leases::default();
    for _ in 0..12 {
        for i in 0..2 {
            workers[i].tick(&w, &mut leases, &mut jobs[i], input(i as u32, [0; 3]));
        }
    }
    assert_eq!(jobs[0].work, Some(p));
    assert_eq!(jobs[1].work, None);
    leases.release(0);
    assert!(leases.acquire(1, p));
}
#[test]
fn area_and_low_energy_preemption() {
    let mut a = Worker::default();
    let mut j = Job {
        area: Some([[1, -2, -1], [6, 1, 3]]),
        ..Default::default()
    };
    let w = Blocks(vec![[0, 0, 1], [4, 0, 2]]);
    let mut leases = Leases::default();
    for _ in 0..3 {
        a.tick(&w, &mut leases, &mut j, input(1, [0; 3]));
    }
    assert_eq!(j.work, Some([4, 0, 2]));
    assert_eq!(
        a.tick(
            &w,
            &mut leases,
            &mut j,
            Input {
                energy: 19999,
                flying: true,
                ..input(1, [1, 0, 0])
            }
        ),
        Action::Stop
    );
    assert!(j.returning);
    assert_eq!(j.work, None);
    assert!(leases.acquire(2, [4, 0, 2]));
}

#[test]
fn reservations_replay_partial_and_cancel() {
    use ai::request::*;
    struct Chest(u32);
    impl Destination for Chest {
        fn available(&self, p: Pos, _: i64) -> bool {
            p == [1, 2, 7]
        }
        fn transfer(&mut self, _: Pos, _: i64, item: &str, max: u32) -> u32 {
            assert_eq!(item, "wheat");
            let accepted = max.min(3);
            self.0 += accepted;
            accepted
        }
    }
    let mut l = Ledger::default();
    let mut c = Chest(0);
    let p = [1, 2, 7];
    assert_eq!(l.reserve(&c, [1, 7, 2], 1, "wheat", 5, 7), None);
    let token = l.reserve(&c, p, 1, "wheat", 5, 7).unwrap();
    assert_eq!(l.reserve(&c, p, 2, "wheat", 5, 1), None);
    assert_eq!(l.deliver(&mut c, p, 2, token, 1), None);
    assert_eq!(l.deliver(&mut c, p, 1, token, 1), Some(3));
    assert_eq!(l.deliver(&mut c, p, 1, token, 1), Some(3));
    assert_eq!(l.deliver(&mut c, p, 1, token, 2), Some(2));
    assert_eq!(c.0, 5);
    assert!(!l.cancel(token, 2));
    assert!(l.cancel(token, 1));
    assert_eq!(l.deliver(&mut c, p, 1, token, 2), None);
}
#[test]
fn shared_budget_protects_and_rotates() {
    use ai::scheduler::*;
    let mut b = Budget::default();
    for i in 0..10 {
        b.publish(
            4,
            i,
            Demand {
                requested: 999,
                waiting: if i == 0 { 10 } else { 0 },
                ..Default::default()
            },
        )
    }
    let granted: Vec<_> = (0..10).map(|i| b.acquire(4, i, 999)).collect();
    assert_eq!(granted.iter().sum::<usize>(), 2048);
    assert_eq!(granted[0], 384);
    assert!(granted[1..].iter().all(|&n| n >= 32 && n < 384));
    assert_eq!(b.acquire(4, 0, 9), 0);
    for i in 0..2500 {
        b.publish(
            7,
            i,
            Demand {
                requested: 33,
                ..Default::default()
            },
        )
    }
    let first: Vec<_> = (0..2500).filter(|&i| b.acquire(7, i, 2) == 1).collect();
    assert_eq!(first.len(), 2048);
    assert!((0..2500).all(|i| first.contains(&i) || b.acquire(8, i, 2) == 1));
    assert_eq!(b.acquire(10, 0, 50), 0);
}

#[test]
fn panel_keeps_busy_and_rotates_idle() {
    let mut q = ai::scheduler::Queue::default();
    let mut ids: Vec<_> = (0..16).map(|id| (id, id == 9)).collect();
    assert_eq!(q.schedule(&ids, 3), [9, 0, 1]);
    ids[1].1 = true;
    assert_eq!(q.schedule(&ids, 3), [9, 1, 2]);
    ids.retain(|&(id, _)| id != 9);
    assert_eq!(q.schedule(&ids, 0), [1]);
    assert_eq!(q.schedule(&ids, 42).len(), 8);
    assert!(q.schedule(&[], 5).is_empty());
}

#[test]
fn released_target_interrupts_empty_scan_cooldown() {
    let p = [6, 0, 2];
    let world = Blocks(vec![p]);
    let mut leases = Leases::default();
    let mut waiting = Worker::default();
    let mut job = Job {
        area: Some([[5, 0, 1], [7, 1, 3]]),
        ..Default::default()
    };
    assert!(leases.acquire(1, p));
    waiting.tick(&world, &mut leases, &mut job, input(2, [0; 3]));
    assert_eq!(job.work, None);
    assert!(waiting.cooldown > 0);
    assert!(!waiting.ready(&leases));
    assert!(leases.owns(1, p));
    leases.release(1);
    assert!(waiting.ready(&leases));
    waiting.tick(&world, &mut leases, &mut job, input(2, [0; 3]));
    assert_eq!(job.work, Some(p));
    assert!(!leases.acquire(3, p));
}

#[test]
fn shared_navigation_expires_on_change_and_tick() {
    let mut n = scheduler::Navigation::default();
    let p = [4, 9, -1];
    n.begin(7);
    assert!(n.open(p, || true));
    n.begin(7);
    assert!(n.open(p, || panic!("同一刻重复查询")));
    n.changed(p);
    assert!(!n.open(p, || false));
    assert_eq!((0..20).map(|_| n.grant()).sum::<usize>(), 64);
    n.begin(8);
    assert!(n.open(p, || true));
    assert_eq!(n.grant(), 8);
}

#[test]
fn idle_and_return_do_not_claim_scan_or_path_budget() {
    struct Idle;
    impl World for Idle {
        fn candidate(&self, _: Pos) -> Option<u16> {
            panic!("空闲时搜索目标")
        }
        fn open(&self, _: Pos) -> bool {
            panic!("空闲时查询方块")
        }
        fn scan_limit(&self) -> usize {
            panic!("空闲时领取扫描预算")
        }
        fn path_budget(&self) -> usize {
            panic!("空闲时领取路径预算")
        }
    }
    let mut w = Worker::default();
    let mut leases = Leases::default();
    let mut job = Job::default();
    let low = Input {
        energy: 19000,
        ..input(11, [0; 3])
    };
    assert_eq!(w.tick(&Idle, &mut leases, &mut job, low), Action::Wait);
    for _ in 0..20 {
        assert!(!w.ready(&leases));
        assert_eq!(
            w.tick(&Idle, &mut leases, &mut job, input(11, [0; 3])),
            Action::Wait
        );
    }
    job.abort();
    assert_eq!(
        w.tick(&Idle, &mut leases, &mut job, input(11, [0; 3])),
        Action::Dock
    );
    assert!(!job.returning);
}

#[test]
fn repeated_action_stops_when_target_disappears() {
    struct Moving(bool);
    impl World for Moving {
        fn candidate(&self, _: Pos) -> Option<u16> {
            self.0.then_some(11)
        }
        fn open(&self, _: Pos) -> bool {
            true
        }
        fn repeated_action(&self) -> bool {
            true
        }
    }
    let target = [4, 1, -3];
    let mut w = Worker::default();
    let mut leases = Leases::default();
    let mut job = Job {
        work: Some(target),
        ..Default::default()
    };
    let actions: Vec<_> = (1..=16)
        .filter(|_| {
            w.tick(&Moving(true), &mut leases, &mut job, input(1, [4, 1, -2]))
                == Action::Harvest(target)
        })
        .collect();
    assert_eq!(actions, [3, 16]);
    assert!(leases.owns(1, target));
    assert_eq!(
        w.tick(&Moving(false), &mut leases, &mut job, input(1, [4, 1, -2])),
        Action::Wait
    );
    assert!(job.returning && job.work.is_none() && job.progress == 0);
    assert!(leases.acquire(2, target));
}

#[test]
fn work_never_claims_an_unpainted_column_inside_its_bounds() {
    struct Zone;
    const HOLE: Pos = [1, 0, 0];
    const PAINTED: Pos = [2, 0, 0];

    impl World for Zone {
        fn work_cell(&self, p: Pos) -> bool { p[0] != HOLE[0] }
        fn candidate(&self, p: Pos) -> Option<u16> {
            [HOLE, PAINTED].contains(&p).then_some(1)
        }
        fn open(&self, _: Pos) -> bool { true }
    }
    let mut worker = Worker::default();
    let mut leases = Leases::default();
    let mut job = Job { area: Some([[0, 0, 0], [3, 0, 2]]), ..Default::default() };
    worker.tick(&Zone, &mut leases, &mut job, input(1, [0; 3]));
    assert_eq!(job.work, Some(PAINTED));
    assert!(!leases.owns(1, HOLE));

    // Restoring work chosen before the player erased the column must release it.
    job.work = Some(HOLE);
    assert_eq!(worker.tick(&Zone, &mut leases, &mut job, input(1, [0; 3])), Action::Wait);
    assert_eq!(job.work, None);
}
