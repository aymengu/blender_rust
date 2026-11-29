//! Port of folder_history.cc `FolderList` (back/forward directory lists).
#![allow(dead_code)]

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FolderList {
    folders: Vec<String>,
}

impl FolderList {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn is_empty(&self) -> bool {
        self.folders.is_empty()
    }

    pub fn len(&self) -> usize {
        self.folders.len()
    }

    /// `folderlist_popdir`: drops the current (last) dir; returns the new last dir if any.
    pub fn popdir(&mut self) -> Option<&str> {
        self.folders.pop()?;
        self.folders.last().map(|s| s.as_str())
    }

    /// `folderlist_pushdir`: ignores empty dirs and a dir equal to the last entry.
    pub fn pushdir(&mut self, dir: &str) {
        if dir.is_empty() {
            return;
        }
        if self.folders.last().is_some_and(|l| l == dir) {
            return;
        }
        self.folders.push(dir.to_string());
    }

    /// `folderlist_peeklastdir`.
    pub fn peeklastdir(&self) -> Option<&str> {
        self.folders.last().map(|s| s.as_str())
    }

    pub fn clear(&mut self) {
        self.folders.clear();
    }
}

/// `folderlist_clear_next`: true when `folders_next` should be cleared, i.e. it has entries and
/// the last previous folder differs from the current directory.
pub fn folderlist_clear_next(next: &FolderList, prev: &FolderList, current_dir: &str) -> bool {
    if next.is_empty() {
        return false;
    }
    match prev.peeklastdir() {
        None => false,
        Some(last) => last != current_dir,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn push_dedups_last_and_ignores_empty() {
        let mut l = FolderList::new();
        l.pushdir("");
        l.pushdir("/a");
        l.pushdir("/a");
        l.pushdir("/b");
        l.pushdir("/a");
        assert_eq!(l.len(), 3);
        assert_eq!(l.peeklastdir(), Some("/a"));
    }

    #[test]
    fn pop_returns_previous() {
        let mut l = FolderList::new();
        assert_eq!(l.popdir(), None);
        l.pushdir("/a");
        l.pushdir("/b");
        assert_eq!(l.popdir(), Some("/a"));
        assert_eq!(l.popdir(), None);
        assert!(l.is_empty());
        assert_eq!(l.peeklastdir(), None);
    }

    #[test]
    fn clear_next_conditions() {
        let mut next = FolderList::new();
        let mut prev = FolderList::new();
        assert!(!folderlist_clear_next(&next, &prev, "/a"));
        next.pushdir("/n");
        assert!(!folderlist_clear_next(&next, &prev, "/a")); // no previous folder
        prev.pushdir("/a");
        assert!(!folderlist_clear_next(&next, &prev, "/a")); // back/forward ops keep next
        assert!(folderlist_clear_next(&next, &prev, "/b")); // user navigated elsewhere
    }
}
