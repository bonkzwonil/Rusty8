//! Requests of the frontends to the thread that owns the machine. They are closures, so
//! nothing around the machine needs a lock.

use crate::session::Session;
use std::sync::mpsc::{self, Receiver, Sender};

pub type Job = Box<dyn FnOnce(&mut Session) + Send>;

#[derive(Clone)]
pub struct Handle(Sender<Job>);

impl Handle {
    pub fn new() -> (Handle, Receiver<Job>) {
        let (tx, rx) = mpsc::channel();
        (Handle(tx), rx)
    }

    /// Have `f` done soon. False = the program is ending.
    pub fn send(&self, f: impl FnOnce(&mut Session) + Send + 'static) -> bool {
        self.0.send(Box::new(f)).is_ok()
    }

    /// Have `f` done and wait for the result. None = the program is ending.
    pub fn with<R: Send + 'static>(&self, f: impl FnOnce(&mut Session) -> R + Send + 'static) -> Option<R> {
        let (tx, rx) = mpsc::channel();
        self.send(move |s| drop(tx.send(f(s))));
        rx.recv().ok()
    }
}

pub fn spawn(name: &str, f: impl FnOnce() + Send + 'static) -> Result<(), String> {
    std::thread::Builder::new().name(name.into()).spawn(f).map(|_| ()).map_err(|e| format!("no thread for {name}: {e}"))
}
