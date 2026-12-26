use crate::{
    Config, Error, Request, Response, Result,
    transport::{Endpoint, finish, models},
};
use reqwest::{
    Client as Http,
    multipart::{Form, Part},
    redirect::Policy,
};
use serde_json::Value;
use tokio::fs::File;

/// Reusable HTTP client. Clones share the connection pool.
#[derive(Clone)]
pub struct Client {
    http: Http,
    endpoint: Endpoint,
}
impl Client {
    pub fn from_env() -> Result<Self> {
        Self::new(Config::from_env()?)
    }
    pub fn new(config: Config) -> Result<Self> {
        let timeout = config.timeout;
        let endpoint = Endpoint::new(config)?;
        let mut builder = Http::builder()
            .timeout(timeout)
            .retry(reqwest::retry::never())
            .redirect(Policy::none())
            .default_headers(endpoint.auth.clone());
        if endpoint.local {
            builder = builder.no_proxy()
        }
        Ok(Self {
            http: builder.build()?,
            endpoint,
        })
    }
    pub async fn models(&self) -> Result<Value> {
        let response = self.http.get(self.endpoint.models.clone()).send().await?;
        models(finish(response.status(), response.json().await)?)
    }
    pub async fn execute_json(&self, body: Value) -> Result<Value> {
        Ok(self.execute(Request::from_json(body)?).await?.into_json())
    }
    pub async fn execute(&self, mut request: Request) -> Result<Response> {
        let headers = self.endpoint.prepare(&mut request)?;
        let post = self
            .http
            .post(self.endpoint.systemone.clone())
            .headers(headers);
        let post = if request.parts.is_empty() {
            post.json(&request.body)
        } else {
            let json = Part::text(request.body.to_string()).mime_str("application/json")?;
            let mut form = Form::new().part("request", json);
            for (name, path) in &request.parts {
                // Opening a named pipe can block before the HTTP timeout starts.
                if !tokio::fs::metadata(path).await?.is_file() {
                    return Err(Error::InvalidRequest("image must be a regular file"));
                }
                let file = File::open(path).await?;
                let metadata = file.metadata().await?;
                if !metadata.is_file() {
                    return Err(Error::InvalidRequest("image must be a regular file"));
                }
                let part = Part::stream_with_length(file, metadata.len())
                    .file_name("image")
                    .mime_str("application/octet-stream")?;
                form = form.part(name.clone(), part);
            }
            post.multipart(form)
        };
        let response = post.send().await?;
        Response::checked(finish(response.status(), response.json().await)?, &request)
    }
}
