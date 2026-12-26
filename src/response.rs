use crate::{Error::InvalidResponse, Result};
use serde_json::Value;

/// Validated answers plus the complete provider response.
#[derive(Debug)]
pub struct Response {
    raw: Value,
    requested: Vec<String>,
}
impl Response {
    #[cfg(any(feature = "sync", feature = "async"))]
    pub(crate) fn checked(raw: Value, request: &crate::Request) -> Result<Self> {
        let questions = request.body["questions"]
            .as_object()
            .ok_or(crate::Error::InvalidRequest("missing questions"))?;
        for (name, q) in questions {
            validate(q, &raw["answers"][name])?;
        }
        Ok(Self {
            raw,
            requested: questions.keys().cloned().collect(),
        })
    }
    pub fn into_json(self) -> Value {
        self.raw
    }
    pub fn answer(&self, name: &str) -> Result<Answer<'_>> {
        if !self.requested.iter().any(|n| n == name) {
            return Err(InvalidResponse("unrequested answer"));
        }
        self.raw["answers"]
            .get(name)
            .map(Answer)
            .ok_or(InvalidResponse("missing answer"))
    }
}
pub struct Answer<'a>(&'a Value);
impl<'a> Answer<'a> {
    fn field(&self, kind: &str) -> Result<&'a Value> {
        if self.0["type"] != kind {
            return Err(InvalidResponse("wrong answer type"));
        }
        self.0
            .get(kind)
            .ok_or(InvalidResponse("missing answer value"))
    }
    pub fn probability(&self) -> Result<f64> {
        unit(self.field("noul")?)
    }
    pub fn choice(&self) -> Result<&'a str> {
        self.field("choice")?
            .as_str()
            .ok_or(InvalidResponse("missing Jev choice"))
    }
    pub fn score(&self) -> Result<f64> {
        self.field("score")?
            .as_f64()
            .ok_or(InvalidResponse("missing Jev score"))
    }
    pub fn bounding_box(&self) -> Result<&'a Value> {
        self.field("box")
    }
}
fn unit(value: &Value) -> Result<f64> {
    value
        .as_f64()
        .filter(|p| (0.0..=1.0).contains(p))
        .ok_or(InvalidResponse("expected a number between zero and one"))
}
#[cfg(any(feature = "sync", feature = "async"))]
fn validate(question: &Value, value: &Value) -> Result<()> {
    let kind = value["type"]
        .as_str()
        .ok_or(InvalidResponse("missing Jev answer type"))?;
    if question["type"] != kind {
        return Err(InvalidResponse("mismatched Jev answer"));
    }
    let answer = Answer(value);
    match kind {
        "noul" => {
            answer.probability()?;
        }
        "choice" => {
            if question["criteria"].get(answer.choice()?).is_none() {
                return Err(InvalidResponse("unknown Jev choice"));
            }
        }
        "score" => {
            let count = question["criteria"]
                .as_array()
                .ok_or(InvalidResponse("missing score levels"))?
                .len();
            if !(0.0..=count as f64 - 1.0).contains(&answer.score()?) {
                return Err(InvalidResponse("score outside requested levels"));
            }
        }
        "box" => {
            let b = answer.bounding_box()?;
            if unit(&b["left"])? >= unit(&b["right"])? || unit(&b["top"])? >= unit(&b["bottom"])? {
                return Err(InvalidResponse("invalid Jev box"));
            }
        }
        _ => return Ok(()),
    }
    if let Some(confidence) = value.get("confidence") {
        unit(confidence)?;
    }
    Ok(())
}
