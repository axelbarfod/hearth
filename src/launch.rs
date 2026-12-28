use std::{
    fs::{self, File},
    os::unix::process::CommandExt,
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::{Arc, atomic::{AtomicBool, Ordering}},
    thread::sleep,
    time::{Duration, Instant},
};

use anyhow::{Context, Result, bail};
use signal_hook::{consts::{SIGHUP, SIGINT, SIGTERM}, flag};

use crate::procs::Snapshot;

const POLL: Duration = Duration::from_millis(500);
const START_TIMEOUT: Duration = Duration::from_secs(120);
/// How long a program must be gone before it counts as closed, so that one
/// restarting itself is not mistaken for an exit.
const GONE_FOR: Duration = Duration::from_secs(3);
/// Time for umu-run to exit by itself before looking at whether to stop it.
const EXIT_GRACE: Duration = Duration::from_secs(5);

pub struct Launch {
    pub label: String,
    pub exe: PathBuf,
    /// Lowercase path ending of the program to watch, e.g. `/_retail_/wow.exe`.
    pub watch: String,
    pub prefix: PathBuf,
    pub proton: PathBuf,
    pub umu_run: PathBuf,
    pub log: PathBuf,
}

impl Launch {
    pub fn env(&self) -> [(&'static str, &Path); 4] {
        [
            ("WINEPREFIX", &self.prefix),
            ("PROTONPATH", &self.proton),
            // Same values as Omarchy's launcher, so both share one setup.
            ("GAMEID", Path::new("umu-battlenet")),
            ("PROTON_VERB", Path::new("run")),
        ]
    }

    /// Starts the program, waits until it closes, then stops the leftover umu-run.
    pub fn run(&self) -> Result<()> {
        let stop = Arc::new(AtomicBool::new(false));
        for sig in [SIGINT, SIGTERM, SIGHUP] {
            // Registered first, so it only fires on a second signal.
            flag::register_conditional_shutdown(sig, 130, stop.clone())?;
            flag::register(sig, stop.clone())?;
        }
        let mut child = self.spawn()?;
        let result = self.watch(&mut child, &stop);
        self.clean_up(&mut child)?;
        result
    }

    fn spawn(&self) -> Result<Child> {
        if let Some(dir) = self.log.parent() {
            fs::create_dir_all(dir)?;
        }
        let log = File::create(&self.log).with_context(|| format!("cannot write {}", self.log.display()))?;
        Command::new(&self.umu_run)
            .arg(&self.exe)
            .envs(self.env())
            .current_dir(self.exe.parent().context("program has no folder")?)
            .stdin(Stdio::null())
            .stdout(log.try_clone()?)
            .stderr(log)
            // Keeps Ctrl+C from hitting umu-run directly; it might hold the
            // wineserver other programs are using.
            .process_group(0)
            .spawn()
            .with_context(|| format!("cannot run {}", self.umu_run.display()))
    }

    fn watch(&self, child: &mut Child, stop: &AtomicBool) -> Result<()> {
        let started = Instant::now();
        while Snapshot::take(&self.prefix).program(&self.watch).is_none() {
            if stop.load(Ordering::Relaxed) {
                return Ok(());
            }
            if let Some(status) = child.try_wait()? {
                bail!("{} did not start ({status}); see {}", self.label, self.log.display());
            }
            if started.elapsed() > START_TIMEOUT {
                bail!("{} did not start within {}s; see {}", self.label, START_TIMEOUT.as_secs(), self.log.display());
            }
            sleep(POLL);
        }
        println!("{} is running.", self.label);

        let mut last_seen = Instant::now();
        let mut asked = false;
        while last_seen.elapsed() < GONE_FOR {
            if let Some(p) = Snapshot::take(&self.prefix).program(&self.watch) {
                last_seen = Instant::now();
                if stop.load(Ordering::Relaxed) && !asked {
                    println!("Closing {}...", self.label);
                    terminate(p.pid);
                    asked = true;
                }
            }
            sleep(POLL);
        }
        println!("{} closed.", self.label);
        Ok(())
    }

    /// Waits for umu-run to exit. It lingers forever after joining a session
    /// something else started, and only then is it safe to stop.
    fn clean_up(&self, child: &mut Child) -> Result<()> {
        let pid = child.id() as i32;
        let started = Instant::now();
        let mut told = false;
        while child.try_wait()?.is_none() {
            if started.elapsed() > EXIT_GRACE {
                if !Snapshot::take(&self.prefix).owns_session(pid) {
                    terminate(pid);
                    child.wait()?;
                    break;
                }
                if !told {
                    println!("Waiting for the rest of the session to close (Battle.net or another game may be open).");
                    told = true;
                }
            }
            sleep(POLL);
        }
        Ok(())
    }
}

fn terminate(pid: i32) {
    // SAFETY: kill has no memory-safety requirements. The pid was read from
    // /proc just now, or is our own child that has not been reaped yet.
    unsafe { libc::kill(pid, libc::SIGTERM) };
}
