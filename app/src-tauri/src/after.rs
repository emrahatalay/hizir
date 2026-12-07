//! What to do when one download finishes, chosen in its progress window ("Bitince").
//! Kept in memory: like IDM, the choice applies to this run only.

use std::{
    collections::HashMap,
    sync::{Mutex, PoisonError},
};

use hizir_core::domain::{DownloadId, DownloadView};
use serde::{Deserialize, Serialize};
use tauri::AppHandle;
use tauri_plugin_opener::OpenerExt;

use crate::system;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[allow(clippy::struct_excessive_bools, reason = "independent check boxes")]
pub struct AfterDone {
    pub open_file: bool,
    pub reveal_file: bool,
    pub play_sound: bool,
    pub power_off: bool,
}

#[derive(Debug, Default)]
pub struct AfterDoneTable(Mutex<HashMap<DownloadId, AfterDone>>);

impl AfterDoneTable {
    fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<DownloadId, AfterDone>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn get(&self, id: DownloadId) -> AfterDone {
        self.lock().get(&id).copied().unwrap_or_default()
    }

    pub fn set(&self, ids: &[DownloadId], actions: AfterDone) {
        let mut table = self.lock();
        for id in ids {
            if actions == AfterDone::default() {
                table.remove(id);
            } else {
                table.insert(*id, actions);
            }
        }
    }

    pub fn forget(&self, id: DownloadId) {
        self.lock().remove(&id);
    }

    /// Runs and forgets the actions of a completed download. Returns whether the computer
    /// should be powered off (the caller stops the engine first).
    pub fn run(&self, app: &AppHandle, view: &DownloadView) -> bool {
        let Some(actions) = self.lock().remove(&view.id) else {
            return false;
        };
        if let Some(name) = &view.file_name {
            let path = std::path::Path::new(&view.directory).join(name);
            if actions.open_file {
                let _ = app.opener().open_path(path.to_string_lossy(), None::<&str>);
            } else if actions.reveal_file {
                let _ = app.opener().reveal_item_in_dir(&path);
            }
        }
        if actions.play_sound {
            system::play_done_sound();
        }
        actions.power_off
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_choice_removes_the_entry() {
        let table = AfterDoneTable::default();
        let id = DownloadId(7);
        let actions = AfterDone {
            play_sound: true,
            ..AfterDone::default()
        };
        table.set(&[id, DownloadId(8)], actions);
        assert_eq!(table.get(id), actions);
        table.set(&[id], AfterDone::default());
        assert_eq!(table.get(id), AfterDone::default());
        assert_eq!(table.get(DownloadId(8)), actions);
    }
}
