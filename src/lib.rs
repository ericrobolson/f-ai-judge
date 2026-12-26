//! Jev System One requests and native async and blocking clients.
//! Enable `async` for `Client` or `sync` for `blocking::Client`.
mod request;
mod response;
pub use request::{Question, Request};
pub use response::{Answer, Response};

#[cfg(any(feature = "async", feature = "sync"))]
mod transport;
#[cfg(any(feature = "async", feature = "sync"))]
pub use transport::Config;
#[cfg(feature = "async")]
mod client;
#[cfg(feature = "async")]
pub use client::Client;
#[cfg(feature = "sync")]
pub mod blocking;

pub type Result<T> = std::result::Result<T, Error>;

#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum Error {
    #[error("set TYPESAFE_API_KEY or JEV_API_KEY")]
    MissingApiKey,
    #[error("invalid configuration: {0}")]
    Config(&'static str),
    #[error("invalid request: {0}")]
    InvalidRequest(&'static str),
    #[error("invalid Jev response: {0}")]
    InvalidResponse(&'static str),
    #[error("Jev HTTP {status}{details}")]
    Api { status: u16, details: String },
    #[error("Jev request timed out")]
    Timeout,
    #[error("Jev request failed")]
    Transport,
    #[error("cannot read image: {0}")]
    Image(#[from] std::io::Error),
}
