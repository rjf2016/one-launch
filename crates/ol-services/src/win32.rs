// What Node's win32 path module answers for a path's root and its folder, worked on UTF-16 units as Node counts them.

const SEP: u16 = b'\\' as u16;
const SLASH: u16 = b'/' as u16;
const COLON: u16 = b':' as u16;

const fn is_sep(unit: u16) -> bool {
    unit == SEP || unit == SLASH
}

const fn is_drive_letter(unit: u16) -> bool {
    matches!(unit, 0x41..=0x5a | 0x61..=0x7a)
}

// Where the root of `path` ends: a separator, a drive with or without its separator, or a share named in full.
fn root_end(path: &[u16]) -> Option<usize> {
    let len = path.len();
    let first = *path.first()?;
    if is_sep(first) {
        let mut end = 1;
        if len > 1 && is_sep(path[1]) {
            let mut j = 2;
            let mut last = j;
            while j < len && !is_sep(path[j]) {
                j += 1;
            }
            if j < len && j != last {
                last = j;
                while j < len && is_sep(path[j]) {
                    j += 1;
                }
                if j < len && j != last {
                    last = j;
                    while j < len && !is_sep(path[j]) {
                        j += 1;
                    }
                    if j == len {
                        end = len;
                    } else if j != last {
                        end = j + 1;
                    }
                }
            }
        }
        Some(end)
    } else if len >= 2 && is_drive_letter(first) && path[1] == COLON {
        Some(if len > 2 && is_sep(path[2]) { 3 } else { 2 })
    } else {
        None
    }
}

// `win32.parse(path).root === path`.
pub fn is_root(path: &str) -> bool {
    let units: Vec<u16> = path.encode_utf16().collect();
    !units.is_empty() && root_end(&units) == Some(units.len())
}

pub fn dirname(path: &str) -> String {
    let units: Vec<u16> = path.encode_utf16().collect();
    if units.is_empty() {
        return ".".to_owned();
    }
    let root = root_end(&units);
    let mut end = None;
    let mut matched_slash = true;
    for at in (root.unwrap_or(0)..units.len()).rev() {
        if is_sep(units[at]) {
            if !matched_slash {
                end = Some(at);
                break;
            }
        } else {
            matched_slash = false;
        }
    }
    match end.or(root) {
        Some(end) => String::from_utf16_lossy(&units[..end]),
        None => ".".to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_folder_of_a_path_is_what_node_names() {
        assert_eq!(dirname(r"D:\Apps\One\OneLaunch.exe"), r"D:\Apps\One");
        assert_eq!(dirname("D:/Apps/One/OneLaunch.exe"), "D:/Apps/One");
        assert_eq!(dirname(r"D:\OneLaunch.exe"), r"D:\");
        assert_eq!(dirname(r"D:OneLaunch.exe"), "D:");
        assert_eq!(dirname(r"D:\Apps\One\\"), r"D:\Apps");
        assert_eq!(dirname(r"\\server\share\x.exe"), r"\\server\share\");
        assert_eq!(dirname(r"\\server\share"), r"\\server\share");
        assert_eq!(dirname(r"\x.exe"), r"\");
        assert_eq!(dirname(r"\"), r"\");
        assert_eq!(dirname("x.exe"), ".");
        assert_eq!(dirname(""), ".");
    }

    #[test]
    fn a_root_is_a_separator_a_drive_or_a_share_and_nothing_after_it() {
        for root in [
            r"\",
            "/",
            "D:",
            r"D:\",
            r"\\server\share",
            r"\\server\share\",
        ] {
            assert!(is_root(root), "{root}");
        }
        for not_root in [
            "",
            "D",
            r"D:\a",
            r"\a",
            r"\\server",
            r"\\server\share\a",
            "a",
        ] {
            assert!(!is_root(not_root), "{not_root}");
        }
    }
}
