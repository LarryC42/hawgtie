//! The background sampler. Reading the process list, the services and the startup entries
//! takes long enough to be seen as a stutter, so none of it runs on the window's thread:
//! this thread samples on the chosen interval and hands each result over a channel.

use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::time::{Duration, Instant};

use eframe::egui;

use crate::app::Tab;
use crate::sampler::{ProcRow, Sampler, Snapshot};
use crate::services::{self, ServiceInfo};
use crate::startup::{self, StartupItem};

const SERVICES_EVERY: Duration = Duration::from_secs(5);
const STARTUP_EVERY: Duration = Duration::from_secs(10);

/// What the window needs sampled: the heavier data is read only for the tab on screen.
#[derive(Clone, Copy, PartialEq)]
pub struct Want {
    pub tab: Tab,
    /// The process list holds still.
    pub frozen: bool,
    pub interval: Duration,
    /// Minimized: nothing is sampled.
    pub paused: bool,
}

pub enum Cmd {
    Want(Want),
    /// Read the services again on a pass that starts now.
    Services,
    /// Read the startup entries again on a pass that starts now.
    Startup,
}

/// One sampling pass. The lists are present only when that pass read them.
pub struct Update {
    pub stats: Snapshot,
    pub procs: Option<Vec<ProcRow>>,
    pub services: Option<Vec<ServiceInfo>>,
    pub startup: Option<Vec<StartupItem>>,
}

pub struct Worker {
    tx: Sender<Cmd>,
    rx: Receiver<Update>,
}

impl Worker {
    /// Starts the thread. It wakes the window through `ctx` whenever a pass is ready, and
    /// ends when the `Worker` is dropped.
    pub fn start(ctx: egui::Context) -> Self {
        let (tx, cmd_rx) = mpsc::channel();
        let (out_tx, rx) = mpsc::channel();
        std::thread::Builder::new()
            .name("sampler".into())
            .spawn(move || run(cmd_rx, out_tx, ctx))
            .expect("sampler thread");
        Self { tx, rx }
    }

    pub fn send(&self, cmd: Cmd) {
        let _ = self.tx.send(cmd);
    }

    /// The next finished pass, if one is waiting.
    pub fn poll(&self) -> Option<Update> {
        self.rx.try_recv().ok()
    }
}

fn due(last: Option<Instant>, every: Duration) -> bool {
    last.is_none_or(|t| t.elapsed() >= every)
}

fn run(rx: Receiver<Cmd>, tx: Sender<Update>, ctx: egui::Context) {
    let mut s = Sampler::new();
    let mut want: Option<Want> = None;
    let mut next = Instant::now();
    let mut have_procs = false;
    let (mut last_services, mut last_startup): (Option<Instant>, Option<Instant>) = (None, None);

    loop {
        // Sleep until the next pass is due, or until the window asks for something.
        let wait = match want {
            Some(w) if !w.paused => next.saturating_duration_since(Instant::now()),
            _ => Duration::from_secs(3600),
        };
        match rx.recv_timeout(wait) {
            Ok(Cmd::Want(w)) => {
                let now = Instant::now();
                // A new tab, a thaw or a return from the taskbar is filled straight away.
                let at_once = want.is_none_or(|old| {
                    old.tab != w.tab || (old.frozen && !w.frozen) || (old.paused && !w.paused)
                });
                next = if at_once { now } else { next.min(now + w.interval) };
                want = Some(w);
                continue;
            }
            Ok(Cmd::Services) => {
                last_services = None;
                next = Instant::now();
                continue;
            }
            Ok(Cmd::Startup) => {
                last_startup = None;
                next = Instant::now();
                continue;
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return,
        }
        let Some(w) = want.filter(|w| !w.paused) else {
            continue;
        };

        s.sample_base();
        let (procs, svc, start) = match w.tab {
            // Frozen: the process list holds still. Everything else keeps updating.
            Tab::Processes => (!w.frozen, false, false),
            Tab::Performance => (true, false, false),
            Tab::Services => (false, true, false),
            // Which entries are running is read from the process list: make sure there is one.
            Tab::Startup => (!have_procs, false, true),
            // The Overview shows a little of everything, each refreshed at its own pace.
            Tab::Overview => (!w.frozen || !have_procs, true, true),
        };
        let mut up = Update { stats: s.snapshot(), procs: None, services: None, startup: None };
        if procs {
            s.sample_processes();
            have_procs = true;
            up.procs = Some(s.procs.clone());
        }
        if svc && due(last_services, SERVICES_EVERY) {
            up.services = Some(services::list());
            last_services = Some(Instant::now());
        }
        if start && due(last_startup, STARTUP_EVERY) {
            up.startup = Some(startup::quick_items());
            last_startup = Some(Instant::now());
        }
        if tx.send(up).is_err() {
            return;
        }
        ctx.request_repaint();

        // Keep an even beat: the next pass is timed from when this one was due, not from
        // when it finished. After a long stall, start again from now.
        let now = Instant::now();
        next += w.interval;
        if next < now {
            next = now + w.interval;
        }
    }
}
