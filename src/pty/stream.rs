//! OSC 133 marker parsing and per-command output accumulation.
//!
//! Shell integration emits `OSC 133;C` before a command runs and `OSC 133;D`
//! once it finishes. The proxy forwards every byte to the real terminal
//! untouched and uses those two markers to slice one command's output out of
//! the stream.

/// Cap on one command's captured output. A command that prints without bound
/// (`yes`) would otherwise grow the proxy heap until the OOM killer steps in.
/// ponytail: keep the first 8 MiB; spill to a file per command if that bites.
const MAX_BLOCK_BYTES: usize = 8 * 1024 * 1024;

/// Cap on the bytes of one OSC payload kept for classification. Extra payload
/// bytes are still consumed up to the BEL/ST terminator but not stored: Fish 4
/// puts the whole command line in `133;C;cmdline_url=...`, so a long command
/// must neither make the parser give up nor grow its heap.
const MAX_OSC_PAYLOAD: usize = 4096;

const ESC: u8 = 0x1b;
const BEL: u8 = 0x07;

/// What the proxy reacts to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Event {
    /// `OSC 133 ; C` — the shell is about to run a command.
    CommandStart,
    /// `OSC 133 ; D [ ; <exit> ]` — the command finished.
    ///
    /// The block's output travels with the event: a single pty read can hold
    /// several completed commands, and bytes after `D` belong to the prompt,
    /// not to the block that just ended.
    CommandEnd {
        exit_code: Option<i32>,
        output: Vec<u8>,
    },
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
enum State {
    #[default]
    Ground,
    /// Saw a bare `ESC`; only `]` makes it an OSC we care about.
    Esc,
    Osc,
    /// Saw `ESC` inside an OSC payload — either the start of `ST` or payload.
    OscEsc,
}

/// Incremental OSC 133 parser plus the current command's output buffer.
#[derive(Debug, Default)]
pub struct Stream {
    buf: Vec<u8>,
    state: State,
    payload: Vec<u8>,
    /// Offset where the marker currently being parsed started.
    seq_start: usize,
    /// Whether a `C` marker has opened a block. Bytes outside a block are the
    /// prompt and the echoed input line, which must never be recorded — a shell
    /// that never emits `C` must produce empty output, not prompt noise.
    in_command: bool,
}

impl Stream {
    /// Feed output bytes; returns the events completed by this chunk.
    ///
    /// A marker split across two reads is fine — the state machine carries over.
    pub fn push(&mut self, bytes: &[u8]) -> Vec<Event> {
        let mut events = Vec::new();
        for &byte in bytes {
            let pos = self.buf.len();
            if self.in_command && self.buf.len() < MAX_BLOCK_BYTES {
                self.buf.push(byte);
            }

            match self.state {
                State::Ground => {
                    if byte == ESC {
                        self.state = State::Esc;
                        self.seq_start = pos;
                    }
                }
                State::Esc => {
                    if byte == b']' {
                        self.state = State::Osc;
                        self.payload.clear();
                    } else {
                        self.state = State::Ground;
                    }
                }
                State::Osc => {
                    if byte == BEL {
                        self.finish(&mut events);
                    } else if byte == ESC {
                        self.state = State::OscEsc;
                    } else if self.payload.len() < MAX_OSC_PAYLOAD {
                        self.payload.push(byte);
                    }
                    // Past the cap, keep consuming until the terminator so a
                    // long payload neither truncates the sequence nor leaks
                    // its tail into the captured output.
                }
                State::OscEsc => {
                    if byte == b'\\' {
                        self.finish(&mut events);
                    } else {
                        // Not a terminator after all; the ESC belonged to the
                        // payload. Drop it — only 133 params are ever read.
                        self.state = State::Osc;
                    }
                }
            }
        }
        events
    }

    /// A marker sequence just ended; classify it and act on the block state.
    fn finish(&mut self, events: &mut Vec<Event>) {
        self.state = State::Ground;
        let payload = std::mem::take(&mut self.payload);
        match classify(&payload) {
            Some(Marker::Start) => {
                // Everything before `C` (prompt, echoed input) is not output.
                self.buf.clear();
                self.in_command = true;
                events.push(Event::CommandStart);
            }
            Some(Marker::End(exit_code)) => {
                // The marker sits at the end of the buffer; drop it. The block
                // closes here, so bytes later in this same chunk are prompt
                // decoration or the next command, never this command's output.
                if self.in_command {
                    self.buf.truncate(self.seq_start);
                }
                let output = std::mem::take(&mut self.buf);
                self.in_command = false;
                events.push(Event::CommandEnd { exit_code, output });
            }
            None => {}
        }
    }
}

enum Marker {
    Start,
    End(Option<i32>),
}

/// Recognize `133;C` / `133;D[;<exit>]`, ignoring any other OSC.
fn classify(payload: &[u8]) -> Option<Marker> {
    let mut fields = payload.split(|byte| *byte == b';');
    if fields.next() != Some(b"133".as_slice()) {
        return None;
    }
    match fields.next()? {
        b"C" => Some(Marker::Start),
        b"D" => {
            Some(Marker::End(fields.next().and_then(|code| {
                std::str::from_utf8(code).ok()?.parse().ok()
            })))
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::{Event, Stream, BEL, MAX_OSC_PAYLOAD};
    use sivtr_core::session::SessionEntry;

    fn run(chunks: &[&[u8]]) -> Vec<Event> {
        let mut stream = Stream::default();
        let mut events = Vec::new();
        for chunk in chunks {
            events.extend(stream.push(chunk));
        }
        events
    }

    fn end(exit_code: Option<i32>, output: &[u8]) -> Event {
        Event::CommandEnd {
            exit_code,
            output: output.to_vec(),
        }
    }

    fn last_output(events: &[Event]) -> Vec<u8> {
        events
            .iter()
            .rev()
            .find_map(|event| match event {
                Event::CommandEnd { output, .. } => Some(output.clone()),
                Event::CommandStart => None,
            })
            .unwrap_or_default()
    }

    #[test]
    fn slices_output_between_c_and_d() {
        let events = run(&[b"\x1b]133;C\x1b\\ok\x1b]133;D;0\x1b\\"]);
        assert_eq!(events, vec![Event::CommandStart, end(Some(0), b"ok")]);
    }

    #[test]
    fn drops_prompt_and_echo_before_c() {
        // Prompt text and the echoed command must not leak into the output.
        let events = run(&[b"repo on main\n\xe2\x9d\xaf ls\x1b]133;C\x1b\\a\x1b]133;D\x1b\\"]);
        assert_eq!(last_output(&events), b"a");
    }

    #[test]
    fn accepts_fish_native_markers_with_parameters() {
        let events = run(&[
            b"\x1b]133;C;cmdline_url=echo%20hi\x07",
            b"hi\r\n",
            b"\x1b]133;D;7\x1b\\",
        ]);
        assert_eq!(events, vec![Event::CommandStart, end(Some(7), b"hi\r\n")]);
    }

    #[test]
    fn fish_prompt_decoration_after_d_is_not_captured() {
        // The real Fish 4.2.1 byte order for a command: C, its own title OSC,
        // output, D, then the cursor show and the PROMPT_SP decoration (⏎ plus
        // padding) before the next prompt. A pty read can carry all of it.
        let mut chunk = Vec::new();
        chunk.extend_from_slice(b"\x1b]133;A;click_events=1\x07prompt> ");
        chunk.extend_from_slice(b"\x1b]133;C;cmdline_url=echo%20fish-through\x07");
        chunk.extend_from_slice(b"\x1b]0;echo fish-through ~\x07\x1b[m\rfish-through\r\n");
        chunk.extend_from_slice(b"\x1b]133;D;0\x07\x1b[?25h\x1b[2m\xe2\x8f\x8e\x1b[m");
        chunk.extend_from_slice(&[b' '; 79]);
        chunk.extend_from_slice(b"\r\xe2\x8f\x8e \r\x1b[K\x1b]0;~\x07\x1b]133;A\x07prompt> ");

        let events = run(&[&chunk]);
        assert_eq!(
            events,
            vec![
                Event::CommandStart,
                end(
                    Some(0),
                    b"\x1b]0;echo fish-through ~\x07\x1b[m\rfish-through\r\n"
                ),
            ]
        );
        let raw = String::from_utf8(last_output(&events)).expect("utf8 output");
        let entry = SessionEntry::new("", "echo fish-through", raw);
        assert_eq!(entry.output, "fish-through");
    }

    #[test]
    fn accepts_bel_terminator_and_missing_exit_code() {
        let events = run(&[b"\x1b]133;C\x07out\x1b]133;D\x07"]);
        assert_eq!(events, vec![Event::CommandStart, end(None, b"out")]);
    }

    #[test]
    fn survives_markers_split_across_reads() {
        let events = run(&[
            b"\x1b]13",
            b"3;C\x1b",
            b"\\partial",
            b"\x1b]133;D;13",
            b"0\x1b\\",
        ]);
        assert_eq!(
            events,
            vec![Event::CommandStart, end(Some(130), b"partial")]
        );
    }

    #[test]
    fn keeps_an_osc_title_inside_the_output() {
        // Only 133 is a boundary; other OSC sequences are ordinary output.
        let events = run(&[b"\x1b]133;C\x1b\\\x1b]0;title\x07body\x1b]133;D\x1b\\"]);
        assert_eq!(last_output(&events), b"\x1b]0;title\x07body");
    }

    #[test]
    fn keeps_csi_colour_sequences() {
        let events = run(&[b"\x1b]133;C\x1b\\\x1b[32mok\x1b[0m\x1b]133;D\x1b\\"]);
        assert_eq!(last_output(&events), b"\x1b[32mok\x1b[0m");
    }

    #[test]
    fn keeps_unicode_output_intact() {
        let events = run(&[
            b"\x1b]133;C\x1b\\",
            "中文 🎨\n".as_bytes(),
            b"\x1b]133;D\x1b\\",
        ]);
        assert_eq!(last_output(&events), "中文 🎨\n".as_bytes());
    }

    #[test]
    fn ignores_prompt_noise_when_no_command_started() {
        // A shell that never emits `C` must record nothing rather than the
        // prompt and echoed input.
        let events = run(&[b"repo on main\n\xe2\x9d\xaf ls\x1b]133;D\x1b\\"]);
        assert_eq!(events, vec![end(None, b"")]);
    }

    #[test]
    fn repeated_commands_reset_the_buffer() {
        let events = run(&[
            b"\x1b]133;C\x1b\\first\x1b]133;D\x1b\\",
            b"\x1b]133;C\x1b\\second\x1b]133;D\x1b\\",
        ]);
        assert_eq!(
            events,
            vec![
                Event::CommandStart,
                end(None, b"first"),
                Event::CommandStart,
                end(None, b"second"),
            ]
        );
    }

    #[test]
    fn multiple_commands_in_one_chunk_keep_their_own_output() {
        // Bytes between D and the next C are prompt/prompt decoration, and each
        // block's output stays attached to its own event.
        let events = run(&[
            b"\x1b]133;C\x07one\x1b]133;D;0\x07prompt\x1b]133;C\x07two\x1b]133;D;3\x07after",
        ]);
        assert_eq!(
            events,
            vec![
                Event::CommandStart,
                end(Some(0), b"one"),
                Event::CommandStart,
                end(Some(3), b"two"),
            ]
        );
    }

    #[test]
    fn bytes_after_d_are_not_captured_without_another_start() {
        let events = run(&[b"\x1b]133;C\x07out\x1b]133;D;0\x07trailing prompt"]);
        assert_eq!(events, vec![Event::CommandStart, end(Some(0), b"out")]);
    }

    #[test]
    fn end_without_start_yields_empty_output() {
        let events = run(&[b"\x1b]133;D;1\x1b\\"]);
        assert_eq!(events, vec![end(Some(1), b"")]);
    }

    #[test]
    fn ignores_other_osc_codes() {
        let events = run(&[b"\x1b]1338;C\x1b\\\x1b]133;C\x1b\\\x1b]133;D\x1b\\"]);
        assert_eq!(events, vec![Event::CommandStart, end(None, b"")]);
    }

    #[test]
    fn accepts_overlong_native_command_start() {
        // Fish 4 puts the URL-escaped command in the C payload; a long command
        // must still start the block without buffering the whole payload.
        let mut marker = b"\x1b]133;C;cmdline_url=echo%20".to_vec();
        marker.extend(std::iter::repeat_n(b'x', MAX_OSC_PAYLOAD * 2));
        marker.push(BEL);

        let mut stream = Stream::default();
        let events = stream.push(&marker);
        assert_eq!(events, vec![Event::CommandStart]);
        assert!(
            stream.payload.len() <= MAX_OSC_PAYLOAD,
            "payload grew to {}",
            stream.payload.len()
        );

        let events = stream.push(b"hi\r\n\x1b]133;D;0\x07");
        assert_eq!(events, vec![end(Some(0), b"hi\r\n")]);
    }

    #[test]
    fn accepts_overlong_native_command_start_split_across_reads() {
        let mut marker = b"\x1b]133;C;cmdline_url=echo%20".to_vec();
        marker.extend(std::iter::repeat_n(b'x', MAX_OSC_PAYLOAD * 2));
        marker.extend_from_slice(b"\x1b\\");

        let mut stream = Stream::default();
        let mut events = Vec::new();
        for chunk in marker.chunks(777) {
            events.extend(stream.push(chunk));
        }
        assert_eq!(events, vec![Event::CommandStart]);
        assert!(
            stream.payload.len() <= MAX_OSC_PAYLOAD,
            "payload grew to {}",
            stream.payload.len()
        );

        let events = stream.push(b"ok\x1b]133;D;0\x07");
        assert_eq!(events, vec![end(Some(0), b"ok")]);
    }

    #[test]
    fn overlong_osc_payload_stays_bounded_and_waits_for_terminator() {
        let mut stream = Stream::default();
        stream.push(b"\x1b]0;");
        // An unterminated OSC that keeps feeding bytes must not buffer forever,
        // and marker lookalikes inside it stay part of the payload.
        for _ in 0..64 {
            let events = stream.push(&[b'x'; 1024]);
            assert!(events.is_empty());
        }
        assert!(
            stream.payload.len() <= MAX_OSC_PAYLOAD,
            "payload grew to {}",
            stream.payload.len()
        );

        // The payload ends here; an embedded `133;C` does not start a block.
        let events = stream.push(b"\x1b]133;C\x07");
        assert!(events.is_empty());

        // The parser recovers, so a later real marker still lands.
        let events = stream.push(b"\x1b]133;C\x1b\\ok\x1b]133;D;0\x1b\\");
        assert_eq!(events, vec![Event::CommandStart, end(Some(0), b"ok")]);
    }
}
