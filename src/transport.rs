use crate::{Error, Request, Result};
use reqwest::{
    StatusCode, Url,
    header::{AUTHORIZATION, HeaderMap, HeaderValue},
};
use serde_json::{Value, json};
use std::{env, net::IpAddr, time::Duration};

pub struct Config {
    key: String,
    base: String,
    model: String,
    pub(crate) timeout: Duration,
    long: bool,
}
impl Config {
    /// Explicit credentials and defaults. Does not read environment variables.
    pub fn new(key: impl Into<String>) -> Self {
        Self {
            key: key.into(),
            base: "https://api.typesafe.ai".into(),
            model: "jev-latest".into(),
            timeout: Duration::from_secs(60),
            long: false,
        }
    }
    pub fn from_env() -> Result<Self> {
        let seconds = match env::var("F_JUDGE_TIMEOUT") {
            Ok(t) => t
                .parse::<u32>()
                .map_err(|_| Error::Config("invalid F_JUDGE_TIMEOUT"))?,
            Err(_) => 60,
        };
        Self::from_env_with_timeout(Duration::from_secs(seconds.into()))
    }
    /// Load credentials, model and endpoint from the environment, overriding F_JUDGE_TIMEOUT.
    pub fn from_env_with_timeout(timeout: Duration) -> Result<Self> {
        let key = ["TYPESAFE_API_KEY", "JEV_API_KEY"]
            .into_iter()
            .filter_map(|k| env::var(k).ok())
            .find(|s| !s.trim().is_empty())
            .ok_or(Error::MissingApiKey)?;
        let mut c = Self::new(key).timeout(timeout);
        if let Ok(base) = env::var("F_JUDGE_BASE_URL") {
            c.base = base
        }
        if let Ok(model) = env::var("F_JUDGE_MODEL") {
            c.model = model
        }
        Ok(c)
    }
    pub fn base_url(mut self, url: impl Into<String>) -> Self {
        self.base = url.into();
        self
    }
    pub fn model(mut self, model: impl Into<String>) -> Self {
        self.model = model.into();
        self
    }
    pub fn timeout(mut self, timeout: Duration) -> Self {
        self.timeout = timeout;
        self
    }
    pub fn long_context(mut self, enabled: bool) -> Self {
        self.long = enabled;
        self
    }
}
#[derive(Clone)]
pub(crate) struct Endpoint {
    pub models: Url,
    pub systemone: Url,
    pub local: bool,
    pub auth: HeaderMap,
    model: String,
    long: bool,
}
impl Endpoint {
    pub fn new(c: Config) -> Result<Self> {
        if c.timeout.is_zero() || c.timeout > Duration::from_secs(u32::MAX.into()) {
            return Err(Error::Config("invalid timeout"));
        }
        if c.key.trim().is_empty() {
            return Err(Error::MissingApiKey);
        }
        let mut token = HeaderValue::from_str(&format!("Bearer {}", c.key))
            .map_err(|_| Error::Config("invalid API key"))?;
        token.set_sensitive(true);
        let mut auth = HeaderMap::new();
        auth.insert(AUTHORIZATION, token);
        let mut url = Url::parse(&c.base).map_err(|_| Error::Config("invalid base URL"))?;
        let host = url.host_str().ok_or(Error::Config("missing host"))?;
        let local = host == "localhost"
            || host
                .trim_matches(['[', ']'])
                .parse::<IpAddr>()
                .is_ok_and(|ip| ip.is_loopback());
        if !(url.scheme() == "https" || (url.scheme() == "http" && local)) {
            return Err(Error::Config("HTTPS required outside loopback"));
        }
        if !url.username().is_empty()
            || url.password().is_some()
            || url.query().is_some()
            || url.fragment().is_some()
        {
            return Err(Error::Config(
                "expected an API base URL without credentials, query or fragment",
            ));
        }
        let path = format!("{}/v1/", url.path().trim_end_matches('/'));
        url.set_path(&format!("{path}models"));
        let models = url.clone();
        url.set_path(&format!("{path}systemone"));
        Ok(Self {
            models,
            systemone: url,
            local,
            auth,
            model: c.model,
            long: c.long,
        })
    }
    pub fn prepare(&self, req: &mut Request) -> Result<HeaderMap> {
        let questions = req.body["questions"]
            .as_object()
            .filter(|q| !q.is_empty())
            .ok_or(Error::InvalidRequest(
                "expected a nonempty questions object",
            ))?;
        let assets = req.body["assets"].as_object();
        let names: Vec<_> = assets
            .into_iter()
            .flat_map(|a| a.values())
            .filter_map(|a| a["part"].as_str())
            .collect();
        if !names.iter().all(|n| req.parts.iter().any(|(k, _)| k == n))
            || !req.parts.iter().all(|(k, _)| names.contains(&k.as_str()))
        {
            return Err(Error::InvalidRequest("part names must match assets[].part"));
        }
        let mut headers = HeaderMap::new();
        if assets.is_some() || questions.values().any(|q| q["type"] == "box") {
            headers.insert(
                "typesafe-danger-zone-images",
                HeaderValue::from_static("true"),
            );
        }
        if self.long {
            headers.insert(
                "typesafe-danger-zone-long-context",
                HeaderValue::from_static("true"),
            );
        }
        if req.body.get("model").is_none() {
            req.body["model"] = json!(self.model)
        }
        Ok(headers)
    }
}

impl From<reqwest::Error> for Error {
    fn from(e: reqwest::Error) -> Self {
        if e.is_timeout() {
            Self::Timeout
        } else if e.is_decode() {
            Self::InvalidResponse("invalid JSON")
        } else {
            Self::Transport
        }
    }
}
pub(crate) fn finish(status: StatusCode, body: reqwest::Result<Value>) -> Result<Value> {
    if !status.is_success() {
        // Never echo provider messages or input fields containing private state.
        let body = body.unwrap_or_default();
        let kinds: Vec<_> = body["detail"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|e| e["type"].as_str())
            .filter(|s| {
                !s.is_empty()
                    && s.len() < 64
                    && s.chars().all(|c| c.is_ascii_lowercase() || c == '_')
            })
            .take(5)
            .collect();
        let details = if kinds.is_empty() {
            String::new()
        } else {
            format!(" ({})", kinds.join(", "))
        };
        return Err(Error::Api {
            status: status.as_u16(),
            details,
        });
    }
    Ok(body?)
}
pub(crate) fn models(value: Value) -> Result<Value> {
    if !value["models"].is_array() {
        return Err(Error::InvalidResponse("missing models"));
    }
    Ok(value)
}
