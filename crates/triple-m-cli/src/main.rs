//! Command-line program for triple-m.

use std::path::{Path, PathBuf};

use anyhow::{bail, Context, Result};
use chrono::Utc;
use clap::{Parser, Subcommand};
use triple_m_core::deps::{self, HttpRegistry, RECENT_DAYS};
use triple_m_core::snapshot::{self, DEFAULT_LIMIT_BYTES};
use triple_m_core::{builtin_registry, check_dependencies, Backlog, Outcome};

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

    /// Copy the working tree into a new snapshot.
    Snapshot {
        /// Folder to snapshot.
        #[arg(long, default_value = ".")]
        root: PathBuf,
    },

    /// List the snapshots in the store.
    Snapshots {
        /// Folder whose snapshots to list.
        #[arg(long, default_value = ".")]
        root: PathBuf,
    },

    /// Check each dependency in a file against its public registry. Exits 1 on a missing,
    /// invalid or unverifiable name. A name first published within 30 days is a warning only.
    #[command(name = "check-deps")]
    CheckDeps {
        /// Cargo.toml, package.json or requirements.txt.
        file: PathBuf,
    },

    /// Restore a snapshot. Shows what would change; add --yes to make the changes.
    Restore {
        /// Snapshot id, from `triple-m snapshots`.
        id: String,
        /// Folder to restore into.
        #[arg(long, default_value = ".")]
        root: PathBuf,
        /// Actually overwrite files. Without this flag nothing is changed.
        #[arg(long)]
        yes: bool,
    },
}

fn main() -> Result<()> {
    init_tracing();
    let cli = Cli::parse();
    match cli.command {
        Command::List => list(),
        Command::Snapshot { root } => take_snapshot(&root),
        Command::Snapshots { root } => show_snapshots(&root),
        Command::Restore { id, root, yes } => restore(&root, &id, yes),
        Command::CheckDeps { file } => check_deps(&file),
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

fn take_snapshot(root: &Path) -> Result<()> {
    let id = snapshot::new_id();
    let manifest = snapshot::create(root, &id, DEFAULT_LIMIT_BYTES)?;
    let bytes: u64 = manifest.files.iter().map(|f| f.bytes).sum();
    println!(
        "Snapshot {id} saved: {} files, {bytes} bytes.",
        manifest.files.len()
    );
    println!(
        "Stored in {}",
        root.join(".triple-m/snapshots").join(&id).display()
    );
    println!("Note: .env and .git were not copied.");
    Ok(())
}

fn show_snapshots(root: &Path) -> Result<()> {
    let ids = snapshot::list(root)?;
    if ids.is_empty() {
        println!("No snapshots yet.");
    }
    for id in ids {
        println!("{id}");
    }
    Ok(())
}

fn restore(root: &Path, id: &str, yes: bool) -> Result<()> {
    let plan = snapshot::restore(root, id, yes)?;
    if !yes {
        println!("Dry run for snapshot {id}. Nothing was changed.");
    } else if plan.to_write.is_empty() {
        println!("Snapshot {id} already matches the tree. Nothing was changed.");
    } else {
        println!(
            "Restored snapshot {id}: {} file(s) overwritten.",
            plan.to_write.len()
        );
    }
    println!("  files to overwrite: {}", plan.to_write.len());
    for path in &plan.to_write {
        println!("    {path}");
    }
    println!("  files already matching: {}", plan.unchanged);
    println!(
        "  files not in the snapshot (left alone): {}",
        plan.kept.len()
    );
    for path in &plan.kept {
        println!("    {path}");
    }
    if !yes && !plan.to_write.is_empty() {
        println!();
        println!("To make these changes, run again with --yes.");
    }
    Ok(())
}

fn check_deps(file: &Path) -> Result<()> {
    let name = file.display().to_string();
    let text = std::fs::read_to_string(file).with_context(|| format!("could not read {name}"))?;
    let dependencies = deps::parse_manifest(&name, &text)?;
    println!(
        "Checking {} dependencies from {name} (one registry request per second)...",
        dependencies.len()
    );

    let results = check_dependencies(
        &dependencies,
        &HttpRegistry::from_env()?,
        Utc::now(),
        RECENT_DAYS,
    );
    let mut failures = 0usize;
    for result in &results {
        let registry = result.dependency.ecosystem.label();
        let dep = &result.dependency.name;
        match &result.outcome {
            Outcome::Ok => println!("  ok        {dep:<32} {registry}"),
            Outcome::Recent { first_published } => println!(
                "  RECENT    {dep:<32} {registry}, first published {}",
                first_published.format("%Y-%m-%d")
            ),
            Outcome::Missing => {
                failures += 1;
                println!("  MISSING   {dep:<32} no such package on {registry}");
            }
            Outcome::Invalid => {
                failures += 1;
                println!("  INVALID   {dep:<32} not a valid package name; not sent");
            }
            Outcome::Error(message) => {
                failures += 1;
                println!("  ERROR     {dep:<32} could not check on {registry}: {message}");
            }
        }
    }

    let recent = results
        .iter()
        .filter(|r| matches!(r.outcome, Outcome::Recent { .. }))
        .count();
    println!();
    println!(
        "Summary: {} checked, {failures} failed, {recent} recent (warning only).",
        results.len()
    );
    if failures > 0 {
        bail!(
            "{failures} dependenc{} failed the check",
            if failures == 1 { "y" } else { "ies" }
        );
    }
    Ok(())
}
