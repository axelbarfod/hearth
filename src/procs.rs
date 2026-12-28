//! Read-only view of `/proc`, limited to what launching needs.

use std::{collections::{HashMap, HashSet}, ffi::OsString, fs, os::unix::ffi::OsStringExt, path::{Path, PathBuf}};

#[derive(Debug, Clone)]
pub struct Proc {
    pub pid: i32,
    /// First argument, lowercased and with `/` separators.
    pub argv0: String,
    pub exe: Option<PathBuf>,
}

/// Processes belonging to one Wine prefix.
#[derive(Debug, Default)]
pub struct Snapshot {
    pub in_prefix: Vec<Proc>,
    parents: HashMap<i32, i32>,
}

impl Snapshot {
    pub fn take(prefix: &Path) -> Self {
        let want = canonical(prefix);
        let mut snap = Self::default();
        let Ok(entries) = fs::read_dir("/proc") else { return snap };
        for entry in entries.flatten() {
            let Some(pid) = entry.file_name().to_str().and_then(|s| s.parse().ok()) else { continue };
            let dir = entry.path();
            let Some((ppid, zombie)) = fs::read_to_string(dir.join("stat")).ok().and_then(|s| parse_stat(&s)) else { continue };
            snap.parents.insert(pid, ppid);
            // Other users' processes are unreadable, and never ours.
            let Ok(environ) = fs::read(dir.join("environ")) else { continue };
            // Proton rewrites WINEPREFIX to `<prefix>/pfx/`, a link back to the prefix.
            if zombie || wineprefix(&environ).is_none_or(|p| canonical(&p) != want) {
                continue;
            }
            let cmdline = fs::read(dir.join("cmdline")).unwrap_or_default();
            let argv0 = String::from_utf8_lossy(cmdline.split(|b| *b == 0).next().unwrap_or_default());
            snap.in_prefix.push(Proc { pid, argv0: argv0.replace('\\', "/").to_lowercase(), exe: fs::read_link(dir.join("exe")).ok() });
        }
        snap
    }

    /// The Windows program whose own path ends in `suffix`. Launcher wrappers
    /// also mention the path, but only in later arguments.
    pub fn program(&self, suffix: &str) -> Option<&Proc> {
        self.in_prefix.iter().find(|p| p.argv0.ends_with(suffix))
    }

    fn wineserver(&self) -> Option<&Proc> {
        self.in_prefix.iter().find(|p| p.argv0.ends_with("/wineserver"))
    }

    /// Proton directory the running prefix uses, if it is running.
    pub fn running_proton(&self) -> Option<PathBuf> {
        proton_root(self.wineserver()?.exe.as_deref()?)
    }

    /// Whether `root`'s process tree holds the prefix's wineserver. Stopping it
    /// would close every program in the prefix, including ones started from
    /// Battle.net, and could cut off a registry save.
    pub fn owns_session(&self, root: i32) -> bool {
        self.wineserver().is_some_and(|w| self.is_under(w.pid, root))
    }

    fn is_under(&self, mut pid: i32, root: i32) -> bool {
        let mut seen = HashSet::new();
        while seen.insert(pid) {
            if pid == root {
                return true;
            }
            match self.parents.get(&pid) {
                Some(&p) => pid = p,
                None => return false,
            }
        }
        false
    }
}

/// `.../GE-ProtonX/files/bin/wineserver` -> `.../GE-ProtonX`
fn proton_root(exe: &Path) -> Option<PathBuf> {
    exe.ancestors().find(|a| a.file_name().is_some_and(|n| n == "files" || n == "dist"))?.parent().map(Path::to_path_buf)
}

/// Returns the parent pid and whether the process is a zombie. The command
/// name may itself contain spaces and parentheses, so split after the last one.
fn parse_stat(stat: &str) -> Option<(i32, bool)> {
    let mut fields = stat.rsplit_once(')')?.1.split_whitespace();
    let state = fields.next()?;
    Some((fields.next()?.parse().ok()?, state == "Z"))
}

fn wineprefix(environ: &[u8]) -> Option<PathBuf> {
    environ
        .split(|b| *b == 0)
        .find_map(|v| v.strip_prefix(b"WINEPREFIX="))
        .map(|v| PathBuf::from(OsString::from_vec(v.to_vec())))
}

fn canonical(p: &Path) -> PathBuf {
    p.canonicalize().unwrap_or_else(|_| p.to_path_buf())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn snap(procs: &[(i32, i32, &str)]) -> Snapshot {
        Snapshot {
            in_prefix: procs.iter().map(|&(pid, _, a)| Proc { pid, argv0: a.into(), exe: None }).collect(),
            parents: procs.iter().map(|&(pid, ppid, _)| (pid, ppid)).collect(),
        }
    }

    #[test]
    fn parses_stat_and_environ() {
        assert_eq!(parse_stat("12 (a) b (c)) S 7 1 1"), Some((7, false)));
        assert_eq!(parse_stat("12 (Wow.exe) Z 7 1 1"), Some((7, true)));
        assert_eq!(wineprefix(b"A=1\0WINEPREFIX=/x y/pfx/\0B=2"), Some("/x y/pfx/".into()));
        assert_eq!(wineprefix(b"A=1\0"), None);
    }

    #[test]
    fn finds_proton_from_wineserver() {
        assert_eq!(proton_root(Path::new("/c/GE-Proton11-20-x86_64/files/bin/wineserver")), Some("/c/GE-Proton11-20-x86_64".into()));
        assert_eq!(proton_root(Path::new("/usr/bin/wineserver")), None);
    }

    #[test]
    fn wrappers_are_not_the_game() {
        let s = snap(&[(1, 0, "/usr/bin/umu-run"), (2, 1, "c:/x/_retail_/wow.exe")]);
        assert_eq!(s.program("/_retail_/wow.exe").unwrap().pid, 2);
        assert!(s.program("/_forever_/wow.exe").is_none());
    }

    #[test]
    fn session_belongs_to_whoever_holds_the_wineserver() {
        // 10 started the prefix; 20 joined it later.
        let s = snap(&[(10, 1, "umu-run"), (11, 10, "pv-adverb"), (12, 11, "/p/wineserver"), (20, 1, "umu-run"), (21, 20, "c:/wow.exe")]);
        assert!(s.owns_session(10));
        assert!(!s.owns_session(20));
        assert!(!snap(&[(10, 1, "umu-run")]).owns_session(10));
    }
}
