//! Command-line program for triple-m.

use anyhow::Result;
use clap::{Parser, Subcommand};
use triple_m_core::{builtin_registry, Backlog};

#[derive(Debug, Parser)]
#[command(
    name = "triple-m",
    version,
    about = "An AI agent that solves everyday developer problems."
)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Debug, Subcommand)]
enum Command {
    /// List the registered capabilities and the problem backlog.
    List,
}

fn main() -> Result<()> {
    init_tracing();
    let cli = Cli::parse();
    match cli.command {
        Command::List => list(),
    }
}

/// Logs go to stderr, so stdout holds only the command's output. Set RUST_LOG to change the level.
fn init_tracing() {
    let filter = tracing_subscriber::EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("warn"));
    tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_writer(std::io::stderr)
        .init();
}

fn list() -> Result<()> {
    let registry = builtin_registry();
    let backlog = Backlog::embedded()?;
    tracing::debug!(
        capabilities = registry.len(),
        problems = backlog.problems.len(),
        "loaded registry and backlog"
    );

    println!("Registered capabilities: {}", registry.len());
    if registry.is_empty() {
        println!("  none yet");
    }
    for id in registry.ids() {
        println!("  {id}");
    }

    println!();
    println!(
        "Problem backlog ({} problems, by rank):",
        backlog.problems.len()
    );
    let mut ranked: Vec<_> = backlog.problems.iter().collect();
    ranked.sort_by_key(|problem| problem.rank);
    for problem in ranked {
        println!(
            "  {:>2}  {:<30} {:<10} {}",
            problem.rank,
            problem.id,
            problem.scope.as_str(),
            problem.status.as_str()
        );
    }
    Ok(())
}
