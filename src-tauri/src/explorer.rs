use crate::{
    filesystem,
    selection::{Selection, SelectionUpdate, MAX_INPUTS},
};
use std::ffi::OsString;
use std::path::PathBuf;
use std::sync::Mutex;

#[derive(Default)]
pub struct Inbox {
    pending: Mutex<Vec<PathBuf>>,
}

impl Inbox {
    #[cfg(windows)]
    pub fn receive(&self, arguments: impl IntoIterator<Item = OsString>) -> bool {
        let mut arguments = arguments.into_iter().skip(1);
        if arguments.next().as_deref() != Some(std::ffi::OsStr::new("--open-in-fileforge")) {
            return false;
        }
        let mut pending = self.pending.lock().unwrap();
        let length = pending.len();
        pending.extend(
            arguments
                .take(MAX_INPUTS + 1 - length)
                .map(PathBuf::from)
                .filter(|path| {
                    path.is_absolute()
                        && path
                            .extension()
                            .and_then(|value| value.to_str())
                            .is_some_and(|ext| {
                                ["png", "jpg", "jpeg", "webp"]
                                    .iter()
                                    .any(|value| ext.eq_ignore_ascii_case(value))
                            })
                }),
        );
        length != pending.len()
    }

    pub fn take(&self, selection: &Selection) -> SelectionUpdate {
        let pending = std::mem::take(&mut *self.pending.lock().unwrap());
        let mut seen = std::collections::HashSet::new();
        let paths: Vec<_> = pending
            .iter()
            .filter_map(|path| filesystem::local_path(path).ok())
            .filter(|path| path.is_file() && seen.insert(path.clone()))
            .collect();
        selection.register(&paths)
    }
}
