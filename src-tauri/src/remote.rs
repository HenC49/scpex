//! Everything that talks to a remote host goes through the system `ssh`/`scp`
//! binaries, so ~/.ssh/config, ssh-agent and known_hosts apply unchanged.

use crate::connections::Connection;
use crate::listing::{self, Listing};
use std::{path::PathBuf, process::Stdio};
use tokio::process::Command;

/// Locate `ssh`/`scp` on PATH, falling back to the usual directories: a GUI
/// launched from Finder gets a minimal PATH.
pub fn binary(name: &str) -> PathBuf {
    let path_dirs: Vec<PathBuf> = std::env::var_os("PATH")
        .map(|p| std::env::split_paths(&p).collect())
        .unwrap_or_default();
    path_dirs
        .into_iter()
        .chain(
            [
                "/usr/bin",
                "/opt/homebrew/bin",
                "/usr/local/bin",
            ]
            .map(PathBuf::from),
        )
        .map(|dir| dir.join(name))
        .find(|candidate| candidate.is_file())
        .unwrap_or_else(|| PathBuf::from(name))
}

/// Options shared by ssh and scp: never prompt (there is no TTY in a GUI), fail
/// fast instead.
pub(crate) fn common_options() -> [String; 4] {
    ["-o", "BatchMode=yes", "-o", "ConnectTimeout=10"].map(String::from)
}

fn ssh_args(conn: &Connection) -> Vec<String> {
    let mut args: Vec<String> = common_options().to_vec();
    args.extend(["-p".into(), conn.port.to_string()]);
    args
}

pub(crate) fn user_host(conn: &Connection) -> String {
    format!("{}@{}", conn.user, conn.host)
}

/// Quote `s` as one word for the remote POSIX shell.
pub fn shell_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', "'\"'\"'"))
}

const MARKER: &str = "--scpex-9d41--";
/// `LC_ALL` keeps month names English on GNU; `QUOTING_STYLE=literal` stops GNU
/// ls from octal-escaping non-ASCII names; `-n` keeps uid/gid numeric so a
/// month name can only appear in the date column.
const LS_COMMAND: &str = "LC_ALL=C.UTF-8 QUOTING_STYLE=literal ls -lAn";

pub async fn list_remote(conn: &Connection, path: &str) -> Result<Listing, String> {
    let dir = if path.is_empty() { "." } else { path };
    let command = format!(
        "cd {} && pwd && printf '%s\\n' {} && {LS_COMMAND}",
        shell_quote(dir),
        MARKER
    );
    let output = run_ssh(conn, &command).await?;
    parse_listing_output(&output)
}

async fn run_ssh(conn: &Connection, remote_command: &str) -> Result<String, String> {
    let output = Command::new(binary("ssh"))
        .args(ssh_args(conn))
        .arg(user_host(conn))
        .arg(remote_command)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .output()
        .await
        .map_err(|e| format!("无法启动 ssh: {e}"))?;
    if !output.status.success() {
        return Err(friendly_error(conn, &String::from_utf8_lossy(&output.stderr)));
    }
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

/// Turn `cd 'DIR' && pwd && printf '%s\n' MARKER && ls -lAn` output into a listing.
fn parse_listing_output(output: &str) -> Result<Listing, String> {
    let lines: Vec<&str> = output.lines().collect();
    let marker = lines
        .iter()
        .position(|line| line.trim_end() == MARKER)
        .ok_or("远程输出格式异常：未找到分隔标记")?;
    if marker == 0 {
        return Err("远程输出格式异常：缺少当前目录".into());
    }
    let mut entries = listing::parse_ls(&lines[marker + 1..].join("\n"));
    listing::sort_entries(&mut entries);
    Ok(Listing {
        path: lines[marker - 1].trim_end().to_string(),
        entries,
    })
}

/// Prefix ssh's stderr with a hint for the failures a GUI user can act on.
pub(crate) fn friendly_error(conn: &Connection, stderr: &str) -> String {
    let text = stderr.trim();
    let detail = text
        .lines()
        .rev()
        .find(|line| !line.trim().is_empty())
        .unwrap_or("")
        .trim()
        .to_string();
    let lower = text.to_lowercase();
    let target = user_host(conn);
    let hint = if text.contains("Permission denied") {
        format!("认证失败。请确认已为 {target} 配置密钥登录（可先在终端执行 `ssh {target}` 验证）。")
    } else if text.contains("Host key verification failed") {
        format!("主机指纹未被信任。请先在终端执行 `ssh {target}` 并接受指纹。")
    } else if ["Could not resolve hostname", "Name or service not known", "nodename nor servname"]
        .iter()
        .any(|s| text.contains(s))
    {
        format!("无法解析主机名 {}。", conn.host)
    } else if text.contains("Connection refused") {
        format!("连接被拒绝：请检查端口 {} 是否正确。", conn.port)
    } else if text.contains("timed out") {
        "连接超时：请检查主机地址与端口。".to_string()
    } else if text.contains("Too many authentication failures") {
        "ssh 尝试了过多密钥。请在 ~/.ssh/config 中为该主机指定 IdentityFile 并设置 IdentitiesOnly=yes。".to_string()
    } else if lower.contains("no such file or directory") || lower.contains("not a directory") {
        "路径不存在或无法访问。".to_string()
    } else {
        return detail;
    };
    format!("{hint}\n\n{detail}")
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

    #[test]
    fn quotes_for_remote_shell() {
        assert_eq!(shell_quote("/var/www"), "'/var/www'");
        assert_eq!(shell_quote("/tmp/it's"), "'/tmp/it'\"'\"'s'");
    }

    #[test]
    fn parses_pwd_and_entries() {
        let out = "/home/root\n--scpex-9d41--\n-rw-r--r-- 1 0 0 12 Dec 21 14:39 a.txt\ndrwxr-xr-x 2 0 0 4096 Dec 21 14:39 dir\n";
        let listing = parse_listing_output(out).unwrap();
        assert_eq!(listing.path, "/home/root");
        assert_eq!(listing.entries.len(), 2);
        assert_eq!(listing.entries[0].name, "dir");
    }

    #[test]
    fn empty_directory_has_no_entries() {
        let out = "/home/root/empty\n--scpex-9d41--\n";
        let listing = parse_listing_output(out).unwrap();
        assert_eq!(listing.path, "/home/root/empty");
        assert!(listing.entries.is_empty());
    }

    #[test]
    fn missing_marker_is_an_error() {
        assert!(parse_listing_output("just noise").is_err());
    }

    #[test]
    fn adds_hints_to_known_failures() {
        let msg = friendly_error(&conn(), "root@example.com: Permission denied (publickey).\n");
        assert!(msg.starts_with("认证失败"));
        assert!(msg.contains("ssh root@example.com"));
        assert!(msg.ends_with("(publickey)."));

        let msg = friendly_error(&conn(), "ssh: connect to host example.com port 2222: Connection refused\n");
        assert!(msg.contains("端口 2222"));

        let msg = friendly_error(&conn(), "some other failure\n");
        assert_eq!(msg, "some other failure");
    }
}
