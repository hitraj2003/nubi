//! Controls notch tab (Phase 3). Stage A: grid, edit mode and sample tile state.
//! Windows access comes in later stages (see docs/plans/2026-11-29-controls-native.md).
pub(crate) mod layout;

use crate::{ControlChoice, ControlDevice, ControlSlot, ControlTile, ControlsData, NotchWindow};
use layout::{Layout, CATALOG, CONN_KEYS};
use slint::{ComponentHandle, Model, VecModel};
use std::{cell::RefCell, collections::BTreeMap, rc::Rc};

/// Sample on/off and slider state until the Windows back ends land (stages B and D).
struct Sample {
    on: BTreeMap<&'static str, bool>,
    values: BTreeMap<&'static str, f32>,
    muted: bool,
}

impl Default for Sample {
    fn default() -> Self {
        let on = [("wifi", true), ("bt", true), ("air", false), ("hot", false), ("share", false), ("focus", false), ("night", true), ("saver", false)];
        Self {
            on: on.into_iter().collect(),
            values: [("bri", 70.), ("vol", 46.)].into_iter().collect(),
            muted: false,
        }
    }
}

impl Sample {
    fn sub(&self, key: &str) -> String {
        let on = self.on.get(key).copied().unwrap_or(false);
        match key {
            "wifi" if on => "Connected".into(),
            "project" => "PC screen only".into(),
            "settings" => "Open Windows Settings".into(),
            "focus" if on => "Do not disturb".into(),
            _ if on => "On".into(),
            _ => "Off".into(),
        }
    }
}

pub struct Controls {
    layout: Layout,
    /// Layout shown while a move or resize drag is in progress.
    preview: Option<Layout>,
    sample: Sample,
    tiles: Rc<VecModel<ControlTile>>,
    slots: Rc<VecModel<ControlSlot>>,
}

impl Controls {
    pub fn connect(ui: &NotchWindow) -> Rc<RefCell<Self>> {
        let this = Rc::new(RefCell::new(Self {
            layout: layout::load(),
            preview: None,
            sample: Sample::default(),
            tiles: Rc::new(VecModel::default()),
            slots: Rc::new(VecModel::default()),
        }));
        let data = ui.global::<ControlsData>();
        data.set_tiles(this.borrow().tiles.clone().into());
        data.set_slots(this.borrow().slots.clone().into());
        let choices: Vec<ControlChoice> = CONN_KEYS.iter().map(|&(key, name)| ControlChoice { key: key.into(), name: name.into() }).collect();
        data.set_slot_choices(Rc::new(VecModel::from(choices)).into());
        let devices = [("head", "Headphones", 64, false), ("mouse", "Mouse", 12, false), ("keys", "Keyboard", 88, true), ("pad", "Controller", -1, false)];
        let devices: Vec<ControlDevice> = devices
            .iter()
            .map(|&(icon, name, percent, charging)| ControlDevice { icon: icon.into(), name: name.into(), percent, charging })
            .collect();
        data.set_devices(Rc::new(VecModel::from(devices)).into());
        data.set_output_name("Speakers".into());

        // Each callback edits state, saves the layout when it changed, then refreshes the models.
        macro_rules! on {
            ($setter:ident, |$this:ident $(, $arg:ident : $ty:ty)*| $body:expr) => {{
                let owner = this.clone();
                let weak = ui.as_weak();
                data.$setter(move |$($arg: $ty),*| {
                    if let Some(ui) = weak.upgrade() {
                        let mut guard = owner.borrow_mut();
                        let $this = &mut *guard;
                        let save: bool = $body;
                        if save {
                            if let Err(error) = layout::save(&$this.layout) {
                                eprintln!("[nubi] controls layout not saved: {error}");
                            }
                        }
                        $this.update(&ui);
                    }
                });
            }};
        }
        on!(on_toggle, |this, id: slint::SharedString| {
            if let Some(on) = this.sample.on.get_mut(id.as_str()) {
                *on = !*on;
            }
            false
        });
        on!(on_toggle_slot, |this, index: i32| {
            let key = usize::try_from(index).ok().and_then(|index| this.layout.slots.get(index)).cloned().unwrap_or_default();
            if let Some(on) = this.sample.on.get_mut(key.as_str()) {
                *on = !*on;
                // Airplane mode turns the radios off, as Windows does.
                if key == "air" && *on {
                    for radio in ["wifi", "bt"] {
                        this.sample.on.insert(radio, false);
                    }
                }
            }
            false
        });
        on!(on_toggle_mute, |this| {
            this.sample.muted = !this.sample.muted;
            false
        });
        on!(on_set_value, |this, id: slint::SharedString, value: f32| {
            if let Some(slot) = this.sample.values.get_mut(id.as_str()) {
                *slot = value.clamp(0., 100.);
                if id == "vol" {
                    this.sample.muted = false;
                }
            }
            false
        });
        on!(on_place, |this, id: slint::SharedString, col: i32, row: i32| {
            let mut preview = this.layout.clone();
            preview.place(&id, u8::try_from(col.max(0)).unwrap_or(0), u16::try_from(row.max(0)).unwrap_or(0));
            this.preview = Some(preview);
            false
        });
        on!(on_cycle, |this, id: slint::SharedString| {
            this.preview = None;
            this.layout.cycle(&id);
            true
        });
        on!(on_resize, |this, id: slint::SharedString, w: f32, h: f32| {
            // Grow from the tile's current corner: pin it there, then apply the nearest allowed size.
            let mut preview = this.layout.clone();
            if let Some(index) = preview.items.iter().position(|item| item.id == id.as_str()) {
                let cell = preview.pack()[index];
                preview.place(&id, cell.col, cell.row);
            }
            if let Some(size) = Layout::nearest(&id, w, h) {
                preview.resize(&id, size);
            }
            this.preview = Some(preview);
            false
        });
        on!(on_commit_preview, |this| {
            match this.preview.take() {
                Some(preview) => {
                    this.layout = preview;
                    true
                }
                None => false,
            }
        });
        on!(on_end_preview, |this| {
            this.preview = None;
            false
        });
        on!(on_remove, |this, id: slint::SharedString| {
            this.layout.remove(&id);
            true
        });
        on!(on_add, |this, id: slint::SharedString| {
            this.layout.add(&id);
            true
        });
        on!(on_reset, |this| {
            this.layout = Layout::default();
            true
        });
        on!(on_set_slot, |this, index: i32, key: slint::SharedString| {
            if let Some(slot) = usize::try_from(index).ok().and_then(|index| this.layout.slots.get_mut(index)) {
                *slot = key.into();
            }
            true
        });
        on!(on_flip_wide, |this, index: i32| {
            if let Ok(index) = usize::try_from(index) {
                if index < 4 && this.layout.can_wide(index) {
                    this.layout.wide[index] = !this.layout.wide[index];
                }
            }
            true
        });
        on!(on_done_editing, |this| {
            let _ = this;
            false
        });
        this.borrow().update(ui);
        this
    }

    fn update(&self, ui: &NotchWindow) {
        let layout = self.preview.as_ref().unwrap_or(&self.layout);
        let cells = layout.pack();
        for (index, tile) in CATALOG.iter().enumerate() {
            let placed = layout.items.iter().position(|item| item.id == tile.id);
            let cell = placed.map(|index| cells[index]);
            let previous = self.tiles.row_data(index);
            let row = ControlTile {
                id: tile.id.into(),
                name: tile.name.into(),
                icon: tile.icon.into(),
                section: tile.section.into(),
                shown: cell.is_some(),
                toggle: tile.toggle,
                on: self.sample.on.get(tile.id).copied().unwrap_or(false),
                sub: self.sample.sub(tile.id).into(),
                // A removed tile keeps its last cell so it does not fly in from the corner when re-added.
                col: cell.map_or_else(|| previous.as_ref().map_or(0, |row| row.col), |cell| i32::from(cell.col)),
                row: cell.map_or_else(|| previous.as_ref().map_or(0, |row| row.row), |cell| i32::from(cell.row)),
                w: cell.map_or_else(|| previous.as_ref().map_or(1, |row| row.w), |cell| i32::from(cell.w)),
                h: cell.map_or_else(|| previous.as_ref().map_or(1, |row| row.h), |cell| i32::from(cell.h)),
                value: self.sample.values.get(tile.id).copied().unwrap_or(0.),
            };
            if previous.as_ref() != Some(&row) {
                if index < self.tiles.row_count() {
                    self.tiles.set_row_data(index, row);
                } else {
                    self.tiles.push(row);
                }
            }
        }
        for (index, key) in self.layout.slots.iter().enumerate() {
            let row = ControlSlot {
                key: key.as_str().into(),
                name: CONN_KEYS.iter().find(|(k, _)| k == key).map_or("", |(_, name)| name).into(),
                on: self.sample.on.get(key.as_str()).copied().unwrap_or(false),
                wide: self.layout.wide[index],
                can_wide: self.layout.can_wide(index),
                sub: self.sample.sub(key).into(),
            };
            if self.slots.row_data(index).as_ref() != Some(&row) {
                if index < self.slots.row_count() {
                    self.slots.set_row_data(index, row);
                } else {
                    self.slots.push(row);
                }
            }
        }
        let data = ui.global::<ControlsData>();
        data.set_rows(i32::from(layout.rows()));
        data.set_muted(self.sample.muted);
    }
}
