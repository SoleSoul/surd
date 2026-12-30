// Copyright (c) 2026 Surd contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The window's side of the process that calculates.

use crate::worker::{Answer, Request, read_answer};
use gtk::glib;
use std::cell::RefCell;
use std::io::{Read, Write};
use std::os::fd::AsRawFd;
use std::os::unix::process::ExitStatusExt;
use std::process::{Child, ChildStdout, Command, Stdio};
use std::rc::Rc;
use std::time::Duration;

/// How long a calculation may hold up the next one
const PATIENCE: Duration = Duration::from_millis(250);

pub enum Outcome {
    Answer(Answer),
    Timeout,
}

type Callback = Box<dyn FnOnce(Outcome)>;

struct Waiting {
    request: Request,
    time: Duration,
    callback: Callback,
}

struct Process {
    child: Child,
    output: ChildStdout,
    /// What was read of the next line
    line: Vec<u8>,
    source: Option<glib::SourceId>,
}

#[derive(Default)]
struct State {
    process: Option<Process>,
    current: Option<(u64, Callback)>,
    waiting: Option<Waiting>,
    timeout: Option<glib::SourceId>,
    patience: Option<glib::SourceId>,
    count: u64,
}

/// Answers one request at a time, and of those that wait only the last
#[derive(Clone, Default)]
pub struct Engine(Rc<RefCell<State>>);

impl Engine {
    pub fn start(&self) {
        if let Err(why) = self.try_start() {
            eprintln!("surd: can't start calculating: {why}");
        }
    }

    fn try_start(&self) -> std::io::Result<()> {
        let mut child = Command::new(std::env::current_exe()?)
            .arg("--worker")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()?;
        let output = child.stdout.take().expect("it was asked for above");
        let engine = self.clone();
        let source = glib::source::unix_fd_add_local(
            output.as_raw_fd(),
            glib::IOCondition::IN | glib::IOCondition::HUP | glib::IOCondition::ERR,
            move |_, _| engine.on_output(),
        );
        self.0.borrow_mut().process =
            Some(Process { child, output, line: vec![], source: Some(source) });
        Ok(())
    }

    /// Ends the process, and says how it ended if it did so by itself
    pub fn stop(&self) -> Option<i32> {
        let mut process = self.0.borrow_mut().process.take()?;
        if let Some(source) = process.source.take() {
            source.remove();
        }
        let _ = process.child.kill();
        process.child.wait().ok()?.signal()
    }

    pub fn ask(&self, request: Request, time: Duration, callback: impl FnOnce(Outcome) + 'static) {
        let mut state = self.0.borrow_mut();
        state.waiting = Some(Waiting { request, time, callback: Box::new(callback) });
        if state.current.is_none() {
            drop(state);
            self.send();
        } else if state.patience.is_none() {
            let engine = self.clone();
            state.patience = Some(glib::timeout_add_local_once(PATIENCE, move || {
                engine.0.borrow_mut().patience = None;
                engine.stop();
                engine.finish(None);
            }));
        }
    }

    fn send(&self) {
        let Some(waiting) = self.0.borrow_mut().waiting.take() else { return };
        if self.0.borrow().process.is_none() {
            self.start();
        }
        let sent = {
            let mut state = self.0.borrow_mut();
            state.count += 1;
            let id = state.count;
            state.current = Some((id, waiting.callback));
            let input = state.process.as_mut().and_then(|p| p.child.stdin.as_mut());
            input.is_some_and(|i| i.write_all(waiting.request.to_line(id).as_bytes()).is_ok())
        };
        if !sent {
            self.on_failed();
            return;
        }
        let engine = self.clone();
        self.0.borrow_mut().timeout = Some(glib::timeout_add_local_once(waiting.time, move || {
            engine.0.borrow_mut().timeout = None;
            engine.stop();
            engine.finish(Some(Outcome::Timeout));
        }));
    }

    fn finish(&self, outcome: Option<Outcome>) {
        let (current, superseded) = {
            let mut state = self.0.borrow_mut();
            for source in [state.timeout.take(), state.patience.take()].into_iter().flatten() {
                source.remove();
            }
            (state.current.take(), state.waiting.is_some())
        };
        if superseded {
            self.send();
        } else if let (Some((_, callback)), Some(outcome)) = (current, outcome) {
            callback(outcome);
        }
    }

    fn on_output(&self) -> glib::ControlFlow {
        let mut part = [0; 1 << 16];
        let line = {
            let mut state = self.0.borrow_mut();
            let Some(process) = &mut state.process else { return glib::ControlFlow::Break };
            match process.output.read(&mut part) {
                Err(why) if why.kind() == std::io::ErrorKind::Interrupted => {
                    return glib::ControlFlow::Continue;
                }
                Ok(n) if n > 0 => process.line.extend(&part[..n]),
                _ => {
                    // the source goes away by itself
                    process.source = None;
                    drop(state);
                    self.on_failed();
                    return glib::ControlFlow::Break;
                }
            }
            if process.line.last() != Some(&b'\n') {
                return glib::ControlFlow::Continue;
            }
            std::mem::take(&mut process.line)
        };
        let answer = read_answer(&String::from_utf8_lossy(&line));
        let wanted = self.0.borrow().current.as_ref().map(|(id, _)| *id);
        if let Some((id, answer)) = answer
            && Some(id) == wanted
        {
            self.finish(Some(Outcome::Answer(answer)));
        }
        glib::ControlFlow::Continue
    }

    /// The process ended by itself
    fn on_failed(&self) {
        let why = match self.stop() {
            // how the libraries end when there is no more memory for a number
            Some(libc::SIGABRT | libc::SIGFPE | libc::SIGSEGV) => {
                "This needs more memory than the calculator may use"
            }
            _ => "The calculation stopped unexpectedly",
        };
        if self.0.borrow().current.is_some() {
            self.finish(Some(Outcome::Answer(Err((why.into(), None)))));
        }
    }
}
