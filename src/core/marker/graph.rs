//! The marker graph of BCCE's `lib.marker` and `core.marker`, without any Horizon type.
//!
//! A volume cache connects markers along one axis at a time: two markers connect when they share
//! two coordinates, no other marker stands between them and the gap is at most
//! [`MAX_DISTANCE`]. A connection may take one axis per dimension of the box it grows into, and
//! its corners are always connectable. The box is the inclusive minimum and maximum of its
//! markers. A path cache connects markers in click order and may close into a loop.
//!
//! The rules here are a direct port of `VolumeConnection`, `VolumeSubCache`, `PathConnection`
//! and `PathSubCache` (BCCE 1.21.1-neoforge). The tests in `tests/marker.rs` pin every branch,
//! including removing a middle path marker and closing a loop.
//!
//! **Saved form.** [`Graph::encode`] writes the marker set and every connection; a path keeps
//! its order and whether it loops, while a volume connection is a set. BCCE saves the same two
//! lists in `MarkerSavedData`; the byte order is this package's, not BCCE's file.

use std::collections::BTreeSet;

/// A block position.
pub type Pos = [i32; 3];

/// `BCCoreConfig.markerMaxDistance`'s default, in blocks.
pub const MAX_DISTANCE: i32 = 64;
fn max_distance() -> i32 {
    #[cfg(test)]
    { MAX_DISTANCE }
    #[cfg(not(test))]
    { crate::config::get().marker_range }
}

/// Which kind of marker graph this is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Volume,
    Path,
}

/// An inclusive box, BCCE's `Box` as an area provider uses it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Area {
    pub min: Pos,
    pub max: Pos,
}

impl Area {
    pub fn of(points: impl IntoIterator<Item = Pos>) -> Option<Self> {
        let mut points = points.into_iter();
        let first = points.next()?;
        let mut area = Area { min: first, max: first };
        for point in points {
            for axis in 0..3 {
                area.min[axis] = area.min[axis].min(point[axis]);
                area.max[axis] = area.max[axis].max(point[axis]);
            }
        }
        Some(area)
    }

    pub fn contains(&self, pos: Pos) -> bool {
        (0..3).all(|axis| (self.min[axis]..=self.max[axis]).contains(&pos[axis]))
    }

    /// BCCE's `Box.isCorner`: every coordinate is at one of the two ends.
    pub fn is_corner(&self, pos: Pos) -> bool {
        (0..3).all(|axis| pos[axis] == self.min[axis] || pos[axis] == self.max[axis])
    }

    /// The distinct corners, in BCCE's `PositionUtil.getCorners` order.
    pub fn corners(&self) -> Vec<Pos> {
        if self.min == self.max {
            return vec![self.min];
        }
        let (min, max) = (self.min, self.max);
        vec![
            min,
            [max[0], min[1], min[2]],
            [min[0], max[1], min[2]],
            [max[0], max[1], min[2]],
            [min[0], min[1], max[2]],
            [max[0], min[1], max[2]],
            [min[0], max[1], max[2]],
            max,
        ]
    }
}

/// The axis one marker is from another, when exactly one coordinate differs.
pub fn direct_axis(from: Pos, to: Pos) -> Option<usize> {
    let diff = [to[0] - from[0], to[1] - from[1], to[2] - from[2]];
    let differs = [diff[0] != 0, diff[1] != 0, diff[2] != 0];
    match differs {
        [true, false, false] => Some(0),
        [false, true, false] => Some(1),
        [false, false, true] => Some(2),
        _ => None,
    }
}

fn distance(from: Pos, to: Pos) -> i64 {
    let mut total = 0i64;
    for axis in 0..3 {
        let d = i64::from(to[axis] - from[axis]);
        total += d * d;
    }
    total
}

/// One connection: a box being marked out, or an ordered path.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Connection {
    /// `VolumeConnection.makeup` and the box it creates.
    Volume { markers: BTreeSet<Pos> },
    /// `PathConnection.positions`; a loop is marked, not stored twice.
    Path { order: Vec<Pos>, looped: bool },
}

impl Connection {
    pub fn contains(&self, pos: Pos) -> bool {
        match self {
            Connection::Volume { markers } => markers.contains(&pos),
            Connection::Path { order, .. } => order.contains(&pos),
        }
    }

    /// The markers of the connection, without a loop's repeated first marker.
    pub fn markers(&self) -> Vec<Pos> {
        match self {
            Connection::Volume { markers } => markers.iter().copied().collect(),
            Connection::Path { order, .. } => order.clone(),
        }
    }

    pub fn len(&self) -> usize {
        match self {
            Connection::Volume { markers } => markers.len(),
            Connection::Path { order, .. } => order.len(),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// `VolumeConnection.getBox`.
    pub fn area(&self) -> Option<Area> {
        match self {
            Connection::Volume { markers } => Area::of(markers.iter().copied()),
            Connection::Path { .. } => None,
        }
    }

    /// `PathConnection.getMarkerPositions`: a loop repeats its first marker at the end.
    pub fn path(&self) -> Vec<Pos> {
        match self {
            Connection::Path { order, looped } => {
                let mut path = order.clone();
                if *looped && !order.is_empty() {
                    path.push(order[0]);
                }
                path
            }
            Connection::Volume { markers } => markers.iter().copied().collect(),
        }
    }
}

/// One dimension's markers and their connections.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Graph {
    kind: Kind,
    markers: BTreeSet<Pos>,
    connections: Vec<Connection>,
    /// `pos -> connections` index, rebuilt after every change: a marker may sit in one
    /// connection only, so one entry per connected marker.
    index: std::collections::BTreeMap<Pos, usize>,
}

impl Graph {
    pub fn new(kind: Kind) -> Self {
        Self { kind, markers: BTreeSet::new(), connections: Vec::new(), index: Default::default() }
    }

    pub fn kind(&self) -> Kind {
        self.kind
    }

    pub fn markers(&self) -> impl Iterator<Item = Pos> + '_ {
        self.markers.iter().copied()
    }

    pub fn has_marker(&self, pos: Pos) -> bool {
        self.markers.contains(&pos)
    }

    pub fn connections(&self) -> &[Connection] {
        &self.connections
    }

    /// `MarkerSubCache.loadMarker`: a marker may be remembered without being loaded.
    pub fn add_marker(&mut self, pos: Pos) -> bool {
        self.markers.insert(pos)
    }

    /// `MarkerSubCache.removeMarker`, including the connection's own removal or split.
    pub fn remove_marker(&mut self, pos: Pos) -> bool {
        // A lone marker is a removal too: returning false for it would leave the caller's
        // `changed` flag unset and skip the store, so the graph would come back from its cache.
        let mut removed = self.markers.remove(&pos);
        let mut index = 0;
        while index < self.connections.len() {
            if !self.connections[index].contains(pos) {
                index += 1;
                continue;
            }
            removed = true;
            let connection = self.connections.remove(index);
            let replacements = remove_from_connection(connection, pos);
            for replacement in replacements {
                if replacement.len() >= 2 {
                    self.connections.push(replacement);
                }
            }
        }
        self.reindex();
        removed
    }

    /// The first connection holding `pos`, in BCCE's map order (any).
    pub fn connection_for(&self, pos: Pos) -> Option<&Connection> {
        self.index.get(&pos).and_then(|index| self.connections.get(*index))
    }

    /// `VolumeSubCache.canConnect` / `PathSubCache.canConnect`.
    pub fn can_connect(&self, from: Pos, to: Pos) -> bool {
        if from == to {
            return false;
        }
        match (self.connection_for(from), self.connection_for(to)) {
            (None, None) => match self.kind {
                Kind::Volume => can_create_volume(from, to, &self.markers),
                Kind::Path => true,
            },
            (None, Some(other)) => match (self.kind, other) {
                (Kind::Volume, Connection::Volume { markers }) => can_add_volume(markers, from),
                (Kind::Path, Connection::Path { order, looped }) => {
                    can_add_path(order, *looped, from, to)
                }
                _ => false,
            },
            (Some(other), None) => match (self.kind, other) {
                (Kind::Volume, Connection::Volume { markers }) => can_add_volume(markers, to),
                (Kind::Path, Connection::Path { order, looped }) => {
                    can_add_path(order, *looped, from, to)
                }
                _ => false,
            },
            (Some(_), Some(_)) => {
                let first = self.connection_index(from).unwrap();
                let second = self.connection_index(to).unwrap();
                if first == second {
                    let connection = &self.connections[first];
                    match (self.kind, connection) {
                        (Kind::Volume, Connection::Volume { .. }) => false,
                        (Kind::Path, Connection::Path { order, looped }) => {
                            !*looped
                                && order.len() > 2
                                && order.first() == Some(&to)
                                && order.last() == Some(&from)
                        }
                        _ => false,
                    }
                } else {
                    match (&self.connections[first], &self.connections[second]) {
                        (
                            Connection::Volume { markers: us },
                            Connection::Volume { markers: them },
                        ) => can_merge_volume(us, them),
                        (
                            Connection::Path { order: a, looped: la },
                            Connection::Path { order: b, looped: lb },
                        ) => can_merge_path(a, *la, b, *lb, from, to),
                        _ => false,
                    }
                }
            }
        }
    }

    /// `VolumeSubCache.tryConnect` / `PathSubCache.tryConnect`, the same order of branches.
    pub fn try_connect(&mut self, from: Pos, to: Pos) -> bool {
        if !self.has_marker(to) {
            return false;
        }
        let changed = self.try_connect_inner(from, to);
        if changed {
            self.reindex();
        }
        changed
    }

    fn try_connect_inner(&mut self, from: Pos, to: Pos) -> bool {
        let from_index = self.connection_index(from);
        let to_index = self.connection_index(to);
        match (from_index, to_index) {
            (None, None) => {
                let connection = match self.kind {
                    Kind::Volume => {
                        if can_create_volume(from, to, &self.markers) {
                            let mut markers = BTreeSet::new();
                            markers.insert(from);
                            markers.insert(to);
                            Connection::Volume { markers }
                        } else {
                            return false;
                        }
                    }
                    Kind::Path => Connection::Path { order: vec![from, to], looped: false },
                };
                self.connections.push(connection);
                true
            }
            (None, Some(index)) => {
                let mut connection = self.connections[index].clone();
                let changed = match (&mut connection, self.kind) {
                    (Connection::Volume { markers }, Kind::Volume) => add_volume(markers, from),
                    (Connection::Path { order, looped }, Kind::Path) => {
                        add_path(order, looped, from, to)
                    }
                    _ => false,
                };
                if changed {
                    self.connections[index] = connection;
                }
                changed
            }
            (Some(index), None) => {
                let mut connection = self.connections[index].clone();
                let changed = match (&mut connection, self.kind) {
                    (Connection::Volume { markers }, Kind::Volume) => add_volume(markers, to),
                    (Connection::Path { order, looped }, Kind::Path) => {
                        add_path(order, looped, from, to)
                    }
                    _ => false,
                };
                if changed {
                    self.connections[index] = connection;
                }
                changed
            }
            (Some(first), Some(second)) => {
                if first == second {
                    let mut connection = self.connections[first].clone();
                    let changed = match (&mut connection, self.kind) {
                        (Connection::Path { order, looped }, Kind::Path) => {
                            !*looped
                                && order.len() > 2
                                && order.first() == Some(&to)
                                && order.last() == Some(&from)
                                && {
                                    *looped = true;
                                    true
                                }
                        }
                        _ => false,
                    };
                    if changed {
                        self.connections[first] = connection;
                    }
                    changed
                } else {
                    let mut us = self.connections[first].clone();
                    let them = self.connections[second].clone();
                    let changed = match (&mut us, &them, self.kind) {
                        (
                            Connection::Volume { markers: ours },
                            Connection::Volume { markers: theirs },
                            Kind::Volume,
                        ) => {
                            if can_merge_volume(ours, theirs) {
                                ours.extend(theirs.iter().copied());
                                true
                            } else {
                                false
                            }
                        }
                        (
                            Connection::Path { order, looped },
                            Connection::Path { order: other, .. },
                            Kind::Path,
                        ) => {
                            if let Some(merged) = merge_path(order, looped, other, false, from, to) {
                                *looped = merged;
                                true
                            } else {
                                false
                            }
                        }
                        _ => false,
                    };
                    if changed {
                        if second < first {
                            self.connections.remove(second);
                            self.connections[first - 1] = us;
                        } else {
                            self.connections[first] = us;
                            self.connections.remove(second);
                        }
                    }
                    changed
                }
            }
        }
    }

    /// `VolumeSubCache.getValidConnections` / `PathSubCache.getValidConnections`.
    pub fn valid_connections(&self, from: Pos) -> Vec<Pos> {
        match self.kind {
            Kind::Volume => {
                let mut taken = BTreeSet::new();
                if let Some(Connection::Volume { markers }) = self.connection_for(from) {
                    for a in markers {
                        for b in markers {
                            if let Some(axis) = direct_axis(*a, *b) {
                                taken.insert(axis);
                            }
                        }
                    }
                }
                let mut valid = Vec::new();
                // BCCE walks `Direction.values()`: down, up, north, south, west, east. The order
                // matters: a connection made first takes its axis and blocks the next one.
                for (axis, sign) in [(1, -1), (1, 1), (2, -1), (2, 1), (0, -1), (0, 1)] {
                    if taken.contains(&axis) {
                        continue;
                    }
                    for step in 1..=max_distance() {
                        let mut probe = from;
                        probe[axis] += sign * step;
                        if self.has_marker(probe) {
                            if self.can_connect(from, probe) {
                                valid.push(probe);
                            }
                            break;
                        }
                    }
                }
                valid
            }
            Kind::Path => {
                let limit = i64::from(max_distance()) * i64::from(max_distance());
                self.markers
                    .iter()
                    .copied()
                    .filter(|pos| *pos != from && distance(from, *pos) <= limit)
                    .filter(|pos| self.can_connect(from, *pos) || self.can_connect(*pos, from))
                    .collect()
            }
        }
    }

    /// `TileMarkerVolume.min`/`max`: a lone marker is a one-block area.
    pub fn area_at(&self, pos: Pos) -> Option<Area> {
        if self.kind != Kind::Volume || !self.has_marker(pos) {
            return None;
        }
        match self.connection_for(pos) {
            Some(Connection::Volume { markers }) => Area::of(markers.iter().copied()),
            _ => Some(Area { min: pos, max: pos }),
        }
    }

    /// `TileMarkerPath.getPath`: empty when it has no connection.
    pub fn path_at(&self, pos: Pos) -> Option<Vec<Pos>> {
        if self.kind != Kind::Path || !self.has_marker(pos) {
            return None;
        }
        Some(match self.connection_for(pos) {
            Some(connection) => connection.path(),
            None => Vec::new(),
        })
    }

    /// `TileMarkerVolume.onPlacedBy`: a marker placed on a box corner joins it.
    pub fn join_if_corner(&mut self, pos: Pos) -> bool {
        if self.kind != Kind::Volume || !self.has_marker(pos) {
            return false;
        }
        if self.connection_for(pos).is_some() {
            return false;
        }
        for other in self.valid_connections(pos) {
            let Some(index) = self.connection_index(other) else { continue };
            let Connection::Volume { markers } = &mut self.connections[index] else { continue };
            let Some(area) = Area::of(markers.iter().copied()) else { continue };
            if area.is_corner(pos) && add_volume(markers, pos) {
                self.reindex();
                return true;
            }
        }
        false
    }

    /// `TileMarkerVolume.onManualConnectionAttempt`: connect every valid neighbour and then fill
    /// in a corner marker that already stands there.
    pub fn manual_attempt(&mut self, pos: Pos) {
        // `TileMarkerVolume.onManualConnectionAttempt` walks the cache's order (Direction.values()),
        // unsorted: the first connection takes the axis the next one would need.
        let valid = self.valid_connections(pos);
        for other in valid {
            if self.try_connect(pos, other) || self.try_connect(other, pos) {
                continue;
            }
        }
        let Some(index) = self.connection_index(pos) else { return };
        let Connection::Volume { markers } = &self.connections[index] else { return };
        let Some(area) = Area::of(markers.iter().copied()) else { return };
        let mut wanted = Vec::new();
        for corner in area.corners() {
            if corner == pos || markers.contains(&corner) || !self.has_marker(corner) {
                continue;
            }
            wanted.push(corner);
        }
        let Some(index) = self.connection_index(pos) else { return };
        let Connection::Volume { markers } = &mut self.connections[index] else { return };
        for corner in wanted {
            add_volume(markers, corner);
        }
        self.reindex();
    }

    /// `PathConnection.reverseDirection`, on the marker's connection.
    pub fn reverse_path(&mut self, pos: Pos) -> bool {
        if self.kind != Kind::Path {
            return false;
        }
        let Some(index) = self.connection_index(pos) else { return false };
        let Connection::Path { order, looped } = &mut self.connections[index] else { return false };
        order.reverse();
        let _ = looped;
        true
    }

    fn connection_index(&self, pos: Pos) -> Option<usize> {
        self.index.get(&pos).copied()
    }

    fn reindex(&mut self) {
        self.index.clear();
        for (index, connection) in self.connections.iter().enumerate() {
            for pos in connection.markers() {
                self.index.insert(pos, index);
            }
        }
    }

    /// The saved byte form; see the module comment.
    pub fn encode(&self) -> Vec<u8> {
        let mut out = Vec::new();
        out.extend_from_slice(b"BCM1");
        out.push(match self.kind {
            Kind::Volume => 0,
            Kind::Path => 1,
        });
        put_u32(&mut out, self.markers.len() as u32);
        for pos in &self.markers {
            put_pos(&mut out, *pos);
        }
        put_u32(&mut out, self.connections.len() as u32);
        for connection in &self.connections {
            match connection {
                Connection::Volume { markers } => {
                    out.push(0);
                    put_u32(&mut out, markers.len() as u32);
                    for pos in markers {
                        put_pos(&mut out, *pos);
                    }
                }
                Connection::Path { order, looped } => {
                    out.push(1);
                    out.push(u8::from(*looped));
                    put_u32(&mut out, order.len() as u32);
                    for pos in order {
                        put_pos(&mut out, *pos);
                    }
                }
            }
        }
        out
    }

    pub fn decode(kind: Kind, bytes: &[u8]) -> Option<Self> {
        let mut cursor = Cursor::new(bytes);
        if cursor.take(4)? != b"BCM1" {
            return None;
        }
        let stored_kind = cursor.u8()?;
        if (stored_kind == 0) != (kind == Kind::Volume) {
            return None;
        }
        let marker_count = cursor.u32()? as usize;
        if marker_count > 1_000_000 {
            return None;
        }
        let mut graph = Graph::new(kind);
        for _ in 0..marker_count {
            graph.markers.insert(cursor.pos()?);
        }
        let connection_count = cursor.u32()? as usize;
        if connection_count > 1_000_000 {
            return None;
        }
        for _ in 0..connection_count {
            let tag = cursor.u8()?;
            let looped = match tag {
                0 if kind == Kind::Volume => false,
                1 if kind == Kind::Path => cursor.u8()? != 0,
                _ => return None,
            };
            let count = cursor.u32()? as usize;
            if count > 1_000_000 {
                return None;
            }
            let mut positions = Vec::with_capacity(count);
            for _ in 0..count {
                positions.push(cursor.pos()?);
            }
            match tag {
                0 if kind == Kind::Volume => {
                    graph.connections.push(Connection::Volume { markers: positions.into_iter().collect() });
                }
                1 if kind == Kind::Path => {
                    graph.connections.push(Connection::Path { order: positions, looped });
                }
                _ => return None,
            }
        }
        graph.reindex();
        Some(graph)
    }
}

fn can_create_volume(from: Pos, to: Pos, markers: &BTreeSet<Pos>) -> bool {
    let Some(axis) = direct_axis(from, to) else { return false };
    let sign = (to[axis] - from[axis]).signum();
    for step in 1..=max_distance() {
        let mut probe = from;
        probe[axis] += sign * step;
        if probe == to {
            return true;
        }
        if markers.contains(&probe) {
            return false;
        }
    }
    false
}

fn connected_axes(markers: &BTreeSet<Pos>) -> BTreeSet<usize> {
    let mut taken = BTreeSet::new();
    for a in markers {
        for b in markers {
            if let Some(axis) = direct_axis(*a, *b) {
                taken.insert(axis);
            }
        }
    }
    taken
}

/// Where the line drawn from `pos` goes (`PathConnection.renderInWorld`, one line a marker): to the
/// next marker, and from the last one back to the first when the path is a loop. `order` holds the
/// first marker once.
pub fn segment_from(order: &[Pos], looped: bool, pos: Pos) -> Option<Pos> {
    let index = order.iter().position(|at| *at == pos)?;
    match order.get(index + 1) {
        Some(next) => Some(*next),
        None if looped => order.first().copied(),
        None => None,
    }
}

/// `VolumeConnection.canAddMarker`.
pub fn can_add_volume(markers: &BTreeSet<Pos>, to: Pos) -> bool {
    let taken = connected_axes(markers);
    for from in markers {
        if let Some(axis) = direct_axis(*from, to)
            && !taken.contains(&axis)
        {
            return true;
        }
    }
    !markers.contains(&to)
        && Area::of(markers.iter().copied()).is_some_and(|area| area.is_corner(to))
}

/// `VolumeConnection.addMarker` without the refresh.
pub fn add_volume(markers: &mut BTreeSet<Pos>, to: Pos) -> bool {
    if can_add_volume(markers, to) {
        markers.insert(to);
        true
    } else {
        false
    }
}

fn can_merge_volume(us: &BTreeSet<Pos>, them: &BTreeSet<Pos>) -> bool {
    let ours = connected_axes(us);
    let theirs = connected_axes(them);
    if ours.len() != 1 || theirs.len() != 1 || ours == theirs {
        return false;
    }
    let blocked: BTreeSet<usize> = ours.union(&theirs).copied().collect();
    for from in us {
        for to in them {
            if let Some(axis) = direct_axis(*from, *to)
                && !blocked.contains(&axis)
            {
                return true;
            }
        }
    }
    false
}

/// `PathConnection.canAddMarker`, including its last-endpoint containment branch.
pub fn can_add_path(order: &[Pos], looped: bool, from: Pos, to_add: Pos) -> bool {
    if looped || order.is_empty() {
        return false;
    }
    let contains = order.contains(&to_add);
    if order[0] == from {
        if contains {
            order[order.len() - 1] == to_add
        } else {
            true
        }
    } else if order[order.len() - 1] == from {
        if contains {
            order[order.len() - 1] == to_add
        } else {
            true
        }
    } else {
        false
    }
}

/// `PathConnection.addMarker`; returns whether anything changed.
pub fn add_path(order: &mut Vec<Pos>, looped: &mut bool, from: Pos, to_add: Pos) -> bool {
    if *looped || order.is_empty() {
        return false;
    }
    let contains = order.contains(&to_add);
    if order[0] == from {
        if order[order.len() - 1] == to_add {
            *looped = true;
        } else if !contains {
            order.insert(0, to_add);
        } else {
            return false;
        }
        true
    } else if order[order.len() - 1] == from {
        if order[0] == to_add {
            *looped = true;
            return true;
        } else if !contains {
            order.push(to_add);
        } else {
            return false;
        }
        true
    } else {
        false
    }
}

fn can_merge_path(
    us: &[Pos],
    our_loop: bool,
    them: &[Pos],
    their_loop: bool,
    from: Pos,
    to: Pos,
) -> bool {
    if our_loop || their_loop {
        return false;
    }
    us.last() == Some(&from) && them.first() == Some(&to)
}

/// `PathConnection.mergeWith` for a real second connection; `None` when it refuses. `Some(true)`
/// means the result is a loop, `Some(false)` an open path.
pub fn merge_path(
    us: &mut Vec<Pos>,
    our_loop: &mut bool,
    them: &[Pos],
    their_loop: bool,
    from: Pos,
    to: Pos,
) -> Option<bool> {
    if *our_loop || their_loop {
        return None;
    }
    if std::ptr::eq(us.as_slice(), them) {
        if us.len() <= 2 || !(us[0] == to && us[us.len() - 1] == from) {
            return None;
        }
        *our_loop = true;
        return Some(true);
    }
    if us.last() == Some(&from) && them.first() == Some(&to) {
        us.extend_from_slice(them);
        return Some(false);
    }
    None
}

fn remove_from_connection(connection: Connection, pos: Pos) -> Vec<Connection> {
    match connection {
        Connection::Volume { mut markers } => {
            markers.remove(&pos);
            if markers.len() < 2 {
                Vec::new()
            } else {
                vec![Connection::Volume { markers }]
            }
        }
        Connection::Path { mut order, looped } => {
            if order.first() == Some(&pos) || order.last() == Some(&pos) {
                if order.first() == Some(&pos) {
                    order.remove(0);
                } else {
                    order.pop();
                }
                if order.len() < 2 {
                    Vec::new()
                } else {
                    vec![Connection::Path { order, looped: false }]
                }
            } else if order.contains(&pos) {
                let mut a = Vec::new();
                let mut b = Vec::new();
                let mut reached = false;
                for point in order {
                    if point == pos {
                        reached = true;
                    } else if reached {
                        b.push(point);
                    } else {
                        a.push(point);
                    }
                }
                let _ = looped;
                let mut out = Vec::new();
                if !a.is_empty() {
                    out.push(Connection::Path { order: a, looped: false });
                }
                if !b.is_empty() {
                    out.push(Connection::Path { order: b, looped: false });
                }
                out
            } else {
                vec![Connection::Path { order, looped }]
            }
        }
    }
}

fn put_u32(out: &mut Vec<u8>, value: u32) {
    out.extend_from_slice(&value.to_le_bytes());
}

fn put_pos(out: &mut Vec<u8>, pos: Pos) {
    for value in pos {
        out.extend_from_slice(&value.to_le_bytes());
    }
}

struct Cursor<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl<'a> Cursor<'a> {
    fn new(bytes: &'a [u8]) -> Self {
        Self { bytes, at: 0 }
    }

    fn take(&mut self, count: usize) -> Option<&'a [u8]> {
        let end = self.at.checked_add(count)?;
        let slice = self.bytes.get(self.at..end)?;
        self.at = end;
        Some(slice)
    }

    fn u8(&mut self) -> Option<u8> {
        Some(*self.take(1)?.first()?)
    }

    fn u32(&mut self) -> Option<u32> {
        Some(u32::from_le_bytes(self.take(4)?.try_into().ok()?))
    }

    fn pos(&mut self) -> Option<Pos> {
        let mut pos = [0; 3];
        for value in &mut pos {
            *value = i32::from_le_bytes(self.take(4)?.try_into().ok()?);
        }
        Some(pos)
    }
}
