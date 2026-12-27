//! Talking to the island, shared by the two small programs here.

#[cfg_attr(windows, path = "windows/talk.rs")]
#[cfg_attr(target_os = "macos", path = "mac/talk.rs")]
#[cfg_attr(target_os = "linux", path = "linux/talk.rs")]
mod talk;
pub mod step;
pub use talk::*;

/// Delivers one line to the island, if it is running.
pub fn send(message: &str) {
    open(message);
}

#[cfg(test)]
mod tests {
    #[test]
    fn finds_its_own_parent() {
        assert!(!super::ancestors().is_empty());
    }
}
