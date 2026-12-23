//! Transfers run one `scp` invocation per selected item, sequentially, so
//! progress and errors are per file and cancelling kills a single process.
//!
//! scp only prints its progress meter when stdout is a terminal, so every
//! invocation gets a pseudo-terminal on stdout; diagnostics stay on stderr.

use crate::connections::Connection;
use crate::remote::{binary, common_options, friendly_error, user_host};
use libc::{fcntl, openpty, ttyname_r, F_GETFL, F_SETFL, O_NONBLOCK};
use serde::{Deserialize, Serialize};
use std::{
    collections::HashMap,
    ffi::{CStr, CString},
    fs::File,
    io::{self, Read},
    os::fd::{AsRawFd, FromRawFd, OwnedFd, RawFd},
    process::Stdio,
    sync::{Mutex, OnceLock},
    time::{SystemTime, UNIX_EPOCH},
};
use tauri::{AppHandle, Emitter};
use tokio::{
    io::{AsyncReadExt, Interest, unix::AsyncFd},
    process::Command,
};

pub const PROGRESS_EVENT: &str = "transfer:progress";
pub const DONE_EVENT: &str = "transfer:done";

#[derive(Deserialize, Serialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Direction {
    Upload,
    Download,
}

#[derive(Deserialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct TransferRequest {
    /// Client-generated id so the UI can show the job before the first event.
    pub id: Option<String>,
    pub connection: Connection,
    /// Absolute source paths.
    pub items: Vec<String>,
    pub direction: Direction,
    /// Existing directory on the other side; items are copied into it.
    pub target_dir: String,
}

#[derive(Serialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct TransferProgress {
    pub id: String,
    pub index: usize,
    pub total: usize,
    pub name: String,
    pub percent: u8,
    pub speed: String,
    pub eta: String,
}

#[derive(Serialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct TransferDone {
    pub id: String,
    pub direction: Direction,
    pub ok: bool,
    pub error: Option<String>,
}

type Tasks = Mutex<HashMap<String, tauri::async_runtime::JoinHandle<()>>>;
static TASKS: OnceLock<Tasks> = OnceLock::new();

fn tasks() -> &'static Tasks {
    TASKS.get_or_init(|| Mutex::new(HashMap::new()))
}

pub fn start(app: AppHandle, req: TransferRequest) -> Result<String, String> {
    if req.items.is_empty() {
        return Err("没有选择要传输的文件".into());
    }
    let id = req
        .id
        .clone()
        .filter(|id| !id.is_empty())
        .unwrap_or_else(|| {
            format!(
                "t-{:x}",
                SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .unwrap_or_default()
                    .as_nanos()
            )
        });
    let handle = tauri::async_runtime::spawn(run(app, id.clone(), req));
    tasks().lock().unwrap().insert(id.clone(), handle);
    Ok(id)
}

/// Aborting the task drops the `Child`, and `kill_on_drop` terminates scp.
pub fn cancel(id: &str) -> Result<(), String> {
    tasks()
        .lock()
        .unwrap()
        .remove(id)
        .map(|handle| handle.abort())
        .ok_or_else(|| "传输不存在或已结束".to_string())
}

async fn run(app: AppHandle, id: String, req: TransferRequest) {
    let report = |progress: TransferProgress| {
        let _ = app.emit(PROGRESS_EVENT, progress);
    };
    let result = run_items(&report, &id, &req).await;
    let done = TransferDone {
        id: id.clone(),
        direction: req.direction,
        ok: result.is_ok(),
        error: result.err(),
    };
    let _ = app.emit(DONE_EVENT, done);
    tasks().lock().unwrap().remove(&id);
}

/// Copy every item into `target_dir`, reporting progress for each in turn.
/// The first failure stops the queue.
pub(crate) async fn run_items(
    report: &impl Fn(TransferProgress),
    id: &str,
    req: &TransferRequest,
) -> Result<(), String> {
    let total = req.items.len();
    for (index, item) in req.items.iter().enumerate() {
        let name = base_name(item).to_string();
        let args = build_command(req.direction, &req.connection, item, &req.target_dir);
        let report_progress = |percent: u8, speed: &str, eta: &str| {
            report(TransferProgress {
                id: id.to_string(),
                index,
                total,
                name: name.clone(),
                percent,
                speed: speed.to_string(),
                eta: eta.to_string(),
            });
        };
        report_progress(0, "", "");

        let pty = open_pty().map_err(|e| format!("无法创建伪终端: {e}"))?;
        let mut command = Command::new(binary("scp"));
        command
            .args(&args)
            .stdin(Stdio::null())
            .stdout(Stdio::from(pty.stdout))
            .stderr(Stdio::piped())
            .kill_on_drop(true);
        // SAFETY: the hook only calls async-signal-safe libc functions.
        unsafe {
            command.pre_exec(controlling_terminal(pty.tty_name));
        }
        let mut child = command.spawn().map_err(|e| format!("无法启动 scp: {e}"))?;
        let mut stderr = child.stderr.take().ok_or("无法读取 scp 输出")?;

        let mut diagnostics: Vec<String> = Vec::new();
        let (meter, errors) = tokio::join!(
            read_meter(pty.read, |line| {
                if let Some(p) = parse_progress(line) {
                    report_progress(p.percent, &p.speed, &p.eta);
                }
            }),
            read_lines(&mut stderr, |line| diagnostics.push(line)),
        );
        meter.map_err(|e| format!("读取 scp 进度失败: {e}"))?;
        errors.map_err(|e| format!("读取 scp 输出失败: {e}"))?;

        let status = child
            .wait()
            .await
            .map_err(|e| format!("等待 scp 结束失败: {e}"))?;
        if !status.success() {
            return Err(format!(
                "{name}：{}",
                friendly_error(&req.connection, &diagnostics.join("\n"))
            ));
        }
        report_progress(100, "", "");
    }
    Ok(())
}

/// A pseudo-terminal for scp's stdout. Its size stays 0×0, which makes scp skip
/// the `|****|` bar and print plain `name NN% <bytes> <rate> <time> ETA` lines.
struct Pty {
    read: AsyncFd<File>,
    stdout: OwnedFd,
    tty_name: CString,
}

fn open_pty() -> io::Result<Pty> {
    let mut master: RawFd = -1;
    let mut slave: RawFd = -1;
    // SAFETY: openpty only stores the two new descriptors; the optional name
    // buffer, terminal attributes and window size may all be null.
    if unsafe {
        openpty(
            &mut master,
            &mut slave,
            std::ptr::null_mut::<libc::c_char>(),
            std::ptr::null_mut::<libc::termios>(),
            std::ptr::null_mut::<libc::winsize>(),
        )
    } != 0
    {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: both descriptors were just opened and are owned only here.
    let (master, slave) = unsafe { (OwnedFd::from_raw_fd(master), OwnedFd::from_raw_fd(slave)) };
    let mut name = [0 as libc::c_char; 256];
    // SAFETY: `name` is a valid, writable buffer of the given length.
    if unsafe { ttyname_r(slave.as_raw_fd(), name.as_mut_ptr(), name.len()) } != 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: ttyname_r NUL-terminates the path it wrote into `name`.
    let tty_name = unsafe { CStr::from_ptr(name.as_ptr()) }.to_owned();
    // SAFETY: `master` is a valid, open descriptor.
    unsafe {
        let flags = fcntl(master.as_raw_fd(), F_GETFL);
        fcntl(master.as_raw_fd(), F_SETFL, flags | O_NONBLOCK);
    }
    // SAFETY: the master descriptor is owned exclusively by this `File`, stays
    // open for the lifetime of the `AsyncFd`, and is only read through it.
    let read = unsafe { AsyncFd::register(File::from(master))? };
    Ok(Pty {
        read,
        stdout: slave,
        tty_name,
    })
}

/// scp draws its meter only when it runs attached to a terminal, so the child
/// becomes a session leader and opens its own tty to take it as controlling
/// terminal (what `script`(1) does for its children).
fn controlling_terminal(tty: CString) -> impl FnMut() -> io::Result<()> + Send + Sync + 'static {
    move || {
        if unsafe { libc::setsid() } == -1 {
            return Err(io::Error::last_os_error());
        }
        // A session leader without a controlling terminal acquires one by opening a tty.
        let fd = unsafe { libc::open(tty.as_ptr(), libc::O_RDWR) };
        if fd == -1 {
            return Err(io::Error::last_os_error());
        }
        unsafe { libc::close(fd) };
        Ok(())
    }
}

/// Read scp's progress meter from the terminal master until the child exits.
async fn read_meter(master: AsyncFd<File>, mut on_line: impl FnMut(&str)) -> io::Result<()> {
    let mut splitter = LineSplitter::default();
    let mut buf = [0u8; 8192];
    loop {
        let read = master
            .async_io(Interest::READABLE, |file| {
                // The closure only gets a shared reference, so read through
                // `impl Read for &File` rather than `impl Read for File`.
                let mut reader = file;
                Read::read(&mut reader, &mut buf)
            })
            .await;
        let n = match read {
            Ok(n) => n,
            // Linux reports EIO on the master once the child closes the slave.
            Err(e) if e.raw_os_error() == Some(libc::EIO) => break,
            Err(e) => return Err(e),
        };
        if n == 0 {
            break;
        }
        splitter.feed(&buf[..n], |line| on_line(&String::from_utf8_lossy(line)));
    }
    splitter.finish(|line| on_line(&String::from_utf8_lossy(line)));
    Ok(())
}

async fn read_lines<R: tokio::io::AsyncRead + Unpin>(
    mut input: R,
    mut on_line: impl FnMut(String),
) -> io::Result<()> {
    let mut splitter = LineSplitter::default();
    let mut buf = [0u8; 8192];
    loop {
        let n = input.read(&mut buf).await?;
        if n == 0 {
            break;
        }
        splitter.feed(&buf[..n], |line| on_line(String::from_utf8_lossy(line).into_owned()));
    }
    splitter.finish(|line| on_line(String::from_utf8_lossy(line).into_owned()));
    Ok(())
}

/// Splits a stream on `\r` as well as `\n`: the meter rewrites one line with
/// carriage returns, while errors end in newlines.
#[derive(Default)]
struct LineSplitter {
    line: Vec<u8>,
}

impl LineSplitter {
    fn feed(&mut self, chunk: &[u8], mut on_line: impl FnMut(&[u8])) {
        for &b in chunk {
            if b == b'\r' || b == b'\n' {
                if !self.line.is_empty() {
                    on_line(&self.line);
                }
                self.line.clear();
            } else {
                self.line.push(b);
            }
        }
    }

    fn finish(&mut self, mut on_line: impl FnMut(&[u8])) {
        if !self.line.is_empty() {
            on_line(&self.line);
            self.line.clear();
        }
    }
}

pub struct Progress {
    pub percent: u8,
    pub speed: String,
    pub eta: String,
}

/// scp's progress meter, e.g. `a.txt  45% 12MB 10.5MB/s 00:03 ETA` when stdout
/// has no width, or `a.txt  45% |**** 12MB ****| 10.5MB/s 00:03 ETA` when it has.
pub fn parse_progress(line: &str) -> Option<Progress> {
    let percent_at = line.rfind('%')?;
    let digits: String = line[..percent_at]
        .chars()
        .rev()
        .take_while(char::is_ascii_digit)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect();
    let percent = digits.parse().ok()?;
    let rest = line[percent_at + 1..].trim_start();
    let after_bar = match rest.strip_prefix('|') {
        Some(bar) => &bar[bar.rfind('|')? + 1..],
        None => rest,
    };
    let mut tokens: Vec<&str> = after_bar.split_whitespace().collect();
    if tokens.last() == Some(&"ETA") {
        tokens.pop();
    }
    let eta = tokens
        .last()
        // `MM:SS` or `HH:MM:SS` while running, `--:--` before the first tick.
        .filter(|token| token.contains(':') && token.chars().all(|c| c.is_ascii_digit() || c == ':' || c == '-'))
        .map(|token| token.to_string());
    if eta.is_some() {
        tokens.pop();
    }
    let speed = tokens
        .iter()
        .position(|token| token.ends_with("/s"))
        .map(|unit| {
            if tokens[unit].chars().any(|c| c.is_ascii_digit()) || unit == 0 {
                tokens[unit].to_string()
            } else {
                format!("{} {}", tokens[unit - 1], tokens[unit])
            }
        })
        .unwrap_or_default();
    Some(Progress { percent, speed, eta: eta.unwrap_or_default() })
}

/// The remote operand is `user@host:/path`, passed verbatim by SFTP-mode scp
/// (quotes would become part of the name). scp expands glob metacharacters in
/// it, so those are backslash-escaped to select the literal path.
fn build_command(direction: Direction, conn: &Connection, item: &str, target_dir: &str) -> Vec<String> {
    // `--` must precede the first operand: BSD getopt does not reorder arguments.
    let mut args = vec!["-r".to_string()];
    args.extend(common_options());
    args.extend(["-P".to_string(), conn.port.to_string(), "--".into()]);
    let remote = |path: &str| format!("{}:{}", user_host(conn), escape_remote_path(path));
    match direction {
        Direction::Upload => {
            args.push(item.to_string());
            args.push(remote(&trailing_slash(target_dir)));
        }
        Direction::Download => {
            args.push(remote(item));
            args.push(trailing_slash(target_dir));
        }
    }
    args
}

fn escape_remote_path(path: &str) -> String {
    let mut escaped = String::with_capacity(path.len());
    for c in path.chars() {
        match c {
            '\\' | '*' | '?' | '[' => escaped.push('\\'),
            _ => {}
        }
        escaped.push(c);
    }
    escaped
}

fn trailing_slash(path: &str) -> String {
    if path.ends_with('/') {
        path.to_string()
    } else {
        format!("{path}/")
    }
}

fn base_name(path: &str) -> &str {
    let trimmed = path.trim_end_matches('/');
    trimmed.rfind('/').map_or(trimmed, |i| &trimmed[i + 1..])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn conn() -> Connection {
        Connection {
            id: "1".into(),
            name: "test".into(),
            host: "example.com".into(),
            port: 2222,
            user: "root".into(),
        }
    }

    fn progress(line: &str) -> (u8, String, String) {
        let p = parse_progress(line).unwrap();
        (p.percent, p.speed, p.eta)
    }

    #[test]
    fn parses_meter_without_bar() {
        // Samples captured from OpenSSH 10.6 with a zero-width terminal.
        assert_eq!(progress("inner.txt 0% 0 0.0KB/s --:-- ETA"), (0, "0.0KB/s".into(), "--:--".into()));
        assert_eq!(progress("big.bin 100% 40MB 425.1MB/s 00:00 "), (100, "425.1MB/s".into(), "00:00".into()));
    }

    #[test]
    fn parses_meter_with_bar() {
        assert_eq!(
            progress("notes.txt            45% |******        |  1234 KiB/s   00:00:03 ETA"),
            (45, "1234 KiB/s".into(), "00:00:03".into())
        );
        assert_eq!(
            progress("big.iso            100% |*************|  10.5 MB/s   00:00"),
            (100, "10.5 MB/s".into(), "00:00".into())
        );
    }

    #[test]
    fn ignores_non_progress_lines() {
        assert!(parse_progress("scp: /nope: No such file or directory").is_none());
        assert!(parse_progress("\u{4}\u{8}\u{8}").is_none());
        // A name ending in digits and '%' must not be mistaken for the counter.
        assert_eq!(progress("100%.txt   0%   0 0.0KB/s --:-- ETA").0, 0);
    }

    #[test]
    fn upload_command_targets_remote_directory() {
        let args = build_command(Direction::Upload, &conn(), "/Users/me/my file.txt", "/var/www/site");
        assert_eq!(
            args,
            [
                "-r", "-o", "BatchMode=yes", "-o", "ConnectTimeout=10", "-P", "2222", "--",
                "/Users/me/my file.txt", "root@example.com:/var/www/site/",
            ]
        );
    }

    #[test]
    fn download_command_escapes_remote_globs() {
        let args = build_command(Direction::Download, &conn(), "/var/log/b[x]*.log", "/Users/me/Downloads");
        assert_eq!(
            args,
            [
                "-r", "-o", "BatchMode=yes", "-o", "ConnectTimeout=10", "-P", "2222", "--",
                "root@example.com:/var/log/b\\[x]\\*.log", "/Users/me/Downloads/",
            ]
        );
    }

    #[test]
    fn download_command_targets_local_directory() {
        let args = build_command(Direction::Download, &conn(), "/var/www/a b.txt", "/Users/me/Downloads");
        assert_eq!(args.last().unwrap(), "/Users/me/Downloads/");
    }

    #[test]
    fn escapes_only_glob_metacharacters() {
        assert_eq!(escape_remote_path("/plain/path.txt"), "/plain/path.txt");
        assert_eq!(escape_remote_path("/a\\b?c[d"), "/a\\\\b\\?c\\[d");
    }

    #[test]
    fn base_names() {
        assert_eq!(base_name("/a/b/c.txt"), "c.txt");
        assert_eq!(base_name("/a/b/"), "b");
        assert_eq!(base_name("c.txt"), "c.txt");
    }
}
