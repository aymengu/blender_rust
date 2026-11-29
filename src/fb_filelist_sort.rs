//! Port of filelist_sort.cc comparators (name/date/size/extension) plus `BLI_strcasecmp_natural`
//! and `BLI_strcasecmp` from blenlib/intern/string.cc.
#![allow(dead_code)]

use std::cmp::Ordering;

pub const FILE_TYPE_BLENDER: u32 = 1 << 2;
pub const FILE_TYPE_BLENDER_BACKUP: u32 = 1 << 3;
pub const FILE_TYPE_DIR: u32 = 1 << 30;
pub const FILE_TYPE_BLENDERLIB: u32 = 1 << 31;

#[derive(Clone, Debug, Default)]
pub struct FileEntry {
    pub relpath: String,
    pub name: String,
    pub typeflag: u32,
    pub blentype: i32,
    /// `local_data.id != nullptr`.
    pub has_local_id: bool,
    pub mtime: i64,
    pub size: u64,
}

fn byte(s: &[u8], i: usize) -> u8 {
    s.get(i).copied().unwrap_or(0)
}

fn strcmp(a: &[u8], b: &[u8]) -> i32 {
    match a.cmp(b) {
        Ordering::Less => -1,
        Ordering::Equal => 0,
        Ordering::Greater => 1,
    }
}

/// `BLI_strcasecmp`.
pub fn strcasecmp(a: &str, b: &str) -> i32 {
    let (a, b) = (a.as_bytes(), b.as_bytes());
    let mut i = 0;
    loop {
        let (c1, c2) = (byte(a, i).to_ascii_lowercase(), byte(b, i).to_ascii_lowercase());
        if c1 < c2 {
            return -1;
        }
        if c1 > c2 {
            return 1;
        }
        if c1 == 0 {
            return 0;
        }
        i += 1;
    }
}

fn left_number_strcmp(s1: &[u8], s2: &[u8], tiebreaker: &mut i32) -> i32 {
    let (mut p1, mut p2) = (0, 0);
    let (mut z1, mut z2) = (0, 0);
    while byte(s1, p1) == b'0' {
        z1 += 1;
        p1 += 1;
    }
    while byte(s2, p2) == b'0' {
        z2 += 1;
        p2 += 1;
    }
    let mut numdigit = 0;
    loop {
        let (d1, d2) = (byte(s1, p1 + numdigit).is_ascii_digit(), byte(s2, p2 + numdigit).is_ascii_digit());
        if d1 && d2 {
            numdigit += 1;
            continue;
        }
        if d1 {
            return 1;
        }
        if d2 {
            return -1;
        }
        break;
    }
    if numdigit > 0 {
        let c = strcmp(&s1[p1..p1 + numdigit], &s2[p2..p2 + numdigit]);
        if c != 0 {
            return c;
        }
    }
    if *tiebreaker == 0 {
        if z1 > z2 {
            *tiebreaker = 1;
        } else if z1 < z2 {
            *tiebreaker = -1;
        }
    }
    0
}

/// `BLI_strcasecmp_natural`.
pub fn strcasecmp_natural(a: &str, b: &str) -> i32 {
    let (s1, s2) = (a.as_bytes(), b.as_bytes());
    let (mut d1, mut d2) = (0usize, 0usize);
    let mut tiebreaker = 0;
    loop {
        if byte(s1, d1).is_ascii_digit() && byte(s2, d2).is_ascii_digit() {
            let n = left_number_strcmp(&s1[d1..], &s2[d2..], &mut tiebreaker);
            if n != 0 {
                return n;
            }
            d1 += 1;
            while byte(s1, d1).is_ascii_digit() {
                d1 += 1;
            }
            d2 += 1;
            while byte(s2, d2).is_ascii_digit() {
                d2 += 1;
            }
        }
        if byte(s1, d1) == 0 || byte(s2, d2) == 0 {
            break;
        }
        let (c1, c2) = (byte(s1, d1).to_ascii_lowercase(), byte(s2, d2).to_ascii_lowercase());
        if c1 != c2 {
            if c1 == b'.' {
                return -1;
            }
            if c2 == b'.' {
                return 1;
            }
            return if c1 < c2 { -1 } else { 1 };
        }
        d1 += 1;
        d2 += 1;
    }
    if tiebreaker != 0 {
        return tiebreaker;
    }
    strcmp(s1, s2)
}

fn inv(val: i32, inverted: bool) -> i32 {
    if inverted { -val } else { val }
}

/// `compare_tiebreaker`.
pub fn compare_tiebreaker(e1: &FileEntry, e2: &FileEntry) -> i32 {
    let order = strcasecmp_natural(&e1.name, &e2.name);
    if order != 0 {
        return order;
    }
    if e1.has_local_id && e2.has_local_id {
        if e1.blentype < e2.blentype {
            return -1;
        }
        if e1.blentype > e2.blentype {
            return 1;
        }
    }
    if e1.has_local_id && !e2.has_local_id {
        return -1;
    }
    if !e1.has_local_id && e2.has_local_id {
        return 1;
    }
    0
}

/// `compare_direntry_generic` (never inverted).
pub fn compare_direntry_generic(e1: &FileEntry, e2: &FileEntry) -> i32 {
    let blend = FILE_TYPE_BLENDER | FILE_TYPE_BLENDER_BACKUP;
    if e1.typeflag & FILE_TYPE_DIR != 0 {
        if e2.typeflag & FILE_TYPE_DIR != 0 {
            if e1.typeflag & FILE_TYPE_BLENDERLIB != 0 {
                if e2.typeflag & FILE_TYPE_BLENDERLIB == 0 {
                    return 1;
                }
            } else if e2.typeflag & FILE_TYPE_BLENDERLIB != 0 {
                return -1;
            } else if e1.typeflag & blend != 0 {
                if e2.typeflag & blend == 0 {
                    return 1;
                }
            } else if e2.typeflag & blend != 0 {
                return -1;
            }
        } else {
            return -1;
        }
    } else if e2.typeflag & FILE_TYPE_DIR != 0 {
        return 1;
    }
    if e1.relpath == "." {
        return -1;
    }
    if e2.relpath == "." {
        return 1;
    }
    if e1.relpath == ".." {
        return -1;
    }
    if e2.relpath == ".." {
        return 1;
    }
    0
}

pub fn compare_name(e1: &FileEntry, e2: &FileEntry, inverted: bool) -> i32 {
    let r = compare_direntry_generic(e1, e2);
    if r != 0 {
        return r;
    }
    inv(compare_tiebreaker(e1, e2), inverted)
}

pub fn compare_date(e1: &FileEntry, e2: &FileEntry, inverted: bool) -> i32 {
    let r = compare_direntry_generic(e1, e2);
    if r != 0 {
        return r;
    }
    match e1.mtime.cmp(&e2.mtime) {
        Ordering::Less => inv(1, inverted),
        Ordering::Greater => inv(-1, inverted),
        Ordering::Equal => inv(compare_tiebreaker(e1, e2), inverted),
    }
}

pub fn compare_size(e1: &FileEntry, e2: &FileEntry, inverted: bool) -> i32 {
    let r = compare_direntry_generic(e1, e2);
    if r != 0 {
        return r;
    }
    match e1.size.cmp(&e2.size) {
        Ordering::Less => inv(1, inverted),
        Ordering::Greater => inv(-1, inverted),
        Ordering::Equal => inv(compare_tiebreaker(e1, e2), inverted),
    }
}

fn suffix(relpath: &str) -> &str {
    if let Some(i) = relpath.find(".blend.gz") {
        return &relpath[i..];
    }
    relpath.rfind('.').map_or("", |i| &relpath[i..])
}

pub fn compare_extension(e1: &FileEntry, e2: &FileEntry, inverted: bool) -> i32 {
    let r = compare_direntry_generic(e1, e2);
    if r != 0 {
        return r;
    }
    let (l1, l2) = (e1.typeflag & FILE_TYPE_BLENDERLIB != 0, e2.typeflag & FILE_TYPE_BLENDERLIB != 0);
    if l1 && !l2 {
        return -1;
    }
    if !l1 && l2 {
        return 1;
    }
    if l1 && l2 {
        let (d1, d2) = (e1.typeflag & FILE_TYPE_DIR != 0, e2.typeflag & FILE_TYPE_DIR != 0);
        if d1 && !d2 {
            return 1;
        }
        if !d1 && d2 {
            return -1;
        }
        if e1.blentype < e2.blentype {
            return inv(-1, inverted);
        }
        if e1.blentype > e2.blentype {
            return inv(1, inverted);
        }
    } else {
        let c = strcasecmp(suffix(&e1.relpath), suffix(&e2.relpath));
        if c != 0 {
            return inv(c, inverted);
        }
    }
    inv(compare_tiebreaker(e1, e2), inverted)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FileSortKey {
    Name,
    Date,
    Size,
    Extension,
}

/// Stable sort of `entries` with the comparator for `key`.
pub fn filelist_sort(entries: &mut [FileEntry], key: FileSortKey, inverted: bool) {
    entries.sort_by(|a, b| {
        let r = match key {
            FileSortKey::Name => compare_name(a, b, inverted),
            FileSortKey::Date => compare_date(a, b, inverted),
            FileSortKey::Size => compare_size(a, b, inverted),
            FileSortKey::Extension => compare_extension(a, b, inverted),
        };
        r.cmp(&0)
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn f(name: &str) -> FileEntry {
        FileEntry { relpath: name.into(), name: name.into(), ..Default::default() }
    }
    fn d(name: &str) -> FileEntry {
        FileEntry { typeflag: FILE_TYPE_DIR, ..f(name) }
    }
    fn names(v: &[FileEntry]) -> Vec<&str> {
        v.iter().map(|e| e.name.as_str()).collect()
    }

    #[test]
    fn natural_compare() {
        assert!(strcasecmp_natural("file2", "file10") < 0);
        assert!(strcasecmp_natural("foo.bar", "foo 1.bar") < 0);
        assert!(strcasecmp_natural("a01", "a1") > 0); // leading zeros break ties
        assert_eq!(strcasecmp_natural("abc", "abc"), 0);
        assert!(strcasecmp_natural("ABC", "abc") < 0); // falls back to strcmp
        assert!(strcasecmp_natural("a", "ab") < 0);
    }

    #[test]
    fn dirs_first_and_dots_first() {
        let mut v = vec![f("b.txt"), d("zdir"), d(".."), f("a.txt"), d("."), d("adir")];
        filelist_sort(&mut v, FileSortKey::Name, false);
        assert_eq!(names(&v), vec![".", "..", "adir", "zdir", "a.txt", "b.txt"]);
    }

    #[test]
    fn inverted_name_keeps_dirs_first() {
        let mut v = vec![f("a2"), d("d"), f("a10"), f("a1")];
        filelist_sort(&mut v, FileSortKey::Name, true);
        assert_eq!(names(&v), vec!["d", "a10", "a2", "a1"]);
    }

    #[test]
    fn size_and_date_largest_newest_first() {
        let mk = |n: &str, s: u64, t: i64| FileEntry { size: s, mtime: t, ..f(n) };
        let mut v = vec![mk("a", 1, 5), mk("b", 9, 1), mk("c", 5, 9)];
        filelist_sort(&mut v, FileSortKey::Size, false);
        assert_eq!(names(&v), vec!["b", "c", "a"]);
        filelist_sort(&mut v, FileSortKey::Date, false);
        assert_eq!(names(&v), vec!["c", "a", "b"]);
        filelist_sort(&mut v, FileSortKey::Date, true);
        assert_eq!(names(&v), vec!["b", "a", "c"]);
    }

    #[test]
    fn extension_order_and_blend_gz() {
        let mut v = vec![f("x.png"), f("y.blend.gz"), f("z.abc"), f("noext")];
        filelist_sort(&mut v, FileSortKey::Extension, false);
        assert_eq!(names(&v), vec!["noext", "z.abc", "y.blend.gz", "x.png"]);
        assert_eq!(suffix("my.v1.blend.gz"), ".blend.gz");
    }

    #[test]
    fn tiebreaker_local_ids() {
        let mut a = f("same");
        let mut b = f("same");
        a.has_local_id = true;
        a.blentype = 5;
        b.has_local_id = true;
        b.blentype = 2;
        assert_eq!(compare_tiebreaker(&a, &b), 1);
        b.has_local_id = false;
        assert_eq!(compare_tiebreaker(&a, &b), -1);
    }
}
