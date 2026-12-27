use std::fmt;

/// Exit codes defined by the CLI contract.
pub const EXIT_OK: i32 = 0;
pub const EXIT_FAILURE: i32 = 1;
pub const EXIT_USAGE: i32 = 2;
pub const EXIT_SKIPPED: i32 = 3;

/// Application error carrying the CLI class, message and exit code.
#[derive(Debug, Clone)]
pub struct AppError {
    pub class: String,
    pub message: String,
    pub exit_code: i32,
}

impl AppError {
    pub fn usage(message: impl Into<String>) -> Self {
        Self {
            class: "usage".into(),
            message: message.into(),
            exit_code: EXIT_USAGE,
        }
    }

    pub fn runtime(class: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            class: class.into(),
            message: message.into(),
            exit_code: EXIT_FAILURE,
        }
    }

    pub fn config(message: impl Into<String>) -> Self {
        Self::usage(message)
    }

    pub fn with_exit(mut self, exit_code: i32) -> Self {
        self.exit_code = exit_code;
        self
    }
}

impl fmt::Display for AppError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.message)
    }
}

impl std::error::Error for AppError {}

impl From<std::io::Error> for AppError {
    fn from(e: std::io::Error) -> Self {
        Self::runtime("io", e.to_string())
    }
}

impl From<serde_json::Error> for AppError {
    fn from(e: serde_json::Error) -> Self {
        Self::runtime("json", e.to_string())
    }
}

impl From<toml::de::Error> for AppError {
    fn from(e: toml::de::Error) -> Self {
        Self::config(format!("invalid configuration: {e}"))
    }
}

impl From<toml::ser::Error> for AppError {
    fn from(e: toml::ser::Error) -> Self {
        Self::runtime("config", e.to_string())
    }
}

pub type AppResult<T> = Result<T, AppError>;
