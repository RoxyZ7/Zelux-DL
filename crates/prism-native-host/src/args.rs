//! Command-line handling: tell browser invocations apart from installer/app
//! and CLI/MCP subcommands.
//!
//! Browsers start the host with:
//! * Chromium: `prism-native-host chrome-extension://<id>/` (on Windows also `--parent-window=<HWND>`)
//! * Firefox: `prism-native-host <path to manifest.json> <extension id>`
//!
//! Anything whose first argument is not one of our subcommand keywords is
//! treated as a browser invocation, so a browser can never trigger a subcommand.

use crate::registration::Browser;
use std::path::PathBuf;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RegisterArgs {
    /// Empty = all supported browsers.
    pub browsers: Vec<Browser>,
    pub chrome_extension_ids: Vec<String>,
    pub firefox_extension_ids: Vec<String>,
    pub manifest_dir: Option<PathBuf>,
    pub host_path: Option<PathBuf>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CliAction {
    Add {
        url: String,
        file_name: Option<String>,
        save_dir: Option<PathBuf>,
        category: Option<String>,
        queue_id: Option<String>,
        description: Option<String>,
        referer: Option<String>,
        start: bool,
        json: bool,
    },
    List {
        status: Option<String>,
        category: Option<String>,
        queue_id: Option<String>,
        search: Option<String>,
        limit: Option<u64>,
        json: bool,
    },
    Get {
        id: String,
        json: bool,
    },
    Wait {
        id: String,
        timeout_secs: u64,
        json: bool,
    },
    Pause {
        ids: Vec<String>,
        all: bool,
        json: bool,
    },
    Resume {
        ids: Vec<String>,
        all: bool,
        json: bool,
    },
    Remove {
        ids: Vec<String>,
        permanent: bool,
        json: bool,
    },
    Stats {
        json: bool,
    },
    Queues {
        json: bool,
    },
    Queue {
        start: bool,
        id: String,
        json: bool,
    },
    Limit {
        enabled: Option<bool>,
        bytes_per_sec: Option<u64>,
        json: bool,
    },
    Open {
        json: bool,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Invocation {
    /// Started by a browser: run the native messaging relay.
    Host {
        caller: Option<String>,
    },
    Register(RegisterArgs),
    Unregister {
        browsers: Vec<Browser>,
        manifest_dir: Option<PathBuf>,
    },
    Status {
        browsers: Vec<Browser>,
        manifest_dir: Option<PathBuf>,
        host_path: Option<PathBuf>,
    },
    Mcp,
    Cli(CliAction),
    Help,
    Version,
}

pub const USAGE: &str = "\
zeluxdl-native-host — ZeluxDL browser bridge, MCP server, and CLI

USAGE (normally started by the browser through native messaging):
  zeluxdl-native-host mcp
  zeluxdl-native-host add <url> [--name <file>] [--dir <folder>] [--category <id>]
                          [--queue <id>] [--description <text>] [--referer <url>] [--later] [--json]
  zeluxdl-native-host list [--status <all|active|queued|completed|failed|paused|trashed>]
                           [--category <id>] [--queue <id>] [--search <text>] [--limit <n>] [--json]
  zeluxdl-native-host get <id> [--json]
  zeluxdl-native-host wait <id> [--timeout <secs>] [--json]
  zeluxdl-native-host pause [<id>...] [--all] [--json]
  zeluxdl-native-host resume [<id>...] [--all] [--json]
  zeluxdl-native-host remove <id>... [--permanent] [--json]
  zeluxdl-native-host stats [--json]
  zeluxdl-native-host queues [--json]
  zeluxdl-native-host queue start|stop [<id>] [--json]
  zeluxdl-native-host limit [<bytes/s|5M|off>] [--on|--off] [--json]
  zeluxdl-native-host open [--json]
  zeluxdl-native-host register   [--browsers all|chrome,edge,...] [--extension-id-chrome <id>]...
                                 [--extension-id-firefox <id>]... [--manifest-dir <dir>] [--host-path <exe>]
  zeluxdl-native-host unregister [--browsers all|...] [--manifest-dir <dir>]
  zeluxdl-native-host status     [--browsers all|...] [--manifest-dir <dir>] [--host-path <exe>]
  zeluxdl-native-host --version | --help

Browsers: chrome, chromium, edge, brave, vivaldi, opera, chrome-for-testing, firefox, all.";

fn is_subcommand(s: &str) -> bool {
    matches!(
        s,
        "register"
            | "unregister"
            | "status"
            | "mcp"
            | "add"
            | "list"
            | "get"
            | "wait"
            | "pause"
            | "resume"
            | "remove"
            | "stats"
            | "queues"
            | "queue"
            | "limit"
            | "open"
            | "help"
            | "--help"
            | "-h"
            | "--version"
            | "-V"
            | "version"
    )
}

/// Classifies `args` (without argv[0]).
pub fn classify(args: &[String]) -> Result<Invocation, String> {
    let Some(first) = args.first() else {
        return Ok(Invocation::Host { caller: None });
    };
    if !is_subcommand(first) {
        return Ok(Invocation::Host {
            caller: browser_caller(args),
        });
    }
    let rest = &args[1..];
    match first.as_str() {
        "help" | "--help" | "-h" => Ok(Invocation::Help),
        "version" | "--version" | "-V" => Ok(Invocation::Version),
        "mcp" => {
            if let Some(arg) = rest.first() {
                return Err(format!("unexpected argument for mcp: {arg}"));
            }
            Ok(Invocation::Mcp)
        }
        "register" | "unregister" | "status" => classify_registration(first, rest),
        _ => classify_cli(first, rest).map(Invocation::Cli),
    }
}

fn classify_registration(cmd: &str, rest: &[String]) -> Result<Invocation, String> {
    let mut browsers = Vec::new();
    let mut chrome = Vec::new();
    let mut firefox = Vec::new();
    let mut manifest_dir = None;
    let mut host_path = None;
    let mut it = rest.iter();
    while let Some(a) = it.next() {
        let (key, inline) = split_flag(a);
        let mut value = || -> Result<String, String> {
            inline
                .clone()
                .or_else(|| it.next().cloned())
                .ok_or_else(|| format!("missing value for {key}"))
        };
        match key.as_str() {
            "--browsers" | "--browser" => browsers = parse_browsers(&value()?)?,
            "--extension-id-chrome" => chrome.push(value()?),
            "--extension-id-firefox" => firefox.push(value()?),
            "--manifest-dir" => manifest_dir = Some(PathBuf::from(value()?)),
            "--host-path" => host_path = Some(PathBuf::from(value()?)),
            other => return Err(format!("unknown argument: {other}")),
        }
    }
    match cmd {
        "register" => Ok(Invocation::Register(RegisterArgs {
            browsers,
            chrome_extension_ids: chrome,
            firefox_extension_ids: firefox,
            manifest_dir,
            host_path,
        })),
        "unregister" => Ok(Invocation::Unregister {
            browsers,
            manifest_dir,
        }),
        _ => Ok(Invocation::Status {
            browsers,
            manifest_dir,
            host_path,
        }),
    }
}

fn classify_cli(cmd: &str, rest: &[String]) -> Result<CliAction, String> {
    let mut json = false;
    let mut positional = Vec::new();
    let mut pairs: Vec<(String, String)> = Vec::new();
    let mut flags: Vec<String> = Vec::new();
    let mut it = rest.iter();
    while let Some(a) = it.next() {
        if a == "--json" {
            json = true;
            continue;
        }
        if matches!(
            a.as_str(),
            "--later" | "--all" | "--permanent" | "--on" | "--off"
        ) {
            flags.push(a.clone());
            continue;
        }
        if a.starts_with("--") {
            let (key, inline) = split_flag(a);
            let val = inline
                .or_else(|| it.next().cloned())
                .ok_or_else(|| format!("missing value for {key}"))?;
            pairs.push((key, val));
        } else if a.starts_with('-') {
            return Err(format!("unknown flag: {a}"));
        } else {
            positional.push(a.clone());
        }
    }

    match cmd {
        "add" => {
            if positional.len() != 1 || !flags.iter().all(|f| f == "--later") {
                return Err("usage: add <url> [--name <file>] [--dir <folder>] [--category <id>] [--queue <id>] [--later] [--json]".into());
            }
            let mut file_name = None;
            let mut save_dir = None;
            let mut category = None;
            let mut queue_id = None;
            let mut description = None;
            let mut referer = None;
            for (k, v) in pairs {
                match k.as_str() {
                    "--name" => file_name = Some(v),
                    "--dir" => save_dir = Some(PathBuf::from(v)),
                    "--category" => category = Some(v),
                    "--queue" => queue_id = Some(v),
                    "--description" => description = Some(v),
                    "--referer" => referer = Some(v),
                    other => return Err(format!("unknown argument: {other}")),
                }
            }
            Ok(CliAction::Add {
                url: positional.remove(0),
                file_name,
                save_dir,
                category,
                queue_id,
                description,
                referer,
                start: !flags.iter().any(|f| f == "--later"),
                json,
            })
        }
        "list" => {
            if !positional.is_empty() || !flags.is_empty() {
                return Err("list takes flags only (--status, --category, --queue, --search, --limit, --json)".into());
            }
            let mut status = None;
            let mut category = None;
            let mut queue_id = None;
            let mut search = None;
            let mut limit = None;
            for (k, v) in pairs {
                match k.as_str() {
                    "--status" => status = Some(v),
                    "--category" => category = Some(v),
                    "--queue" => queue_id = Some(v),
                    "--search" => search = Some(v),
                    "--limit" => {
                        let n: u64 = v.parse().map_err(|_| format!("invalid --limit '{v}'"))?;
                        limit = Some(n);
                    }
                    other => return Err(format!("unknown argument: {other}")),
                }
            }
            Ok(CliAction::List {
                status,
                category,
                queue_id,
                search,
                limit,
                json,
            })
        }
        "get" => {
            if positional.len() != 1 || !flags.is_empty() || !pairs.is_empty() {
                return Err("usage: get <id> [--json]".into());
            }
            Ok(CliAction::Get {
                id: positional.remove(0),
                json,
            })
        }
        "wait" => {
            if positional.len() != 1 || !flags.is_empty() {
                return Err("usage: wait <id> [--timeout <secs>] [--json]".into());
            }
            let mut timeout_secs = 300u64;
            for (k, v) in pairs {
                match k.as_str() {
                    "--timeout" => {
                        timeout_secs = v
                            .parse::<u64>()
                            .map_err(|_| format!("invalid --timeout '{v}'"))?
                            .clamp(1, 1800);
                    }
                    other => return Err(format!("unknown argument: {other}")),
                }
            }
            Ok(CliAction::Wait {
                id: positional.remove(0),
                timeout_secs,
                json,
            })
        }
        "pause" | "resume" => {
            if !pairs.is_empty() || !flags.iter().all(|f| f == "--all") {
                return Err(format!("usage: {cmd} [<id>...] [--all] [--json]"));
            }
            let all = flags.iter().any(|f| f == "--all");
            if !all && positional.is_empty() {
                return Err(format!("usage: {cmd} [<id>...] [--all] [--json]"));
            }
            if cmd == "pause" {
                Ok(CliAction::Pause {
                    ids: positional,
                    all,
                    json,
                })
            } else {
                Ok(CliAction::Resume {
                    ids: positional,
                    all,
                    json,
                })
            }
        }
        "remove" => {
            if positional.is_empty()
                || !pairs.is_empty()
                || !flags.iter().all(|f| f == "--permanent")
            {
                return Err("usage: remove <id>... [--permanent] [--json]".into());
            }
            Ok(CliAction::Remove {
                ids: positional,
                permanent: flags.iter().any(|f| f == "--permanent"),
                json,
            })
        }
        "stats" => {
            if !positional.is_empty() || !flags.is_empty() || !pairs.is_empty() {
                return Err("usage: stats [--json]".into());
            }
            Ok(CliAction::Stats { json })
        }
        "queues" => {
            if !positional.is_empty() || !flags.is_empty() || !pairs.is_empty() {
                return Err("usage: queues [--json]".into());
            }
            Ok(CliAction::Queues { json })
        }
        "queue" => {
            if !flags.is_empty()
                || !pairs.is_empty()
                || positional.is_empty()
                || positional.len() > 2
            {
                return Err("usage: queue start|stop [<id>] [--json]".into());
            }
            let start = match positional[0].as_str() {
                "start" => true,
                "stop" => false,
                other => {
                    return Err(format!(
                        "unknown queue action '{other}' (expected start|stop)"
                    ));
                }
            };
            let id = positional.get(1).cloned().unwrap_or_else(|| "main".into());
            Ok(CliAction::Queue { start, id, json })
        }
        "limit" => {
            if !pairs.is_empty()
                || positional.len() > 1
                || !flags.iter().all(|f| f == "--on" || f == "--off")
            {
                return Err("usage: limit [<bytes/s|5M|off>] [--on|--off] [--json]".into());
            }
            let mut enabled = if flags.iter().any(|f| f == "--off") {
                Some(false)
            } else if flags.iter().any(|f| f == "--on") {
                Some(true)
            } else {
                None
            };
            let mut bytes_per_sec = None;
            if let Some(arg) = positional.first() {
                if arg.eq_ignore_ascii_case("off") {
                    enabled = Some(false);
                } else {
                    bytes_per_sec = Some(parse_rate(arg)?);
                    if enabled.is_none() {
                        enabled = Some(true);
                    }
                }
            }
            Ok(CliAction::Limit {
                enabled,
                bytes_per_sec,
                json,
            })
        }
        "open" => {
            if !positional.is_empty() || !flags.is_empty() || !pairs.is_empty() {
                return Err("usage: open [--json]".into());
            }
            Ok(CliAction::Open { json })
        }
        other => Err(format!("unknown command: {other}")),
    }
}

fn split_flag(a: &str) -> (String, Option<String>) {
    match a.split_once('=') {
        Some((k, v)) if k.starts_with("--") => (k.to_string(), Some(v.to_string())),
        _ => (a.to_string(), None),
    }
}

pub fn parse_rate(raw: &str) -> Result<u64, String> {
    let s = raw.trim();
    if s.is_empty() {
        return Err("empty speed limit".into());
    }
    let lower = s.to_ascii_lowercase();
    let (num, mult) = if let Some(n) = lower.strip_suffix("kb").or_else(|| lower.strip_suffix('k'))
    {
        (n, 1024u64)
    } else if let Some(n) = lower.strip_suffix("mb").or_else(|| lower.strip_suffix('m')) {
        (n, 1024 * 1024)
    } else if let Some(n) = lower.strip_suffix("gb").or_else(|| lower.strip_suffix('g')) {
        (n, 1024 * 1024 * 1024)
    } else {
        (lower.as_str(), 1u64)
    };
    let val: u64 = num
        .trim()
        .parse()
        .map_err(|_| format!("invalid speed limit '{raw}'"))?;
    val.checked_mul(mult)
        .ok_or_else(|| format!("speed limit overflow '{raw}'"))
}

/// Extracts the calling extension (origin for Chromium, id for Firefox).
fn browser_caller(args: &[String]) -> Option<String> {
    let first = &args[0];
    if first.starts_with("chrome-extension://") || first.starts_with("moz-extension://") {
        return Some(first.clone());
    }
    // Firefox: <manifest path> <extension id>
    if first.to_ascii_lowercase().ends_with(".json") {
        return args.get(1).cloned();
    }
    None
}

/// Parses `all` or a comma separated browser list.
pub fn parse_browsers(s: &str) -> Result<Vec<Browser>, String> {
    let mut out = Vec::new();
    for part in s.split(',').map(str::trim).filter(|p| !p.is_empty()) {
        if part.eq_ignore_ascii_case("all") {
            return Ok(Vec::new());
        }
        let b: Browser = part.parse()?;
        if !out.contains(&b) {
            out.push(b);
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(a: &[&str]) -> Vec<String> {
        a.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn chrome_invocation_is_host() {
        let inv = classify(&v(&["chrome-extension://abc/", "--parent-window=0"])).unwrap();
        assert_eq!(
            inv,
            Invocation::Host {
                caller: Some("chrome-extension://abc/".into())
            }
        );
        let inv = classify(&v(&["chrome-extension://abc/"])).unwrap();
        assert!(matches!(inv, Invocation::Host { .. }));
    }

    #[test]
    fn firefox_invocation_is_host() {
        let inv = classify(&v(&[
            r"C:\Users\u\AppData\Roaming\Prism\native-messaging\dev.prism.host.firefox.json",
            "prism@prism.dev",
        ]))
        .unwrap();
        assert_eq!(
            inv,
            Invocation::Host {
                caller: Some("prism@prism.dev".into())
            }
        );
        let inv = classify(&v(&[
            "/home/u/.mozilla/native-messaging-hosts/dev.prism.host.json",
            "prism@prism.dev",
        ]))
        .unwrap();
        assert!(matches!(inv, Invocation::Host { .. }));
    }

    #[test]
    fn no_args_or_unknown_is_host() {
        assert_eq!(classify(&[]).unwrap(), Invocation::Host { caller: None });
        assert_eq!(
            classify(&v(&["--parent-window=5"])).unwrap(),
            Invocation::Host { caller: None }
        );
        assert_eq!(
            classify(&v(&["registerx"])).unwrap(),
            Invocation::Host { caller: None }
        );
    }

    #[test]
    fn register_args() {
        let inv = classify(&v(&[
            "register",
            "--browsers",
            "chrome,edge",
            "--extension-id-chrome=aaaa",
            "--extension-id-chrome",
            "bbbb",
            "--extension-id-firefox",
            "x@y",
            "--manifest-dir",
            "/tmp/m",
        ]))
        .unwrap();
        let Invocation::Register(r) = inv else {
            panic!()
        };
        assert_eq!(r.browsers, vec![Browser::Chrome, Browser::Edge]);
        assert_eq!(r.chrome_extension_ids, vec!["aaaa", "bbbb"]);
        assert_eq!(r.firefox_extension_ids, vec!["x@y"]);
        assert_eq!(r.manifest_dir, Some(PathBuf::from("/tmp/m")));
    }

    #[test]
    fn browsers_all_and_errors() {
        assert_eq!(parse_browsers("all").unwrap(), vec![]);
        assert!(parse_browsers("netscape").is_err());
        assert!(classify(&v(&["status", "--bogus"])).is_err());
        assert!(classify(&v(&["register", "--browsers"])).is_err());
        assert_eq!(classify(&v(&["--version"])).unwrap(), Invocation::Version);
        assert!(matches!(
            classify(&v(&["status"])).unwrap(),
            Invocation::Status { .. }
        ));
        assert!(matches!(
            classify(&v(&["unregister", "--browsers", "firefox"])).unwrap(),
            Invocation::Unregister { .. }
        ));
    }

    #[test]
    fn parses_mcp_and_all_cli_subcommands() {
        assert_eq!(classify(&v(&["mcp"])).unwrap(), Invocation::Mcp);
        assert!(classify(&v(&["mcp", "--json"])).is_err());

        assert!(matches!(
            classify(&v(&[
                "add",
                "https://example.com/a.zip",
                "--later",
                "--json"
            ]))
            .unwrap(),
            Invocation::Cli(CliAction::Add {
                start: false,
                json: true,
                ..
            })
        ));
        assert!(matches!(
            classify(&v(&[
                "list",
                "--status",
                "completed",
                "--limit=10",
                "--json"
            ]))
            .unwrap(),
            Invocation::Cli(CliAction::List {
                limit: Some(10),
                json: true,
                ..
            })
        ));
        assert!(matches!(
            classify(&v(&["get", "abc", "--json"])).unwrap(),
            Invocation::Cli(CliAction::Get { json: true, .. })
        ));
        assert!(matches!(
            classify(&v(&["wait", "abc", "--timeout", "9999", "--json"])).unwrap(),
            Invocation::Cli(CliAction::Wait {
                timeout_secs: 1800,
                json: true,
                ..
            })
        ));
        assert!(classify(&v(&["pause"])).is_err());
        assert!(matches!(
            classify(&v(&["pause", "--all"])).unwrap(),
            Invocation::Cli(CliAction::Pause { all: true, .. })
        ));
        assert!(matches!(
            classify(&v(&["resume", "a", "b"])).unwrap(),
            Invocation::Cli(CliAction::Resume { all: false, .. })
        ));
        assert!(classify(&v(&["remove"])).is_err());
        assert!(matches!(
            classify(&v(&["remove", "a", "--permanent", "--json"])).unwrap(),
            Invocation::Cli(CliAction::Remove {
                permanent: true,
                json: true,
                ..
            })
        ));
        assert!(matches!(
            classify(&v(&["stats", "--json"])).unwrap(),
            Invocation::Cli(CliAction::Stats { json: true })
        ));
        assert!(matches!(
            classify(&v(&["queues"])).unwrap(),
            Invocation::Cli(CliAction::Queues { json: false })
        ));
        assert!(matches!(
            classify(&v(&["queue", "start", "q2", "--json"])).unwrap(),
            Invocation::Cli(CliAction::Queue {
                start: true,
                json: true,
                ..
            })
        ));
        assert!(matches!(
            classify(&v(&["limit", "5M", "--json"])).unwrap(),
            Invocation::Cli(CliAction::Limit {
                enabled: Some(true),
                bytes_per_sec: Some(5_242_880),
                json: true
            })
        ));
        assert!(matches!(
            classify(&v(&["open", "--json"])).unwrap(),
            Invocation::Cli(CliAction::Open { json: true })
        ));
    }
}
