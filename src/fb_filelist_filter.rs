//! Port of filelist_filter.cc: `is_filtered_hidden`, name/relpath pattern filters,
//! `is_filtered_file_type` and `is_filtered_file` (asset/ID filters are out of scope).
#![allow(dead_code)]

pub const FILE_TYPE_BLENDER: u32 = 1 << 2;
pub const FILE_TYPE_BLENDER_BACKUP: u32 = 1 << 3;
pub const FILE_TYPE_FOLDER: u32 = 1 << 11;
pub const FILE_TYPE_ASSET: u32 = 1 << 28;
pub const FILE_TYPE_DIR: u32 = 1 << 30;
pub const FILE_TYPE_BLENDERLIB: u32 = 1 << 31;

pub const FLF_DO_FILTER: u32 = 1 << 0;
pub const FLF_HIDE_DOT: u32 = 1 << 1;
pub const FLF_HIDE_PARENT: u32 = 1 << 2;
pub const FLF_HIDE_LIB_DIR: u32 = 1 << 3;
pub const FLF_ASSETS_ONLY: u32 = 1 << 4;

#[derive(Clone, Debug, Default)]
pub struct FileListFilter {
    pub filter: u32,
    pub flags: u32,
    pub filter_search: String,
}

#[derive(Clone, Debug, Default)]
pub struct FilterEntry {
    pub relpath: String,
    pub name: String,
    pub typeflag: u32,
    /// `attributes & FILE_ATTR_HIDDEN`.
    pub hidden: bool,
}

/// `fnmatch(pattern, s, FNM_CASEFOLD)` == 0: `*`, `?`, `[set]`/`[!set]` with ranges, `\` escape.
pub fn fnmatch_casefold(pattern: &str, s: &str) -> bool {
    let p: Vec<char> = pattern.chars().flat_map(|c| c.to_lowercase()).collect();
    let t: Vec<char> = s.chars().flat_map(|c| c.to_lowercase()).collect();
    glob(&p, &t)
}

fn glob(p: &[char], t: &[char]) -> bool {
    let Some(&c) = p.first() else { return t.is_empty() };
    match c {
        '*' => {
            let rest = &p[1..];
            (0..=t.len()).any(|i| glob(rest, &t[i..]))
        }
        '?' => !t.is_empty() && glob(&p[1..], &t[1..]),
        '[' => {
            let Some(&ch) = t.first() else { return false };
            match match_set(&p[1..], ch) {
                Some((matched, used)) => matched && glob(&p[1 + used..], &t[1..]),
                None => ch == '[' && glob(&p[1..], &t[1..]), // unterminated: literal '['
            }
        }
        '\\' if p.len() > 1 => t.first() == Some(&p[1]) && glob(&p[2..], &t[1..]),
        _ => t.first() == Some(&c) && glob(&p[1..], &t[1..]),
    }
}

/// Matches `ch` against a bracket set body; returns (matched, chars consumed incl. `]`).
fn match_set(p: &[char], ch: char) -> Option<(bool, usize)> {
    let mut i = 0;
    let negate = matches!(p.first(), Some('!') | Some('^'));
    if negate {
        i = 1;
    }
    let start = i;
    let mut matched = false;
    loop {
        let c = *p.get(i)?;
        if c == ']' && i > start {
            return Some((matched != negate, i + 1));
        }
        if p.get(i + 1) == Some(&'-') && p.get(i + 2).is_some_and(|&e| e != ']') {
            let hi = p[i + 2];
            if c <= ch && ch <= hi {
                matched = true;
            }
            i += 3;
        } else {
            if c == ch {
                matched = true;
            }
            i += 1;
        }
    }
}

fn is_curr_or_parent(n: &str) -> bool {
    n == "." || n == ".."
}

/// `is_filtered_hidden`: true if the entry should be hidden.
pub fn is_filtered_hidden(filename: &str, filter: &FileListFilter, file: &FilterEntry) -> bool {
    if filename == "." {
        return true;
    }
    if filter.flags & FLF_HIDE_PARENT != 0 && filename == ".." {
        return true;
    }
    if filter.flags & FLF_HIDE_DOT != 0 && file.hidden {
        return true;
    }
    file.typeflag & FILE_TYPE_DIR == 0
        && file.typeflag & FILE_TYPE_BLENDERLIB != 0
        && filter.flags & FLF_ASSETS_ONLY != 0
        && file.typeflag & FILE_TYPE_ASSET == 0
}

fn is_filtered_file_relpath(file: &FilterEntry, filter: &FileListFilter) -> bool {
    filter.filter_search.is_empty() || fnmatch_casefold(&filter.filter_search, &file.relpath)
}

fn is_filtered_file_name(file: &FilterEntry, filter: &FileListFilter) -> bool {
    filter.filter_search.is_empty() || fnmatch_casefold(&filter.filter_search, &file.name)
}

/// `is_filtered_file_type`: true when the file should be in the result set.
pub fn is_filtered_file_type(file: &FilterEntry, filter: &FileListFilter) -> bool {
    if is_filtered_hidden(&file.relpath, filter, file) {
        return false;
    }
    if is_curr_or_parent(&file.relpath) {
        return false;
    }
    if filter.filter != 0 && filter.flags & FLF_DO_FILTER != 0 {
        if file.typeflag & FILE_TYPE_DIR != 0 {
            if file.typeflag & (FILE_TYPE_BLENDERLIB | FILE_TYPE_BLENDER | FILE_TYPE_BLENDER_BACKUP) != 0 {
                if filter.filter & (FILE_TYPE_BLENDER | FILE_TYPE_BLENDER_BACKUP) == 0 {
                    return false;
                }
            } else if filter.filter & FILE_TYPE_FOLDER == 0 {
                return false;
            }
        } else if file.typeflag & filter.filter == 0 {
            return false;
        }
    }
    true
}

/// `is_filtered_file`.
pub fn is_filtered_file(file: &FilterEntry, filter: &FileListFilter) -> bool {
    is_filtered_file_type(file, filter)
        && (is_filtered_file_relpath(file, filter) || is_filtered_file_name(file, filter))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn e(name: &str, typeflag: u32) -> FilterEntry {
        FilterEntry { relpath: name.into(), name: name.into(), typeflag, hidden: false }
    }

    #[test]
    fn glob_basics() {
        assert!(fnmatch_casefold("*.blend", "Scene.BLEND"));
        assert!(fnmatch_casefold("a?c", "ABC"));
        assert!(fnmatch_casefold("*cube*", "my_Cube_01.png"));
        assert!(!fnmatch_casefold("*.png", "a.jpg"));
        assert!(fnmatch_casefold("[a-c]x", "bx"));
        assert!(!fnmatch_casefold("[!a-c]x", "bx"));
        assert!(fnmatch_casefold("a\\*b", "a*b"));
        assert!(!fnmatch_casefold("a\\*b", "axb"));
        assert!(fnmatch_casefold("", ""));
    }

    #[test]
    fn hidden_and_dots() {
        let f = FileListFilter { flags: FLF_HIDE_DOT | FLF_HIDE_PARENT, ..Default::default() };
        let mut hid = e(".git", FILE_TYPE_DIR);
        hid.hidden = true;
        assert!(is_filtered_hidden(".", &f, &hid));
        assert!(is_filtered_hidden("..", &f, &e("..", FILE_TYPE_DIR)));
        assert!(is_filtered_hidden(".git", &f, &hid));
        assert!(!is_filtered_hidden("..", &FileListFilter::default(), &e("..", 0)));
        assert!(!is_filtered_file(&e("..", FILE_TYPE_DIR), &FileListFilter::default()));
    }

    #[test]
    fn type_filter_and_dirs() {
        let f = FileListFilter { filter: FILE_TYPE_BLENDER, flags: FLF_DO_FILTER, ..Default::default() };
        assert!(is_filtered_file(&e("a.blend", FILE_TYPE_BLENDER), &f));
        assert!(!is_filtered_file(&e("a.png", 1 << 4), &f));
        assert!(!is_filtered_file(&e("dir", FILE_TYPE_DIR), &f)); // folders need FILE_TYPE_FOLDER
        let f2 = FileListFilter { filter: FILE_TYPE_FOLDER, ..f.clone() };
        assert!(is_filtered_file(&e("dir", FILE_TYPE_DIR), &f2));
        assert!(is_filtered_file(&e("lib.blend", FILE_TYPE_DIR | FILE_TYPE_BLENDER), &f));
        assert!(!is_filtered_file(&e("lib.blend", FILE_TYPE_DIR | FILE_TYPE_BLENDER), &f2));
        // no type filter active: everything passes
        assert!(is_filtered_file(&e("x", 1 << 4), &FileListFilter::default()));
    }

    #[test]
    fn search_string_matches_name_or_relpath() {
        let f = FileListFilter { filter_search: "*cube*".into(), ..Default::default() };
        assert!(is_filtered_file(&e("Cube.blend", FILE_TYPE_BLENDER), &f));
        assert!(!is_filtered_file(&e("sphere.blend", FILE_TYPE_BLENDER), &f));
        let mut x = e("sub/cube.txt", 0);
        x.name = "other".into();
        assert!(is_filtered_file(&x, &f)); // relpath matches even if name does not
    }

    #[test]
    fn assets_only_hides_non_assets() {
        let f = FileListFilter { flags: FLF_ASSETS_ONLY, ..Default::default() };
        let lib = e("Mesh", FILE_TYPE_BLENDERLIB);
        assert!(is_filtered_hidden("Mesh", &f, &lib));
        assert!(!is_filtered_hidden("Mesh", &f, &e("Mesh", FILE_TYPE_BLENDERLIB | FILE_TYPE_ASSET)));
        assert!(!is_filtered_hidden("Dir", &f, &e("Dir", FILE_TYPE_BLENDERLIB | FILE_TYPE_DIR)));
    }
}
