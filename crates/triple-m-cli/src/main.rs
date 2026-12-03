//! Command-line program for triple-m.

use std::path::{Path, PathBuf};

use anyhow::{bail, Context, Result};
use chrono::Utc;
use clap::{Parser, Subcommand};
use std::sync::Arc;
use std::time::Duration;
use triple_m_core::agent::{
    run_agent, AgentConfig, AgentEvent, DEFAULT_GOAL, MAX_AGENT_STEPS, TOOLS,
};
use triple_m_core::checks::{self, CheckStatus, CHECKS_FILE, DEFAULT_CHECK_TIMEOUT};
use triple_m_core::deps::{self, HttpRegistry, RECENT_DAYS};
use triple_m_core::rules::{self, RULES_FILE};
use triple_m_core::snapshot::{self, DEFAULT_LIMIT_BYTES};

use triple_m_core::{
    builtin_registry, check_dependencies, client_from_settings, run_plan_blocking, Backlog,
    Capability, ChangeExplain, DiffReview, Limits, Outcome, Registry, RulesReview, Step,
};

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

    /// Run the checks listed in checks.toml, in order. Exits 1 if any check does not pass.
    Checks {
        /// Project folder that holds checks.toml.
        #[arg(long, default_value = ".")]
        root: PathBuf,
    },

    /// Run read-only capabilities side by side. Each argument is capability=input,
    /// such as `dependency-check=Cargo.toml rules-check=.`. A step that finds problems
    /// still completes: read its report. Exits 1 only if a step could not run.
    Run {
        /// Steps to run, each as capability=input.
        #[arg(required = true)]
        steps: Vec<String>,
    },

    /// Send the uncommitted change in a git repository to a model for review. The model is
    /// Ollama on your machine by default, or Groq's free tier with TRIPLE_M_PROVIDER=groq. Credentials are removed first.
    Review {
        /// Git repository to review.
        #[arg(long, default_value = ".")]
        root: PathBuf,
    },

    /// Run the investigator agent: you give it a goal, and a model decides step by step which
    /// read-only tool to use (changed files, the diff, written rules, the pattern rules, a
    /// dependency file) before it writes a report. It cannot edit, delete or run anything.
    /// What it reads is sent to the model, with credentials removed first.
    Agent {
        /// Git repository to investigate.
        #[arg(long, default_value = ".")]
        root: PathBuf,
        /// What the agent should find out.
        #[arg(long, default_value = DEFAULT_GOAL)]
        goal: String,
    },

    /// Explain the uncommitted change to a reviewer: a short summary and what to check first. The
    /// change is sent to the model, with credentials removed first. New files not yet added to
    /// git are listed by name only and never read.
    Explain {
        /// Git repository to explain.
        #[arg(long, default_value = ".")]
        root: PathBuf,
    },

    /// Check the uncommitted change against the written rules in AGENTS.md, CLAUDE.md and
    /// rules.toml, using a model. Those rule files and the change are sent to the model, with
    /// credentials removed first. With no written rules, nothing is sent.
    RulesReview {
        /// Git repository to review.
        #[arg(long, default_value = ".")]
        root: PathBuf,
    },

    /// Find lines that break a rule in rules.toml. Exits 1 if any line breaks a rule.
    Rules {
        /// Project folder that holds rules.toml.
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
    // Settings and keys may come from a .env file in the folder the command runs in.
    let _ = dotenvy::dotenv();
    init_tracing();
    let cli = Cli::parse();
    match cli.command {
        Command::List => list(),
        Command::Snapshot { root } => take_snapshot(&root),
        Command::Snapshots { root } => show_snapshots(&root),
        Command::Restore { id, root, yes } => restore(&root, &id, yes),
        Command::CheckDeps { file } => check_deps(&file),
        Command::Checks { root } => run_checks(&root),
        Command::Rules { root } => run_rules(&root),
        Command::Run { steps } => run_steps(&steps),
        Command::Review { root } => run_review(&root),
        Command::Agent { root, goal } => run_agent_command(&root, &goal),
        Command::Explain { root } => run_explain(&root),
        Command::RulesReview { root } => run_rules_review(&root),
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

fn run_checks(root: &Path) -> Result<()> {
    let path = root.join(CHECKS_FILE);
    let text = std::fs::read_to_string(&path)
        .with_context(|| format!("no {CHECKS_FILE} in {}", root.display()))?;
    let specs = checks::parse_checks(&text)?;
    if specs.is_empty() {
        bail!("{CHECKS_FILE} lists no checks");
    }
    println!("Running {} check(s) from {}.", specs.len(), path.display());
    println!("These are commands from your project. They can change files in it.");
    println!(
        "Each command runs without a shell, and stops after {} minutes.",
        DEFAULT_CHECK_TIMEOUT.as_secs() / 60
    );
    println!();

    let mut failed = 0usize;
    for spec in &specs {
        println!("== {} : {}", spec.name, spec.command.join(" "));
        let result = checks::run_check(spec, root, DEFAULT_CHECK_TIMEOUT);
        match &result.status {
            CheckStatus::Passed => println!("   PASSED"),
            CheckStatus::Failed(code) => {
                failed += 1;
                let code = code.map_or("signal".to_string(), |c| format!("exit code {c}"));
                println!("   FAILED ({code})");
            }
            CheckStatus::TimedOut => {
                failed += 1;
                println!("   TIMED OUT");
            }
            CheckStatus::NotRunnable(message) => {
                failed += 1;
                println!("   NOT RUN: {message}");
            }
        }
        if !result.status.is_pass() {
            for line in &result.tail {
                println!("   | {line}");
            }
        }
        println!();
    }

    println!(
        "Summary: {} passed, {failed} did not pass.",
        specs.len() - failed
    );
    if failed > 0 {
        bail!("{failed} check(s) did not pass");
    }
    Ok(())
}

fn run_rules(root: &Path) -> Result<()> {
    let path = root.join(RULES_FILE);
    let text = std::fs::read_to_string(&path)
        .with_context(|| format!("no {RULES_FILE} in {}", root.display()))?;
    let rules = rules::parse_rules(&text)?;
    if rules.is_empty() {
        bail!("{RULES_FILE} lists no rules");
    }
    println!(
        "Checking the project against {} rule(s) from {}.",
        rules.len(),
        path.display()
    );
    let violations = rules::check_tree(root, &rules)?;
    for violation in &violations {
        println!();
        println!(
            "{}:{}  [{}]",
            violation.path, violation.line, violation.rule_id
        );
        println!("    {}", violation.text);
        println!("    rule: {}", violation.description);
    }
    println!();
    println!("Summary: {} violation(s).", violations.len());
    for name in ["AGENTS.md", "CLAUDE.md"] {
        if root.join(name).is_file() {
            println!("Note: {name} is not checked. Only rules in {RULES_FILE} are enforced.");
        }
    }
    if !violations.is_empty() {
        bail!("{} rule violation(s) found", violations.len());
    }
    Ok(())
}

fn run_steps(arguments: &[String]) -> Result<()> {
    let mut steps = Vec::new();
    for argument in arguments {
        let (capability, input) = argument
            .split_once('=')
            .with_context(|| format!("step '{argument}' must look like capability=input"))?;
        steps.push(Step {
            capability: capability.to_string(),
            input: input.to_string(),
            reason: "requested on the command line".to_string(),
        });
    }
    let reports = run_plan_blocking(Arc::new(builtin_registry()), steps, Limits::default())?;
    let mut failed = 0usize;
    for report in &reports {
        println!("== {} ({})", report.capability, report.input);
        match &report.outcome {
            Ok(text) => println!("{text}"),
            Err(message) => {
                failed += 1;
                println!("FAILED: {message}");
            }
        }
        println!();
    }
    println!(
        "Summary: {} step(s), {failed} could not run.",
        reports.len()
    );
    if failed > 0 {
        bail!("{failed} step(s) failed");
    }
    Ok(())
}

fn run_review(root: &Path) -> Result<()> {
    let client = client_from_settings(|key| std::env::var(key).ok())?;
    let provider = client.provider().to_string();
    let limit_kb = client.max_input_bytes() / 1000;
    println!(
        "This sends the uncommitted change in {} to {provider} for review.",
        root.display()
    );
    println!("Credentials are removed first, and the diff is capped at {limit_kb} KB.");
    run_model_step(
        Box::new(DiffReview::new(Arc::from(client))),
        root,
        "review command",
    )
}

fn run_agent_command(root: &Path, goal: &str) -> Result<()> {
    let client = client_from_settings(|key| std::env::var(key).ok())?;
    let provider = client.provider().to_string();
    println!("Investigator agent, using {provider}.");
    println!("Goal: {goal}");
    println!(
        "It decides for itself which of these tools to use, up to {MAX_AGENT_STEPS} steps, then writes a report:"
    );
    for (name, what) in TOOLS {
        println!("  {name}: {what}");
    }
    println!(
        "It can only read. It cannot edit, delete, run or install anything. What it reads is sent to {provider}: the uncommitted change in {} and your written rules, with credentials removed first. If it checks a dependency file, package names may be looked up on crates.io, npm or PyPI.",
        root.display()
    );
    if provider == "groq" {
        println!("Groq's free tier has a rate limit, so a run can take a few minutes.");
    }
    println!();

    let mut show = |event: &AgentEvent| {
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
                println!("Step {number}: {tool}{target}");
                if !reason.is_empty() {
                    println!("  why: {reason}");
                }
            }
            AgentEvent::Observed { bytes, failed, .. } => {
                if *failed {
                    println!("  result: the tool refused or failed ({bytes} bytes sent back)");
                } else {
                    println!("  result: {bytes} bytes read");
                }
            }
            AgentEvent::Invalid { number, problem } => {
                println!("Step {number}: the model's reply could not be used ({problem})");
            }
            AgentEvent::Waiting { seconds } => {
                println!("  waiting {seconds}s for the free tier's limit to reset...");
            }
            AgentEvent::Finalising => {
                println!("Out of steps. Asking for the final report.");
            }
        }
        let _ = std::io::Write::flush(&mut std::io::stdout());
    };
    let outcome = run_agent(
        root,
        goal,
        client.as_ref(),
        &AgentConfig::default(),
        &mut show,
    );

    println!();
    println!("Report:");
    println!("{}", outcome.report.trim());
    println!();
    println!(
        "{} step(s), {} model call(s), {} credential(s) removed.",
        outcome.steps.len(),
        outcome.model_calls,
        outcome.credentials_removed
    );
    if !outcome.finished {
        if let Some(note) = &outcome.note {
            println!("The agent did not finish on its own: {note}");
        }
        bail!("the agent stopped before it finished");
    }
    Ok(())
}

fn run_explain(root: &Path) -> Result<()> {
    let client = client_from_settings(|key| std::env::var(key).ok())?;
    let provider = client.provider().to_string();
    let limit_kb = client.max_input_bytes() / 1000;
    println!(
        "This sends the uncommitted change in {} to {provider} to be explained.",
        root.display()
    );
    println!(
        "Credentials are removed first. Whole files are sent in order up to {limit_kb} KB, and the report says which files were not sent."
    );
    run_model_step(
        Box::new(ChangeExplain::new(Arc::from(client))),
        root,
        "explain command",
    )
}

fn run_rules_review(root: &Path) -> Result<()> {
    let client = client_from_settings(|key| std::env::var(key).ok())?;
    let provider = client.provider().to_string();
    let limit_kb = client.max_input_bytes() / 1000;
    println!(
        "This sends the written rules (AGENTS.md, CLAUDE.md and the rule descriptions in rules.toml) and the uncommitted change in {} to {provider} for review.",
        root.display()
    );
    println!(
        "Credentials are removed first, and the total is capped at {limit_kb} KB. With no written rules, nothing is sent."
    );
    run_model_step(
        Box::new(RulesReview::new(Arc::from(client))),
        root,
        "rules-review command",
    )
}

/// Runs one model-backed capability on `root` and prints its report.
fn run_model_step(capability: Box<dyn Capability>, root: &Path, reason: &str) -> Result<()> {
    let id = capability.id().to_string();
    let mut registry = Registry::new();
    registry.register(capability)?;
    let steps = vec![Step {
        capability: id.clone(),
        input: root.display().to_string(),
        reason: reason.to_string(),
    }];
    // A model reply can take minutes, so this step gets more time than the default.
    let limits = Limits {
        step_timeout: Duration::from_secs(600),
        ..Limits::default()
    };
    let reports = run_plan_blocking(Arc::new(registry), steps, limits)?;
    match &reports[0].outcome {
        Ok(text) => {
            println!();
            println!("{text}");
            Ok(())
        }
        Err(message) => bail!("{id} failed: {message}"),
    }
}
