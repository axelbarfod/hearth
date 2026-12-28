use std::{cmp::Ordering, fs, path::{Path, PathBuf}};

use anyhow::{Context, Result, bail};

/// umu needs both files to run a Proton build.
fn is_valid(dir: &Path) -> bool {
    dir.join("proton").is_file() && dir.join("toolmanifest.vdf").is_file()
}

/// Installed Proton versions, oldest first.
pub fn installed(proton_dir: &Path) -> Result<Vec<String>> {
    let entries = fs::read_dir(proton_dir).with_context(|| format!("no Proton folder at {}", proton_dir.display()))?;
    let mut names: Vec<String> = entries
        .filter_map(|e| e.ok())
        .filter(|e| is_valid(&e.path()))
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    names.sort_by(|a, b| natural_cmp(a, b));
    Ok(names)
}

/// Accepts a full directory name, or shorthand such as `GE-Proton11-20` or `11-20`.
pub fn resolve(proton_dir: &Path, query: &str) -> Result<String> {
    let names = installed(proton_dir)?;
    let candidates = [
        query.to_string(),
        format!("{query}-x86_64"),
        format!("GE-Proton{query}"),
        format!("GE-Proton{query}-x86_64"),
    ];
    match candidates.iter().find(|c| names.contains(c)) {
        Some(name) => Ok(name.clone()),
        None => bail!("Proton '{query}' is not installed (found: {})", names.join(", ")),
    }
}

#[derive(Debug, PartialEq)]
pub struct Choice {
    pub path: PathBuf,
    pub reason: &'static str,
}

/// Picks the Proton to launch with. Never downloads anything.
///
/// A prefix that is already running must keep its Proton: a second version
/// would talk to the first one's wineserver.
pub fn choose(proton_dir: &Path, pin: Option<&str>, running: Option<&Path>, use_running: bool) -> Result<Choice> {
    let pinned = match pin {
        Some(p) => Some(proton_dir.join(resolve(proton_dir, p).context("the pinned Proton is missing; pin another version or run 'hearth proton unpin'")?)),
        None => None,
    };
    let name = |p: &Path| p.file_name().unwrap_or_default().to_string_lossy().into_owned();
    match (pinned, running) {
        (Some(p), Some(r)) if canonical(&p) != canonical(r) && !use_running => bail!(
            "the prefix is already running on {}, but {} is pinned.\n\
             Close Battle.net and any running games first, or pass --use-running to use {} this once.",
            name(r), name(&p), name(r)
        ),
        (Some(p), None) => Ok(Choice { path: p, reason: "pinned" }),
        (Some(p), Some(r)) if canonical(&p) == canonical(r) => Ok(Choice { path: p, reason: "pinned" }),
        (_, Some(r)) => Ok(Choice { path: r.to_path_buf(), reason: "already running" }),
        (None, None) => {
            let newest = installed(proton_dir)?.into_iter().rfind(|n| n.starts_with("GE-Proton"));
            let newest = newest.with_context(|| format!("no GE-Proton found in {}", proton_dir.display()))?;
            Ok(Choice { path: proton_dir.join(newest), reason: "newest installed" })
        }
    }
}

fn canonical(p: &Path) -> PathBuf {
    p.canonicalize().unwrap_or_else(|_| p.to_path_buf())
}

/// Compares digit runs as numbers, so 11-9 sorts before 11-20.
fn natural_cmp(a: &str, b: &str) -> Ordering {
    fn key(s: &str) -> Vec<(u64, String)> {
        let mut out = vec![(0u64, String::new())];
        let mut in_digits = false;
        for c in s.chars() {
            if let Some(d) = c.to_digit(10) {
                let last = out.last_mut().unwrap();
                last.0 = last.0.saturating_mul(10).saturating_add(u64::from(d));
                in_digits = true;
            } else {
                if in_digits {
                    out.push((0, String::new()));
                    in_digits = false;
                }
                out.last_mut().unwrap().1.push(c);
            }
        }
        out
    }
    let (ka, kb) = (key(a), key(b));
    for (x, y) in ka.iter().zip(&kb) {
        let ord = x.1.cmp(&y.1).then(x.0.cmp(&y.0));
        if ord != Ordering::Equal {
            return ord;
        }
    }
    ka.len().cmp(&kb.len())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fake() -> tempfile::TempDir {
        let tmp = tempfile::tempdir().unwrap();
        for v in ["GE-Proton11-20-x86_64", "GE-Proton11-9-x86_64", "GE-Proton9-27", "UMU-Proton-9.0"] {
            fs::create_dir(tmp.path().join(v)).unwrap();
            fs::write(tmp.path().join(v).join("proton"), "").unwrap();
            fs::write(tmp.path().join(v).join("toolmanifest.vdf"), "").unwrap();
        }
        fs::create_dir(tmp.path().join("GE-Proton11-99-x86_64")).unwrap(); // half-extracted
        tmp
    }

    #[test]
    fn sorts_numerically_and_skips_broken() {
        let tmp = fake();
        assert_eq!(installed(tmp.path()).unwrap(), ["GE-Proton9-27", "GE-Proton11-9-x86_64", "GE-Proton11-20-x86_64", "UMU-Proton-9.0"]);
    }

    #[test]
    fn resolves_shorthand() {
        let tmp = fake();
        for q in ["11-20", "GE-Proton11-20", "GE-Proton11-20-x86_64"] {
            assert_eq!(resolve(tmp.path(), q).unwrap(), "GE-Proton11-20-x86_64");
        }
        assert_eq!(resolve(tmp.path(), "9-27").unwrap(), "GE-Proton9-27");
        assert!(resolve(tmp.path(), "11-99").is_err());
        assert!(resolve(tmp.path(), "11").is_err());
    }

    #[test]
    fn choice_rules() {
        let tmp = fake();
        let d = tmp.path();
        let (old, new) = (d.join("GE-Proton11-9-x86_64"), d.join("GE-Proton11-20-x86_64"));
        let pick = |pin, run: Option<&Path>, force| choose(d, pin, run, force);
        assert_eq!(pick(None, None, false).unwrap(), Choice { path: new.clone(), reason: "newest installed" });
        assert_eq!(pick(Some("11-9"), None, false).unwrap(), Choice { path: old.clone(), reason: "pinned" });
        assert_eq!(pick(None, Some(&old), false).unwrap(), Choice { path: old.clone(), reason: "already running" });
        assert_eq!(pick(Some("11-20"), Some(&new), false).unwrap().reason, "pinned");
        let err = pick(Some("11-9"), Some(&new), false).unwrap_err().to_string();
        assert!(err.contains("already running on GE-Proton11-20"), "{err}");
        assert_eq!(pick(Some("11-9"), Some(&new), true).unwrap().path, new);
        assert!(pick(Some("11-50"), None, false).is_err());
    }
}
