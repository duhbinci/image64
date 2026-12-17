//! Reads the user's OpenSSH client config (`%USERPROFILE%\.ssh\config`) and lists the hosts it
//! defines, so the SCP auto-copy format can offer them as targets.
//!
//! Only `Host`, `HostName`, `User`, `Port` and `Include` are looked at. Wildcard and negated
//! `Host` patterns are skipped because they are not something you can `scp` to.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

/// Hosts beyond this are not listed (they would not fit in a menu anyway).
pub const MAX_HOSTS: usize = 200;
const MAX_INCLUDE_DEPTH: usize = 16;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SshHost {
    /// The name after `Host`, which is what `scp` is given.
    pub alias: String,
    pub host_name: Option<String>,
    pub user: Option<String>,
    pub port: Option<String>,
}

impl SshHost {
    /// e.g. `devbox   (kshitiz@10.0.0.5:2222)`.
    pub fn menu_label(&self) -> String {
        let mut target = String::new();
        if let Some(user) = &self.user {
            target.push_str(user);
            target.push('@');
        }
        target.push_str(self.host_name.as_deref().unwrap_or(&self.alias));
        if let Some(port) = self.port.as_deref().filter(|p| *p != "22") {
            target.push(':');
            target.push_str(port);
        }
        if target == self.alias {
            self.alias.clone()
        } else {
            format!("{}   ({})", self.alias, target)
        }
    }
}

/// `%USERPROFILE%\.ssh` (or `$HOME/.ssh`), the folder Windows OpenSSH reads.
pub fn ssh_dir() -> Option<PathBuf> {
    home_dir().map(|home| home.join(".ssh"))
}

pub fn config_path() -> Option<PathBuf> {
    ssh_dir().map(|dir| dir.join("config"))
}

fn home_dir() -> Option<PathBuf> {
    std::env::var_os("USERPROFILE")
        .filter(|v| !v.is_empty())
        .or_else(|| std::env::var_os("HOME").filter(|v| !v.is_empty()))
        .map(PathBuf::from)
}

/// Reads `path` and every file it includes, and returns the concrete hosts in file order.
pub fn load_hosts(path: &Path) -> io::Result<Vec<SshHost>> {
    let text = fs::read_to_string(path)?;
    let base = path
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or_else(|| PathBuf::from("."));
    let mut hosts = Vec::new();
    parse_into(&text, &base, home_dir().as_deref(), 0, &mut hosts);
    hosts.truncate(MAX_HOSTS);
    Ok(hosts)
}

/// Parses config text. `base` is the folder relative `Include` paths resolve against (`~/.ssh`).
pub fn parse_into(
    text: &str,
    base: &Path,
    home: Option<&Path>,
    depth: usize,
    hosts: &mut Vec<SshHost>,
) {
    // Indices into `hosts` that the current `Host` block applies to.
    let mut block: Vec<usize> = Vec::new();

    for line in text.lines() {
        let Some((keyword, args)) = split_line(line) else {
            continue;
        };

        match keyword.as_str() {
            "host" => {
                block.clear();
                for pattern in &args {
                    if !is_concrete(pattern) {
                        continue;
                    }
                    let index = match hosts.iter().position(|h| h.alias == *pattern) {
                        Some(index) => index,
                        None => {
                            hosts.push(SshHost {
                                alias: pattern.clone(),
                                ..Default::default()
                            });
                            hosts.len() - 1
                        }
                    };
                    if !block.contains(&index) {
                        block.push(index);
                    }
                }
            }
            // Settings under `Match` apply conditionally; they don't name hosts.
            "match" => block.clear(),
            "hostname" | "user" | "port" => {
                let Some(value) = args.first() else { continue };
                for &index in &block {
                    let host = &mut hosts[index];
                    // Like ssh, the first value obtained wins.
                    let slot = match keyword.as_str() {
                        "hostname" => &mut host.host_name,
                        "user" => &mut host.user,
                        _ => &mut host.port,
                    };
                    if slot.is_none() {
                        *slot = Some(value.clone());
                    }
                }
            }
            "include" if depth < MAX_INCLUDE_DEPTH => {
                for pattern in &args {
                    for file in resolve_include(pattern, base, home) {
                        if let Ok(included) = fs::read_to_string(&file) {
                            parse_into(&included, base, home, depth + 1, hosts);
                        }
                    }
                }
            }
            _ => {}
        }
    }
}

/// Splits a config line into a lowercased keyword and its arguments. Handles `Key value`,
/// `Key=value`, comments and double-quoted arguments.
fn split_line(line: &str) -> Option<(String, Vec<String>)> {
    let line = line.trim();
    if line.is_empty() || line.starts_with('#') {
        return None;
    }

    let key_end = line
        .find(|c: char| c.is_whitespace() || c == '=')
        .unwrap_or(line.len());
    let keyword = line[..key_end].to_ascii_lowercase();
    let mut rest = line[key_end..].trim_start();
    if let Some(stripped) = rest.strip_prefix('=') {
        rest = stripped.trim_start();
    }

    let mut args = Vec::new();
    let mut chars = rest.chars().peekable();
    loop {
        while chars.next_if(|c| c.is_whitespace()).is_some() {}
        let Some(&first) = chars.peek() else { break };
        if first == '#' {
            break;
        }
        let mut arg = String::new();
        if first == '"' {
            chars.next();
            for c in chars.by_ref() {
                if c == '"' {
                    break;
                }
                arg.push(c);
            }
        } else {
            while let Some(c) = chars.next_if(|c| !c.is_whitespace()) {
                arg.push(c);
            }
        }
        args.push(arg);
    }

    Some((keyword, args))
}

fn is_concrete(pattern: &str) -> bool {
    !pattern.is_empty() && !pattern.contains(['*', '?', '!'])
}

/// Expands `~`, resolves relative paths against `base` and expands `*`/`?` in the file name.
fn resolve_include(pattern: &str, base: &Path, home: Option<&Path>) -> Vec<PathBuf> {
    let path = if let Some(rest) = pattern
        .strip_prefix("~/")
        .or_else(|| pattern.strip_prefix("~\\"))
    {
        match home {
            Some(home) => home.join(rest),
            None => return Vec::new(),
        }
    } else {
        let p = PathBuf::from(pattern);
        if p.is_absolute() { p } else { base.join(p) }
    };

    let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
        return Vec::new();
    };
    if !name.contains(['*', '?']) {
        return vec![path];
    }

    let Some(dir) = path.parent() else {
        return Vec::new();
    };
    let mut files: Vec<PathBuf> = fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_file()))
        .filter(|e| {
            e.file_name()
                .to_str()
                .is_some_and(|n| wildcard_match(name, n))
        })
        .map(|e| e.path())
        .collect();
    files.sort();
    files
}

fn wildcard_match(pattern: &str, text: &str) -> bool {
    let p: Vec<char> = pattern.chars().collect();
    let t: Vec<char> = text.chars().collect();
    let (mut pi, mut ti) = (0, 0);
    let (mut star, mut mark) = (None, 0);
    while ti < t.len() {
        if pi < p.len() && (p[pi] == '?' || p[pi] == t[ti]) {
            pi += 1;
            ti += 1;
        } else if pi < p.len() && p[pi] == '*' {
            star = Some(pi);
            pi += 1;
            mark = ti;
        } else if let Some(s) = star {
            pi = s + 1;
            mark += 1;
            ti = mark;
        } else {
            return false;
        }
    }
    while pi < p.len() && p[pi] == '*' {
        pi += 1;
    }
    pi == p.len()
}

/// The command that copies a saved screenshot from its Windows path to `host`'s home folder.
/// It is meant to be pasted into a local PowerShell or cmd window.
pub fn scp_command(local: &Path, host: &str) -> String {
    let name = local
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "screenshot.png".to_string());
    format!(
        "scp {} {}:{}",
        quote_local(&local.to_string_lossy()),
        host,
        remote_name(&name)
    )
}

/// The file name the screenshot gets on the remote side, e.g. `screenshot-20261217-101500-123.png`.
pub fn remote_name(local_name: &str) -> String {
    format!("screenshot-{local_name}")
}

fn quote_local(path: &str) -> String {
    // Double quotes work in both cmd and PowerShell, except that PowerShell expands `$` and
    // backticks inside them; single quotes are literal in PowerShell.
    if path.contains(['$', '`']) && !path.contains('\'') {
        format!("'{path}'")
    } else {
        format!("\"{path}\"")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(text: &str) -> Vec<SshHost> {
        let mut hosts = Vec::new();
        parse_into(text, Path::new("/nonexistent"), None, 0, &mut hosts);
        hosts
    }

    #[test]
    fn lists_concrete_hosts_with_details() {
        let hosts = parse(
            "# comment\n\
             Host *\n  ServerAliveInterval 30\n\
             Host devbox dev\n  HostName 10.0.0.5\n  User kshitiz\n  Port 2222\n\
             Host=gpu\n  HostName=gpu.example.com # trailing\n\
             Host *.internal !bad\n  User nobody\n",
        );
        let aliases: Vec<_> = hosts.iter().map(|h| h.alias.as_str()).collect();
        assert_eq!(aliases, ["devbox", "dev", "gpu"]);
        assert_eq!(hosts[0].host_name.as_deref(), Some("10.0.0.5"));
        assert_eq!(hosts[1].user.as_deref(), Some("kshitiz"));
        assert_eq!(hosts[0].menu_label(), "devbox   (kshitiz@10.0.0.5:2222)");
        assert_eq!(hosts[2].menu_label(), "gpu   (gpu.example.com)");
    }

    #[test]
    fn first_value_wins_and_match_blocks_are_ignored() {
        let hosts = parse(
            "Host a\n  User first\nHost a\n  User second\n  HostName a.example\n\
             Match host a\n  User third\nHost \"quoted\"\n",
        );
        assert_eq!(hosts.len(), 2);
        assert_eq!(hosts[0].user.as_deref(), Some("first"));
        assert_eq!(hosts[0].host_name.as_deref(), Some("a.example"));
        assert_eq!(hosts[1].alias, "quoted");
        assert_eq!(hosts[1].menu_label(), "quoted");
    }

    #[test]
    fn follows_includes_with_wildcards() {
        let dir = std::env::temp_dir().join(format!("image64-ssh-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("config.d")).unwrap();
        fs::write(
            dir.join("config.d/work"),
            "Host work\n  HostName w.example\n",
        )
        .unwrap();
        fs::write(dir.join("config.d/home"), "Host nas\n").unwrap();
        fs::write(dir.join("config"), "Include config.d/*\nHost local\n").unwrap();

        let hosts = load_hosts(&dir.join("config")).unwrap();
        let aliases: Vec<_> = hosts.iter().map(|h| h.alias.as_str()).collect();
        assert_eq!(aliases, ["nas", "work", "local"]);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn wildcard_matching() {
        assert!(wildcard_match("*", "anything"));
        assert!(wildcard_match("*.conf", "a.conf"));
        assert!(!wildcard_match("*.conf", "a.txt"));
        assert!(wildcard_match("h?st", "host"));
    }

    #[cfg(windows)]
    #[test]
    fn scp_command_uses_windows_path() {
        let cmd = scp_command(
            Path::new(r"C:\Users\me\AppData\Local\Image64Tray\history\20261217-101500-123.png"),
            "devbox",
        );
        assert_eq!(
            cmd,
            r#"scp "C:\Users\me\AppData\Local\Image64Tray\history\20261217-101500-123.png" devbox:screenshot-20261217-101500-123.png"#
        );
        assert_eq!(
            scp_command(Path::new(r"C:\Users\a$b\x.png"), "h"),
            r"scp 'C:\Users\a$b\x.png' h:screenshot-x.png"
        );
    }
}
