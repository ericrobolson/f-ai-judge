use crate::{Error::InvalidRequest, Result};
use serde_json::{Map, Value, json};
use std::path::PathBuf;
use uuid::Uuid;

/// A single question in a named question map.
pub struct Question(Value);
impl Question {
    pub fn ask(prompt: &str) -> Self {
        Self(json!({"type":"noul","instructions":prompt}))
    }
    pub fn choose(
        prompt: &str,
        labels: impl IntoIterator<Item = impl Into<String>>,
    ) -> Result<Self> {
        let mut criteria = Map::new();
        for label in labels {
            let label = label.into();
            if label.is_empty() || criteria.insert(label, Value::Null).is_some() {
                return Err(InvalidRequest("empty or duplicate label"));
            }
        }
        Self::choice(prompt, criteria)
    }
    pub fn choice(prompt: &str, criteria: Map<String, Value>) -> Result<Self> {
        if !(1..=255).contains(&criteria.len()) || criteria.contains_key("") {
            return Err(InvalidRequest("choose needs 1–255 nonempty options"));
        }
        Ok(Self(
            json!({"type":"choice","instructions":prompt,"criteria":criteria}),
        ))
    }
    pub fn score(prompt: &str, levels: impl IntoIterator<Item = impl Into<Value>>) -> Result<Self> {
        let levels: Vec<Value> = levels.into_iter().map(Into::into).collect();
        if !(2..=10).contains(&levels.len()) {
            return Err(InvalidRequest("score needs 2–10 levels"));
        }
        Ok(Self(
            json!({"type":"score","instructions":prompt,"criteria":levels}),
        ))
    }
    pub fn bounding_box(prompt: &str) -> Self {
        Self(json!({"type":"box","instructions":prompt}))
    }
    pub fn into_json(self) -> Value {
        self.0
    }
}

/// A native System One request with optional file bindings.
#[derive(Clone)]
pub struct Request {
    pub(crate) body: Value,
    pub(crate) parts: Vec<(String, PathBuf)>,
}
impl Request {
    pub fn new(state: impl Into<Value>) -> Self {
        Self {
            body: json!({"state":state.into(),"questions":{}}),
            parts: vec![],
        }
    }
    pub fn ask(prompt: &str, state: impl Into<Value>) -> Self {
        Self::new(state).question("result", Question::ask(prompt))
    }
    /// A repeated name replaces the previous question.
    pub fn question(mut self, name: &str, q: Question) -> Self {
        self.body["questions"][name] = q.0;
        self
    }
    pub fn model(mut self, model: &str) -> Self {
        self.body["model"] = json!(model);
        self
    }
    pub fn from_json(body: Value) -> Result<Self> {
        if body.get("state").is_none() {
            return Err(InvalidRequest("request requires state"));
        }
        if !body["questions"].as_object().is_some_and(|m| !m.is_empty()) {
            return Err(InvalidRequest("expected a nonempty questions object"));
        }
        Ok(Self {
            body,
            parts: vec![],
        })
    }
    pub fn body(&self) -> &Value {
        &self.body
    }
    /// Bind an existing assets[].part reference to a local image.
    pub fn part(mut self, name: impl Into<String>, path: impl Into<PathBuf>) -> Result<Self> {
        let name = name.into();
        if name.is_empty() || name == "request" || self.parts.iter().any(|(n, _)| n == &name) {
            return Err(InvalidRequest("reserved, empty or duplicate part name"));
        }
        self.parts.push((name, path.into()));
        Ok(self)
    }
    /// Attach a batch of images to the state, creating the assets map.
    pub fn images(mut self, paths: impl IntoIterator<Item = impl Into<PathBuf>>) -> Result<Self> {
        if self.body.get("assets").is_some() || !self.parts.is_empty() {
            return Err(InvalidRequest("assets already specified"));
        }
        let mut images = Vec::new();
        for path in paths {
            let id = Uuid::new_v4().to_string();
            self.body["assets"][&id] = json!({"type":"image","part":id});
            images.push(id.clone());
            self.parts.push((id, path.into()));
        }
        if !images.is_empty() {
            let state = self.body["state"].take();
            self.body["state"] = if state == "" && images.len() == 1 {
                json!(images[0])
            } else {
                json!({"content":state,"images":images})
            };
        }
        Ok(self)
    }
}
