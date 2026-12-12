//! Reads a secret from standard input.

use std::io::{self, IsTerminal as _, Read};

use crate::secrets::{SecretText, VALUE_LIMIT};

/// A secret piped in, or typed at a prompt that doesn't show it. The line
/// ending a shell adds isn't part of it.
pub fn read_secret(name: &str) -> Result<SecretText, &'static str> {
    if !io::stdin().is_terminal() {
        return read_value(io::stdin().lock());
    }
    let _hidden = HiddenInput::start().ok_or("Pipe the value in. This terminal would show it")?;
    eprint!("Value for {name} (hidden): ");
    let mut value = String::new();
    let read = io::stdin().read_line(&mut value);
    eprintln!();
    let value = SecretText::new(value);
    read.map_err(|_| NOT_TEXT)?;
    read_value(value.reveal().as_bytes())
}

const NOT_TEXT: &str = "A secret must be UTF-8 text";

fn read_value(input: impl Read) -> Result<SecretText, &'static str> {
    // One byte past the limit and a line ending, so a longer value is
    // refused instead of cut.
    let mut value = Vec::with_capacity(VALUE_LIMIT + 3);
    let read = input.take(VALUE_LIMIT as u64 + 3).read_to_end(&mut value);
    let mut value = String::from_utf8(value).map_err(|_| NOT_TEXT)?;
    if value.ends_with('\n') {
        value.pop();
        if value.ends_with('\r') {
            value.pop();
        }
    }
    let value = SecretText::new(value);
    read.map_err(|_| "Could not read the value from standard input")?;
    if value.reveal().len() > VALUE_LIMIT {
        return Err("A secret can be at most 64 KiB");
    }
    Ok(value)
}

/// Turns the terminal's echo off until it is dropped.
#[cfg(windows)]
struct HiddenInput(windows_sys::Win32::System::Console::CONSOLE_MODE);

#[cfg(windows)]
impl HiddenInput {
    fn start() -> Option<Self> {
        use windows_sys::Win32::System::Console::{
            ENABLE_ECHO_INPUT, GetConsoleMode, GetStdHandle, STD_INPUT_HANDLE, SetConsoleMode,
        };
        let mut mode = 0;
        // SAFETY: the handle is this process's own standard input, and
        // `mode` outlives the call that writes it.
        let hidden = unsafe {
            let input = GetStdHandle(STD_INPUT_HANDLE);
            GetConsoleMode(input, &raw mut mode) != 0
                && SetConsoleMode(input, mode & !ENABLE_ECHO_INPUT) != 0
        };
        hidden.then_some(Self(mode))
    }
}

#[cfg(windows)]
impl Drop for HiddenInput {
    fn drop(&mut self) {
        use windows_sys::Win32::System::Console::{GetStdHandle, STD_INPUT_HANDLE, SetConsoleMode};
        // SAFETY: the handle is this process's own standard input.
        unsafe {
            SetConsoleMode(GetStdHandle(STD_INPUT_HANDLE), self.0);
        }
    }
}

#[cfg(not(windows))]
struct HiddenInput;

#[cfg(not(windows))]
impl HiddenInput {
    fn start() -> Option<Self> {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(input: &[u8]) -> Result<String, &'static str> {
        read_value(input).map(|value| value.reveal().to_owned())
    }

    #[test]
    fn a_piped_value_loses_one_line_ending_only() {
        for (input, value) in [
            ("hunter 22", "hunter 22"),
            ("hunter 22\n", "hunter 22"),
            ("hunter 22\r\n", "hunter 22"),
            (" spaced \n\n", " spaced \n"),
        ] {
            assert_eq!(read(input.as_bytes()).as_deref(), Ok(value));
        }
    }

    #[test]
    fn a_long_or_binary_value_is_refused_without_quoting_it() {
        let longest = "x".repeat(VALUE_LIMIT);
        assert_eq!(read(format!("{longest}\r\n").as_bytes()), Ok(longest));
        assert_eq!(
            read("x".repeat(VALUE_LIMIT + 1).as_bytes()),
            Err("A secret can be at most 64 KiB")
        );
        assert_eq!(read(b"hunter\xff22"), Err(NOT_TEXT));
    }
}
