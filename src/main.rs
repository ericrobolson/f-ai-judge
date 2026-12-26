mod cli;
use f_judge::{Config, blocking::Client};

use anyhow::{Context, Result, bail, ensure};
use clap::Parser;
use cli::{Cli, Command};
use serde_json::Value;
use std::{
    io::{self, Write},
    process::ExitCode,
    time::Instant,
};

fn probability(value: &Value) -> Result<f64> {
    value
        .as_f64()
        .filter(|p| (0.0..=1.0).contains(p))
        .context("invalid probability or confidence")
}

fn run(cli: Cli) -> Result<u8> {
    let request = cli.request()?;
    let start = Instant::now();
    let config = Config::from_env_with_timeout(std::time::Duration::from_secs(cli.timeout))?
        .long_context(cli.long_context);
    let client = Client::new(config)?;
    let response = match request {
        Some(request) => client.execute(request)?.into_json(),
        None => client.models()?,
    };
    if cli.verbose {
        eprintln!(
            "elapsed={}ms model={} input_tokens={} output_tokens={}",
            start.elapsed().as_millis(),
            response["model"],
            response["usage"]["input_tokens"],
            response["usage"]["output_tokens"]
        );
    }
    let mut stdout = io::stdout().lock();
    let check = matches!(cli.command, Some(Command::Check { .. }));
    if check || cli.threshold.is_some() || cli.plain {
        let answers = response["answers"].as_object().context("missing answers")?;
        ensure!(answers.len() == 1, "expected one answer");
        let answer = answers.values().next().unwrap();
        let field = match answer["type"].as_str() {
            Some("noul") => "noul",
            Some("choice") => "choice",
            Some("score") => "score",
            Some("box") => "box",
            _ => bail!("unsupported answer type for extraction"),
        };
        let value = &answer[field];
        ensure!(!value.is_null(), "missing answer value");
        let p = if field == "noul" {
            Some(probability(value)?)
        } else {
            None
        };
        if let Some(t) = cli.threshold {
            let confidence = match p {
                Some(p) => p.max(1.0 - p),
                None => probability(&answer["confidence"])?,
            };
            if confidence < t {
                return Ok(2);
            }
        }
        if check {
            return Ok(u8::from(p.context("expected noul")? < 0.5));
        }
        if cli.plain {
            match value {
                Value::String(s) => writeln!(stdout, "{s}")?,
                _ => writeln!(stdout, "{value}")?,
            }
            return Ok(0);
        }
    }
    if cli.pretty {
        serde_json::to_writer_pretty(&mut stdout, &response)?;
    } else {
        serde_json::to_writer(&mut stdout, &response)?;
    }
    writeln!(stdout)?;
    Ok(0)
}

fn main() -> ExitCode {
    let cli = Cli::try_parse().unwrap_or_else(|err| {
        if err.use_stderr() {
            eprintln!("f-judge: {}, see f-judge --help", err.kind());
            std::process::exit(3);
        }
        err.exit()
    });
    match run(cli) {
        Ok(code) => ExitCode::from(code),
        Err(e) => {
            eprintln!("f-judge: {e:#}");
            ExitCode::from(3)
        }
    }
}
