//! Draws the state.

use termite::{Color, Node, RichText, TextOverflow, TextSpan, TextStyle};

use super::state::{Run, State};
use crate::job::{Fpga, Target};

pub(super) const STYLE: &str = "
    #app { padding: 0 1; }
    #title, #keys, #notice { height: 1; }
    #main { height: 1fr; }
    #left { width: 30; margin-right: 1; }
    #right { width: 1fr; }
    .panel { border: round #5c6773; border-title-color: #d7dce2; padding: 0 1; }
    #design { height: auto; }
    #steps { height: 1fr; }
    #runs { height: 1fr; }
    #cells { height: 1fr; }
    #messages { height: 5; }
    #messages.long { height: 11; }
";

const QUIET: Color = Color::Rgb(139, 150, 163);
const GOOD: Color = Color::Rgb(126, 200, 140);
const BAD: Color = Color::Rgb(232, 128, 120);
const ACCENT: Color = Color::Rgb(224, 164, 98);

/// Rows of runs above the selected one that stay visible.
const RUNS_ABOVE: usize = 4;

#[derive(Default)]
struct Text(Vec<TextSpan>);

impl Text {
    fn add(&mut self, text: &str, style: TextStyle) {
        // Sources may contain anything, and a terminal acts on control characters.
        let clean = |c: char| if c == '\n' || !c.is_control() { c } else { '·' };
        let text: String = text.replace('\t', "    ").chars().map(clean).collect();
        self.0.push(TextSpan::plain(text).styled(style));
    }

    fn plain(&mut self, text: &str) {
        self.add(text, TextStyle::new());
    }

    fn color(&mut self, text: &str, color: Color) {
        self.add(text, TextStyle::new().with_foreground(color));
    }

    fn node(mut self, key: u64, id: &str, scroll: usize) -> Node {
        // The end of the last line would take a row of its own.
        if let Some(last) = self.0.last_mut()
            && last.text.ends_with('\n')
        {
            last.text.pop();
        }
        let text = RichText::new(self.0)
            .with_overflow(TextOverflow::Clip)
            .with_scroll_y(u16::try_from(scroll).unwrap_or(u16::MAX));
        Node::rich_text(key, text).with_id(id)
    }

    fn panel(self, key: u64, id: &str, title: &str, scroll: usize) -> Node {
        let title = RichText::plain(title);
        self.node(key, id, scroll).with_class("panel").with_border_title(title)
    }
}

pub(super) fn view(state: &State) -> Node {
    let left = Node::column(3, vec![design(state), steps(state)]).with_id("left");
    let right = Node::column(4, vec![runs(state), cells(state)]).with_id("right");
    let mut title = Text::default();
    title.color("Ferrite", ACCENT);
    title.color(concat!(" ", env!("CARGO_PKG_VERSION")), QUIET);
    let mut notice = Text::default();
    notice.color(&state.notice, ACCENT);
    Node::column(
        1,
        vec![
            title.node(5, "title", 0),
            Node::row(2, vec![left, right]).with_id("main"),
            messages(state),
            notice.node(6, "notice", 0),
            keys().node(7, "keys", 0),
        ],
    )
    .with_id("app")
}

fn keys() -> Text {
    let mut text = Text::default();
    for (key, meaning) in [
        ("r", "run"),
        ("t", "target"),
        ("e", "equal logic"),
        ("w", "write last"),
        ("↑↓", "run"),
        ("PgUp/Dn", "cells"),
        ("q", "quit"),
    ] {
        text.color(key, ACCENT);
        text.color(&format!(" {meaning}  "), QUIET);
    }
    text
}

fn name(target: Target) -> String {
    match target {
        Target::Luts(size) => format!("LUT{size}"),
        Target::Fpga(Fpga::Ice40) => "iCE40".into(),
        Target::Fpga(Fpga::Ice40up) => "iCE40 UP".into(),
        Target::Fpga(Fpga::Ecp5) => "ECP5".into(),
        Target::Cells => "cells".into(),
    }
}

fn design(state: &State) -> Node {
    let job = &state.job;
    let mut text = Text::default();
    let mut row = |label: &str, value: &str| {
        text.color(&format!("{label:<12}"), QUIET);
        text.plain(&format!("{value}\n"));
    };
    let file = |path: &std::path::Path| {
        path.file_name().map_or_else(String::new, |name| name.to_string_lossy().into_owned())
    };
    let first = job.files.first().map(|path| file(path)).unwrap_or_default();
    row("Source", &first);
    if job.files.len() > 1 {
        row("", &format!("and {} more", job.files.len() - 1));
    }
    row("Top", job.top.as_deref().unwrap_or("automatic"));
    if let Some(liberty) = &job.liberty {
        row("Library", &file(liberty));
    }
    row("Target", &name(state.target()));
    row("Equal logic", if job.no_sweep { "kept" } else { "merged" });
    text.panel(10, "design", "Design", 0)
}

fn steps(state: &State) -> Node {
    let mut text = Text::default();
    let mut waiting = false;
    for (step, time) in &state.steps {
        match time {
            Some(time) => {
                text.color("✓ ", GOOD);
                text.plain(&format!("{step:<10}{time:>10.1} ms\n"));
            }
            // The first step without a time is the one that runs, or that failed.
            None if !waiting => {
                waiting = true;
                let (mark, color) = if state.running { ("▸ ", ACCENT) } else { ("✗ ", BAD) };
                text.color(mark, color);
                text.plain(&format!("{step}\n"));
            }
            None => text.color(&format!("· {step}\n"), QUIET),
        }
    }
    text.panel(11, "steps", if state.running { "Running" } else { "Steps" }, 0)
}

fn size(run: &Run) -> String {
    match run.target {
        Target::Luts(_) | Target::Fpga(_) => format!("{:.0} LUTs", run.size),
        Target::Cells => format!("{:.1} area", run.size),
    }
}

fn runs(state: &State) -> Node {
    let mut text = Text::default();
    // The most important columns come first, as narrow terminals cut the others.
    text.color(
        &format!(
            "  {:>2} {:<6}{:>14}{:>8}{:>6}{:>12}{:>9}  {}\n",
            "#", "Target", "Size", "Change", "Depth", "Time", "Cells", "Equal logic"
        ),
        QUIET,
    );
    let start = state.selected.saturating_sub(RUNS_ABOVE);
    for (at, run) in state.runs.iter().enumerate().skip(start) {
        text.color(if at == state.selected { "▸ " } else { "  " }, ACCENT);
        text.plain(&format!("{:>2} {:<6}{:>14}", at + 1, name(run.target), size(run)));
        // Changes that print as 0.0 are none.
        match run.change {
            Some(change) if change <= -0.05 => text.color(&format!("{change:>+7.1}%"), GOOD),
            Some(change) if change >= 0.05 => text.color(&format!("{change:>+7.1}%"), BAD),
            Some(_) => text.color(&format!("{:>8}", "="), QUIET),
            None => text.plain(&format!("{:>8}", "")),
        }
        let equal = if run.sweep { "merged" } else { "kept" };
        let (cells, time) = (run.cell_count(), run.milliseconds);
        text.plain(&format!("{:>6}{time:>9.1} ms{cells:>9}  {equal}\n", run.depth));
    }
    if state.runs.is_empty() {
        text.color("   No finished run yet\n", QUIET);
    }
    text.panel(12, "runs", "Runs", 0)
}

fn cells(state: &State) -> Node {
    let mut text = Text::default();
    let Some(run) = state.runs.get(state.selected) else {
        return text.panel(13, "cells", "Cells", 0);
    };
    for (kind, count) in &run.cells {
        text.plain(&format!("{count:>9}  {kind}\n"));
    }
    let title = format!("Cells of {} in run {}", run.module, state.selected + 1);
    text.panel(13, "cells", &title, state.scroll)
}

fn messages(state: &State) -> Node {
    let mut text = Text::default();
    for line in &state.messages {
        let color = if line.contains("error: ") {
            Some(BAD)
        } else if line.contains("warning: ") {
            Some(ACCENT)
        } else {
            None
        };
        match color {
            Some(color) => text.color(line, color),
            None => text.plain(line),
        }
        text.plain("\n");
    }
    if state.messages.is_empty() {
        text.color("No problems", QUIET);
    }
    let panel = text.panel(14, "messages", "Problems", 0);
    // One problem takes three lines.
    if state.messages.len() > 3 { panel.with_class("long") } else { panel }
}
