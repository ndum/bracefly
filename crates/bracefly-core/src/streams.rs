//! What stands between the editor and a program that runs: what it says, what it
//! gets, and its end. Somebody has to wait for each of these, so they are for
//! threads, which need little memory of their own.

use std::io::{self, BufWriter, ErrorKind, Read, Write};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::thread::{Builder, JoinHandle};
use std::time::{Duration, Instant};

use crate::terminal::{Program, Running};

/// How much memory such a thread has for itself.
const STACK: usize = 256 * 1024;

/// How much is taken at once: little enough for a window that wants to look at
/// what came of it.
pub(crate) const PORTION: usize = 64 * 1024;

/// How long the number of a program that has ended is waited for at the most, and
/// the pause between two looks.
const LATEST: Duration = Duration::from_secs(1);
const LOOK: Duration = Duration::from_millis(2);

/// Has a thread of its own do `work`.
///
/// # Errors
///
/// If the system gives none.
pub(crate) fn thread(work: impl FnOnce() + Send + 'static) -> io::Result<JoinHandle<()>> {
    Builder::new().stack_size(STACK).spawn(work)
}

/// Hands each part of `from` to `take` until that ends.
pub(crate) fn read(mut from: impl Read, mut take: impl FnMut(&[u8])) {
    let mut bytes = vec![0; PORTION];
    loop {
        match from.read(&mut bytes) {
            Ok(0) => return,
            Ok(count) => take(&bytes[..count]),
            Err(error) if error.kind() == ErrorKind::Interrupted => {}
            Err(_) => return,
        }
    }
}

/// Writes to `to` what is `said`, each at once, until nobody reads it or nobody
/// says anything any more. `written` is told how many bytes of it are done.
pub(crate) fn write(mut to: impl Write, said: &Receiver<Vec<u8>>, written: impl Fn(usize)) {
    for bytes in said {
        if to.write_all(&bytes).is_err() || to.flush().is_err() {
            return;
        }
        written(bytes.len());
    }
}

/// What a program wrote until it ended, and the number that it ended with.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Said {
    pub(crate) output: Vec<u8>,
    pub(crate) errors: Vec<u8>,
    pub(crate) code: i32,
}

/// How much is kept of the errors of a program.
const ERRORS: u64 = 64 * 1024;

/// Each of both streams at its end.
enum Written {
    Output(Vec<u8>),
    Errors(Vec<u8>),
}

/// Reads up to `most` bytes of `from`, and goes on to its end so that nobody
/// waits for somebody who reads.
fn read_all(mut from: Box<dyn Read + Send>, most: u64) -> Vec<u8> {
    let mut bytes = Vec::new();
    let _ = from.by_ref().take(most).read_to_end(&mut bytes);
    let _ = io::copy(&mut from, &mut io::sink());
    bytes
}

/// Lets `running` go to its end: `say` writes what it gets, and up to `most` bytes
/// of what it writes are kept. `None` for one that does not end in `patience`, or that
/// closes its output and goes on, because that can be half of what it had to say; it is
/// ended then.
///
/// # Errors
///
/// If the system gives no thread for it.
pub(crate) fn gather(
    running: Running,
    say: impl FnOnce(&mut dyn Write) + Send + 'static,
    most: u64,
    patience: Duration,
) -> io::Result<Option<Said>> {
    let Running {
        input,
        output,
        errors,
        program,
        ..
    } = running;
    let until = Instant::now() + patience;
    let (tell, told) = mpsc::channel();
    let tell_errors = tell.clone();
    let begun = thread(move || {
        // A program can end before it has read all of it.
        let mut input = BufWriter::with_capacity(PORTION, input);
        say(&mut input);
        let _ = input.flush();
    })
    .and_then(|_| {
        thread(move || {
            let _ = tell.send(Written::Output(read_all(output, most)));
        })
    })
    .and_then(|_| {
        thread(move || {
            let errors = errors.map(|errors| read_all(errors, ERRORS));
            let _ = tell_errors.send(Written::Errors(errors.unwrap_or_default()));
        })
    });
    if let Err(error) = begun {
        program.end();
        return Err(error);
    }
    let (mut made, mut said) = (None, None);
    while made.is_none() || said.is_none() {
        let left = until.saturating_duration_since(Instant::now());
        match told.recv_timeout(left) {
            Ok(Written::Output(bytes)) => made = Some(bytes),
            Ok(Written::Errors(bytes)) => said = Some(bytes),
            Err(RecvTimeoutError::Timeout | RecvTimeoutError::Disconnected) => {
                program.end();
                return Ok(None);
            }
        }
    }
    let Some(code) = code_of(&*program) else {
        program.end();
        return Ok(None);
    };
    Ok(Some(Said {
        output: made.unwrap_or_default(),
        errors: said.unwrap_or_default(),
        code,
    }))
}

/// `text` without the escape sequences that colour it in a terminal.
pub(crate) fn without_sequences(text: &str) -> String {
    let mut plain = String::with_capacity(text.len());
    let mut signs = text.chars();
    while let Some(sign) = signs.next() {
        if sign != '\u{1B}' {
            plain.push(sign);
            continue;
        }
        if signs.next() == Some('[') {
            // Up to the letter that ends it.
            let _ = signs.by_ref().find(|sign| ('@'..='~').contains(sign));
        }
    }
    plain
}

/// The number that `program` ended with, whose output is at its end: it can come a
/// moment later than that. `None` for one that goes on without saying anything.
pub(crate) fn code_of(program: &dyn Program) -> Option<i32> {
    let ended = Instant::now();
    loop {
        let code = program.code();
        if code.is_some() || ended.elapsed() >= LATEST {
            return code;
        }
        std::thread::sleep(LOOK);
    }
}

#[cfg(test)]
mod tests {
    use std::io::{self, ErrorKind, Read, Write};
    use std::sync::atomic::{AtomicU32, Ordering};
    use std::sync::mpsc;

    use super::{code_of, read, write};
    use crate::terminal::{Program, Size};

    /// A program whose number comes after so many looks.
    struct Late(AtomicU32);

    impl Program for Late {
        fn resize(&self, _size: Size) {}
        fn runs(&self) -> Option<String> {
            None
        }
        fn code(&self) -> Option<i32> {
            let looks = self.0.load(Ordering::Relaxed);
            self.0.store(looks.saturating_sub(1), Ordering::Relaxed);
            (looks == 0).then_some(3)
        }
        fn end(&self) {}
    }

    #[test]
    fn the_number_of_a_program_is_waited_for() {
        for looks in [0, 1, 5] {
            assert_eq!(code_of(&Late(AtomicU32::new(looks))), Some(3));
        }
    }

    /// One that says something, is interrupted and then fails.
    struct Parts(Vec<io::Result<&'static [u8]>>);

    impl Read for Parts {
        fn read(&mut self, bytes: &mut [u8]) -> io::Result<usize> {
            let part = self.0.remove(0)?;
            bytes[..part.len()].copy_from_slice(part);
            Ok(part.len())
        }
    }

    #[test]
    fn everything_is_read_up_to_an_error() {
        let parts = vec![
            Ok(&b"one"[..]),
            Err(ErrorKind::Interrupted.into()),
            Ok(b"two"),
            Err(ErrorKind::BrokenPipe.into()),
            Ok(b"three"),
        ];
        let mut found = Vec::new();
        read(Parts(parts), |part| found.push(part.to_vec()));
        assert_eq!(found, [b"one", b"two"]);
    }

    /// One that takes so many texts.
    struct Reader(usize);

    impl Write for Reader {
        fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
            self.0 = self.0.checked_sub(1).ok_or(ErrorKind::BrokenPipe)?;
            Ok(bytes.len())
        }
        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    #[test]
    fn nothing_more_is_written_once_nobody_reads() {
        let (say, said) = mpsc::channel();
        for text in ["one", "two", "three"] {
            say.send(text.as_bytes().to_vec()).expect("a reader");
        }
        // It ends though somebody could go on.
        let written = std::cell::Cell::new(0);
        write(Reader(1), &said, |count| written.set(written.get() + count));
        assert_eq!(said.try_recv().as_deref(), Ok(&b"three"[..]));
        assert_eq!(written.get(), 3);
    }
}
