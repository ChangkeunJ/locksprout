mod graph;
mod render;
mod report;

use std::fs::File;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use anyhow::{Context, Result, ensure};
use clap::{Parser, ValueEnum};

use graph::Lock;

const LIMIT: u64 = 64 * 1024 * 1024;

#[derive(Debug, Clone, Copy, ValueEnum)]
enum Format {
    Text,
    Json,
    Markdown,
    Html,
}

#[derive(Debug, Parser)]
#[command(
    version,
    about = "Explain changes in npm package-lock.json files with dependency paths",
    after_help = "Examples:\n  locksprout --demo\n  locksprout before.json after.json --format html > review.html\n  git show HEAD:package-lock.json | locksprout - package-lock.json\n  locksprout package-lock.json --why esbuild\n\nExit codes: 0 success, 1 policy violation, 2 input or execution error."
)]
struct Options {
    /// Before and after lockfiles, or a single lockfile with --why. Use - for stdin
    #[arg(value_name = "LOCKFILE", num_args = 1..=2, required_unless_present = "demo")]
    files: Vec<PathBuf>,

    /// Explore an example that adds Vite to an empty app
    #[arg(long, conflicts_with = "files")]
    demo: bool,

    /// Find every locked copy by exact installed or declared package name
    #[arg(long, value_name = "NAME", conflicts_with_all = ["max_added","fail_on_scripts","deny"])]
    why: Option<String>,

    /// Select the report written to stdout
    #[arg(long, value_enum, default_value = "text")]
    format: Format,

    /// Exit 1 if more than N installation locations were added
    #[arg(long, value_name = "N")]
    max_added: Option<usize>,

    /// Exit 1 for added or changed locations marked hasInstallScript in the new lock
    #[arg(long)]
    fail_on_scripts: bool,

    /// Exit 1 for this name at an added or changed location (repeatable)
    #[arg(long, value_name = "NAME")]
    deny: Vec<String>,
}

fn load(path: &Path) -> Result<Lock> {
    let input: Box<dyn Read> = if path == Path::new("-") {
        Box::new(io::stdin())
    } else {
        Box::new(File::open(path).context("cannot open lockfile")?)
    };
    let mut buf = Vec::new();
    input.take(LIMIT + 1).read_to_end(&mut buf)?;
    ensure!(buf.len() <= LIMIT as usize, "lockfile exceeds 64 MiB");
    Lock::parse(&buf)
}

fn run(opts: Options) -> Result<ExitCode> {
    let (before, after) = if opts.demo {
        let before = if opts.why.is_some() {
            None
        } else {
            Some(Lock::parse(include_bytes!("../examples/before.json"))?)
        };
        (
            before,
            Lock::parse(include_bytes!("../examples/after.json"))?,
        )
    } else if opts.why.is_some() {
        ensure!(opts.files.len() == 1, "pass one lockfile with --why");
        (None, load(&opts.files[0])?)
    } else {
        ensure!(
            opts.files.len() == 2,
            "pass before and after lockfiles, or use --why NAME"
        );
        ensure!(
            opts.files.iter().filter(|p| *p == Path::new("-")).count() <= 1,
            "stdin can only be used once"
        );
        (
            Some(load(&opts.files[0]).context("before")?),
            load(&opts.files[1]).context("after")?,
        )
    };
    let report = report::analyze(before.as_ref(), &after, &opts)?;
    let output = match opts.format {
        Format::Text => render::text(&report),
        Format::Json => serde_json::to_string_pretty(&report)?,
        Format::Markdown => render::markdown(&report),
        Format::Html => render::html(&report)?,
    };
    let mut out = io::stdout().lock();
    if let Err(err) = writeln!(out, "{}", output.trim_end()).and_then(|_| out.flush())
        && err.kind() != io::ErrorKind::BrokenPipe
    {
        return Err(err.into());
    }
    Ok(ExitCode::from(u8::from(!report.violations.is_empty())))
}

fn main() -> ExitCode {
    match run(Options::parse()) {
        Ok(code) => code,
        Err(e) => {
            eprintln!("locksprout: {}", render::safe(&format!("{e:#}")));
            ExitCode::from(2)
        }
    }
}
