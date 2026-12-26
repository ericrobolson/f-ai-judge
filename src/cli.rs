use anyhow::{Context, Result, ensure};
use clap::{Parser, Subcommand};
use f_judge::{Question, Request};
use serde_json::{Map, Value, json};
use std::{
    fs,
    io::{self, IsTerminal, Read},
    path::{Path, PathBuf},
};

#[derive(Parser)]
#[command(version, about = "Send a Jev JSON request on stdin, or use a shortcut")]
pub struct Cli {
    #[command(subcommand)]
    pub command: Option<Command>,
    /// Native JSON request file
    #[arg(long, conflicts_with = "questions")]
    file: Option<PathBuf>,
    /// Named questions JSON file to combine with state
    #[arg(long)]
    questions: Option<PathBuf>,
    #[arg(long, global = true)]
    state: Option<String>,
    #[arg(long, global = true)]
    state_file: Option<PathBuf>,
    /// Parse state as JSON instead of text
    #[arg(long, global = true)]
    json_state: bool,
    /// Attach an image to shortcut state (repeatable)
    #[arg(long, global = true)]
    image: Vec<PathBuf>,
    /// Bind an assets entry's part name to a local file
    #[arg(long, global = true, value_name = "NAME=PATH")]
    part: Vec<String>,
    #[arg(long, global = true)]
    model: Option<String>,
    #[arg(long, global = true)]
    pub long_context: bool,
    #[arg(long, global=true,env="F_JUDGE_TIMEOUT",default_value="60",value_parser=clap::value_parser!(u64).range(1..=u32::MAX as u64))]
    pub timeout: u64,
    #[arg(long, global = true)]
    pub plain: bool,
    #[arg(long, global = true)]
    pub pretty: bool,
    /// Minimum confidence for a single answer
    #[arg(long, global = true)]
    pub threshold: Option<f64>,
    #[arg(long, global = true)]
    pub verbose: bool,
}

#[derive(Subcommand)]
pub enum Command {
    /// Send a native JSON request file
    Run { path: PathBuf },
    /// List models and aliases
    Models,
    /// Probability of yes
    Ask { question: String },
    /// Silent yes/no test for shell conditionals
    Check { question: String },
    /// Classify using labels or described options
    Choose {
        question: String,
        labels: Vec<String>,
        #[arg(long, value_name = "LABEL=DESCRIPTION")]
        option: Vec<String>,
    },
    /// Rate on ordered levels, starting at zero
    Score {
        question: String,
        #[arg(long, required = true)]
        level: Vec<String>,
    },
    /// Locate an object in an image
    Box { question: String },
}

fn read_json(path: &Path) -> Result<Value> {
    serde_json::from_reader(io::BufReader::new(
        fs::File::open(path).context("cannot open JSON file")?,
    ))
    .context("invalid JSON file")
}

fn stdin() -> Result<String> {
    ensure!(
        !io::stdin().is_terminal(),
        "pipe input on stdin or see --help"
    );
    let mut data = String::new();
    io::stdin().read_to_string(&mut data)?;
    Ok(data)
}

fn pair(s: &str) -> Result<(&str, &str)> {
    s.split_once('=')
        .filter(|(k, v)| !k.is_empty() && !v.is_empty())
        .context("expected a nonempty NAME=VALUE pair")
}

impl Cli {
    fn questions(&self) -> Result<Value> {
        use Command::*;
        let q = match &self.command {
            Some(Ask { question } | Check { question }) => Question::ask(question),
            Some(Choose {
                question,
                labels,
                option,
            }) => {
                let mut criteria = Map::new();
                for label in labels {
                    ensure!(
                        !label.is_empty() && criteria.insert(label.clone(), Value::Null).is_none(),
                        "empty or duplicate label"
                    );
                }
                for item in option {
                    let (label, description) = pair(item)?;
                    ensure!(
                        criteria.insert(label.into(), json!(description)).is_none(),
                        "duplicate label"
                    );
                }
                Question::choice(question, criteria)?
            }
            Some(Score { question, level }) => Question::score(question, level.iter().cloned())?,
            Some(Box { question }) => {
                ensure!(!self.image.is_empty(), "box requires --image");
                Question::bounding_box(question)
            }
            _ => return read_json(self.questions.as_deref().context("missing questions")?),
        };
        Ok(json!({"result":q.into_json()}))
    }

    fn shortcut(&self) -> Result<Request> {
        let questions = self.questions()?;
        let text = if let Some(path) = &self.state_file {
            fs::read_to_string(path).context("cannot read state file")?
        } else if let Some(text) = &self.state {
            text.clone()
        } else if !self.image.is_empty() && io::stdin().is_terminal() {
            String::new()
        } else {
            stdin()?
        };
        let state = if self.json_state {
            serde_json::from_str(&text).context("invalid JSON state")?
        } else {
            Value::String(text)
        };
        Ok(
            Request::from_json(json!({"state":state,"questions":questions}))?
                .images(&self.image)?,
        )
    }

    pub fn request(&self) -> Result<Option<Request>> {
        ensure!(
            self.command.is_none() || (self.file.is_none() && self.questions.is_none()),
            "choose one request source"
        );
        // Global flags may have been parsed on opposite sides of a subcommand.
        ensure!(
            !(self.plain && self.pretty),
            "--plain conflicts with --pretty"
        );
        ensure!(
            self.state.is_none() || self.state_file.is_none(),
            "--state conflicts with --state-file"
        );
        if let Some(t) = self.threshold {
            ensure!(
                (0.0..=1.0).contains(&t),
                "threshold must be between 0 and 1"
            );
        }
        if matches!(self.command, Some(Command::Check { .. })) {
            ensure!(!self.plain && !self.pretty, "check is silent");
        }
        let mut request = if self.questions.is_some()
            || !matches!(
                self.command,
                None | Some(Command::Models | Command::Run { .. })
            ) {
            ensure!(self.part.is_empty(), "--part requires a native request");
            self.shortcut()?
        } else {
            ensure!(
                self.state.is_none()
                    && self.state_file.is_none()
                    && !self.json_state
                    && self.image.is_empty(),
                "state flags require a shortcut or --questions"
            );
            if matches!(self.command, Some(Command::Models)) {
                ensure!(
                    !self.plain
                        && self.threshold.is_none()
                        && self.model.is_none()
                        && self.part.is_empty()
                        && !self.long_context,
                    "unsupported models flag"
                );
                return Ok(None);
            }
            let body = match (&self.command, &self.file) {
                (Some(Command::Run { path }), _) | (_, Some(path)) => read_json(path)?,
                _ => serde_json::from_str(&stdin()?).context("invalid JSON request")?,
            };
            let mut request = Request::from_json(body)?;
            for arg in &self.part {
                let (name, path) = pair(arg)?;
                request = request.part(name, path)?;
            }
            request
        };
        ensure!(
            !(self.plain || self.threshold.is_some())
                || request.body()["questions"]
                    .as_object()
                    .is_some_and(|q| q.len() == 1),
            "single answer required"
        );
        if let Some(model) = &self.model {
            request = request.model(model);
        }
        Ok(Some(request))
    }
}
