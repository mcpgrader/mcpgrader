use std::time::Duration;

/// Why a probe failed outright. Problems that still leave a usable snapshot go
/// in `Snapshot::errors` instead.
#[derive(Debug, thiserror::Error)]
pub enum ProbeError {
    #[error("no command given")]
    EmptyCommand,

    #[error("could not start `{command}`: {source}")]
    Spawn {
        command: String,
        // `#[source]` lets error reporters walk the cause chain.
        #[source]
        source: std::io::Error,
    },

    /// Names the header only: its value is a secret.
    #[error("invalid HTTP header `{0}`")]
    InvalidHeader(String),

    /// Does not repeat the URL: it can carry a token.
    #[error("invalid URL")]
    InvalidUrl,

    #[error("could not connect to the server: {0}")]
    Connect(String),

    #[error("server did not answer within the {0:?} connect timeout")]
    ConnectTimeout(Duration),

    #[error("probe did not finish within the {0:?} overall timeout")]
    TotalTimeout(Duration),

    #[error("could not listen for shutdown signals: {0}")]
    Signals(#[source] std::io::Error),

    /// Ctrl-C or SIGTERM arrived. The server has already been shut down.
    #[error("interrupted")]
    Interrupted,
}
