// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! An `ssh` step's run: one line for the server's shell, made of a plain word and arguments each quoted whole, so
//! no value is read as anything but an argument. A script goes to the shell as what it reads, never into the line.
//! The server's shell is taken to be a POSIX one (sh, bash, dash, zsh).

use super::{Kept, Local, Ran, SshStep, What};
use crate::apps::Credential;
use crate::run::Effects;
use crate::storage::sftp::command::{self, Asked};

/// `text` as one word of a POSIX shell's line: in single quotes, where nothing is special, a quote of its own
/// written as `'\''`.
pub(crate) fn quoted(text: &str) -> String {
    let plain = !text.is_empty()
        && text.chars().all(|c| {
            c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.' | '/' | ':' | '=' | '+' | ',' | '@')
        });
    if plain {
        return text.to_owned();
    }
    format!("'{}'", text.replace('\'', "'\\''"))
}

/// The server a credential names.
pub(super) fn host(c: &Credential, name: &str) -> Result<String, String> {
    command::host(c, name)
}

/// The line the server's shell reads, and what the command reads.
fn line(step: &SshStep, args: &[String], input: Vec<u8>) -> Result<(String, Vec<u8>), String> {
    let quoted_args = args.iter().map(|a| quoted(a)).collect::<Vec<_>>().join(" ");
    match &step.common.what {
        What::Program(word) => Ok((format!("{word} {quoted_args}").trim_end().to_owned(), input)),
        What::Script { shell, text } => {
            if !input.is_empty() {
                return Err(
                    "input: a script over SSH is what the shell reads, so it takes no input beside it: give values \
                     in args"
                        .to_owned(),
                );
            }
            Ok((
                format!("{shell} -s -- {quoted_args}").trim_end().to_owned(),
                text.clone().into_bytes(),
            ))
        }
    }
}

pub(super) async fn run(
    effects: &dyn Effects,
    local: &Local,
    step: &SshStep,
    args: &[String],
    input: Vec<u8>,
) -> Result<Ran, String> {
    let credential = effects.credential(&step.credential)?;
    let (line, input) = line(step, args, input)?;
    let ran = command::run(
        effects,
        &step.credential,
        &credential,
        Asked {
            line: &line,
            input: &input,
            most: step.common.max_output,
            time: step.common.timeout,
            allow_private: local.allow_private,
            trust_first_use: local.commands.ssh_trust_first_use,
        },
    )
    .await?;
    Ok(Ran {
        exit: ran.exit.map(i64::from),
        signal: ran.signal,
        stdout: Kept {
            bytes: ran.stdout,
            cut: ran.stdout_cut,
        },
        stderr: Kept {
            bytes: ran.stderr,
            cut: ran.stderr_cut,
        },
        ms: 0,
    })
}

#[cfg(test)]
mod tests {
    use super::quoted;

    #[test]
    fn every_argument_is_one_word_of_the_line() {
        assert_eq!(quoted("nginx.service"), "nginx.service");
        assert_eq!(quoted(""), "''");
        assert_eq!(quoted("a b"), "'a b'");
        assert_eq!(quoted("; rm -rf /"), "'; rm -rf /'");
        assert_eq!(quoted("$(reboot)"), "'$(reboot)'");
        assert_eq!(quoted("it's"), "'it'\\''s'");
        assert_eq!(quoted("`id`\n&& x"), "'`id`\n&& x'");
        assert_eq!(quoted("-rf"), "-rf");
    }
}
