//! Host tests of the marker graph and the volume boxes: every rule a connection, a removal or a
//! box edit follows is pinned here, without a game. The modules are the real ones.

#[path = "../src/core/marker/graph.rs"]
mod graph;
#[path = "../src/core/marker/volume/mod.rs"]
mod volume;

use graph::{Area, Connection, Graph, Kind};
use volume::addon::{self, Addon, TestAddon};
use volume::{Lock, LockTarget, VolumeBox, VolumeData};

fn markers(graph: &Graph) -> Vec<[i32; 3]> {
    graph.markers().collect()
}

fn connection(graph: &Graph, pos: [i32; 3]) -> Connection {
    graph.connection_for(pos).cloned().expect("a connection at the marker")
}

#[test]
fn volume_connects_along_one_axis_only_and_stops_at_max_distance() {
    let mut graph = Graph::new(Kind::Volume);
    for pos in [[0, 0, 0], [1, 0, 0], [1, 1, 0], [66, 0, 0]] {
        graph.add_marker(pos);
    }
    assert!(graph.try_connect([0, 0, 0], [1, 0, 0]), "two in a row");
    assert_eq!(connection(&graph, [0, 0, 0]).markers(), vec![[0, 0, 0], [1, 0, 0]]);
    assert!(!graph.try_connect([0, 0, 0], [66, 0, 0]), "64 blocks apart, one more than the limit");
    assert!(!graph.try_connect([1, 0, 0], [66, 0, 0]), "a gap of 65");
    graph.add_marker([64, 0, 0]);
    assert!(!graph.try_connect([0, 0, 0], [64, 0, 0]), "a marker stands between them");
    assert!(graph.try_connect([64, 0, 0], [66, 0, 0]), "two left of the row, 2 apart");
    // A fresh pair on a diagonal: nothing of the first connects them.
    graph.add_marker([10, 0, 0]);
    graph.add_marker([10, 1, 1]);
    assert!(!graph.try_connect([10, 0, 0], [10, 1, 1]), "a pair diagonal, no box");
}

#[test]
fn volume_grows_along_a_second_and_a_third_axis_and_joins_on_a_corner() {
    let mut graph = Graph::new(Kind::Volume);
    for pos in [[0, 0, 0], [2, 0, 0], [2, 0, 2], [0, 0, 2], [2, 2, 2], [2, 2, 0]] {
        graph.add_marker(pos);
    }
    graph.try_connect([0, 0, 0], [2, 0, 0]);
    graph.try_connect([2, 0, 0], [2, 0, 2]);
    graph.try_connect([0, 0, 0], [0, 0, 2]);
    assert_eq!(graph.connection_for([0, 0, 0]).unwrap().len(), 4, "the bottom rectangle");
    graph.try_connect([2, 0, 0], [2, 2, 0]);
    graph.try_connect([2, 2, 0], [2, 2, 2]);
    let area = graph.area_at([0, 0, 0]).unwrap();
    assert_eq!(area, Area { min: [0, 0, 0], max: [2, 2, 2] });
    assert_eq!(area.corners().len(), 8);
    assert!(area.is_corner([0, 2, 2]));

    // A lone marker placed on the box's corner joins it (`TileMarkerVolume.onPlacedBy`).
    let mut alone = Graph::new(Kind::Volume);
    alone.add_marker([4, 0, 4]);
    alone.add_marker([6, 0, 4]);
    alone.add_marker([4, 0, 6]);
    alone.try_connect([4, 0, 4], [6, 0, 4]);
    alone.try_connect([4, 0, 4], [4, 0, 6]);
    assert_eq!(alone.area_at([4, 0, 4]).unwrap(), Area { min: [4, 0, 4], max: [6, 0, 6] });
    alone.add_marker([6, 0, 6]);
    assert!(alone.join_if_corner([6, 0, 6]));
    assert_eq!(alone.connection_for([6, 0, 6]).unwrap().len(), 4, "the corner joins the box");
}

#[test]
fn volume_merges_two_connections_along_the_free_axis() {
    let mut graph = Graph::new(Kind::Volume);
    for pos in [[0, 0, 0], [1, 0, 0], [1, 1, 0], [1, 1, 1]] {
        graph.add_marker(pos);
    }
    graph.try_connect([0, 0, 0], [1, 0, 0]);
    graph.try_connect([1, 1, 0], [1, 1, 1]);
    assert_eq!(graph.connections().len(), 2);
    assert!(graph.try_connect([1, 0, 0], [1, 1, 0]), "a merge along the free Y axis");
    assert_eq!(graph.connections().len(), 1);
    assert_eq!(connection(&graph, [1, 0, 0]).markers(), vec![[0, 0, 0], [1, 0, 0], [1, 1, 0], [1, 1, 1]]);
}

#[test]
fn volume_removal_splits_or_shrinks() {
    let mut graph = Graph::new(Kind::Volume);
    for pos in [[0, 0, 0], [1, 0, 0], [1, 0, 1], [0, 0, 1]] {
        graph.add_marker(pos);
    }
    for pair in [([0, 0, 0], [1, 0, 0]), ([1, 0, 0], [1, 0, 1]), ([0, 0, 0], [0, 0, 1])] {
        graph.try_connect(pair.0, pair.1);
    }
    assert_eq!(graph.connections().len(), 1);
    graph.remove_marker([1, 0, 0]);
    assert_eq!(graph.connections().len(), 1, "the box goes on without the middle marker");
    assert_eq!(connection(&graph, [0, 0, 0]).markers(), vec![[0, 0, 0], [0, 0, 1], [1, 0, 1]]);
    graph.remove_marker([1, 0, 1]);
    assert_eq!(graph.connections().len(), 1, "two are still a box edge");
    graph.remove_marker([0, 0, 1]);
    assert_eq!(graph.connections().len(), 0, "one marker alone makes no connection");
    assert!(!graph.has_marker([0, 0, 1]));
}

#[test]
fn path_keeps_click_order_and_closes_into_a_loop() {
    let mut graph = Graph::new(Kind::Path);
    for pos in [[0, 0, 0], [1, 0, 0], [2, 0, 0]] {
        graph.add_marker(pos);
    }
    graph.try_connect([0, 0, 0], [1, 0, 0]);
    graph.try_connect([1, 0, 0], [2, 0, 0]);
    assert_eq!(graph.path_at([0, 0, 0]).unwrap(), vec![[0, 0, 0], [1, 0, 0], [2, 0, 0]]);
    assert!(graph.try_connect([2, 0, 0], [0, 0, 0]), "the ends close");
    assert_eq!(graph.path_at([1, 0, 0]).unwrap(), vec![[0, 0, 0], [1, 0, 0], [2, 0, 0], [0, 0, 0]]);
    assert!(!graph.can_connect([0, 0, 0], [2, 0, 0]), "a loop takes no more markers");
    graph.reverse_path([0, 0, 0]);
    assert_eq!(graph.path_at([1, 0, 0]).unwrap(), vec![[2, 0, 0], [1, 0, 0], [0, 0, 0], [2, 0, 0]]);
}

#[test]
fn each_path_marker_draws_the_line_to_the_next_and_the_last_one_closes_the_loop() {
    let order = [[0, 0, 0], [4, 0, 0], [4, 0, 4], [0, 0, 4]];
    let lines = |looped| order.map(|pos| graph::segment_from(&order, looped, pos));
    assert_eq!(lines(false), [Some(order[1]), Some(order[2]), Some(order[3]), None]);
    assert_eq!(lines(true), [Some(order[1]), Some(order[2]), Some(order[3]), Some(order[0])]);
    assert_eq!(graph::segment_from(&order, true, [9, 9, 9]), None);
}

#[test]
fn path_end_removal_opens_the_loop_and_middle_removal_splits() {
    let mut graph = Graph::new(Kind::Path);
    for pos in [[0, 0, 0], [1, 0, 0], [2, 0, 0], [3, 0, 0]] {
        graph.add_marker(pos);
    }
    for pair in [([0, 0, 0], [1, 0, 0]), ([1, 0, 0], [2, 0, 0]), ([2, 0, 0], [3, 0, 0])] {
        graph.try_connect(pair.0, pair.1);
    }
    graph.try_connect([3, 0, 0], [0, 0, 0]);
    assert_eq!(graph.path_at([1, 0, 0]).unwrap().len(), 5);
    graph.remove_marker([0, 0, 0]);
    assert_eq!(graph.path_at([1, 0, 0]).unwrap(), vec![[1, 0, 0], [2, 0, 0], [3, 0, 0]], "no loop");

    let mut split = Graph::new(Kind::Path);
    for pos in [[0, 0, 0], [1, 0, 0], [2, 0, 0], [3, 0, 0]] {
        split.add_marker(pos);
    }
    for pair in [([0, 0, 0], [1, 0, 0]), ([1, 0, 0], [2, 0, 0]), ([2, 0, 0], [3, 0, 0])] {
        split.try_connect(pair.0, pair.1);
    }
    split.remove_marker([1, 0, 0]);
    assert_eq!(split.connections().len(), 1, "the far half keeps two markers");
    assert_eq!(split.path_at([2, 0, 0]).unwrap(), vec![[2, 0, 0], [3, 0, 0]]);
    split.remove_marker([2, 0, 0]);
    assert_eq!(split.connections().len(), 0, "one marker alone makes no path");
    let mut lone = Graph::new(Kind::Path);
    lone.add_marker([0, 0, 0]);
    assert_eq!(lone.path_at([0, 0, 0]).unwrap(), Vec::<[i32; 3]>::new());
}

#[test]
fn valid_connections_skip_a_taken_axis_and_find_the_nearest_only() {
    let mut graph = Graph::new(Kind::Volume);
    for pos in [[0, 0, 0], [1, 0, 0], [2, 0, 0], [3, 0, 0], [1, 0, 3], [1, 0, 5]] {
        graph.add_marker(pos);
    }
    graph.try_connect([0, 0, 0], [1, 0, 0]);
    let valid = graph.valid_connections([1, 0, 0]);
    assert!(!valid.contains(&[2, 0, 0]), "an X arm cannot grow off an X connection");
    assert!(valid.contains(&[1, 0, 3]), "a Z arm may leave the row's middle");
    assert!(!valid.contains(&[3, 0, 0]), "the nearest on +X only, not the one behind it");
}

#[test]
fn valid_connections_walk_direction_order() {
    let mut graph = Graph::new(Kind::Volume);
    for pos in [[0, 0, 0], [0, -2, 0], [0, 2, 0], [0, 0, -2], [0, 0, 2], [-2, 0, 0], [2, 0, 0]] {
        graph.add_marker(pos);
    }
    // Direction.values(): down, up, north, south, west, east.
    assert_eq!(
        graph.valid_connections([0, 0, 0]),
        vec![[0, -2, 0], [0, 2, 0], [0, 0, -2], [0, 0, 2], [-2, 0, 0], [2, 0, 0]]
    );
    graph.try_connect([0, 0, 0], [0, -2, 0]);
    let after = graph.valid_connections([0, 0, 0]);
    assert!(!after.contains(&[0, 2, 0]), "the Y axis is taken by the first connection");
    assert_eq!(after.first(), Some(&[0, 0, -2]), "north comes before the rest now");
}

#[test]
fn manual_attempt_connects_in_direction_order() {
    let mut graph = Graph::new(Kind::Volume);
    for pos in [[0, 0, 0], [0, 0, 2], [0, 2, 0]] {
        graph.add_marker(pos);
    }
    graph.manual_attempt([0, 0, 0]);
    // Down/up first, then south: each takes its own axis, and the last corner (0,2,2) is absent.
    let members = graph.connection_for([0, 0, 0]).map(|connection| connection.markers());
    // A volume connection is a set, so its members answer in position order.
    assert_eq!(members, Some(vec![[0, 0, 0], [0, 0, 2], [0, 2, 0]]),
               "both connect, then the box corner is filled in");
    assert_eq!(graph.area_at([0, 0, 0]), Some(Area { min: [0, 0, 0], max: [0, 2, 2] }));
}

#[test]
fn graph_saved_form_round_trips_both_kinds() {
    let mut volume = Graph::new(Kind::Volume);
    for pos in [[0, 0, 0], [1, 0, 0], [1, 1, 0]] {
        volume.add_marker(pos);
    }
    volume.try_connect([0, 0, 0], [1, 0, 0]);
    volume.try_connect([1, 0, 0], [1, 1, 0]);
    let bytes = volume.encode();
    assert_eq!(Graph::decode(Kind::Volume, &bytes), Some(volume.clone()));
    assert_eq!(Graph::decode(Kind::Path, &bytes), None, "a volume file is not a path's");

    let mut path = Graph::new(Kind::Path);
    for pos in [[0, 0, 0], [1, 0, 0], [2, 0, 0]] {
        path.add_marker(pos);
    }
    path.try_connect([0, 0, 0], [1, 0, 0]);
    path.try_connect([1, 0, 0], [2, 0, 0]);
    path.try_connect([2, 0, 0], [0, 0, 0]);
    let bytes = path.encode();
    assert_eq!(Graph::decode(Kind::Path, &bytes), Some(path.clone()));
    assert!(Graph::decode(Kind::Path, b"BCM1").is_none(), "a truncated file is refused");
}

#[test]
fn volume_box_corners_and_slot_boxes() {
    let area = Area { min: [0, 0, 0], max: [4, 4, 4] };
    // Bit 2 is the low X end, bit 1 the low Y end, bit 0 the low Z end.
    assert_eq!(volume::slot_corner(0, area), [4, 4, 4]);
    assert_eq!(volume::slot_corner(7, area), [0, 0, 0]);
    assert_eq!(volume::slot_corner(4, area), [0, 4, 4]);
    assert_eq!(volume::slot_corner(2, area), [4, 0, 4]);
    assert_eq!(volume::slot_corner(1, area), [4, 4, 0]);
    // The handle is on `Box.getBoundingBox()`'s max side: max + 1, not max.
    assert_eq!(volume::slot_box(0, area, 0.0), [5.0, 5.0, 5.0, 5.0, 5.0, 5.0]);
    assert_eq!(volume::slot_box(7, area, 0.0), [0.0, 0.0, 0.0, 0.0, 0.0, 0.0]);
    let bounds = volume::slot_box(7, area, 3.0 / 16.0);
    assert_eq!(bounds, [-3.0 / 16.0, -3.0 / 16.0, -3.0 / 16.0, 3.0 / 16.0, 3.0 / 16.0, 3.0 / 16.0]);
    let high = volume::slot_box(0, area, 3.0 / 16.0);
    assert_eq!(high, [5.0 - 3.0 / 16.0, 5.0 - 3.0 / 16.0, 5.0 - 3.0 / 16.0, 5.0 + 3.0 / 16.0, 5.0 + 3.0 / 16.0, 5.0 + 3.0 / 16.0]);
}

#[test]
fn volume_box_edit_resize_cancel_and_confirm() {
    let mut volume_box = VolumeBox::new(7, [2, 0, 2]);
    assert_eq!(volume_box.area(), Area { min: [2, 0, 2], max: [2, 0, 2] });
    volume_box.start_edit(11, [2, 0, 2], 1.0);
    assert!(volume_box.is_editing_by(11));
    assert_eq!(volume_box.dist, 1.5, "the shortest edit distance");
    assert!(volume_box.update_edit([4, 0, 5]));
    assert_eq!(volume_box.area(), Area { min: [2, 0, 2], max: [4, 0, 5] });
    assert!(!volume_box.update_edit([4, 0, 5]));
    assert_eq!(volume_box.held_for_corner([2, 0, 2]), [4, 0, 5]);
    assert_eq!(volume_box.held_for_corner([4, 0, 5]), [2, 0, 2]);
    volume_box.cancel_editing();
    assert_eq!(volume_box.area(), Area { min: [2, 0, 2], max: [2, 0, 2] });
    assert!(!volume_box.is_editing());

    volume_box.start_edit(12, [2, 0, 2], 4.0);
    volume_box.update_edit([5, 3, 6]);
    volume_box.confirm_editing();
    assert_eq!(volume_box.area(), Area { min: [2, 0, 2], max: [5, 3, 6] });
    assert!(!volume_box.is_editing());
    assert!(volume_box.held.is_none() && volume_box.old_min.is_none());
}

#[test]
fn volume_box_pause_and_resume_keep_the_editor() {
    let mut volume_box = VolumeBox::new(1, [0, 0, 0]);
    volume_box.start_edit(9, [0, 0, 0], 2.0);
    volume_box.pause_editing();
    assert!(!volume_box.is_editing() && volume_box.is_paused_for(9));
    volume_box.resume_editing();
    assert!(volume_box.is_editing_by(9) && !volume_box.is_paused_for(9));
}

#[test]
fn volume_box_locks_and_single_addons() {
    let mut volume_box = VolumeBox::new(1, [0, 0, 0]);
    volume_box.locks.push(Lock {
        cause: [1, 2, 3],
        block: "minecraft:stone".into(),
        targets: vec![LockTarget::Resize, LockTarget::Addon(3)],
    });
    assert!(volume_box.has_resize_lock());
    assert!(!volume_box.has_remove_lock());
    assert!(volume_box.has_addon_lock(3) && !volume_box.has_addon_lock(4));
    assert_eq!(volume_box.machine_use(), None);
    volume_box.locks.push(Lock {
        cause: [4, 5, 6],
        block: "minecraft:diamond_block".into(),
        targets: vec![LockTarget::UsedByMachine(1)],
    });
    assert_eq!(volume_box.machine_use(), Some(1));

    let addon = TestAddon::default();
    assert!(volume_box.can_place_addon(&addon), "nothing of its kind yet");
    volume_box.addons.insert(5, Box::new(addon));
    assert!(!volume_box.can_place_addon(&TestAddon::default()), "single add-on already there");
}

#[test]
fn volume_box_addon_save_load_and_click() {
    addon::register_test_addon();
    let mut mounted = addon::create("buildcraftcore:test_addon").expect("the test add-on");
    mounted.on_right_click();
    assert_eq!(mounted.save().len(), 8);
    let bytes = mounted.save();
    let mut fresh = TestAddon { value: 0, clicks: 0 };
    assert!(fresh.load(&bytes));
    assert_eq!(fresh.clicks, 1);
    assert!(!fresh.load(&[1, 2, 3]), "a short value is refused");

    let mut volume_box = VolumeBox::new(1, [0, 0, 0]);
    volume_box.addons.insert(2, Box::new(TestAddon { value: 7, clicks: 2 }));
    let bytes = volume_box.encode();
    let mut cursor = volume::Cursor::new(&bytes);
    let loaded = VolumeBox::decode(&mut cursor).expect("a saved box");
    assert_eq!(loaded.min, [0, 0, 0]);
    let saved = loaded.addons.get(&2).expect("the add-on comes back");
    assert_eq!(saved.kind(), "buildcraftcore:test_addon");
    assert_eq!(saved.save(), bytes_of(7, 2));
}

fn bytes_of(value: i32, clicks: i32) -> Vec<u8> {
    let mut bytes = value.to_le_bytes().to_vec();
    bytes.extend_from_slice(&clicks.to_le_bytes());
    bytes
}

#[test]
fn volume_data_saved_form_round_trips_boxes_editors_and_locks() {
    addon::register_test_addon();
    let mut data = VolumeData::default();
    let mut first = VolumeBox::new(0x1234_5678_9abc_def0, [0, 0, 0]);
    first.max = [3, 4, 5];
    first.editing = Some(42);
    first.addons.insert(0, Box::new(TestAddon { value: 3, clicks: 1 }));
    first.locks.push(Lock {
        cause: [1, 0, 0],
        block: "minecraft:stone".into(),
        targets: vec![LockTarget::Remove, LockTarget::UsedByMachine(1)],
    });
    let mut second = VolumeBox::new(9, [-4, -4, -4]);
    second.paused = Some(7);
    data.boxes.push(first);
    data.boxes.push(second);
    let bytes = data.encode();
    let loaded = VolumeData::decode(&bytes).expect("the saved boxes");
    assert_eq!(loaded.boxes.len(), 2);
    assert_eq!(loaded.by_id(0x1234_5678_9abc_def0).unwrap().area(), Area { min: [0, 0, 0], max: [3, 4, 5] });
    assert_eq!(loaded.editing_by(42).unwrap().id, 0x1234_5678_9abc_def0);
    assert_eq!(loaded.boxes[1].paused, Some(7));
    assert_eq!(loaded.boxes[0].addons.len(), 1);
    assert_eq!(loaded.boxes[0].locks.len(), 1);
    assert_eq!(loaded.boxes[0].locks[0].targets, vec![LockTarget::Remove, LockTarget::UsedByMachine(1)]);
    assert!(loaded.at([2, 2, 2]).is_some());
    assert!(loaded.at([9, 9, 9]).is_none());
    assert!(VolumeData::decode(b"BVB1\x01\x00\x00\x00").is_none(), "a truncated box is refused");
}

#[test]
fn volume_box_ray_selection() {
    let mut volume_box = VolumeBox::new(1, [0, 0, 0]);
    volume_box.max = [2, 2, 2];
    // The add-on handle is a 1/16 cube centred on `Box.getBoundingBox()`'s corner (3, 3, 3).
    let (slot, _) = volume_box.selects_slot([6.0, 3.0, 3.0], [-1.0, 0.0, 0.0]).expect("the +X corner");
    assert_eq!(volume::slot_corner(slot, volume_box.area()), [2, 2, 2]);
    assert_eq!(volume::slot_box(slot, volume_box.area(), 0.0), [3.0, 3.0, 3.0, 3.0, 3.0, 3.0]);
    // The resize handle is the whole corner block, 2..3 on every axis.
    let (corner, _) = volume_box.selects_corner([6.0, 3.0, 3.0], [-1.0, 0.0, 0.0]).expect("the full corner");
    assert_eq!(corner, [2, 2, 2]);
    assert!(volume_box.selects_corner([6.0, 30.0, 6.0], [-1.0, 0.0, 0.0]).is_none());
}

#[test]
fn take_area_and_take_path_need_a_connection() {
    // `TileMarkerVolume.removeFromWorld` / `TileMarkerPath.removeFromWorld` only ever walk a
    // connection; a lone marker answers its own cell but is left standing. The rule is pinned
    // here through the graph, which is what the host-free part of the call decides.
    let mut volume = Graph::new(Kind::Volume);
    volume.add_marker([1, 1, 1]);
    assert_eq!(volume.area_at([1, 1, 1]), Some(Area { min: [1, 1, 1], max: [1, 1, 1] }));
    assert!(volume.connection_for([1, 1, 1]).is_none());
    let mut path = Graph::new(Kind::Path);
    path.add_marker([1, 1, 1]);
    assert_eq!(path.path_at([1, 1, 1]), Some(Vec::new()));
}

#[test]
fn removing_a_lone_marker_reports_a_change() {
    // The server writes the graph back only when `remove_marker` says something changed; a lone
    // marker left in the cache would otherwise reappear from the saved graph.
    let mut graph = Graph::new(Kind::Volume);
    graph.add_marker([1, 1, 1]);
    assert!(graph.remove_marker([1, 1, 1]));
    assert!(!graph.has_marker([1, 1, 1]));
    assert!(!graph.remove_marker([1, 1, 1]), "a second removal changes nothing");
}

#[test]
fn clip_finds_where_a_ray_enters_a_box() {
    let bounds = [0.0, 0.0, 0.0, 1.0, 1.0, 1.0];
    let hit = volume::clip([-2.0, 0.5, 0.5], [2.0, 0.5, 0.5], bounds).expect("through the middle");
    assert_eq!(hit, [0.0, 0.5, 0.5]);
    assert!(volume::clip([-2.0, 5.0, 0.5], [2.0, 5.0, 0.5], bounds).is_none(), "above it");
    assert!(volume::clip([2.0, 0.5, 0.5], [4.0, 0.5, 0.5], bounds).is_none(), "pointing away");
    assert_eq!(volume::clip([0.5, 0.5, 0.5], [2.0, 0.5, 0.5], bounds), Some([0.5, 0.5, 0.5]),
               "a start inside is no enter point");
}

#[allow(dead_code)]
#[path = "config_runtime.rs"]
mod config;
