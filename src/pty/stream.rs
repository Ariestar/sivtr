//! OSC 133 marker parsing.
//!
//! Shell integration emits `OSC 133;C` before a command runs and `OSC 133;D`
//! once it finishes. The parser forwards ordinary output bytes and reports the
//! markers in stream order. The recorder owns the open output blocks, so block
//! lifetime, output slicing and metadata pairing all live in one place.

pub(crate) const MAX_OSC_PAYLOAD: usize = 4096;

/// Cap on raw bytes held for an OSC that may turn out to be ordinary output.
/// Longer 133 markers only keep their truncated payload for classification.
const MAX_HELD_OSC: usize = MAX_OSC_PAYLOAD + 16;

use std::borrow::Cow;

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

/// One parsed piece of terminal traffic, in stream order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Event<'a> {
    /// Bytes that belong to terminal output: everything outside a classified
    /// `133;C`/`133;D` marker. Non-marker OSC sequences are ordinary output.
    Output(Cow<'a, [u8]>),
    /// `OSC 133 ; C [ ; cmdline_url=... ]` — the shell is about to run a command.
    /// Fish 4 native markers carry the command line hint.
    CommandStart { hint: Option<CommandHint> },
    /// `OSC 133 ; D [ ; <exit> ] [ ; sivtr=<token> ]` — the command finished.
    CommandEnd {
        exit_code: Option<i32>,
        token: Option<String>,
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

/// Incremental OSC 133 parser.
#[derive(Debug, Default)]
pub struct Stream {
    state: State,
    payload: Vec<u8>,
    payload_truncated: bool,
    /// Raw bytes of the OSC sequence currently being parsed, kept so an
    /// ordinary (non-133) OSC can be emitted unchanged. Bounded so an overlong
    /// Fish command line or broken OSC cannot grow memory without bound.
    held: Vec<u8>,
}

impl Stream {
    /// Feed output bytes; returns the output pieces and markers in order.
    ///
    /// A marker split across two reads is fine — the state machine carries over.
    pub fn push<'a>(&mut self, bytes: &'a [u8]) -> Vec<Event<'a>> {
        let mut events = Vec::new();
        let mut index = 0;
        while index < bytes.len() {
            match self.state {
                State::Ground => {
                    let start = index;
                    while index < bytes.len() && bytes[index] != ESC {
                        index += 1;
                    }
                    if index > start {
                        events.push(Event::Output(Cow::Borrowed(&bytes[start..index])));
                    }
                    if index < bytes.len() {
                        self.held.clear();
                        self.push_held(ESC);
                        self.state = State::Esc;
                        index += 1;
                    }
                }
                State::Esc => {
                    let byte = bytes[index];
                    index += 1;
                    if byte == b']' {
                        self.push_held(byte);
                        self.payload.clear();
                        self.payload_truncated = false;
                        self.state = State::Osc;
                    } else {
                        self.push_held(byte);
                        let held = std::mem::take(&mut self.held);
                        events.push(Event::Output(Cow::Owned(held)));
                        self.state = State::Ground;
                    }
                }
                State::Osc => {
                    let byte = bytes[index];
                    index += 1;
                    if byte == BEL {
                        self.push_held(byte);
                        self.finish_osc(&mut events);
                    } else if byte == ESC {
                        self.state = State::OscEsc;
                    } else {
                        self.push_held(byte);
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
                            // Flush what was held and resynchronize in Ground so
                            // a following marker is not swallowed as payload.
                            let held = std::mem::take(&mut self.held);
                            if !held.is_empty() {
                                events.push(Event::Output(Cow::Owned(held)));
                            }
                            self.payload.clear();
                            self.payload_truncated = false;
                            self.state = State::Ground;
                        }
                    }
                }
                State::OscEsc => {
                    let byte = bytes[index];
                    index += 1;
                    if byte == b'\\' {
                        self.push_held(ESC);
                        self.push_held(byte);
                        self.finish_osc(&mut events);
                    } else if byte == b']' {
                        // A new OSC begins here; the previous one was never
                        // terminated, so its bytes are ordinary output.
                        let held = std::mem::take(&mut self.held);
                        if !held.is_empty() {
                            events.push(Event::Output(Cow::Owned(held)));
                        }
                        self.push_held(ESC);
                        self.push_held(byte);
                        self.payload.clear();
                        self.payload_truncated = false;
                        self.state = State::Osc;
                    } else {
                        self.push_held(ESC);
                        self.push_held(byte);
                        self.state = State::Osc;
                    }
                }
            }
        }
        events
    }

    fn push_held(&mut self, byte: u8) {
        if self.held.len() < MAX_HELD_OSC {
            self.held.push(byte);
        }
    }

    /// A marker sequence just ended; emit the marker or flush it as output.
    fn finish_osc<'a>(&mut self, events: &mut Vec<Event<'a>>) {
        self.state = State::Ground;
        let payload = std::mem::take(&mut self.payload);
        let truncated = self.payload_truncated;
        self.payload_truncated = false;
        let held = std::mem::take(&mut self.held);
        match classify(&payload, truncated) {
            Some(Marker::Start { hint }) => events.push(Event::CommandStart { hint }),
            Some(Marker::End { exit_code, token }) => {
                events.push(Event::CommandEnd { exit_code, token })
            }
            None => {
                if !held.is_empty() {
                    events.push(Event::Output(Cow::Owned(held)));
                }
            }
        }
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
    use super::{CommandHint, Event, Stream, BEL, MAX_OSC_PAYLOAD};
    use sivtr_core::session::SessionEntry;

    #[derive(Debug, Clone, PartialEq, Eq)]
    enum OwnedEvent {
        Output(Vec<u8>),
        Start(Option<CommandHint>),
        End {
            exit_code: Option<i32>,
            token: Option<String>,
        },
    }

    fn own(events: Vec<Event<'_>>) -> Vec<OwnedEvent> {
        events
            .into_iter()
            .map(|event| match event {
                Event::Output(data) => OwnedEvent::Output(data.into_owned()),
                Event::CommandStart { hint } => OwnedEvent::Start(hint),
                Event::CommandEnd { exit_code, token } => OwnedEvent::End { exit_code, token },
            })
            .collect()
    }

    fn run(chunks: &[&[u8]]) -> Vec<OwnedEvent> {
        let mut stream = Stream::default();
        let mut events = Vec::new();
        for chunk in chunks {
            events.extend(own(stream.push(chunk)));
        }
        events
    }

    fn hint(command: &str) -> CommandHint {
        CommandHint {
            command: command.as_bytes().to_vec(),
            truncated: false,
        }
    }

    fn start(hint: Option<CommandHint>) -> OwnedEvent {
        OwnedEvent::Start(hint)
    }

    fn end(exit_code: Option<i32>, token: Option<&str>) -> OwnedEvent {
        OwnedEvent::End {
            exit_code,
            token: token.map(str::to_string),
        }
    }

    /// Reference block accumulator: output bytes go to every open block, and
    /// `D` closes the innermost one.
    fn block_outputs(events: &[OwnedEvent]) -> Vec<(Vec<u8>, Option<i32>, Option<String>)> {
        let mut stack: Vec<Vec<u8>> = Vec::new();
        let mut finished = Vec::new();
        for event in events {
            match event {
                OwnedEvent::Start(_) => stack.push(Vec::new()),
                OwnedEvent::Output(data) => {
                    for block in &mut stack {
                        block.extend_from_slice(data);
                    }
                }
                OwnedEvent::End { exit_code, token } => {
                    let output = stack.pop().unwrap_or_default();
                    finished.push((output, *exit_code, token.clone()));
                }
            }
        }
        finished
    }

    #[test]
    fn slices_output_between_c_and_d() {
        let events = run(&[b"\x1b]133;C\x1b\\ok\x1b]133;D;0\x1b\\"]);
        assert_eq!(
            events,
            vec![
                start(None),
                OwnedEvent::Output(b"ok".to_vec()),
                end(Some(0), None),
            ]
        );
    }

    #[test]
    fn drops_prompt_and_echo_before_c() {
        // Prompt text and the echoed command must not leak into the output.
        let events = run(&[b"repo on main\n\xe2\x9d\xaf ls\x1b]133;C\x1b\\a\x1b]133;D\x1b\\"]);
        assert_eq!(block_outputs(&events), vec![(b"a".to_vec(), None, None)]);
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
            events.extend(own(stream.push(chunk)));
        }
        assert_eq!(
            events,
            vec![
                start(Some(hint("echo hi"))),
                OwnedEvent::Output(b"hi\r\n".to_vec()),
                end(Some(7), None),
            ]
        );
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
        let events = own(stream.push(&chunk));
        assert_eq!(
            block_outputs(&events),
            vec![(
                b"\x1b]0;echo fish-through ~\x07\x1b[m\rfish-through\r\n".to_vec(),
                Some(0),
                None
            )]
        );
        assert_eq!(
            events
                .iter()
                .find(|event| matches!(event, OwnedEvent::Start(_))),
            Some(&start(Some(hint("echo fish-through"))))
        );
        let raw = String::from_utf8(block_outputs(&events).remove(0).0).expect("utf8 output");
        let entry = SessionEntry::new("", "echo fish-through", raw);
        assert_eq!(entry.output, "fish-through");
    }

    #[test]
    fn accepts_bel_terminator_and_missing_exit_code() {
        let events = run(&[b"\x1b]133;C\x07out\x1b]133;D\x07"]);
        assert_eq!(block_outputs(&events), vec![(b"out".to_vec(), None, None)]);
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
            block_outputs(&events),
            vec![(b"partial".to_vec(), Some(130), None)]
        );
    }

    #[test]
    fn keeps_an_osc_title_inside_the_output() {
        // Only 133 is a boundary; other OSC sequences are ordinary output.
        let events = run(&[b"\x1b]133;C\x1b\\\x1b]0;title\x07body\x1b]133;D\x1b\\"]);
        assert_eq!(
            block_outputs(&events)[0].0,
            b"\x1b]0;title\x07body".to_vec()
        );
    }

    #[test]
    fn keeps_csi_colour_sequences() {
        let events = run(&[b"\x1b]133;C\x1b\\\x1b[32mok\x1b[0m\x1b]133;D\x1b\\"]);
        assert_eq!(block_outputs(&events)[0].0, b"\x1b[32mok\x1b[0m".to_vec());
    }

    #[test]
    fn keeps_unicode_output_intact() {
        let events = run(&[
            b"\x1b]133;C\x1b\\",
            "中文 🎨\n".as_bytes(),
            b"\x1b]133;D\x1b\\",
        ]);
        assert_eq!(block_outputs(&events)[0].0, "中文 🎨\n".as_bytes().to_vec());
    }

    #[test]
    fn ignores_prompt_noise_when_no_command_started() {
        // A shell that never emits `C` must record nothing rather than the
        // prompt and echoed input.
        let events = run(&[b"repo on main\n\xe2\x9d\xaf ls\x1b]133;D\x1b\\"]);
        assert_eq!(
            events,
            vec![
                OwnedEvent::Output(b"repo on main\n\xe2\x9d\xaf ls".to_vec()),
                end(None, None),
            ]
        );
        assert_eq!(block_outputs(&events), vec![(Vec::new(), None, None)]);
    }

    #[test]
    fn repeated_commands_reset_the_buffer() {
        let events = run(&[
            b"\x1b]133;C\x1b\\first\x1b]133;D\x1b\\",
            b"\x1b]133;C\x1b\\second\x1b]133;D\x1b\\",
        ]);
        assert_eq!(
            block_outputs(&events),
            vec![
                (b"first".to_vec(), None, None),
                (b"second".to_vec(), None, None),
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
            block_outputs(&events),
            vec![
                (b"one".to_vec(), Some(0), None),
                (b"two".to_vec(), Some(3), None),
            ]
        );
    }

    #[test]
    fn bytes_after_d_are_not_captured_without_another_start() {
        let events = run(&[b"\x1b]133;C\x07out\x1b]133;D;0\x07trailing prompt"]);
        assert_eq!(
            block_outputs(&events),
            vec![(b"out".to_vec(), Some(0), None)]
        );
    }

    #[test]
    fn end_without_start_yields_empty_output() {
        let events = run(&[b"\x1b]133;D;1\x1b\\"]);
        assert_eq!(events, vec![end(Some(1), None)]);
        assert_eq!(block_outputs(&events), vec![(Vec::new(), Some(1), None)]);
    }

    #[test]
    fn ignores_other_osc_codes() {
        let events = run(&[b"\x1b]1338;C\x1b\\\x1b]133;C\x1b\\\x1b]133;D\x1b\\"]);
        assert_eq!(block_outputs(&events), vec![(Vec::new(), None, None)]);
    }

    #[test]
    fn accepts_overlong_native_command_start() {
        // Fish 4 puts the URL-escaped command in the C payload; a long command
        // must still start the block without buffering the whole payload.
        let mut marker = b"\x1b]133;C;cmdline_url=echo%20".to_vec();
        marker.extend(std::iter::repeat_n(b'x', MAX_OSC_PAYLOAD * 2));
        marker.push(BEL);

        let mut stream = Stream::default();
        let events = own(stream.push(&marker));
        assert_eq!(events.len(), 1, "{events:?}");
        let OwnedEvent::Start(Some(start_hint)) = &events[0] else {
            panic!("expected start hint, got {:?}", events[0]);
        };
        assert!(start_hint.truncated);
        assert!(start_hint.command.starts_with(b"echo xxx"));
        let long_command = format!("echo {}", "x".repeat(MAX_OSC_PAYLOAD * 2));
        assert!(start_hint.matches(&long_command));
        assert!(
            stream.payload.len() <= MAX_OSC_PAYLOAD,
            "payload grew to {}",
            stream.payload.len()
        );

        let events = own(stream.push(b"hi\r\n\x1b]133;D;0\x07"));
        assert_eq!(
            events,
            vec![OwnedEvent::Output(b"hi\r\n".to_vec()), end(Some(0), None),]
        );
    }

    #[test]
    fn overlong_native_command_start_takes_effect_only_after_terminator() {
        let mut marker = b"\x1b]133;C;cmdline_url=echo%20".to_vec();
        marker.extend(std::iter::repeat_n(b'x', MAX_OSC_PAYLOAD * 2));
        let mut stream = Stream::default();
        let mut events = Vec::new();
        for chunk in marker.chunks(777) {
            events.extend(own(stream.push(chunk)));
        }
        assert!(events.is_empty(), "unterminated C must wait: {events:?}");

        let events = own(stream.push(b"\x1b\\"));
        assert_eq!(events.len(), 1, "{events:?}");
        let OwnedEvent::Start(Some(start_hint)) = &events[0] else {
            panic!("expected start hint, got {:?}", events[0]);
        };
        assert!(start_hint.truncated);
        let events = own(stream.push(b"ok\x1b]133;D;0\x07"));
        assert_eq!(
            events,
            vec![OwnedEvent::Output(b"ok".to_vec()), end(Some(0), None),]
        );
    }

    #[test]
    fn accepts_overlong_native_command_start_split_across_reads() {
        let mut marker = b"\x1b]133;C;cmdline_url=echo%20".to_vec();
        marker.extend(std::iter::repeat_n(b'x', MAX_OSC_PAYLOAD * 2));
        marker.extend_from_slice(b"\x1b\\");

        let mut stream = Stream::default();
        let mut events = Vec::new();
        for chunk in marker.chunks(777) {
            events.extend(own(stream.push(chunk)));
        }
        assert_eq!(events.len(), 1, "{events:?}");
        let OwnedEvent::Start(Some(start_hint)) = &events[0] else {
            panic!("expected start hint, got {:?}", events[0]);
        };
        assert!(start_hint.truncated);
        let long_command = format!("echo {}", "x".repeat(MAX_OSC_PAYLOAD * 2));
        assert!(start_hint.matches(&long_command));
        assert!(
            stream.payload.len() <= MAX_OSC_PAYLOAD,
            "payload grew to {}",
            stream.payload.len()
        );

        let events = own(stream.push(b"ok\x1b]133;D;0\x07"));
        assert_eq!(
            events,
            vec![OwnedEvent::Output(b"ok".to_vec()), end(Some(0), None),]
        );
    }

    #[test]
    fn overlong_non_marker_osc_resyncs_before_the_next_marker() {
        let mut stream = Stream::default();
        let mut events = Vec::new();
        events.extend(own(stream.push(b"\x1b]0;")));
        // An unterminated non-marker OSC that keeps feeding bytes must not
        // buffer forever; once it is clearly not 133, the parser resynchronizes.
        for _ in 0..64 {
            let pushed = own(stream.push(&[b'x'; 1024]));
            for event in pushed {
                assert!(
                    matches!(event, OwnedEvent::Output(_)),
                    "unexpected marker while parsing title: {event:?}"
                );
                events.push(event);
            }
        }
        assert!(
            stream.payload.len() <= MAX_OSC_PAYLOAD,
            "payload grew to {}",
            stream.payload.len()
        );
        assert!(
            events
                .iter()
                .any(|event| matches!(event, OwnedEvent::Output(_))),
            "overlong title bytes must stay ordinary output"
        );

        // A following marker is no longer swallowed as more OSC payload.
        let pushed = own(stream.push(b"\x1b]133;C\x1b\\ok\x1b]133;D;0\x1b\\"));
        assert_eq!(
            pushed,
            vec![
                start(None),
                OwnedEvent::Output(b"ok".to_vec()),
                end(Some(0), None),
            ]
        );
    }

    #[test]
    fn unterminated_overlong_title_does_not_swallow_the_next_end_marker() {
        let mut stream = Stream::default();
        let mut events = Vec::new();
        events.extend(own(stream.push(b"\x1b]133;C\x07before")));
        let mut title = b"\x1b]0;".to_vec();
        title.extend(std::iter::repeat_n(b'x', MAX_OSC_PAYLOAD * 2));
        events.extend(own(stream.push(&title)));

        events.extend(own(stream.push(b"\x1b]133;D;4\x07")));
        let finished = block_outputs(&events);
        assert_eq!(finished.len(), 1);
        let (output, exit_code, _) = &finished[0];
        assert_eq!(*exit_code, Some(4));
        assert!(output.starts_with(b"before\x1b]0;"), "{output:?}");
        assert!(!output.windows(8).any(|window| window == b"133;D;4\x07"));
    }

    #[test]
    fn unterminated_short_title_resyncs_at_the_next_osc() {
        let mut stream = Stream::default();
        let mut events = own(stream.push(b"\x1b]133;C\x07out\x1b]0;unfinished"));
        events.extend(own(stream.push(b"\x1b]133;D;2\x07")));
        assert_eq!(
            block_outputs(&events),
            vec![(b"out\x1b]0;unfinished".to_vec(), Some(2), None)]
        );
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
            block_outputs(&events),
            vec![
                (b"inner-out".to_vec(), Some(7), None),
                (b"outer-beforeinner-outafter-inner".to_vec(), Some(0), None),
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
            block_outputs(&events),
            vec![
                (b"in".to_vec(), Some(2), None),
                (b"outerintail".to_vec(), Some(0), None),
            ]
        );
    }

    #[test]
    fn extra_end_marker_does_not_consume_open_block_output() {
        let events = run(&[b"\x1b]133;C\x07first\x1b]133;D;0\x07\
              \x1b]133;D;9\x07\
              \x1b]133;C\x07second\x1b]133;D;3\x07"]);
        assert_eq!(
            block_outputs(&events),
            vec![
                (b"first".to_vec(), Some(0), None),
                (Vec::new(), Some(9), None),
                (b"second".to_vec(), Some(3), None),
            ]
        );
    }

    #[test]
    fn parses_report_tokens_from_complete_end_markers() {
        let events = run(&[b"\x1b]133;C\x07ok\x1b]133;D;5;sivtr=abc123\x07"]);
        assert_eq!(
            block_outputs(&events),
            vec![(b"ok".to_vec(), Some(5), Some("abc123".to_string()))]
        );
    }
}
