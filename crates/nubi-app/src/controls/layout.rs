//! Controls grid: tile catalog, dense first-fit packing and the edit-mode operations.
//! Ported from `docs/mockups/controls-tab.html` (CSS grid, 8 columns, `row dense`).
use serde::{Deserialize, Serialize};

/// Grid columns. Cells are 62 px with 14 px gaps, so 8 columns fill the 596 px open notch.
pub const COLS: u8 = 8;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum Size {
    #[serde(rename = "1x1")]
    S11,
    #[serde(rename = "2x1")]
    S21,
    #[serde(rename = "1x2")]
    S12,
    #[serde(rename = "2x2")]
    S22,
    #[serde(rename = "4x1")]
    S41,
    #[serde(rename = "4x2")]
    S42,
}

impl Size {
    /// Width and height in cells.
    pub fn dims(self) -> (u8, u8) {
        match self {
            Size::S11 => (1, 1),
            Size::S21 => (2, 1),
            Size::S12 => (1, 2),
            Size::S22 => (2, 2),
            Size::S41 => (4, 1),
            Size::S42 => (4, 2),
        }
    }
}

pub struct Tile {
    pub id: &'static str,
    pub name: &'static str,
    pub icon: &'static str,
    pub section: &'static str,
    /// Allowed sizes; the first is the default.
    pub sizes: &'static [Size],
    /// A single on/off (or one-tap action) tile.
    pub toggle: bool,
}

use Size::*;
pub const CATALOG: &[Tile] = &[
    Tile { id: "conn", name: "Connectivity", icon: "wifi", section: "Connectivity", sizes: &[S22, S41, S21], toggle: false },
    Tile { id: "bri", name: "Brightness", icon: "sun", section: "Display", sizes: &[S12, S22, S21, S41, S11], toggle: false },
    Tile { id: "vol", name: "Volume", icon: "vol", section: "Sound", sizes: &[S12, S22, S21, S41, S11], toggle: false },
    Tile { id: "focus", name: "Focus", icon: "focus", section: "Focus", sizes: &[S21, S11], toggle: true },
    Tile { id: "night", name: "Night light", icon: "night", section: "Display", sizes: &[S11, S21], toggle: true },
    Tile { id: "saver", name: "Energy saver", icon: "saver", section: "Power", sizes: &[S11, S21], toggle: true },
    Tile { id: "project", name: "Project", icon: "project", section: "Display", sizes: &[S11, S21], toggle: true },
    Tile { id: "share", name: "Nearby sharing", icon: "share", section: "Connectivity", sizes: &[S11, S21], toggle: true },
    Tile { id: "settings", name: "Settings", icon: "gear", section: "Windows", sizes: &[S11, S21], toggle: true },
    Tile { id: "output", name: "Sound output", icon: "airplay", section: "Sound", sizes: &[S21, S11, S41], toggle: false },
    Tile { id: "batt", name: "Batteries", icon: "batt", section: "Devices", sizes: &[S41, S22, S21], toggle: false },
    Tile { id: "launch", name: "Quick launch", icon: "grid", section: "Apps", sizes: &[S41, S22, S21], toggle: false },
];

pub fn tile(id: &str) -> Option<&'static Tile> {
    CATALOG.iter().find(|tile| tile.id == id)
}

/// Toggles the grouped Connectivity tile can hold in its slots.
pub const CONN_KEYS: &[(&str, &str)] = &[
    ("wifi", "Wi-Fi"),
    ("bt", "Bluetooth"),
    ("air", "Airplane mode"),
    ("hot", "Hotspot"),
    ("share", "Nearby sharing"),
    ("focus", "Focus"),
    ("night", "Night light"),
    ("saver", "Energy saver"),
];

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Item {
    pub id: String,
    pub size: Size,
    /// Fixed cell (column, row), 0-based, set by dragging. None = flows into free space.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub at: Option<(u8, u16)>,
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Layout {
    pub items: Vec<Item>,
    /// Connectivity slots; empty string = empty slot.
    pub slots: [String; 4],
    /// Slot shown two circles wide.
    pub wide: [bool; 4],
}

impl Default for Layout {
    fn default() -> Self {
        let items = [
            ("conn", S22), ("bri", S12), ("vol", S12), ("focus", S21), ("night", S11), ("saver", S11),
            ("share", S11), ("project", S11), ("settings", S11), ("output", S21), ("batt", S41), ("launch", S41),
        ];
        Self {
            items: items.iter().map(|&(id, size)| Item { id: id.into(), size, at: None }).collect(),
            slots: ["wifi".into(), "bt".into(), "air".into(), "share".into()],
            wide: [false; 4],
        }
    }
}

/// Placed rectangle in cells.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Cell {
    pub col: u8,
    pub row: u16,
    pub w: u8,
    pub h: u8,
}

struct Grid(Vec<[bool; COLS as usize]>);

impl Grid {
    fn free(&self, col: u8, row: u16, w: u8, h: u8) -> bool {
        (row..row + u16::from(h)).all(|r| {
            self.0.get(usize::from(r)).is_none_or(|line| line[usize::from(col)..usize::from(col + w)].iter().all(|used| !used))
        })
    }
    fn take(&mut self, cell: Cell) {
        let end = usize::from(cell.row) + usize::from(cell.h);
        if self.0.len() < end {
            self.0.resize(end, [false; COLS as usize]);
        }
        for line in &mut self.0[usize::from(cell.row)..end] {
            line[usize::from(cell.col)..usize::from(cell.col + cell.w)].fill(true);
        }
    }
}

impl Layout {
    /// Places every item: fixed ones first at their cell, the rest dense first-fit in list order.
    pub fn pack(&self) -> Vec<Cell> {
        let mut grid = Grid(Vec::new());
        let mut cells = vec![Cell { col: 0, row: 0, w: 1, h: 1 }; self.items.len()];
        for (index, item) in self.items.iter().enumerate() {
            if let Some((col, row)) = item.at {
                let (w, h) = item.size.dims();
                let cell = Cell { col: col.min(COLS - w), row, w, h };
                grid.take(cell);
                cells[index] = cell;
            }
        }
        for (index, item) in self.items.iter().enumerate().filter(|(_, item)| item.at.is_none()) {
            let (w, h) = item.size.dims();
            let cell = (0u16..)
                .flat_map(|row| (0..=COLS - w).map(move |col| (col, row)))
                .find(|&(col, row)| grid.free(col, row, w, h))
                .map(|(col, row)| Cell { col, row, w, h })
                .unwrap_or(Cell { col: 0, row: 0, w, h });
            grid.take(cell);
            cells[index] = cell;
        }
        cells
    }

    /// Grid height in rows.
    pub fn rows(&self) -> u16 {
        self.pack().iter().map(|cell| cell.row + u16::from(cell.h)).max().unwrap_or(0)
    }

    fn index(&self, id: &str) -> Option<usize> {
        self.items.iter().position(|item| item.id == id)
    }

    /// Fixes an item at a cell. Fixed items it overlaps lose their cell and flow into free space.
    pub fn place(&mut self, id: &str, col: u8, row: u16) {
        let Some(index) = self.index(id) else { return };
        let (w, h) = self.items[index].size.dims();
        let col = col.min(COLS - w);
        self.items[index].at = Some((col, row));
        for (other, item) in self.items.iter_mut().enumerate() {
            if other == index {
                continue;
            }
            if let Some((oc, or)) = item.at {
                let (ow, oh) = item.size.dims();
                if oc < col + w && col < oc + ow && or < row + u16::from(h) && row < or + u16::from(oh) {
                    item.at = None;
                }
            }
        }
        // Fixed items first so the flowing rest fill around them (stable order otherwise).
        self.items.sort_by_key(|item| item.at.is_none());
    }

    pub fn resize(&mut self, id: &str, size: Size) {
        let Some(index) = self.index(id) else { return };
        if !tile(id).is_some_and(|tile| tile.sizes.contains(&size)) || self.items[index].size == size {
            return;
        }
        self.items[index].size = size;
        if let Some((col, row)) = self.items[index].at {
            self.place(id, col, row);
        }
    }

    /// Next allowed size, wrapping (a tap on the resize grabber).
    pub fn cycle(&mut self, id: &str) {
        let (Some(index), Some(tile)) = (self.index(id), tile(id)) else { return };
        let current = tile.sizes.iter().position(|&size| size == self.items[index].size).unwrap_or(0);
        self.resize(id, tile.sizes[(current + 1) % tile.sizes.len()]);
    }

    /// Allowed size closest to a dragged span of `w` x `h` cells.
    pub fn nearest(id: &str, w: f32, h: f32) -> Option<Size> {
        let distance = |size: &Size| {
            let (sw, sh) = size.dims();
            (f32::from(sw) - w).hypot(f32::from(sh) - h)
        };
        tile(id)?.sizes.iter().copied().min_by(|a, b| distance(a).total_cmp(&distance(b)))
    }

    pub fn add(&mut self, id: &str) {
        if let (None, Some(tile)) = (self.index(id), tile(id)) {
            self.items.push(Item { id: id.into(), size: tile.sizes[0], at: None });
        }
    }

    pub fn remove(&mut self, id: &str) {
        self.items.retain(|item| item.id != id);
    }

    #[cfg(test)]
    pub fn contains(&self, id: &str) -> bool {
        self.index(id).is_some()
    }

    /// Connectivity slot that may grow two circles wide (a neighbor in the same row exists).
    pub fn can_wide(&self, slot: usize) -> bool {
        match self.items.iter().find(|item| item.id == "conn").map(|item| item.size) {
            Some(S41) => slot < 3,
            Some(S22) => slot.is_multiple_of(2),
            _ => false,
        }
    }

    /// Drops unknown tiles, duplicates and sizes the catalog no longer allows.
    pub fn sanitize(mut self) -> Self {
        let mut seen = Vec::new();
        self.items.retain_mut(|item| {
            let Some(tile) = tile(&item.id) else { return false };
            if seen.contains(&item.id) {
                return false;
            }
            seen.push(item.id.clone());
            if !tile.sizes.contains(&item.size) {
                item.size = tile.sizes[0];
            }
            if let Some((col, row)) = item.at {
                item.at = Some((col.min(COLS - item.size.dims().0), row.min(64)));
            }
            true
        });
        for slot in &mut self.slots {
            if !slot.is_empty() && !CONN_KEYS.iter().any(|(key, _)| key == slot) {
                slot.clear();
            }
        }
        self
    }
}

fn path() -> std::path::PathBuf {
    nubi_core::settings::data_dir().join("controls.json")
}

pub fn load() -> Layout {
    std::fs::read_to_string(path())
        .ok()
        .and_then(|text| serde_json::from_str::<Layout>(&text).ok())
        .map(Layout::sanitize)
        .unwrap_or_default()
}

pub fn save(layout: &Layout) -> Result<(), String> {
    let path = path();
    let tmp = path.with_extension("json.tmp");
    let text = serde_json::to_string_pretty(layout).map_err(|error| error.to_string())?;
    std::fs::write(&tmp, text).map_err(|error| error.to_string())?;
    std::fs::rename(&tmp, &path).map_err(|error| error.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(layout: &Layout, id: &str) -> Cell {
        layout.pack()[layout.index(id).unwrap()]
    }

    #[test]
    fn default_layout_packs_dense_without_overlap() {
        let layout = Layout::default();
        let cells = layout.pack();
        for (i, a) in cells.iter().enumerate() {
            assert!(a.col + a.w <= COLS);
            for b in &cells[i + 1..] {
                let overlap = a.col < b.col + b.w && b.col < a.col + a.w && a.row < b.row + u16::from(b.h) && b.row < a.row + u16::from(a.h);
                assert!(!overlap, "{a:?} overlaps {b:?}");
            }
        }
        assert_eq!(at(&layout, "conn"), Cell { col: 0, row: 0, w: 2, h: 2 });
        assert_eq!(at(&layout, "bri"), Cell { col: 2, row: 0, w: 1, h: 2 });
        assert_eq!(at(&layout, "focus"), Cell { col: 4, row: 0, w: 2, h: 1 });
        // Dense packing fills the holes left of wide tiles.
        assert_eq!(at(&layout, "night"), Cell { col: 6, row: 0, w: 1, h: 1 });
        assert_eq!(at(&layout, "share"), Cell { col: 4, row: 1, w: 1, h: 1 });
        assert_eq!(layout.rows(), 4);
    }

    #[test]
    fn place_fixes_item_and_frees_overlapped_fixed_items() {
        let mut layout = Layout::default();
        layout.place("night", 0, 3);
        layout.place("saver", 0, 3);
        assert_eq!(layout.items[0].id, "saver");
        assert_eq!(layout.items.iter().find(|item| item.id == "night").unwrap().at, None);
        assert_eq!(at(&layout, "saver"), Cell { col: 0, row: 3, w: 1, h: 1 });
        layout.place("batt", 7, 5);
        assert_eq!(at(&layout, "batt").col, 4, "clamped so it stays inside the grid");
    }

    #[test]
    fn resize_only_allows_catalog_sizes_and_cycles() {
        let mut layout = Layout::default();
        layout.resize("night", S42);
        assert_eq!(at(&layout, "night").w, 1);
        layout.cycle("night");
        assert_eq!(at(&layout, "night").w, 2);
        layout.cycle("night");
        assert_eq!(at(&layout, "night").w, 1);
        assert_eq!(Layout::nearest("vol", 2.2, 0.9), Some(S21));
        assert_eq!(Layout::nearest("vol", 3.6, 1.4), Some(S41));
    }

    #[test]
    fn add_remove_and_sanitize() {
        let mut layout = Layout::default();
        layout.remove("batt");
        assert!(!layout.contains("batt"));
        layout.add("batt");
        layout.add("batt");
        assert_eq!(layout.items.iter().filter(|item| item.id == "batt").count(), 1);
        let json = r#"{"items":[{"id":"cast","size":"1x1"},{"id":"vol","size":"4x2"},{"id":"vol","size":"1x1"}],"slots":["wifi","nope","",""]}"#;
        let layout = serde_json::from_str::<Layout>(json).unwrap().sanitize();
        assert_eq!(layout.items, vec![Item { id: "vol".into(), size: S12, at: None }]);
        assert_eq!(layout.slots[1], "");
        assert_eq!(layout.wide, [false; 4]);
    }

    #[test]
    fn wide_slots_follow_tile_size() {
        let mut layout = Layout::default();
        assert!(layout.can_wide(0) && !layout.can_wide(1) && layout.can_wide(2));
        layout.resize("conn", S41);
        assert!(layout.can_wide(2) && !layout.can_wide(3));
        layout.resize("conn", S21);
        assert!(!layout.can_wide(0));
    }
}
