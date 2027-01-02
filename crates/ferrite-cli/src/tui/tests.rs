//! Drives the interface without a terminal.

use std::fs;

use clap::Parser;
use termite::Size;
use termite::testing::Pilot;

use super::*;

#[derive(clap::Parser)]
struct Line {
    #[command(flatten)]
    arguments: Arguments,
}

const GOOD: &str = "module top(input clk, input [3:0] d, output reg [3:0] q);
    always @(posedge clk) q <= ~d; endmodule";

/// An interface in an empty directory with one source. `$` in arguments stands for the directory.
struct Fixture {
    directory: PathBuf,
    pilot: Pilot,
    app: App,
}

impl Fixture {
    fn new(name: &str, source: &str, arguments: &[&str]) -> Self {
        let directory = std::env::temp_dir().join(format!("ferrite-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&directory);
        fs::create_dir_all(&directory).unwrap();
        fs::write(directory.join("top.v"), source).unwrap();
        let place = directory.display().to_string();
        let arguments = arguments.iter().map(|argument| argument.replace('$', &place));
        let line = ["tui".to_owned(), format!("{place}/top.v")].into_iter().chain(arguments);
        let Arguments { job, output } = Line::parse_from(line).arguments;
        let mut session = Session::headless(Size::new(120, 40), Theme::default()).unwrap();
        let app = App::new(&mut session, State::new(job, output)).unwrap();
        Self { directory, pilot: Pilot::from_session(session), app }
    }

    fn press(&mut self, key: KeySymbol) -> bool {
        let modifiers = Modifiers::default();
        let phase = termite::KeyPhase::Press;
        let session = self.pilot.session_mut();
        session
            .inject_interaction(termite::InteractionInput::Key { key, phase, modifiers })
            .unwrap();
        self.app.step(session, Duration::ZERO).unwrap()
    }

    /// Starts a run and waits for its end.
    fn run(&mut self) -> String {
        self.press(KeySymbol::Character('r'));
        while let Some(worker) = &self.app.worker {
            let update = worker.updates.recv().unwrap();
            let (target, sweep) = (worker.target, worker.sweep);
            self.app.state.update(update, target, sweep);
            self.app.receive();
        }
        self.screen()
    }

    fn screen(&mut self) -> String {
        self.app.step(self.pilot.session_mut(), Duration::ZERO).unwrap();
        self.pilot.screen_text().unwrap()
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.directory);
    }
}

fn assert_shows(screen: &str, parts: &[&str]) {
    for part in parts {
        assert!(screen.contains(part), "no `{part}` in\n{screen}");
    }
}

#[test]
fn runs_are_compared_after_an_edit() {
    let mut fixture = Fixture::new("edit", GOOD, &[]);
    assert_shows(&fixture.screen(), &["No finished run yet", "top.v", "LUT4", "r run"]);
    let screen = fixture.run();
    assert_shows(&screen, &["4 LUTs", "4  flip-flop", "Cells of top in run 1", "✓ map"]);
    let source = GOOD.replace("~d", "{4{d[0]}} & d");
    fs::write(fixture.directory.join("top.v"), source).unwrap();
    assert_shows(&fixture.run(), &["3 LUTs", "-25.0%", "run 2"]);
    fixture.press(KeySymbol::Up);
    assert_shows(&fixture.screen(), &["run 1"]);
}

#[test]
fn errors_are_shown_and_can_be_fixed() {
    let source = "module top(output y);\nassign y = z1;\nassign y = z2; endmodule";
    let mut fixture = Fixture::new("error", source, &[]);
    assert_shows(&fixture.run(), &["top.v:2:", "✗ read", "error: the design has"]);
    fs::write(fixture.directory.join("top.v"), GOOD).unwrap();
    assert_shows(&fixture.run(), &["No problems", "4 LUTs"]);
}

#[test]
fn control_characters_do_not_reach_the_terminal() {
    let source = "module top(output y); assign y = \u{1b}[2J; endmodule";
    let mut fixture = Fixture::new("control", source, &[]);
    let screen = fixture.run();
    assert!(!screen.contains('\u{1b}'), "{screen}");
    assert_shows(&screen, &["error: "]);
}

#[test]
fn netlists_are_written_on_request_only() {
    let library = concat!(env!("CARGO_MANIFEST_DIR"), "/../../tests/liberty/tiny.lib");
    let mut fixture = Fixture::new("write", GOOD, &["--liberty", library, "-o", "$/out.v"]);
    let written = fixture.directory.join("out.v");
    fixture.press(KeySymbol::Character('w'));
    assert_shows(&fixture.screen(), &["there is no finished run"]);
    assert_shows(&fixture.run(), &["area", "liberty"]);
    assert!(!written.exists());
    fixture.press(KeySymbol::Character('w'));
    assert_shows(&fixture.screen(), &["Wrote the netlist of run 1"]);
    assert!(fs::read_to_string(&written).unwrap().contains("module top"));
    fs::remove_file(&written).unwrap();
    fixture.press(KeySymbol::Character('t'));
    fixture.run();
    fixture.press(KeySymbol::Character('w'));
    assert_shows(&fixture.screen(), &["use JSON for LUTs"]);
    assert!(!written.exists());
}

#[test]
fn a_narrow_terminal_shows_sizes() {
    let library = concat!(env!("CARGO_MANIFEST_DIR"), "/../../tests/liberty/tiny.lib");
    let mut fixture = Fixture::new("narrow", GOOD, &["--liberty", library]);
    fixture.pilot.resize(80, 24).unwrap();
    assert_shows(&fixture.run(), &["area", "✓ liberty", "✓ map", "Depth", "q quit"]);
}

#[test]
fn writing_needs_a_name() {
    let mut fixture = Fixture::new("name", GOOD, &[]);
    fixture.run();
    fixture.press(KeySymbol::Character('w'));
    assert_shows(&fixture.screen(), &["start with -o FILE"]);
}

#[test]
fn keys_work_during_a_run() {
    let mut fixture = Fixture::new("during", GOOD, &[]);
    fixture.press(KeySymbol::Character('r'));
    // Whether the run has ended by now or not, these keys are accepted.
    fixture.press(KeySymbol::Character('e'));
    assert_shows(&fixture.screen(), &["Equal logic kept"]);
    assert!(!fixture.press(KeySymbol::Character('q')));
}
