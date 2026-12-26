//! Deterministic parser fuzz smoke tests.
//!
//! These feed arbitrary strings (including invalid UTF-8, control bytes, and
//! deeply nested punctuation) to the pure parsers that handle provider and
//! command input. A panic fails the test; a returned error or skipped input is
//! fine. The goal is that malformed input never takes down a sync or a query.

use sivtr_core::history::{parse_history, HistoryShell};
use sivtr_core::record::{WorkRef, WorkRefSelector};
use sivtr_core::session::SessionEvent;

fn next(state: &mut u64) -> u64 {
    // xorshift64*: deterministic across machines, no rand dependency.
    let mut value = *state;
    value ^= value >> 12;
    value ^= value << 25;
    value ^= value >> 27;
    *state = value;
    value.wrapping_mul(0x2545_f491_4f6c_dd1d)
}

fn arbitrary_string(state: &mut u64, max_len: usize) -> String {
    let len = (next(state) as usize) % max_len.max(1);
    let mut bytes = Vec::with_capacity(len);
    for _ in 0..len {
        let roll = next(state) % 10;
        let byte = match roll {
            0..=4 => b'a' + (next(state) % 26) as u8,
            5..=6 => {
                let punctuation = b" /\\:*?\"'<>|[]{}()#;,.!@$%^&-_=+\t\r\n";
                punctuation[(next(state) as usize) % punctuation.len()]
            }
            7 => 0x00,
            8 => (next(state) % 0x80) as u8,
            _ => (next(state) % 0x80 + 0x7f) as u8,
        };
        bytes.push(byte);
    }
    String::from_utf8_lossy(&bytes).into_owned()
}

#[test]
fn arbitrary_input_never_panics_a_parser() {
    let mut state = 0x5eed_1234_abcd_9876;
    for iteration in 0..2_000 {
        let value = arbitrary_string(&mut state, 256);
        let _ = value.parse::<WorkRef>();
        let _ = value.parse::<WorkRefSelector>();
        let _ = sivtr_core::time::parse_timestamp(&value);
        for shell in [
            HistoryShell::Bash,
            HistoryShell::Zsh,
            HistoryShell::Fish,
            HistoryShell::PowerShell,
        ] {
            let entries = parse_history(shell, &value);
            for entry in entries {
                // Imported entries must stay usable by the record builder.
                let _ = entry.render();
            }
        }
        let _ = serde_json::from_str::<SessionEvent>(&value);
        // Exercise the selector boundary specifically: a few iterations use
        // the canonical shape with arbitrary ids.
        if iteration % 10 == 0 {
            let _ = format!("session/{value}/{iteration}").parse::<WorkRef>();
            let _ = format!("{value}/{value}/{iteration}/p{iteration}").parse::<WorkRef>();
        }
    }
}
