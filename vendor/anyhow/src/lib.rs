//! Small, dependency-free subset of `anyhow` used by the offline Lumen-x build.
//!
//! This is intentionally not a general-purpose replacement. It implements the
//! surface used by the migrated Lumen crates: `Result`, `Error`, `Context`,
//! `anyhow!`, `bail!`, and `ensure!`.

use std::error::Error as StdError;
use std::fmt::{self, Debug, Display};

pub type Result<T, E = Error> = std::result::Result<T, E>;

pub struct Error {
    message: String,
    prior: Option<Box<Error>>,
    source: Option<Box<dyn StdError + Send + Sync + 'static>>,
}

impl Error {
    pub fn msg<M>(message: M) -> Self
    where
        M: Display,
    {
        Self {
            message: message.to_string(),
            prior: None,
            source: None,
        }
    }

    pub fn context<C>(self, context: C) -> Self
    where
        C: Display,
    {
        Self {
            message: context.to_string(),
            prior: Some(Box::new(self)),
            source: None,
        }
    }

    pub fn chain(&self) -> Chain<'_> {
        Chain {
            current: self.source.as_deref().map(|error| error as &(dyn StdError + 'static)),
        }
    }
}

impl Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)?;
        if let Some(prior) = self.prior.as_deref() {
            write!(f, ": {prior}")?;
        }
        let mut source: Option<&(dyn StdError + 'static)> = self
            .source
            .as_deref()
            .map(|error| error as &(dyn StdError + 'static));
        while let Some(error) = source {
            f.write_str(": ")?;
            write!(f, "{error}")?;
            source = error.source();
        }
        Ok(())
    }
}

impl Debug for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        Display::fmt(self, f)
    }
}

impl<E> From<E> for Error
where
    E: StdError + Send + Sync + 'static,
{
    fn from(error: E) -> Self {
        Self {
            message: error.to_string(),
            prior: None,
            source: Some(Box::new(error)),
        }
    }
}

pub struct Chain<'a> {
    current: Option<&'a (dyn StdError + 'static)>,
}

impl<'a> Iterator for Chain<'a> {
    type Item = &'a (dyn StdError + 'static);

    fn next(&mut self) -> Option<Self::Item> {
        let current = self.current?;
        self.current = current.source();
        Some(current)
    }
}

pub trait Context<T> {
    fn context<C>(self, context: C) -> Result<T>
    where
        C: Display;

    fn with_context<C, F>(self, f: F) -> Result<T>
    where
        C: Display,
        F: FnOnce() -> C;
}

trait IntoError {
    fn into_error(self) -> Error;
}

impl<E> IntoError for E
where
    E: StdError + Send + Sync + 'static,
{
    fn into_error(self) -> Error {
        Error::from(self)
    }
}

impl IntoError for Error {
    fn into_error(self) -> Error {
        self
    }
}

impl<T, E> Context<T> for Result<T, E>
where
    E: IntoError,
{
    fn context<C>(self, context: C) -> Result<T>
    where
        C: Display,
    {
        self.map_err(|error| error.into_error().context(context))
    }

    fn with_context<C, F>(self, f: F) -> Result<T>
    where
        C: Display,
        F: FnOnce() -> C,
    {
        self.map_err(|error| error.into_error().context(f()))
    }
}

impl<T> Context<T> for Option<T> {
    fn context<C>(self, context: C) -> Result<T>
    where
        C: Display,
    {
        self.ok_or_else(|| Error::msg(context))
    }

    fn with_context<C, F>(self, f: F) -> Result<T>
    where
        C: Display,
        F: FnOnce() -> C,
    {
        self.ok_or_else(|| Error::msg(f()))
    }
}

#[macro_export]
macro_rules! anyhow {
    ($($arg:tt)*) => {
        $crate::Error::msg(format!($($arg)*))
    };
}

#[macro_export]
macro_rules! bail {
    ($($arg:tt)*) => {
        return Err($crate::anyhow!($($arg)*))
    };
}

#[macro_export]
macro_rules! ensure {
    ($condition:expr, $($arg:tt)*) => {
        if !$condition {
            $crate::bail!($($arg)*);
        }
    };
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io;

    #[test]
    fn context_preserves_the_source_chain() {
        let error = io::Error::new(io::ErrorKind::NotFound, "missing")
            .context("open settings");
        assert!(error.to_string().contains("open settings"));
        assert!(error.to_string().contains("missing"));
    }

    #[test]
    fn macros_build_errors() {
        fn fail() -> Result<()> {
            ensure!(false, "bad value {}", 7);
            Ok(())
        }
        assert_eq!(fail().unwrap_err().to_string(), "bad value 7");
    }
}
