//! `ferrite tui`.

mod state;
mod view;

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, channel};
use std::time::Duration;

use termite::{
    BindingScope, Error, Event, InputModes, KeyBinding, KeySymbol, Modifiers, Session,
    SessionOptions, Shortcut, Theme,
};

use crate::STACK_SIZE;
use crate::job::{Job, Target};
use state::{Action, State, Update};

/// How long to wait for a key before looking again.
const WAIT: Duration = Duration::from_millis(250);
/// Name of the threads that synthesize.
const WORKER: &str = "synthesis";

#[derive(clap::Args)]
pub(crate) struct Arguments {
    #[command(flatten)]
    job: Job,
    /// Where the key `w` writes the netlist: a `.json` file, or `.v` for library cells.
    #[arg(short, long, value_name = "FILE")]
    output: Option<PathBuf>,
}

pub(crate) fn run(arguments: Arguments) -> Result<(), String> {
    hide_panics_of_workers();
    let options = SessionOptions::new().with_input(InputModes::NONE);
    let result = Session::open(options, Theme::default()).and_then(|mut session| {
        let mut app = App::new(&mut session, State::new(arguments.job, arguments.output))?;
        app.start(&mut session)?;
        while app.step(&mut session, WAIT)? {}
        session.close()
    });
    result.map_err(|error| format!("the terminal interface failed: {error}"))
}

/// The text of a panic would land in the middle of the screen. The run reports it instead.
fn hide_panics_of_workers() {
    let hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        if std::thread::current().name() != Some(WORKER) {
            hook(info);
        }
    }));
}

/// A run that is going on.
struct Worker {
    updates: Receiver<Update>,
    target: Target,
    sweep: bool,
}

struct App {
    state: State,
    worker: Option<Worker>,
}

const KEYS: [(KeySymbol, Action); 10] = [
    (KeySymbol::Character('r'), Action::Run),
    (KeySymbol::Character('t'), Action::NextTarget),
    (KeySymbol::Character('e'), Action::ToggleSweep),
    (KeySymbol::Character('w'), Action::Write),
    (KeySymbol::Up, Action::Previous),
    (KeySymbol::Down, Action::Next),
    (KeySymbol::PageUp, Action::ScrollUp),
    (KeySymbol::PageDown, Action::ScrollDown),
    (KeySymbol::Character('q'), Action::Quit),
    (KeySymbol::Escape, Action::Quit),
];

impl App {
    fn new(session: &mut Session, state: State) -> Result<Self, Error> {
        session.set_stylesheet(view::STYLE)?;
        session.submit(view::view(&state))?;
        for (number, (key, action)) in (0..).zip(KEYS) {
            let binding = KeyBinding {
                shortcut: Shortcut { key, modifiers: Modifiers::default() },
                action: number,
                label: format!("{action:?}"),
                priority: 0,
                repeat: !matches!(action, Action::Run | Action::Write | Action::Quit),
                id: None,
            };
            session.bind_key(BindingScope::Global, binding)?;
        }
        Ok(Self { state, worker: None })
    }

    /// Draws, waits for a key or for news of a run, and handles them. Returns false at the end.
    fn step(&mut self, session: &mut Session, wait: Duration) -> Result<bool, Error> {
        session.draw()?;
        let event = session.poll_interaction(wait)?.map(|routed| routed.outcome);
        match event {
            Some(Event::Quit) => return Ok(false),
            Some(Event::Action(number)) => {
                let action = usize::try_from(number).ok().and_then(|number| KEYS.get(number));
                match action.map(|(_, action)| *action) {
                    Some(Action::Quit) => return Ok(false),
                    Some(Action::Run) => self.start(session)?,
                    Some(action) => self.state.act(action),
                    None => {}
                }
            }
            _ => {}
        }
        self.receive();
        session.submit(view::view(&self.state))?;
        Ok(true)
    }

    fn receive(&mut self) {
        let Some(worker) = &self.worker else { return };
        while let Ok(update) = worker.updates.try_recv() {
            self.state.update(update, worker.target, worker.sweep);
        }
        if !self.state.running {
            self.worker = None;
        }
    }

    fn start(&mut self, session: &mut Session) -> Result<(), Error> {
        self.state.act(Action::Run);
        if !self.state.begin() {
            return Ok(());
        }
        let (job, target) = (self.state.job.clone(), self.state.target());
        let (sender, updates) = channel();
        let sweep = !job.no_sweep;
        let waker = session.waker();
        let news = sender.clone();
        let work = move || {
            // Nobody listens any more if sending fails.
            let send = |update| {
                let _ = sender.send(update);
                waker.wake();
            };
            let run = || job.run(target, &mut |event| send(Update::During(event)));
            let result = catch_unwind(AssertUnwindSafe(run)).unwrap_or_else(|panic| {
                let text = panic.downcast_ref::<String>().map(String::as_str);
                let text = text.or_else(|| panic.downcast_ref::<&str>().copied());
                Err(format!("Ferrite failed: {}", text.unwrap_or("unknown reason")))
            });
            send(Update::Done(result.map(Box::new)));
        };
        let thread = std::thread::Builder::new().name(WORKER.into()).stack_size(STACK_SIZE);
        if let Err(error) = thread.spawn(work) {
            let _ = news.send(Update::Done(Err(format!("cannot start: {error}"))));
        }
        self.worker = Some(Worker { updates, target, sweep });
        session.submit(view::view(&self.state))
    }
}

#[cfg(test)]
mod tests;
