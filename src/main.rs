mod config;
mod games;
mod launch;
mod procs;
mod proton;

use std::path::PathBuf;

use anyhow::{Result, bail};
use clap::{Args, Parser, Subcommand};

use config::Config;
use launch::Launch;
use procs::Snapshot;

/// Launch World of Warcraft directly, on the Proton version you choose.
#[derive(Parser)]
#[command(version)]
struct Cli {
    #[command(subcommand)]
    command: Cmd,
}

#[derive(Subcommand)]
enum Cmd {
    /// List installed WoW versions
    List,
    /// Start a WoW version without the Battle.net client
    Play {
        /// Name shown by `hearth list`, e.g. retail or forever
        game: String,
        #[command(flatten)]
        opts: LaunchOpts,
    },
    /// Start the Battle.net client on the same Proton version
    Client {
        #[command(flatten)]
        opts: LaunchOpts,
    },
    /// Show or change the Proton version
    Proton {
        #[command(subcommand)]
        command: Option<ProtonCmd>,
    },
}

#[derive(Args)]
struct LaunchOpts {
    /// If the prefix is already running, use its Proton even if another is pinned
    #[arg(long)]
    use_running: bool,
    /// Print what would run, without starting it
    #[arg(long)]
    dry_run: bool,
}

#[derive(Subcommand)]
enum ProtonCmd {
    /// List installed versions
    List,
    /// Always use one version, e.g. `11-20` (default: the one in use now)
    Pin { version: Option<String> },
    /// Go back to the newest installed version
    Unpin,
}

fn main() -> Result<()> {
    let cli = Cli::parse();
    let path = config::config_path()?;
    let mut cfg = Config::load(&path)?;
    match cli.command {
        Cmd::List => {
            for g in games::scan(&cfg.prefix()?)? {
                println!("{:<12} {:<8} {}", g.name, g.product, g.dir.display());
            }
        }
        Cmd::Play { game, opts } => {
            let game = games::find(&cfg.prefix()?, &game)?;
            let watch = format!("/_{}_/wow.exe", game.name.to_lowercase());
            start(&cfg, &format!("WoW {}", game.name), &game.name, game.exe(), watch, &opts)?;
        }
        Cmd::Client { opts } => {
            let exe = cfg.prefix()?.join("drive_c/Program Files (x86)/Battle.net/Battle.net Launcher.exe");
            if !exe.is_file() {
                bail!("Battle.net is not installed; run omarchy-install-gaming-battlenet first");
            }
            start(&cfg, "Battle.net", "client", exe, "/battle.net/battle.net.exe".into(), &opts)?;
        }
        Cmd::Proton { command } => {
            let dir = cfg.proton_dir()?;
            let running = Snapshot::take(&cfg.prefix()?).running_proton();
            match command {
                None | Some(ProtonCmd::List) => {
                    let choice = proton::choose(&dir, cfg.proton.as_deref(), None, false);
                    let next = choice.as_ref().ok();
                    for name in proton::installed(&dir)? {
                        let mut notes = Vec::new();
                        notes.extend(next.filter(|c| c.path.ends_with(&name)).map(|c| c.reason));
                        notes.extend(running.as_ref().filter(|r| r.ends_with(&name)).map(|_| "running now"));
                        println!("{name:<28} {}", notes.join(", "));
                    }
                    choice?;
                }
                Some(ProtonCmd::Pin { version }) => {
                    let name = match version {
                        Some(v) => proton::resolve(&dir, &v)?,
                        None => {
                            let c = proton::choose(&dir, None, running.as_deref(), true)?;
                            let name = c.path.file_name().unwrap_or_default().to_string_lossy();
                            proton::resolve(&dir, &name)?
                        }
                    };
                    println!("Pinned {name}.");
                    cfg.proton = Some(name);
                    cfg.save(&path)?;
                }
                Some(ProtonCmd::Unpin) => {
                    cfg.proton = None;
                    cfg.save(&path)?;
                    println!("Unpinned; the newest installed GE-Proton will be used.");
                }
            }
        }
    }
    Ok(())
}

fn start(cfg: &Config, label: &str, log: &str, exe: PathBuf, watch: String, opts: &LaunchOpts) -> Result<()> {
    let prefix = cfg.prefix()?;
    let snap = Snapshot::take(&prefix);
    let running = snap.running_proton();
    let choice = proton::choose(&cfg.proton_dir()?, cfg.proton.as_deref(), running.as_deref(), opts.use_running)?;
    let launch = Launch {
        label: label.into(),
        exe,
        watch,
        prefix,
        proton: choice.path,
        umu_run: cfg.umu_run(),
        log: config::log_dir()?.join(format!("{log}.log")),
    };
    if opts.dry_run {
        for (key, value) in launch.env() {
            println!("{key}={}", value.display());
        }
        println!("{} {:?}", launch.umu_run.display(), launch.exe);
        return Ok(());
    }
    if snap.program(&launch.watch).is_some() {
        bail!("{label} is already running");
    }
    let version = launch.proton.file_name().unwrap_or_default().to_string_lossy();
    println!("Starting {label} with {version} ({}).", choice.reason);
    launch.run()
}
