//! A disk whose writing a test holds back and lets fail.

use crate::file::{RenameReplace, ReplaceFile, WriteOut};
use std::io::{self};
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::Instant;

use super::LONGEST;
/// Holds the threads that read files before each block, and before they open
/// one if a test asks for that, until the test lets them go on. Without the
/// test nothing holds them any more.
pub(crate) struct Held {
    gate: Gate,
    go: Option<Sender<io::Result<()>>>,
    at: Receiver<u64>,
}

/// The ends of the two channels that a thread has: it tells where it stands,
/// and hears how its next block is to be read.
pub(super) type Ends = (Sender<u64>, Receiver<io::Result<()>>);

/// Where the threads of a [`Held`] stand.
#[derive(Clone)]
pub(crate) struct Gate {
    ends: Arc<Mutex<Ends>>,
    running: Arc<AtomicUsize>,
    /// Whether they stop before they open their file, too.
    is_early: bool,
}

/// What a thread shows at the gate; it runs as long as it has it.
pub(crate) struct Pass(Gate);

/// Files replaced through the portable fallback, as long as the disk is not
/// full.
#[derive(Clone, Default)]
pub(crate) struct Disk {
    is_full: Arc<AtomicBool>,
    /// Where each write waits, when a test holds them.
    gate: Arc<Mutex<Option<Gate>>>,
}

impl Held {
    pub(crate) fn new() -> Self {
        let (go, wait) = mpsc::channel();
        let (tell, at) = mpsc::channel();
        let gate = Gate {
            ends: Arc::new(Mutex::new((tell, wait))),
            running: Arc::default(),
            is_early: false,
        };
        Self {
            gate,
            go: Some(go),
            at,
        }
    }

    /// One that holds them before they open their file, too, as the scanner of
    /// a system can.
    pub(crate) fn early() -> Self {
        let mut held = Self::new();
        held.gate.is_early = true;
        held
    }

    pub(crate) fn gate(&self) -> Gate {
        self.gate.clone()
    }

    /// Waits until a thread stands before its next block, and returns how many
    /// bytes it has read.
    pub(crate) fn at(&self) -> u64 {
        let told = self.at.recv_timeout(LONGEST);
        told.expect("a thread that reads")
    }

    /// Lets the thread go on, or its read fail with `outcome`.
    pub(crate) fn go_on(&self, outcome: io::Result<()>) {
        let go = self.go.as_ref().expect("a gate that is not open");
        go.send(outcome).expect("the gate is there");
    }

    /// Holds nothing any more from now on.
    pub(crate) fn open(&mut self) {
        self.go = None;
    }

    /// Waits until no thread runs any more, and none may read another block
    /// before that.
    pub(crate) fn assert_end(&self) {
        let until = Instant::now() + LONGEST;
        while self.gate.running.load(Ordering::SeqCst) > 0 {
            if let Ok(at) = self.at.try_recv() {
                panic!("a thread goes on at {at}");
            }
            assert!(Instant::now() < until, "a thread never ends");
            std::thread::yield_now();
        }
        assert!(self.at.try_recv().is_err(), "another block was read");
    }
}

impl Gate {
    /// A thread begins.
    pub(crate) fn enter(&self) -> Pass {
        self.running.fetch_add(1, Ordering::SeqCst);
        Pass(self.clone())
    }
}

impl Pass {
    /// Stands before its file, which is not open yet, if a test holds it there.
    pub(crate) fn open(&self) -> io::Result<()> {
        if self.0.is_early {
            self.wait(0)
        } else {
            Ok(())
        }
    }

    /// Stands before a block, after `read` bytes, until it goes on.
    pub(crate) fn wait(&self, read: u64) -> io::Result<()> {
        let ends = self.0.ends.lock().expect("no panic");
        let _ = ends.0.send(read);
        ends.1.recv().unwrap_or(Ok(()))
    }
}

impl Drop for Pass {
    fn drop(&mut self) {
        self.0.running.fetch_sub(1, Ordering::SeqCst);
    }
}

impl Disk {
    /// Whether nothing more can be written from now on.
    pub(crate) fn set_full(&self, is_full: bool) {
        self.is_full.store(is_full, Ordering::Relaxed);
    }

    /// Has each write from now on wait before it begins until `held` lets it
    /// go on.
    pub(crate) fn hold(&self, held: &Held) {
        *self.gate.lock().expect("no panic") = Some(held.gate());
    }
}

impl ReplaceFile for Disk {
    fn replace_file(&self, path: &Path, contents: &dyn WriteOut) -> std::io::Result<()> {
        let gate = self.gate.lock().expect("no panic").clone();
        if let Some(gate) = gate {
            gate.enter().wait(0)?;
        }
        if self.is_full.load(Ordering::Relaxed) {
            return Err(std::io::ErrorKind::StorageFull.into());
        }
        RenameReplace.replace_file(path, contents)
    }
}
