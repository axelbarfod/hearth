//! Runs the real binary against a fake prefix, Proton and umu-run.

use std::{fs, os::unix::fs::PermissionsExt, path::Path, process::{Command, Output}};

/// `umu` is the body of the fake umu-run script; `$GAME` holds the Windows path.
fn setup(umu: &str, config: &str) -> tempfile::TempDir {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let game = root.join("pfx/drive_c/Program Files (x86)/World of Warcraft/_retail_");
    fs::create_dir_all(&game).unwrap();
    fs::write(game.join(".flavor.info"), "Product Flavor!STRING:0\nwow\n").unwrap();
    fs::write(game.join("Wow.exe"), "").unwrap();
    for v in ["GE-Proton11-19-x86_64", "GE-Proton11-20-x86_64"] {
        fs::create_dir_all(root.join("proton").join(v)).unwrap();
        fs::write(root.join("proton").join(v).join("proton"), "").unwrap();
        fs::write(root.join("proton").join(v).join("toolmanifest.vdf"), "").unwrap();
    }
    let script = root.join("umu-run");
    fs::write(&script, format!("#!/bin/bash\nGAME='C:\\WoW\\_retail_\\Wow.exe'\n{umu}\n")).unwrap();
    fs::set_permissions(&script, fs::Permissions::from_mode(0o755)).unwrap();
    fs::create_dir_all(root.join("config/hearth")).unwrap();
    let r = root.display();
    fs::write(
        root.join("config/hearth/config.toml"),
        format!("prefix = \"{r}/pfx\"\nproton_dir = \"{r}/proton\"\numu_run = \"{r}/umu-run\"\n{config}"),
    )
    .unwrap();
    tmp
}

fn cmd(root: &Path, args: &[&str]) -> Command {
    let mut c = Command::new(env!("CARGO_BIN_EXE_hearth"));
    c.args(args).env("XDG_CONFIG_HOME", root.join("config")).env("XDG_STATE_HOME", root.join("state"));
    c
}

fn hearth(root: &Path, args: &[&str]) -> Output {
    cmd(root, args).output().unwrap()
}

fn out(o: &Output) -> String {
    format!("{}{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr))
}

#[test]
fn stops_umu_run_that_lingers_after_the_game() {
    let t = setup(r#"echo $$ > "$WINEPREFIX/umu.pid"; pwd > "$WINEPREFIX/cwd"; echo "$PROTONPATH" > "$WINEPREFIX/proton"
        (exec -a "$GAME" sleep 2) & exec sleep 300"#, "proton = \"GE-Proton11-19-x86_64\"\n");
    let o = hearth(t.path(), &["play", "retail"]);
    assert!(o.status.success(), "{}", out(&o));
    assert!(out(&o).contains("GE-Proton11-19-x86_64 (pinned)"), "{}", out(&o));
    assert!(out(&o).contains("WoW retail closed."), "{}", out(&o));
    let read = |f: &str| fs::read_to_string(t.path().join("pfx").join(f)).unwrap().trim().to_string();
    assert!(!Path::new("/proc").join(read("umu.pid")).exists(), "umu-run still running");
    assert!(read("cwd").ends_with("/_retail_"));
    assert!(read("proton").ends_with("/GE-Proton11-19-x86_64"));
}

#[test]
fn never_stops_a_session_it_owns() {
    // The wineserver outlives the game by well over the grace period.
    let t = setup(r#"(exec -a /p/files/bin/wineserver sleep 14) & s=$!
        (exec -a "$GAME" sleep 1) & wait $s; echo $? > "$WINEPREFIX/server.exit""#, "");
    let o = hearth(t.path(), &["play", "retail"]);
    assert!(o.status.success(), "{}", out(&o));
    assert!(out(&o).contains("Waiting for the rest"), "{}", out(&o));
    assert_eq!(fs::read_to_string(t.path().join("pfx/server.exit")).unwrap(), "0\n");
}

#[test]
fn reports_a_failed_start() {
    let t = setup("echo boom; exit 3", "");
    let o = hearth(t.path(), &["play", "retail"]);
    assert!(!o.status.success());
    assert!(out(&o).contains("did not start"), "{}", out(&o));
    assert_eq!(fs::read_to_string(t.path().join("state/hearth/retail.log")).unwrap(), "boom\n");
}

#[test]
fn ctrl_c_closes_the_game() {
    let t = setup(r#"(exec -a "$GAME" sleep 300) & echo $! > "$WINEPREFIX/game.pid"; wait"#, "");
    let child = cmd(t.path(), &["play", "retail"]).spawn().unwrap();
    std::thread::sleep(std::time::Duration::from_secs(2));
    Command::new("kill").args(["-INT", &child.id().to_string()]).status().unwrap();
    assert!(child.wait_with_output().unwrap().status.success());
    let pid = fs::read_to_string(t.path().join("pfx/game.pid")).unwrap();
    assert!(!Path::new("/proc").join(pid.trim()).exists(), "game still running");
}

#[test]
fn pin_and_unpin() {
    let t = setup("", "");
    assert!(hearth(t.path(), &["proton", "pin", "11-19"]).status.success());
    let dry = out(&hearth(t.path(), &["play", "retail", "--dry-run"]));
    assert!(dry.contains("PROTONPATH=") && dry.contains("GE-Proton11-19-x86_64"), "{dry}");
    assert!(!hearth(t.path(), &["proton", "pin", "11-1"]).status.success());
    assert!(hearth(t.path(), &["proton", "unpin"]).status.success());
    let list = out(&hearth(t.path(), &["proton"]));
    assert!(list.contains("GE-Proton11-20-x86_64        newest installed"), "{list}");
}
