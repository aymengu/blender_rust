//! Port of fsmenu.cc list logic: `fsmenu_insert_entry`, `fsmenu_remove_entry`,
//! `fsmenu_can_save`, `fsmenu_get_active_indices`, `ED_fsmenu_entry_get_name`.
//! The C linked lists become `Vec`s; no file-system access (same as Blender).
#![allow(dead_code)]

pub const SEP: char = '/';
pub const FSMENU_RECENT_MAX: usize = 10;
/// Stand-in for `FSMENU_CURRENT_FILE_ICON` (`ICON_CURRENT_FILE`).
pub const FSMENU_CURRENT_FILE_ICON: i32 = -2;

pub const FS_INSERT_SORTED: u32 = 1 << 0;
pub const FS_INSERT_SAVE: u32 = 1 << 1;
pub const FS_INSERT_FIRST: u32 = 1 << 2;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FsCategory {
    System,
    SystemBookmarks,
    Bookmarks,
    Recent,
    Other,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FsEntry {
    /// `None` is a separator.
    pub path: Option<String>,
    pub name: String,
    pub icon: i32,
    pub save: bool,
}

#[derive(Clone, Debug, Default)]
pub struct FsMenu {
    pub system: Vec<FsEntry>,
    pub system_bookmarks: Vec<FsEntry>,
    pub bookmarks: Vec<FsEntry>,
    pub recent: Vec<FsEntry>,
    pub other: Vec<FsEntry>,
}

impl FsMenu {
    pub fn category(&self, c: FsCategory) -> &Vec<FsEntry> {
        match c {
            FsCategory::System => &self.system,
            FsCategory::SystemBookmarks => &self.system_bookmarks,
            FsCategory::Bookmarks => &self.bookmarks,
            FsCategory::Recent => &self.recent,
            FsCategory::Other => &self.other,
        }
    }

    pub fn category_mut(&mut self, c: FsCategory) -> &mut Vec<FsEntry> {
        match c {
            FsCategory::System => &mut self.system,
            FsCategory::SystemBookmarks => &mut self.system_bookmarks,
            FsCategory::Bookmarks => &mut self.bookmarks,
            FsCategory::Recent => &mut self.recent,
            FsCategory::Other => &mut self.other,
        }
    }

    /// `ED_fsmenu_get_nentries`.
    pub fn nentries(&self, c: FsCategory) -> usize {
        self.category(c).len()
    }

    /// `fsmenu_can_save`.
    pub fn can_save(&self, c: FsCategory, idx: usize) -> bool {
        self.category(c).get(idx).is_some_and(|e| e.save)
    }

    /// `fsmenu_get_active_indices`: index of the entry whose path equals `dir`, or -1.
    pub fn active_index(&self, c: FsCategory, dir: &str) -> i32 {
        self.category(c)
            .iter()
            .position(|e| e.path.as_deref() == Some(dir))
            .map_or(-1, |i| i as i32)
    }

    /// `fsmenu_remove_entry`: only saved, non-separator entries can be removed.
    pub fn remove_entry(&mut self, c: FsCategory, idx: usize) {
        let list = self.category_mut(c);
        if list.get(idx).is_some_and(|e| e.save && e.path.is_some()) {
            list.remove(idx);
        }
    }

    /// `fsmenu_insert_entry`; returns true when a new entry was added.
    pub fn insert_entry(&mut self, c: FsCategory, path: &str, name: Option<&str>, icon: i32, flag: u32) -> bool {
        if path.is_empty() {
            return false;
        }
        let has_trailing = path.ends_with(SEP);
        let full = if has_trailing { path.to_string() } else { format!("{path}{SEP}") };
        let n = path.len();
        let list = self.category(c);
        // `fsm_prev = fsm_head` ("odd and not really correct" in Blender): starts at index 0.
        let mut prev: Option<usize> = if list.is_empty() { None } else { Some(0) };
        for i in 0..list.len() {
            let e = &list[i];
            if let Some(p) = &e.path {
                if e.icon == FSMENU_CURRENT_FILE_ICON {
                    prev = Some(i);
                    continue;
                }
                let cmp = ncmp(path.as_bytes(), p.as_bytes(), n);
                let tail = p.get(n..).unwrap_or("\u{0}");
                if cmp == 0 && tail == if has_trailing { "" } else { "/" } {
                    if flag & FS_INSERT_FIRST != 0 && i != 0 {
                        let e = self.category_mut(c).remove(i);
                        self.category_mut(c).insert(0, e);
                    }
                    return false;
                }
                if flag & FS_INSERT_SORTED != 0 && cmp < 0 {
                    break;
                }
            } else if flag & FS_INSERT_SAVE != 0 {
                break;
            }
            prev = Some(i);
        }
        // Inherit icon/name from the same path in another list.
        let (mut icon, mut name) = (icon, name.unwrap_or("").to_string());
        if matches!(c, FsCategory::SystemBookmarks | FsCategory::Bookmarks | FsCategory::Recent) {
            let mut cats = vec![FsCategory::Other, FsCategory::System, FsCategory::SystemBookmarks, FsCategory::Bookmarks];
            if c == FsCategory::Bookmarks {
                cats.pop();
            }
            'outer: for cat in cats.into_iter().rev() {
                for t in self.category(cat) {
                    if t.icon == FSMENU_CURRENT_FILE_ICON {
                        continue;
                    }
                    if t.path.as_deref() == Some(full.as_str()) {
                        icon = t.icon;
                        if !t.name.is_empty() && name.is_empty() {
                            name = t.name.clone();
                        }
                        break 'outer;
                    }
                }
            }
        }
        let entry = FsEntry { path: Some(full), name, icon, save: flag & FS_INSERT_SAVE != 0 };
        let list = self.category_mut(c);
        match prev {
            Some(_) if flag & FS_INSERT_FIRST != 0 => list.insert(0, entry),
            Some(p) => list.insert(p + 1, entry),
            None => list.insert(0, entry),
        }
        true
    }
}

/// `strncmp` on bytes (NUL padded).
fn ncmp(a: &[u8], b: &[u8], n: usize) -> i32 {
    for i in 0..n {
        let (x, y) = (a.get(i).copied().unwrap_or(0), b.get(i).copied().unwrap_or(0));
        if x != y {
            return if x < y { -1 } else { 1 };
        }
        if x == 0 {
            break;
        }
    }
    0
}

/// `fsmenu_entry_generate_name`: last path component, or "/" for the root.
pub fn generate_name(path: &str) -> String {
    let trimmed = path.trim_end_matches(SEP);
    match trimmed.rsplit(SEP).next() {
        Some(s) if !s.is_empty() => s.to_string(),
        _ => "/".to_string(),
    }
}

/// `ED_fsmenu_entry_get_name`.
pub fn entry_name(e: &FsEntry) -> String {
    if !e.name.is_empty() {
        return e.name.clone();
    }
    generate_name(e.path.as_deref().unwrap_or(""))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn paths(m: &FsMenu, c: FsCategory) -> Vec<String> {
        m.category(c).iter().map(|e| e.path.clone().unwrap_or_default()).collect()
    }

    #[test]
    fn insert_adds_trailing_slash_and_dedups() {
        let mut m = FsMenu::default();
        assert!(m.insert_entry(FsCategory::Bookmarks, "/home/a", None, 1, FS_INSERT_SAVE));
        assert!(!m.insert_entry(FsCategory::Bookmarks, "/home/a/", None, 1, FS_INSERT_SAVE));
        assert!(!m.insert_entry(FsCategory::Bookmarks, "/home/a", None, 1, 0));
        assert_eq!(paths(&m, FsCategory::Bookmarks), vec!["/home/a/"]);
        assert!(m.can_save(FsCategory::Bookmarks, 0));
        assert!(!m.insert_entry(FsCategory::Bookmarks, "", None, 0, 0));
    }

    #[test]
    fn insert_first_and_dup_moves_to_front() {
        let mut m = FsMenu::default();
        m.insert_entry(FsCategory::Recent, "/a", None, 0, 0);
        m.insert_entry(FsCategory::Recent, "/b", None, 0, 0);
        m.insert_entry(FsCategory::Recent, "/c", None, 0, FS_INSERT_FIRST);
        assert_eq!(paths(&m, FsCategory::Recent), vec!["/c/", "/a/", "/b/"]);
        assert!(!m.insert_entry(FsCategory::Recent, "/b", None, 0, FS_INSERT_FIRST));
        assert_eq!(paths(&m, FsCategory::Recent), vec!["/b/", "/c/", "/a/"]);
    }

    #[test]
    fn save_inserts_before_separator() {
        let mut m = FsMenu::default();
        m.bookmarks.push(FsEntry { path: Some("/x/".into()), save: true, ..Default::default() });
        m.bookmarks.push(FsEntry::default()); // separator
        m.bookmarks.push(FsEntry { path: Some("/auto/".into()), ..Default::default() });
        m.insert_entry(FsCategory::Bookmarks, "/new", None, 0, FS_INSERT_SAVE);
        assert_eq!(paths(&m, FsCategory::Bookmarks), vec!["/x/", "/new/", "", "/auto/"]);
    }

    #[test]
    fn remove_only_saved_non_separator() {
        let mut m = FsMenu::default();
        m.insert_entry(FsCategory::Bookmarks, "/keep", None, 0, 0);
        m.insert_entry(FsCategory::Bookmarks, "/del", None, 0, FS_INSERT_SAVE);
        m.remove_entry(FsCategory::Bookmarks, 0);
        assert_eq!(m.nentries(FsCategory::Bookmarks), 2);
        let idx = m.active_index(FsCategory::Bookmarks, "/del/");
        assert_eq!(idx, 1);
        m.remove_entry(FsCategory::Bookmarks, idx as usize);
        assert_eq!(paths(&m, FsCategory::Bookmarks), vec!["/keep/"]);
        assert_eq!(m.active_index(FsCategory::Bookmarks, "/nope/"), -1);
    }

    #[test]
    fn inherits_icon_and_name_from_other_list() {
        let mut m = FsMenu::default();
        m.system.push(FsEntry { path: Some("/mnt/d/".into()), name: "Disk".into(), icon: 7, save: false });
        m.insert_entry(FsCategory::Bookmarks, "/mnt/d", None, 3, FS_INSERT_SAVE);
        let e = &m.bookmarks[0];
        assert_eq!((e.icon, e.name.as_str()), (7, "Disk"));
    }

    #[test]
    fn generated_names() {
        assert_eq!(generate_name("/home/user/docs/"), "docs");
        assert_eq!(generate_name("/"), "/");
        let e = FsEntry { path: Some("/a/b/".into()), ..Default::default() };
        assert_eq!(entry_name(&e), "b");
    }
}
