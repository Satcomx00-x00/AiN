/// Every feature's error, worded for the user.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error(transparent)]
    Io(#[from] std::io::Error),
    #[error("not supported on this platform")]
    Unsupported,
    #[error("background worker stopped")]
    WorkerGone,
    /// A feature-specific failure, already worded for the user.
    #[error("{0}")]
    Message(String),
}

impl Error {
    pub fn msg(message: impl Into<String>) -> Self {
        Self::Message(message.into())
    }
}

pub type Res<T> = Result<T, Error>;
