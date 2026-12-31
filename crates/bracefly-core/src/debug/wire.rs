//! How the messages of the Debug Adapter Protocol lie in a stream of bytes:
//! each with a head that tells its length, as in HTTP.

use crate::json::Json;

/// The field of the head that counts, and what ends the head.
const LENGTH: &[u8] = b"content-length:";
const END: &[u8] = b"\r\n\r\n";
/// The longest message that is one. What tells of a longer one is no head.
const LONGEST: usize = 256 << 20;
/// How much of what is no message is kept, in which the start of a head can
/// lie.
const KEPT: usize = 4096;

/// `message` as it goes over the wire.
pub(crate) fn encode(message: &Json) -> Vec<u8> {
    let body = message.to_string();
    let mut bytes = format!("Content-Length: {}\r\n\r\n", body.len()).into_bytes();
    bytes.extend_from_slice(body.as_bytes());
    bytes
}

/// Takes the messages out of a stream that comes in pieces. What stands
/// between them, as when a shell greets before the debugger begins, is passed.
#[derive(Debug, Default)]
pub(crate) struct Decoder {
    /// What has come and is no whole message yet.
    bytes: Vec<u8>,
}

impl Decoder {
    /// Takes `bytes` in and returns the messages that are whole now.
    pub(crate) fn feed(&mut self, bytes: &[u8]) -> Vec<Json> {
        self.bytes.extend_from_slice(bytes);
        let mut messages = Vec::new();
        let mut from = 0;
        while let Some((start, length)) = head(&self.bytes[from..]) {
            let start = from + start;
            let Some(body) = self.bytes.get(start..start + length) else {
                self.bytes.drain(..from);
                return messages;
            };
            let body = std::str::from_utf8(body).ok();
            messages.extend(body.and_then(Json::read));
            from = start + length;
        }
        self.bytes.drain(..from);
        let over = self.bytes.len().saturating_sub(KEPT);
        self.bytes.drain(..over);
        messages
    }
}

/// Where the body of the next message begins in `bytes`, and how long it is;
/// `None` when no whole head has come.
fn head(bytes: &[u8]) -> Option<(usize, usize)> {
    /// The most signs of the number, with the blanks around it.
    const DIGITS: usize = 40;
    let mut from = 0;
    // The end of the head that was looked for last: many fields can stand before one.
    let mut end = 0;
    loop {
        let found = bytes[from..].windows(LENGTH.len());
        let field = from + { found }.position(|part| part.eq_ignore_ascii_case(LENGTH))?;
        let number = field + LENGTH.len();
        if end < number {
            let mut ends = bytes[number..].windows(END.len());
            end = number + ends.position(|part| part == END)?;
        }
        let digits = &bytes[number..end.min(number + DIGITS)];
        let digits = digits.split(|byte| *byte == b'\r').next();
        let digits = digits.and_then(|digits| std::str::from_utf8(digits).ok());
        let length = digits.and_then(|digits| digits.trim().parse().ok());
        if let Some(length) = length.filter(|length| *length <= LONGEST) {
            return Some((end + END.len(), length));
        }
        from = number;
    }
}

#[cfg(test)]
mod tests {
    use super::{Decoder, KEPT, encode};
    use crate::json::Json;

    #[test]
    fn messages_come_out_however_the_stream_is_cut() {
        let messages: Vec<Json> = (0..4_i64)
            .map(|seq| Json::object([("seq", seq.into()), ("text", "\u{E4}\r\n\r\n".into())]))
            .collect();
        let mut stream = b"Welcome!\nContent-Length: none\r\n\r\n".to_vec();
        for message in &messages {
            stream.extend(encode(message));
        }
        // Another field in the head, and other letters.
        let body = messages[0].to_string();
        let more = format!(
            "content-type: x\r\ncontent-length:{}\r\nx: y\r\n\r\n{body}",
            body.len()
        );
        stream.extend(more.into_bytes());
        for size in [1, 2, 7, 64, stream.len()] {
            let mut decoder = Decoder::default();
            let found = stream.chunks(size).flat_map(|part| decoder.feed(part));
            let found: Vec<Json> = found.collect();
            assert_eq!(found[..4], messages, "{size}");
            assert_eq!(found[4..], messages[..1], "{size}");
            assert!(decoder.bytes.is_empty());
        }
    }

    /// Each of the fields would be read up to the one end behind all of them.
    #[test]
    fn heads_without_a_number_take_no_time() {
        let mut stream = b"content-length:".repeat(400_000);
        stream.extend(b"\r\n\r\n");
        let message = Json::Text("a".to_owned());
        stream.extend(encode(&message));
        let mut decoder = Decoder::default();
        assert_eq!(decoder.feed(&stream), [message]);
    }

    #[test]
    fn what_is_no_message_is_passed_and_not_kept_for_ever() {
        let mut decoder = Decoder::default();
        for _ in 0..100 {
            assert!(decoder.feed(&[b'x'; 1000]).is_empty());
        }
        assert!(decoder.bytes.len() <= KEPT);
        assert!(
            decoder
                .feed(b"Content-Length: 99999999999\r\n\r\n")
                .is_empty()
        );
        // A body that is no JSON costs only itself.
        let mut stream = b"Content-Length: 3\r\n\r\n{x}".to_vec();
        stream.extend(encode(&Json::Bool(true)));
        assert_eq!(decoder.feed(&stream), [Json::Bool(true)]);
        assert_eq!(encode(&Json::Null), b"Content-Length: 4\r\n\r\nnull");
    }

    /// A debugger is a program of somebody else, and what it debugs can write into its line.
    #[test]
    fn a_damaged_stream_ends_soon() {
        let sample =
            "Content-Length: 13\r\nX: y\r\n\r\n{\"seq\":1,\"a\":2}Content-Length: 2\r\n\r\n{}";
        crate::testing::outlives(&[sample], 0x317E, |text| {
            let mut wire = Decoder::default();
            for part in text.chunks(700) {
                let _ = wire.feed(part);
            }
        });
    }
}
