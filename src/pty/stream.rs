//! OSC 133 marker parsing and per-command output accumulation.
//!
//! Shell integration emits `OSC 133;C` before a command runs and `OSC 133;D`
//! once it finishes. The proxy forwards every byte to the real terminal
//! untouched and uses those two markers to slice one command's output out of
//! the stream. Markers nest when a shell starts another interactive shell, so
//! output buffers form a stack: the inner block closes first and the outer
//! block keeps the whole terminal output it produced.

/// Cap on captured output. A command that prints without bound (`yes`) would
/// otherwise grow the proxy heap until the OOM killer steps in. This is the
/// total budget across every open nested block.
/// ponytail: keep the first 8 MiB; spill to a file per command if that bites.
const MAX_BLOCK_BYTES: usize = 8 * 1024 * 1024;

/// Cap on the bytes of one OSC payload kept for classification. Extra payload
/// bytes are still consumed up to the BEL/ST terminator but not stored: Fish 4
/// puts the whole command line in `133;C;cmdline_url=...`, so a long command
/// must neither make the parser give up nor grow its heap.
const MAX_OSC_PAYLOAD: usize = 4096;

/// Cap on open blocks so a stream of unmatched `C` markers cannot grow the
/// stack without bound. Real shells nest a handful of levels at most.
pub(crate) const MAX_OPEN_BLOCKS: usize = 64;

use std::collections::VecDeque;

const ESC: u8 = 0x1b;
const BEL: u8 = 0x07;

/// Command line carried by fish's native `133;C;cmdline_url=...` marker.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommandHint {
    /// URL-decoded command line bytes. Kept as bytes because a truncated
    /// payload can end in the middle of a UTF-8 character.
    pub command: Vec<u8>,
    /// True when the OSC payload hit [`MAX_OSC_PAYLOAD`], so `command` is a
    /// prefix of the shell's real command line.
    pub truncated: bool,
}

impl CommandHint {
    /// Whether `command` from the pending metadata is the command this marker
    /// announced.
    pub fn matches(&self, command: &str) -> bool {
        if self.truncated {
            !self.command.is_empty() && command.as_bytes().starts_with(&self.command)
        } else {
            command.as_bytes() == self.command
        }
    }
}

/// What the proxy reacts to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Event {
    /// `OSC 133 ; C [ ; cmdline_url=... ]` — the shell is about to run a command.
    ///
    /// Fish 4 native markers carry the command line; consume it in order with
    /// [`Stream::take_start_hint`] to pair nested blocks with the metadata
    /// queued at their start.
    CommandStart,
    /// `OSC 133 ; D [ ; <exit> ]` — the command finished.
    ///
    /// The block's output travels with the event: a single pty read can hold
    /// several completed commands, and bytes after `D` belong to the prompt,
    /// not to the block that just ended. For nested markers this is the output
    /// of the innermost open block.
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

#[derive(Debug, Default)]
struct OutputBlock {
    bytes: Vec<u8>,
    /// Set once the shared byte budget refused a byte while this block was
    /// open. The block keeps its contiguous prefix and never resumes writing
    /// after space is freed by a nested block closing.
    sealed: bool,
}

/// Incremental OSC 133 parser plus the open command output buffers.
#[derive(Debug, Default)]
pub struct Stream {
    /// One buffer per open `C` marker, outermost first. Bytes inside a block
    /// are copied to every open buffer, so an outer block includes the output
    /// of any nested commands.
    buffers: Vec<OutputBlock>,
    /// Sum of the lengths of all buffers, capped at [`MAX_BLOCK_BYTES`].
    buffered: usize,
    state: State,
    payload: Vec<u8>,
    payload_truncated: bool,
    /// Per-buffer lengths just before the ESC that opened the current OSC.
    /// Used to remove a classified `C`/`D` marker from every open buffer.
    marker_starts: Vec<usize>,
    /// Per-buffer lengths just before an ESC seen inside an OSC payload. If
    /// the next byte is `]`, that ESC begins a fresh OSC and these become the
    /// new marker start positions.
    candidate_starts: Vec<usize>,
    /// Hints for completed `CommandStart` events, in event order.
    start_hints: VecDeque<Option<CommandHint>>,
    /// Start markers ignored because [`MAX_OPEN_BLOCKS`] was already reached.
    /// Their matching `D` markers must be ignored too.
    ignored_starts: usize,
    /// End-marker report tokens, one slot per `CommandEnd` event in order.
    /// Consume with [`Stream::take_end_token`].
    end_tokens: VecDeque<Option<String>>,
}

impl Stream {
    /// Consume the command hint for the next [`Event::CommandStart`] returned
    /// by [`Stream::push`]. Shells without native fish markers return `None`.
    pub fn take_start_hint(&mut self) -> Option<CommandHint> {
        self.start_hints.pop_front().flatten()
    }
    /// Consume the report token carried by the next [`Event::CommandEnd`], in
    /// event order. Shells that emit their own markers return `None`.
    pub fn take_end_token(&mut self) -> Option<String> {
        self.end_tokens.pop_front().flatten()
    }
    /// Feed output bytes; returns the events completed by this chunk.
    ///
    /// A marker split across two reads is fine — the state machine carries over.
    pub fn push(&mut self, bytes: &[u8]) -> Vec<Event> {
        let mut events = Vec::new();
        for &byte in bytes {
            match self.state {
                State::Ground => {
                    if byte == ESC {
                        self.marker_starts.clear();
                        self.marker_starts
                            .extend(self.buffers.iter().map(|buffer| buffer.bytes.len()));
                        self.capture(byte);
                        self.state = State::Esc;
                    } else {
                        self.capture(byte);
                    }
                }
                State::Esc => {
                    self.capture(byte);
                    if byte == b']' {
                        self.state = State::Osc;
                        self.payload.clear();
                        self.payload_truncated = false;
                    } else {
                        self.marker_starts.clear();
                        self.state = State::Ground;
                    }
                }
                State::Osc => {
                    if byte == BEL {
                        self.capture(byte);
                        self.finish(&mut events);
                    } else if byte == ESC {
                        self.candidate_starts.clear();
                        self.candidate_starts
                            .extend(self.buffers.iter().map(|buffer| buffer.bytes.len()));
                        self.capture(byte);
                        self.state = State::OscEsc;
                    } else {
                        self.capture(byte);
                        if self.payload.len() < MAX_OSC_PAYLOAD {
                            self.payload.push(byte);
                        } else if self.payload_truncated || classify(&self.payload, true).is_some()
                        {
                            // Past the cap, keep consuming a long 133 marker
                            // until its terminator so Fish's command line does
                            // not leak into output or truncate the sequence.
                            self.payload_truncated = true;
                        } else {
                            // An overlong non-marker OSC (typically an
                            // unterminated window title) is ordinary output.
                            // Re-enter Ground so a following marker is not
                            // swallowed as more payload.
                            self.marker_starts.clear();
                            self.candidate_starts.clear();
                            self.payload.clear();
                            self.payload_truncated = false;
                            self.state = State::Ground;
                        }
                    }
                }
                State::OscEsc => {
                    if byte == b'\\' {
                        self.capture(byte);
                        self.finish(&mut events);
                    } else if byte == b']' {
                        // A new OSC begins here; the previous one was never
                        // terminated. Treat this ESC as the new marker start.
                        self.marker_starts = std::mem::take(&mut self.candidate_starts);
                        self.capture(byte);
                        self.payload.clear();
                        self.payload_truncated = false;
                        self.state = State::Osc;
                    } else {
                        self.capture(byte);
                        self.candidate_starts.clear();
                        self.state = State::Osc;
                    }
                }
            }
        }
        events
    }

    /// Copy one stream byte into every open block, within the total budget.
    ///
    /// A block that cannot take a byte is sealed: later bytes never append to
    /// it even after a nested block closes and frees budget. New blocks can
    /// use that freed space with their own contiguous prefix.
    fn capture(&mut self, byte: u8) {
        let mut buffered = self.buffered;
        for buffer in &mut self.buffers {
            if buffer.sealed {
                continue;
            }
            if buffered < MAX_BLOCK_BYTES {
                buffer.bytes.push(byte);
                buffered += 1;
            } else {
                buffer.sealed = true;
            }
        }
        self.buffered = buffered;
    }

    /// A marker sequence just ended; classify it and act on the block stack.
    fn finish(&mut self, events: &mut Vec<Event>) {
        self.state = State::Ground;
        let payload = std::mem::take(&mut self.payload);
        let truncated = self.payload_truncated;
        self.payload_truncated = false;
        self.candidate_starts.clear();
        let starts = std::mem::take(&mut self.marker_starts);
        match classify(&payload, truncated) {
            Some(Marker::Start { hint }) => {
                // Everything before `C` (prompt, echoed input) is not output.
                // The marker itself was captured while parsing; remove it from
                // the open outer blocks, then open a fresh inner block.
                self.remove_marker_bytes(&starts);
                if self.buffers.len() < MAX_OPEN_BLOCKS {
                    self.buffers.push(OutputBlock::default());
                    self.start_hints.push_back(hint);
                    events.push(Event::CommandStart);
                } else {
                    // No block was opened, so no event or hint may be emitted;
                    // its matching end marker is ignored below.
                    self.ignored_starts = self.ignored_starts.saturating_add(1);
                }
            }
            Some(Marker::End { exit_code, token }) => {
                // The marker sits at the end of every open buffer; drop it.
                self.remove_marker_bytes(&starts);
                if self.ignored_starts > 0 {
                    self.ignored_starts -= 1;
                    return;
                }
                let output = if let Some(block) = self.buffers.pop() {
                    self.buffered = self.buffered.saturating_sub(block.bytes.len());
                    block.bytes
                } else {
                    Vec::new()
                };
                self.end_tokens.push_back(token);
                events.push(Event::CommandEnd { exit_code, output });
            }
            None => {}
        }
    }

    /// Remove the bytes of a classified marker from every open buffer.
    fn remove_marker_bytes(&mut self, starts: &[usize]) {
        let mut removed = 0;
        for (buffer, start) in self.buffers.iter_mut().zip(starts) {
            if *start < buffer.bytes.len() {
                removed += buffer.bytes.len() - *start;
                buffer.bytes.truncate(*start);
            }
        }
        self.buffered = self.buffered.saturating_sub(removed);
    }
}

enum Marker {
    Start {
        hint: Option<CommandHint>,
    },
    End {
        exit_code: Option<i32>,
        token: Option<String>,
    },
}

/// Recognize `133;C` / `133;D[;<exit>][;sivtr=<token>]`, ignoring any other OSC.
fn classify(payload: &[u8], truncated: bool) -> Option<Marker> {
    let mut fields = payload.split(|byte| *byte == b';');
    if fields.next() != Some(b"133".as_slice()) {
        return None;
    }
    match fields.next()? {
        b"C" => Some(Marker::Start {
            hint: cmdline_hint(fields, truncated),
        }),
        b"D" => {
            let mut exit_code = None;
            let mut token = None;
            for field in fields {
                if let Some(value) = field.strip_prefix(b"sivtr=") {
                    if !truncated && token.is_none() {
                        token = std::str::from_utf8(value)
                            .ok()
                            .filter(|value| !value.is_empty())
                            .map(str::to_string);
                    }
                } else if exit_code.is_none() {
                    exit_code = std::str::from_utf8(field)
                        .ok()
                        .and_then(|code| code.parse().ok());
                }
            }
            Some(Marker::End { exit_code, token })
        }
        _ => None,
    }
}

/// Decode fish's `cmdline_url=` parameter into the command line bytes.
fn cmdline_hint<'a>(
    fields: impl Iterator<Item = &'a [u8]>,
    truncated: bool,
) -> Option<CommandHint> {
    for field in fields {
        if let Some(url) = field.strip_prefix(b"cmdline_url=") {
            return Some(CommandHint {
                command: decode_url(url, truncated),
                truncated,
            });
        }
    }
    None
}

/// Percent-decode a URL-escaped command line. When the payload was truncated,
/// stop at an incomplete `%XX` escape instead of fabricating a byte.
fn decode_url(value: &[u8], truncated: bool) -> Vec<u8> {
    let mut decoded = Vec::with_capacity(value.len());
    let mut index = 0;
    while index < value.len() {
        if value[index] == b'%' {
            if index + 2 < value.len() {
                if let (Some(high), Some(low)) =
                    (hex_digit(value[index + 1]), hex_digit(value[index + 2]))
                {
                    decoded.push(high * 16 + low);
                    index += 3;
                    continue;
                }
            } else if truncated {
                break;
            }
            decoded.push(b'%');
            index += 1;
        } else {
            decoded.push(value[index]);
            index += 1;
        }
    }
    decoded
}

fn hex_digit(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::{
        CommandHint, Event, Stream, BEL, MAX_BLOCK_BYTES, MAX_OPEN_BLOCKS, MAX_OSC_PAYLOAD,
    };
    use sivtr_core::session::SessionEntry;

    fn run(chunks: &[&[u8]]) -> Vec<Event> {
        let mut stream = Stream::default();
        let mut events = Vec::new();
        for chunk in chunks {
            events.extend(stream.push(chunk));
        }
        events
    }

    fn hint(command: &str) -> CommandHint {
        CommandHint {
            command: command.as_bytes().to_vec(),
            truncated: false,
        }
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
        let mut stream = Stream::default();
        let mut events = Vec::new();
        for chunk in [
            b"\x1b]133;C;cmdline_url=echo%20hi\x07".as_slice(),
            b"hi\r\n",
            b"\x1b]133;D;7\x1b\\",
        ] {
            events.extend(stream.push(chunk));
        }
        assert_eq!(events, vec![Event::CommandStart, end(Some(7), b"hi\r\n")]);
        assert_eq!(stream.take_start_hint(), Some(hint("echo hi")));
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

        let mut stream = Stream::default();
        let events = stream.push(&chunk);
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
        assert_eq!(stream.take_start_hint(), Some(hint("echo fish-through")));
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
        assert_eq!(events.len(), 1);
        let start_hint = stream
            .take_start_hint()
            .expect("overlong native C carries a hint");
        assert!(start_hint.truncated);
        assert!(start_hint.command.starts_with(b"echo xxx"));
        let long_command = format!("echo {}", "x".repeat(MAX_OSC_PAYLOAD * 2));
        assert!(start_hint.matches(&long_command));
        assert!(
            stream.payload.len() <= MAX_OSC_PAYLOAD,
            "payload grew to {}",
            stream.payload.len()
        );

        let events = stream.push(b"hi\r\n\x1b]133;D;0\x07");
        assert_eq!(events, vec![end(Some(0), b"hi\r\n")]);
    }

    #[test]
    fn overlong_native_command_start_takes_effect_only_after_terminator() {
        let mut marker = b"\x1b]133;C;cmdline_url=echo%20".to_vec();
        marker.extend(std::iter::repeat_n(b'x', MAX_OSC_PAYLOAD * 2));
        let mut stream = Stream::default();
        let mut events = Vec::new();
        for chunk in marker.chunks(777) {
            events.extend(stream.push(chunk));
        }
        assert!(events.is_empty(), "unterminated C must wait: {events:?}");
        assert!(stream.take_start_hint().is_none());

        let events = stream.push(b"\x1b\\");
        assert_eq!(events, vec![Event::CommandStart]);
        let hint = stream
            .take_start_hint()
            .expect("terminated C carries a hint");
        assert!(hint.truncated);
        assert!(stream.push(b"ok\x1b]133;D;0\x07") == vec![end(Some(0), b"ok")]);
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
        assert_eq!(events.len(), 1);
        let start_hint = stream
            .take_start_hint()
            .expect("split overlong C carries a hint");
        assert!(start_hint.truncated);
        let long_command = format!("echo {}", "x".repeat(MAX_OSC_PAYLOAD * 2));
        assert!(start_hint.matches(&long_command));
        assert!(
            stream.payload.len() <= MAX_OSC_PAYLOAD,
            "payload grew to {}",
            stream.payload.len()
        );

        let events = stream.push(b"ok\x1b]133;D;0\x07");
        assert_eq!(events, vec![end(Some(0), b"ok")]);
    }

    #[test]
    fn overlong_non_marker_osc_resyncs_before_the_next_marker() {
        let mut stream = Stream::default();
        stream.push(b"\x1b]0;");
        // An unterminated non-marker OSC that keeps feeding bytes must not
        // buffer forever; once it is clearly not 133, the parser resynchronizes.
        for _ in 0..64 {
            let events = stream.push(&[b'x'; 1024]);
            assert!(events.is_empty());
        }
        assert!(
            stream.payload.len() <= MAX_OSC_PAYLOAD,
            "payload grew to {}",
            stream.payload.len()
        );

        // A following marker is no longer swallowed as more OSC payload.
        let events = stream.push(b"\x1b]133;C\x1b\\ok\x1b]133;D;0\x1b\\");
        assert_eq!(events, vec![Event::CommandStart, end(Some(0), b"ok")]);
    }

    #[test]
    fn unterminated_overlong_title_does_not_swallow_the_next_end_marker() {
        let mut stream = Stream::default();
        let events = stream.push(b"\x1b]133;C\x07before");
        assert_eq!(events, vec![Event::CommandStart]);
        let mut title = b"\x1b]0;".to_vec();
        title.extend(std::iter::repeat_n(b'x', MAX_OSC_PAYLOAD * 2));
        assert!(stream.push(&title).is_empty());

        let events = stream.push(b"\x1b]133;D;4\x07");
        assert_eq!(events.len(), 1, "{events:?}");
        let Event::CommandEnd { exit_code, output } = &events[0] else {
            panic!("expected command end, got {:?}", events[0]);
        };
        assert_eq!(*exit_code, Some(4));
        assert!(output.starts_with(b"before\x1b]0;"), "{output:?}");
        assert!(!output.windows(8).any(|window| window == b"133;D;4\x07"));
    }

    #[test]
    fn unterminated_short_title_resyncs_at_the_next_osc() {
        let mut stream = Stream::default();
        assert_eq!(
            stream.push(b"\x1b]133;C\x07out\x1b]0;unfinished"),
            vec![Event::CommandStart]
        );
        let events = stream.push(b"\x1b]133;D;2\x07");
        assert_eq!(events, vec![end(Some(2), b"out\x1b]0;unfinished")]);
    }

    #[test]
    fn nested_blocks_pair_output_and_exit_codes() {
        let events = run(&[b"\x1b]133;C;cmdline_url=fish\x07\
            outer-before\
            \x1b]133;C;cmdline_url=echo%20inner\x07\
            inner-out\
            \x1b]133;D;7\x07\
            after-inner\
            \x1b]133;D;0\x07trailing"]);
        assert_eq!(
            events,
            vec![
                Event::CommandStart,
                Event::CommandStart,
                end(Some(7), b"inner-out"),
                end(Some(0), b"outer-beforeinner-outafter-inner"),
            ]
        );
    }

    #[test]
    fn nested_blocks_survive_markers_split_across_reads() {
        let events = run(&[
            b"\x1b]133;C;cmdline_url=fish\x07out",
            b"er\x1b]133",
            b";C;cmdline_url=echo%20in\x07",
            b"in\x1b]13",
            b"3;D;2\x07tail\x1b]133;D;0\x1b\\",
        ]);
        assert_eq!(
            events,
            vec![
                Event::CommandStart,
                Event::CommandStart,
                end(Some(2), b"in"),
                end(Some(0), b"outerintail"),
            ]
        );
    }

    #[test]
    fn extra_end_marker_does_not_consume_open_block_output() {
        let events = run(&[b"\x1b]133;C\x07first\x1b]133;D;0\x07\
              \x1b]133;D;9\x07\
              \x1b]133;C\x07second\x1b]133;D;3\x07"]);
        assert_eq!(
            events,
            vec![
                Event::CommandStart,
                end(Some(0), b"first"),
                end(Some(9), b""),
                Event::CommandStart,
                end(Some(3), b"second"),
            ]
        );
    }

    #[test]
    fn unmatched_start_depth_is_bounded() {
        let mut marker = Vec::new();
        for _ in 0..MAX_OPEN_BLOCKS * 3 {
            marker.extend_from_slice(b"\x1b]133;C\x07");
        }
        marker.extend_from_slice(b"out");
        // Each ignored start has a matching end that must not close a real block.
        for _ in 0..MAX_OPEN_BLOCKS * 2 {
            marker.extend_from_slice(b"\x1b]133;D;9\x07");
        }
        for _ in 0..MAX_OPEN_BLOCKS {
            marker.extend_from_slice(b"\x1b]133;D;0\x07");
        }

        let mut stream = Stream::default();
        let events = stream.push(&marker);
        assert!(stream.buffers.len() <= MAX_OPEN_BLOCKS);
        assert_eq!(
            events
                .iter()
                .filter(|event| matches!(event, Event::CommandStart))
                .count(),
            MAX_OPEN_BLOCKS
        );
        assert_eq!(
            events
                .iter()
                .filter(|event| matches!(event, Event::CommandEnd { .. }))
                .count(),
            MAX_OPEN_BLOCKS
        );
        assert!(events
            .iter()
            .filter_map(|event| match event {
                Event::CommandEnd { exit_code, output } => Some((exit_code, output)),
                Event::CommandStart => None,
            })
            .all(|(exit_code, output)| *exit_code == Some(0) && output == b"out"));
    }

    #[test]
    fn ignored_deep_start_and_end_leave_nested_exit_codes_untouched() {
        let mut stream = Stream::default();
        let mut events = Vec::new();
        for _ in 0..MAX_OPEN_BLOCKS {
            events.extend(stream.push(b"\x1b]133;C\x07"));
        }
        assert_eq!(events.len(), MAX_OPEN_BLOCKS);

        let ignored = stream.push(b"\x1b]133;C\x07out\x1b]133;D;99\x07");
        assert!(
            ignored.is_empty(),
            "ignored depth must not emit start or end: {ignored:?}"
        );

        assert_eq!(
            stream.push(b"\x1b]133;D;64\x07"),
            vec![end(Some(64), b"out")]
        );
        let mut rest = Vec::new();
        for exit in (1..MAX_OPEN_BLOCKS).rev() {
            rest.extend_from_slice(format!("\x1b]133;D;{exit}\x07").as_bytes());
        }
        let ends = stream.push(&rest);
        let codes: Vec<Option<i32>> = ends
            .iter()
            .filter_map(|event| match event {
                Event::CommandEnd { exit_code, .. } => Some(*exit_code),
                Event::CommandStart => None,
            })
            .collect();
        let expected: Vec<Option<i32>> = (1..MAX_OPEN_BLOCKS)
            .rev()
            .map(|exit| Some(exit as i32))
            .collect();
        assert_eq!(codes, expected);
    }

    #[test]
    fn nested_budget_seals_buffers_and_new_blocks_reuse_freed_space() {
        let mut stream = Stream::default();
        stream.push(b"\x1b]133;C\x07");
        stream.push(b"\x1b]133;C\x07");
        let chunk = vec![b'a'; MAX_BLOCK_BYTES / 2 / 32];
        for _ in 0..32 {
            assert!(stream.push(&chunk).is_empty());
        }
        // The shared budget is exhausted; this byte is refused and seals both.
        stream.push(b"b");

        let inner = stream.push(b"\x1b]133;D;1\x07");
        assert_eq!(inner.len(), 1);
        let Event::CommandEnd { output, .. } = &inner[0] else {
            panic!("expected inner end");
        };
        assert_eq!(output.len(), MAX_BLOCK_BYTES / 2);
        assert!(output.iter().all(|&byte| byte == b'a'));

        // A fresh nested block reuses the space the closed block freed.
        stream.push(b"\x1b]133;C\x07");
        let events = stream.push(b"fresh\x1b]133;D;2\x07");
        assert_eq!(events, vec![end(Some(2), b"fresh")]);

        // The outer block stays sealed: later output cannot splice onto its prefix.
        stream.push(b"tail");
        let outer = stream.push(b"\x1b]133;D;0\x07");
        assert_eq!(outer.len(), 1);
        let Event::CommandEnd { output, .. } = &outer[0] else {
            panic!("expected outer end");
        };
        assert_eq!(output.len(), MAX_BLOCK_BYTES / 2);
        assert!(output.iter().all(|&byte| byte == b'a'));
    }
}
