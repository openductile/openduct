// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! A command whose reader went away: `openduct workflow check orders.yaml | head -1`, once `head` has its line.
//!
//! Every command writes its answer with `println!`, which panics when what it writes to is closed - and a panic says
//! so at length and ends the program with the status of a fault in it (101). A closed pipe is no fault: whoever was
//! reading has what they wanted. So such a panic ends the program quietly, with the status a shell reports for a
//! program a closed pipe stopped ([`STATUS`]) - for every command at once, whichever line it was writing. Any other
//! panic, and any other failure to write (a full disk, say), is reported as before.

/// 128 + 13: what a shell reports for a program stopped by a closed pipe.
const STATUS: i32 = 141;

/// How the system says a pipe is closed, in the text of the error `println!` panics with.
#[cfg(unix)]
const CLOSED: &[&str] = &["(os error 32)"]; // EPIPE
#[cfg(windows)]
const CLOSED: &[&str] = &["(os error 109)", "(os error 232)"]; // ERROR_BROKEN_PIPE, ERROR_NO_DATA
#[cfg(not(any(unix, windows)))]
const CLOSED: &[&str] = &[];

/// Whether a panic's message is `println!`'s (or `eprintln!`'s) for a closed pipe.
fn closed(message: &str) -> bool {
    (message.starts_with("failed printing to stdout") || message.starts_with("failed printing to stderr"))
        && CLOSED.iter().any(|said| message.contains(said))
}

/// From here on, writing to a closed pipe ends the program quietly.
pub(crate) fn end_quietly() {
    let report = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |panic| {
        let payload = panic.payload();
        let message = payload
            .downcast_ref::<String>()
            .map(String::as_str)
            .or_else(|| payload.downcast_ref::<&str>().copied())
            .unwrap_or_default();
        if closed(message) {
            std::process::exit(STATUS);
        }
        report(panic);
    }));
}

#[cfg(test)]
mod tests {
    use super::closed;

    #[test]
    #[cfg(unix)]
    fn only_a_closed_pipe_is_told_from_other_failures() {
        assert!(closed("failed printing to stdout: Broken pipe (os error 32)"));
        assert!(closed("failed printing to stderr: Broken pipe (os error 32)"));
        // A full disk is a failure to report; another panic is a fault.
        assert!(!closed(
            "failed printing to stdout: No space left on device (os error 28)"
        ));
        assert!(!closed("index out of bounds: the len is 3 but the index is 32"));
        assert!(!closed("Broken pipe (os error 32)"));
        assert!(!closed(""));
    }
}
