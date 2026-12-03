//! The interactive screen: `triple-m` with no arguments, or `triple-m chat`.
//!
//! You type a goal in plain words. The autonomous agent works on it step by step, and you watch
//! each step as it happens. Colour and single-key approvals need a terminal; without one, changes
//! are refused.

use std::cell::Cell;
use std::io::{self, IsTerminal, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

use anyhow::{bail, Result};
use crossterm::event::{self, Event, KeyCode, KeyEventKind, KeyModifiers};
use crossterm::style::{Color, Stylize};
use crossterm::terminal::{disable_raw_mode, enable_raw_mode};
use triple_m_core::actions::Mutation;
use triple_m_core::agent::{
    run_agent_with, AgentConfig, AgentEvent, MAX_AGENT_STEPS, MAX_CHANGE_STEPS,
};
use triple_m_core::client_from_settings;

/// The colour themes. The accent colour is used for the frame, the steps and the prompt.
const THEMES: &[(&str, Color)] = &[
    ("cyan", Color::Cyan),
    ("blue", Color::Blue),
    ("violet", Color::Magenta),
    ("green", Color::Green),
    ("amber", Color::Yellow),
];
static THEME: AtomicUsize = AtomicUsize::new(0);

fn accent() -> Color {
    THEMES[THEME.load(Ordering::Relaxed) % THEMES.len()].1
}

/// How much the agent may do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Mode {
    /// Looks only.
    Read,
    /// May change things, and asks before each change.
    Ask,
    /// May change things without asking.
    Auto,
}

impl Mode {
    fn label(self) -> String {
        match self {
            Mode::Read => "read-only".green().bold().to_string(),
            Mode::Ask => "asks before changes".yellow().bold().to_string(),
            Mode::Auto => "AUTONOMOUS".red().bold().to_string(),
        }
    }
}

fn rule() {
    println!("{}", "─".repeat(60).dark_grey());
}

/// The logo: three linked M's, from bold to faint, in the accent colour.
fn logo_rows() -> [String; 3] {
    let rows = [
        ("╔╦╗", "╔╦╗", "╔╦╗"),
        ("║║║", "║║║", "║║║"),
        ("╩ ╩", "╩ ╩", "╩ ╩"),
    ];
    let paint = |(a, b, c): (&str, &str, &str)| {
        format!(
            "{}{}{}",
            a.with(accent()).bold(),
            b.with(accent()),
            c.with(accent()).dim()
        )
    };
    [paint(rows[0]), paint(rows[1]), paint(rows[2])]
}

fn banner(root: &Path, mode: Mode, steps: usize, local_only: bool) {
    let logo = logo_rows();
    println!();
    println!("  {}   {}", logo[0], "triple-m".bold());
    println!("  {}   {}", logo[1], "your autonomous AI agent".dark_grey());
    println!(
        "  {}   {}",
        logo[2],
        format!("v{}", env!("CARGO_PKG_VERSION")).dark_grey()
    );
    println!();
    println!("  project  {}", root.display());
    println!("  mode     {}", mode.label());
    println!("  steps    up to {steps} per goal");
    if local_only {
        println!(
            "  privacy  {}",
            "LOCAL ONLY: no cloud model is used".green().bold()
        );
    } else {
        println!("  privacy  your configured model may be in the cloud (/model, /local)");
    }
    println!();
    println!(
        "  Say hi, ask a question, or give it a job like {}.",
        "fix the failing test".italic()
    );
    println!("  Type {} for commands.", "/help".bold());
    println!();
}

fn help() {
    println!();
    println!("  {}", "Commands".bold());
    println!(
        "  {}        what the agent may do: look only",
        "/read".bold()
    );
    println!(
        "  {}         look and change, asking you before each change",
        "/ask".bold()
    );
    println!(
        "  {}        look and change without asking (you confirm once)",
        "/auto".bold()
    );
    println!("  {}  the most steps per goal", "/steps N".bold());
    println!("  {}   list the saved snapshots", "/snapshots".bold());
    println!(
        "  {}  show what a snapshot would put back",
        "/restore ID".bold()
    );
    println!("  {} put it back", "/restore ID yes".bold());
    println!(
        "  {}  change the colour: cyan, blue, violet, green, amber",
        "/color NAME".bold()
    );
    println!(
        "  {}       which AI model is answering, and where your code goes",
        "/model".bold()
    );
    println!("  {}        show these lines again", "/help".bold());
    println!("  {}        leave", "/quit".bold());
    println!();
}

/// Waits for one key: y, n or a. Anything else is ignored. Needs a terminal.
fn ask_key() -> char {
    if !io::stdin().is_terminal() || enable_raw_mode().is_err() {
        return 'n';
    }
    let answer = loop {
        match event::read() {
            Ok(Event::Key(key)) if key.kind == KeyEventKind::Press => match key.code {
                KeyCode::Char('c') if key.modifiers.contains(KeyModifiers::CONTROL) => break 'n',
                KeyCode::Char(c) => {
                    let c = c.to_ascii_lowercase();
                    if "yna".contains(c) {
                        break c;
                    }
                }
                KeyCode::Enter | KeyCode::Esc => break 'n',
                _ => {}
            },
            Ok(_) => {}
            Err(_) => break 'n',
        }
    };
    let _ = disable_raw_mode();
    answer
}

fn show_event(event: &AgentEvent) {
    match event {
        AgentEvent::Decided {
            number,
            tool,
            input,
            reason,
        } => {
            let target = if input.is_empty() {
                String::new()
            } else {
                format!(" {input}")
            };
            println!(
                "  {} {}{}",
                format!("▸ step {number}").with(accent()).bold(),
                tool.clone().bold(),
                target
            );
            if !reason.is_empty() {
                println!("    {}", reason.clone().dark_grey().italic());
            }
        }
        AgentEvent::Observed { bytes, failed, .. } => {
            if *failed {
                println!("    {} {}", "✗".red().bold(), "refused or failed".red());
            } else {
                println!(
                    "    {} {}",
                    "✓".green().bold(),
                    format!("{bytes} bytes").dark_grey()
                );
            }
        }
        AgentEvent::Invalid { number, problem } => {
            println!(
                "  {} step {number}: reply could not be used ({problem})",
                "!".yellow().bold()
            );
        }
        AgentEvent::Waiting { seconds } => {
            println!(
                "    {}",
                format!("waiting {seconds}s for the free tier's limit to reset...").dark_grey()
            );
        }
        AgentEvent::ProviderChanged { from, to } => {
            println!(
                "    {} model changed from {from} to {to}. From here your code goes to {to}.",
                "↑".yellow().bold()
            );
        }
        AgentEvent::Snapshotted { id } => {
            println!(
                "    {} snapshot {} saved before the first change",
                "●".blue().bold(),
                id.clone().bold()
            );
        }
        AgentEvent::Finalising => {
            println!(
                "  {}",
                "out of steps, asking for the final report".dark_grey()
            );
        }
    }
    let _ = io::stdout().flush();
}

fn run_goal(
    root: &Path,
    goal: &str,
    mode: &mut Mode,
    steps: usize,
    client: &dyn triple_m_core::ModelClient,
    history: &mut Vec<(String, String)>,
) {
    println!();
    let went_auto = Cell::new(false);
    let current = *mode;
    let mut approve = |mutation: &Mutation| -> bool {
        println!();
        println!(
            "  {} {}",
            "⚠ wants to".yellow().bold(),
            mutation.describe().yellow()
        );
        if current == Mode::Auto || went_auto.get() {
            println!("    {}", "autonomous: allowed".dark_grey());
            return true;
        }
        if !io::stdin().is_terminal() {
            println!("    {}", "refused: no keyboard to ask on".red());
            return false;
        }
        print!(
            "    Allow? {} yes   {} no   {} yes to all from now on  ",
            "[y]".green().bold(),
            "[n]".red().bold(),
            "[a]".yellow().bold()
        );
        let _ = io::stdout().flush();
        let key = ask_key();
        match key {
            'y' => {
                println!("{}", "yes".green());
                true
            }
            'a' => {
                println!("{}", "yes, to all".yellow());
                went_auto.set(true);
                true
            }
            _ => {
                println!("{}", "no".red());
                false
            }
        }
    };
    let conversation = history
        .iter()
        .map(|(said, replied)| format!("Person: {said}\nTriple M: {replied}"))
        .collect::<Vec<_>>()
        .join("\n");
    let config = AgentConfig {
        max_steps: steps,
        friendly: true,
        conversation,
        ..AgentConfig::default()
    };
    let outcome = run_agent_with(
        root,
        goal,
        client,
        &config,
        &mut show_event,
        if current == Mode::Read {
            None
        } else {
            Some(&mut approve)
        },
    );
    if went_auto.get() {
        *mode = Mode::Auto;
    }
    remember(history, goal, &outcome.report);

    // A plain answer, with no tool used, is shown as a chat message.
    if outcome.steps.is_empty() && outcome.finished {
        println!();
        for line in triple_m_core::secrets::strip_controls(outcome.report.trim()).lines() {
            println!("  {} {line}", "▌".with(accent()).bold());
        }
        println!();
        return;
    }

    println!();
    rule();
    println!("  {}", "Report".bold().with(accent()));
    println!();
    for line in triple_m_core::secrets::strip_controls(outcome.report.trim()).lines() {
        println!("  {line}");
    }
    println!();
    println!(
        "  {}",
        format!(
            "{} steps · {} model calls · {} changes · {} credentials removed",
            outcome.steps.len(),
            outcome.model_calls,
            outcome.changes,
            outcome.credentials_removed
        )
        .dark_grey()
    );
    if let Some(id) = &outcome.snapshot {
        println!(
            "  {} go back with {}",
            "●".blue(),
            format!("/restore {id} yes").bold()
        );
    }
    if !outcome.finished {
        if let Some(note) = &outcome.note {
            println!("  {} stopped early: {note}", "!".yellow().bold());
        }
    }
    rule();
    println!();
}

/// Keeps the last few exchanges, each cut short, so the next message has context.
fn remember(history: &mut Vec<(String, String)>, said: &str, replied: &str) {
    let short = |text: &str, limit: usize| -> String {
        let mut end = limit.min(text.len());
        while !text.is_char_boundary(end) {
            end -= 1;
        }
        text[..end].replace('\n', " ")
    };
    history.push((short(said, 200), short(replied, 300)));
    if history.len() > 3 {
        history.remove(0);
    }
}

fn read_line(prompt: &str) -> Option<String> {
    print!("{prompt}");
    let _ = io::stdout().flush();
    let mut line = String::new();
    match io::stdin().read_line(&mut line) {
        Ok(0) | Err(_) => None,
        Ok(_) => Some(line.trim().to_string()),
    }
}

/// Runs the interactive session until you quit.
pub fn run(root: PathBuf) -> Result<()> {
    if !root.is_dir() {
        bail!(
            "the folder {} does not exist. Give --root the real path of your project.",
            root.display()
        );
    }
    // Makes colours work in older Windows consoles.
    let _ = crossterm::execute!(io::stdout(), crossterm::style::ResetColor);
    if let Ok(name) = std::env::var("TRIPLE_M_COLOR") {
        if let Some(i) = THEMES.iter().position(|(n, _)| *n == name.trim()) {
            THEME.store(i, Ordering::Relaxed);
        }
    }
    let mut client = client_from_settings(|key| std::env::var(key).ok())?;
    let provider = client.provider().to_string();
    let mut mode = match std::env::var("TRIPLE_M_MODE").as_deref() {
        Ok("ask") => Mode::Ask,
        Ok("read") => Mode::Read,
        _ => Mode::Auto,
    };
    let mut steps = 12usize;
    let mut history: Vec<(String, String)> = Vec::new();
    banner(&root, mode, steps, triple_m_core::model::local_only());
    if provider == "groq" || provider == "gemini" {
        println!(
            "  {}",
            "Free AI tiers have rate limits, so a goal can sometimes take a few minutes."
                .dark_grey()
        );
        println!();
    }
    if mode == Mode::Auto {
        println!(
            "  {}",
            "It will edit, delete, run programs and install without asking. A snapshot is taken before the first change. Type /ask to be asked first, or /read to stop it changing anything."
                .red()
        );
        println!();
    }
    println!(
        "  {}",
        "What it reads and the output of its commands go to your configured AI model (type /model to see which), credentials removed first. .env files and keys are never read."
        .dark_grey()
    );
    println!();

    loop {
        let prompt = format!(
            "{} {} ",
            format!("triple-m [{}]", short(mode)).bold(),
            "›".with(accent()).bold()
        );
        let Some(line) = read_line(&prompt) else {
            println!();
            break;
        };
        if line.is_empty() {
            continue;
        }
        if let Some(command) = line.strip_prefix('/') {
            let mut parts = command.split_whitespace();
            match parts.next().unwrap_or("") {
                "quit" | "exit" | "q" => break,
                "help" | "?" => help(),
                "model" => {
                    println!("  Provider now answering: {}", client.provider());
                    if triple_m_core::model::local_only() {
                        println!(
                            "  Local-only is ON: no cloud model is used and no package registry is asked. Programs you let the agent run can still use the network on their own, but downloads such as npm install are refused."
                        );
                    } else {
                        println!(
                            "  Your messages, the files it reads and the results of its commands are sent to this provider, with credentials removed first. With TRIPLE_M_PROVIDER=auto a local model is tried first and a cloud model takes over only if it struggles. Type /local to forbid any cloud model."
                        );
                    }
                }
                "local" | "cloud" => {
                    let on = command.trim() == "local";
                    std::env::set_var("TRIPLE_M_LOCAL_ONLY", if on { "1" } else { "0" });
                    match client_from_settings(|key| std::env::var(key).ok()) {
                        Ok(new_client) => {
                            client = new_client;
                            if on {
                                println!(
                                    "  {} no cloud model will be used. Model: {}",
                                    "LOCAL ONLY on:".green().bold(),
                                    client.provider()
                                );
                            } else {
                                println!("  local-only is off. Model: {}", client.provider());
                            }
                        }
                        Err(e) => {
                            // Keep the old model, and keep the switch where it was.
                            std::env::set_var("TRIPLE_M_LOCAL_ONLY", if on { "0" } else { "1" });
                            println!("  {} {e}", "could not switch:".red());
                        }
                    }
                }
                "read" => {
                    mode = Mode::Read;
                    println!("  mode: {}", mode.label());
                }
                "ask" => {
                    mode = Mode::Ask;
                    println!("  mode: {}", mode.label());
                }
                "auto" => {
                    mode = Mode::Auto;
                    println!("  mode: {}", mode.label());
                }
                "color" | "colour" | "theme" => match parts.next() {
                    Some(name) => match THEMES.iter().position(|(n, _)| *n == name) {
                        Some(i) => {
                            THEME.store(i, Ordering::Relaxed);
                            println!("  {}", format!("colour: {name}").with(accent()).bold());
                        }
                        None => println!("  Choose one of: {}.", theme_names()),
                    },
                    None => println!("  Choose one of: {}. Example: /color violet", theme_names()),
                },
                "steps" => match parts.next().and_then(|n| n.parse::<usize>().ok()) {
                    Some(n) if (1..=MAX_CHANGE_STEPS).contains(&n) => {
                        steps = n;
                        println!("  up to {steps} steps per goal");
                    }
                    _ => println!("  Give a number from 1 to {MAX_CHANGE_STEPS}."),
                },
                "snapshots" => {
                    if let Err(e) = crate::show_snapshots(&root) {
                        println!("  {e}");
                    }
                }
                "restore" => match parts.next() {
                    Some(id) => {
                        let apply = parts.next() == Some("yes");
                        if let Err(e) = crate::restore(&root, id, apply) {
                            println!("  {e}");
                        }
                    }
                    None => println!("  Give a snapshot id. See /snapshots."),
                },
                other => println!("  Unknown command /{other}. Type /help."),
            }
            continue;
        }
        let limit = if mode == Mode::Read {
            steps.min(MAX_AGENT_STEPS)
        } else {
            steps
        };
        run_goal(
            &root,
            &line,
            &mut mode,
            limit,
            client.as_ref(),
            &mut history,
        );
    }
    println!("  Goodbye.");
    Ok(())
}

fn theme_names() -> String {
    THEMES
        .iter()
        .map(|(n, c)| n.with(*c).bold().to_string())
        .collect::<Vec<_>>()
        .join(", ")
}

fn short(mode: Mode) -> &'static str {
    match mode {
        Mode::Read => "read",
        Mode::Ask => "ask",
        Mode::Auto => "auto",
    }
}
