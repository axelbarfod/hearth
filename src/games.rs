use std::{fs, path::{Path, PathBuf}};

use anyhow::{Context, Result, bail};

#[derive(Debug, Clone, PartialEq)]
pub struct Game {
    /// What you type: `retail` for the `_retail_` folder.
    pub name: String,
    /// Blizzard's product code, e.g. `wow` or `wowf`.
    pub product: String,
    pub dir: PathBuf,
}

impl Game {
    pub fn exe(&self) -> PathBuf {
        self.dir.join("Wow.exe")
    }
}

/// Finds every WoW flavor installed in the prefix.
pub fn scan(prefix: &Path) -> Result<Vec<Game>> {
    let root = prefix.join("drive_c/Program Files (x86)/World of Warcraft");
    let entries = fs::read_dir(&root).with_context(|| format!("no World of Warcraft folder at {}", root.display()))?;
    let mut games = Vec::new();
    for entry in entries {
        let dir = entry?.path();
        let folder = dir.file_name().unwrap_or_default().to_string_lossy();
        let Some(name) = folder.strip_prefix('_').and_then(|n| n.strip_suffix('_')) else { continue };
        let Ok(info) = fs::read_to_string(dir.join(".flavor.info")) else { continue };
        if !dir.join("Wow.exe").is_file() {
            continue;
        }
        // The first line is a column header; the second is the product code.
        let product = info.lines().nth(1).unwrap_or("").trim().to_string();
        games.push(Game { name: name.to_string(), product, dir });
    }
    games.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(games)
}

pub fn find(prefix: &Path, name: &str) -> Result<Game> {
    let games = scan(prefix)?;
    match games.iter().find(|g| g.name.eq_ignore_ascii_case(name)) {
        Some(g) => Ok(g.clone()),
        None => {
            let names: Vec<_> = games.iter().map(|g| g.name.as_str()).collect();
            bail!("'{name}' is not installed (found: {})", names.join(", "))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_only_complete_flavors() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("drive_c/Program Files (x86)/World of Warcraft");
        for (dir, code, exe) in [("_retail_", "wow", true), ("_forever_", "wowf", true), ("_ptr_", "wowt", false)] {
            fs::create_dir_all(root.join(dir)).unwrap();
            fs::write(root.join(dir).join(".flavor.info"), format!("Product Flavor!STRING:0\n{code}\n")).unwrap();
            if exe {
                fs::write(root.join(dir).join("Wow.exe"), "").unwrap();
            }
        }
        fs::create_dir_all(root.join("Data")).unwrap();
        let found: Vec<_> = scan(tmp.path()).unwrap().into_iter().map(|g| (g.name, g.product)).collect();
        assert_eq!(found, [("forever".into(), "wowf".into()), ("retail".into(), "wow".into())]);
        assert_eq!(find(tmp.path(), "Retail").unwrap().product, "wow");
        assert!(find(tmp.path(), "ptr").unwrap_err().to_string().contains("forever, retail"));
    }
}
