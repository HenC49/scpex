//! Directory listings shared by the local filesystem and remote `ls` output.

use chrono::{Datelike, Local, NaiveDate, NaiveTime, TimeZone};
use serde::{Deserialize, Serialize};
use std::{fs, time::UNIX_EPOCH};

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Entry {
    pub name: String,
    /// `dir` | `file` | `symlink` | `other`
    pub kind: String,
    /// Only set for regular files.
    pub size: Option<u64>,
    /// Modification time, seconds since the Unix epoch.
    pub mtime: Option<i64>,
}

#[derive(Serialize, Deserialize, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Listing {
    pub path: String,
    pub entries: Vec<Entry>,
}

pub fn list_local(path: &str) -> Result<Listing, String> {
    let entries = fs::read_dir(path)
        .map_err(|e| format!("无法读取目录 {path}: {e}"))?
        .map(|item| -> Result<Entry, String> {
            let item = item.map_err(|e| e.to_string())?;
            let meta = fs::symlink_metadata(item.path()).map_err(|e| e.to_string())?;
            let file_type = meta.file_type();
            let kind = if file_type.is_symlink() {
                "symlink"
            } else if file_type.is_dir() {
                "dir"
            } else if file_type.is_file() {
                "file"
            } else {
                "other"
            };
            Ok(Entry {
                name: item.file_name().to_string_lossy().into_owned(),
                kind: kind.to_string(),
                size: if kind == "file" { Some(meta.len()) } else { None },
                mtime: meta
                    .modified()
                    .ok()
                    .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                    .map(|d| d.as_secs() as i64),
            })
        })
        .collect::<Result<Vec<_>, _>>()?;
    let mut entries = entries;
    sort_entries(&mut entries);
    Ok(Listing {
        path: path.to_string(),
        entries,
    })
}

/// Directories first, then case-insensitive by name.
pub fn sort_entries(entries: &mut [Entry]) {
    entries.sort_by(|a, b| {
        let is_dir = |e: &Entry| e.kind == "dir";
        match (is_dir(a), is_dir(b)) {
            (true, false) => std::cmp::Ordering::Less,
            (false, true) => std::cmp::Ordering::Greater,
            _ => a
                .name
                .to_lowercase()
                .cmp(&b.name.to_lowercase())
                .then_with(|| a.name.cmp(&b.name)),
        }
    });
}

const MONTHS: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];

/// Parse `LC_ALL=C ls -lAn` output (BSD and GNU layouts). Symlinks are reported
/// as `name -> target`; the target is dropped.
pub fn parse_ls(output: &str) -> Vec<Entry> {
    output
        .lines()
        .filter_map(|line| parse_ls_line(line))
        .collect()
}

fn parse_ls_line(line: &str) -> Option<Entry> {
    let tokens = tokens_with_pos(line);
    if tokens.len() < 9 {
        return None; // "total 12" or anything unexpected
    }
    let perms = tokens[0].1;
    if perms.len() < 10 {
        return None;
    }
    // Locate the month column from the left: device files add a "major, minor"
    // pair before it, so the position is not fixed.
    let month_idx = (4..tokens.len() - 3).find(|&i| MONTHS.contains(&tokens[i].1))?;
    let (time_end, time_token) = tokens[month_idx + 2];
    let name_start = time_end + time_token.len() + 1; // exactly one space separates time from name
    if name_start > line.len() {
        return None;
    }
    let raw_name = &line[name_start..];
    let (name, kind) = match perms.as_bytes()[0] {
        b'l' => (raw_name.rsplit_once(" -> ").map_or(raw_name, |(n, _)| n), "symlink"),
        b'd' => (raw_name, "dir"),
        b'-' => (raw_name, "file"),
        _ => (raw_name, "other"),
    };
    // `ls` reports a byte count for directories and symlinks too; it is meaningless there.
    let size = if kind == "file" { tokens[month_idx - 1].1.parse().ok() } else { None };
    Some(Entry {
        name: unquote(name),
        kind: kind.to_string(),
        size,
        mtime: parse_mtime(tokens[month_idx].1, tokens[month_idx + 1].1, time_token),
    })
}

/// Whitespace-separated tokens with their byte offsets: `(start, text)`.
fn tokens_with_pos(line: &str) -> Vec<(usize, &str)> {
    let mut tokens = Vec::new();
    let mut start: Option<usize> = None;
    for (i, ch) in line.char_indices() {
        if ch.is_whitespace() {
            if let Some(s) = start.take() {
                tokens.push((s, &line[s..i]));
            }
        } else if start.is_none() {
            start = Some(i);
        }
    }
    if let Some(s) = start {
        tokens.push((s, &line[s..]));
    }
    tokens
}

/// `ls` prints `Mon DD HH:MM` for recent dates and `Mon DD  YYYY` otherwise;
/// the year has to be inferred in the first case.
fn parse_mtime(month: &str, day: &str, time_or_year: &str) -> Option<i64> {
    let month = MONTHS.iter().position(|m| *m == month)? as u32 + 1;
    let day: u32 = day.parse().ok()?;
    let now = Local::now();
    let timestamp = |naive| Local.from_local_datetime(&naive).single().map(|d| d.timestamp());
    let date = |year| NaiveDate::from_ymd_opt(year, month, day);

    if let Ok(year) = time_or_year.parse::<i32>() {
        return timestamp(date(year)?.and_time(NaiveTime::from_hms_opt(0, 0, 0)?));
    }
    let (hour, minute) = time_or_year.split_once(':')?;
    let time = NaiveTime::from_hms_opt(hour.parse().ok()?, minute.parse().ok()?, 0)?;
    let this_year = timestamp(date(now.year())?.and_time(time))?;
    // A timestamp in the future means the date belongs to last year.
    if this_year > now.timestamp() + 86_400 {
        timestamp(date(now.year() - 1)?.and_time(time))
    } else {
        Some(this_year)
    }
}

/// Undo the `shell-escape` quoting GNU ls applies to names with control
/// characters (`"a\tb"` → `a<TAB>b`). Plain names are returned unchanged.
fn unquote(name: &str) -> String {
    let bytes = name.as_bytes();
    if bytes.len() < 2 || bytes[0] != b'"' || bytes[bytes.len() - 1] != b'"' {
        return name.to_string();
    }
    let inner = &bytes[1..bytes.len() - 1];
    let mut out = Vec::with_capacity(inner.len());
    let mut i = 0;
    while i < inner.len() {
        if inner[i] == b'\\' && i + 1 < inner.len() {
            let (len, byte) = match inner[i + 1] {
                b'n' => (2, b'\n'),
                b't' => (2, b'\t'),
                b'r' => (2, b'\r'),
                b'\\' => (2, b'\\'),
                b'"' => (2, b'"'),
                b'0'..=b'7' if i + 3 < inner.len() => {
                    let v = &inner[i + 1..i + 4];
                    if v.iter().all(|b| (b'0'..=b'7').contains(b)) {
                        (4, (v[0] - b'0') * 64 + (v[1] - b'0') * 8 + (v[2] - b'0'))
                    } else {
                        (1, inner[i])
                    }
                }
                _ => (1, inner[i]),
            };
            out.push(byte);
            i += len;
        } else {
            out.push(inner[i]);
            i += 1;
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Everything but the timestamp, which is asserted separately.
    fn describe(entries: &[Entry]) -> Vec<(String, String, Option<u64>)> {
        entries
            .iter()
            .map(|e| (e.name.clone(), e.kind.clone(), e.size))
            .collect()
    }

    #[test]
    fn parses_bsd_ls_output() {
        let out = "total 0\n\
                   -rw-r--r--@  1  501  20    1234 Dec 21 14:39 notes.txt\n\
                   lrwxr-xr-x   1  501  20      12 Dec 21 14:39 link -> target file\n\
                   drwxr-xr-x   3  501  20      96 Dec 21  2024 dir with spaces\n\
                   -rw-r--r--   1  501  20  1234567 Dec  21  2023 old.log\n\
                   crw--w----   1    0    4  16,   1 Dec 21 14:39 ttys000\n";
        let entries = parse_ls(out);
        assert_eq!(
            describe(&entries),
            vec![
                ("notes.txt".into(), "file".into(), Some(1234)),
                ("link".into(), "symlink".into(), None),
                ("dir with spaces".into(), "dir".into(), None),
                ("old.log".into(), "file".into(), Some(1234567)),
                ("ttys000".into(), "other".into(), None),
            ]
        );
        let old = Local
            .with_ymd_and_hms(2023, 12, 21, 0, 0, 0)
            .unwrap()
            .timestamp();
        assert_eq!(entries[3].mtime, Some(old));
        assert!(entries[0].mtime.unwrap() > 0);
    }

    #[test]
    fn parses_gnu_ls_output() {
        let out = "-rw-r--r-- 1 1000 1000    42 Dec 21 14:39 中文 文件名.txt\n\
                   -rw-r--r-- 1 1000 1000     5 Dec 21 14:39 \"a\\tb.txt\"\n\
                   drwxr-xr-x 2 1000 1000  4096 Dec 21 14:39 .hidden\n";
        let entries = parse_ls(out);
        assert_eq!(
            describe(&entries),
            vec![
                ("中文 文件名.txt".into(), "file".into(), Some(42)),
                ("a\tb.txt".into(), "file".into(), Some(5)),
                (".hidden".into(), "dir".into(), None),
            ]
        );
    }

    #[test]
    fn infers_year_for_time_only_dates() {
        let now = Local::now();
        let recent = parse_mtime("Dec", "21", "14:39").unwrap();
        assert!(recent <= now.timestamp() + 86_400);
        let with_year = parse_mtime("Dec", "21", "2019").unwrap();
        assert_eq!(with_year, Local.with_ymd_and_hms(2019, 12, 21, 0, 0, 0).unwrap().timestamp());
        assert!(parse_mtime("Foo", "21", "14:39").is_none());
        assert!(parse_mtime("Dec", "xx", "14:39").is_none());
    }

    #[test]
    fn empty_output_yields_no_entries() {
        assert!(parse_ls("").is_empty());
        assert!(parse_ls("total 0\n").is_empty());
    }

    #[test]
    fn sorts_directories_first() {
        let mut entries = vec![
            entry("zeta.txt", "file", None),
            entry("beta", "dir", None),
            entry("Alpha.txt", "file", None),
            entry("Gamma", "dir", None),
        ];
        sort_entries(&mut entries);
        let names: Vec<&str> = entries.iter().map(|e| e.name.as_str()).collect();
        assert_eq!(names, ["beta", "Gamma", "Alpha.txt", "zeta.txt"]);
    }

    fn entry(name: &str, kind: &str, size: Option<u64>) -> Entry {
        Entry {
            name: name.into(),
            kind: kind.into(),
            size,
            mtime: None,
        }
    }
}
