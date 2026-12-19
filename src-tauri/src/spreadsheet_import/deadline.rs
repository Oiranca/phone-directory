//! The wall-clock limit of one import parse, checked cooperatively.
//!
//! Parsing is synchronous and cannot be interrupted from outside, so the loops
//! that can run long ask the deadline whether to go on. A file that would take
//! longer than the limit fails with a message instead of freezing the app.

use std::time::{Duration, Instant};

/// Long enough for any real directory export; a file past it is being abused.
pub const PARSE_TIMEOUT: Duration = Duration::from_secs(10);

pub fn timed_out() -> String {
    "No se pudo leer la hoja de cálculo seleccionada. El procesamiento tardó demasiado. Prueba con un archivo más pequeño o conviértelo a CSV.".to_owned()
}

#[derive(Clone, Copy, Debug)]
pub struct Deadline(Instant);

impl Deadline {
    pub fn after(limit: Duration) -> Self {
        Deadline(Instant::now() + limit)
    }

    /// The limit of an import that starts now.
    pub fn for_import() -> Self {
        Self::after(PARSE_TIMEOUT)
    }

    pub fn check(self) -> Result<(), String> {
        if Instant::now() >= self.0 { Err(timed_out()) } else { Ok(()) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_deadline_that_has_passed_fails_with_the_timeout_message() {
        assert_eq!(Deadline::after(Duration::ZERO).check(), Err(timed_out()));
    }

    #[test]
    fn a_deadline_that_has_not_passed_lets_the_work_go_on() {
        assert_eq!(Deadline::after(Duration::from_secs(3600)).check(), Ok(()));
    }
}
