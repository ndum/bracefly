//! The line to a debugger: over the pipes of a program, over a socket or a named
//! pipe that is the user's alone, or over a connection to a port of this computer.
//! Threads read and write, so that the window waits for neither.
//!
//! A debugger does what it is told, which includes to start any program, and the
//! editor starts what a debugger wants. So nobody else should be able to take part.
//! Every user of the computer can reach a port, and only some debuggers know nothing
//! better.

use std::io::{self, Read, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpStream};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use super::wire::{self, Decoder};
use crate::json::Json;
use crate::streams::{self, thread};

/// How much is kept of what a debugger writes beside its messages.
const KEPT: usize = 4 * 1024;

/// How long a debugger has until it listens at its port, how long one attempt
/// takes at the most, and the pause until the next one.
const PATIENCE: Duration = Duration::from_secs(20);
const ATTEMPT: Duration = Duration::from_millis(250);
const PAUSE: Duration = Duration::from_millis(25);

/// Both ends of an open line: what the debugger says, and what it hears.
pub type Ends = (Box<dyn Read + Send>, Box<dyn Write + Send>);

/// Where a debugger waits for whoever talks with it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Address {
    /// At this port of this computer.
    Port(u16),
    /// At the socket with this path, or on Windows at the pipe with this name.
    Own(PathBuf),
}

/// What opens a connection to an address at which somebody begins to listen in a
/// moment, unless the flag says that nobody will.
pub type Connector = Arc<dyn Fn(&Address, &AtomicBool) -> io::Result<Ends> + Send + Sync>;

/// Does `attempt` until it comes to something, as long as a debugger has time to begin.
///
/// # Errors
///
/// That of the last attempt, when nobody listened there for too long, or `is_gone` says
/// that nobody will.
pub fn patiently<T>(
    is_gone: &AtomicBool,
    mut attempt: impl FnMut() -> io::Result<T>,
) -> io::Result<T> {
    let begun = Instant::now();
    loop {
        match attempt() {
            Err(_) if !is_gone.load(Ordering::Acquire) && begun.elapsed() <= PATIENCE => {
                std::thread::sleep(PAUSE);
            }
            outcome => return outcome,
        }
    }
}

/// Opens a connection to `port` of this computer.
///
/// # Errors
///
/// As [`patiently`].
pub fn over_port(port: u16, is_gone: &AtomicBool) -> io::Result<TcpStream> {
    let address = SocketAddr::from((Ipv4Addr::LOCALHOST, port));
    let stream = patiently(is_gone, || TcpStream::connect_timeout(&address, ATTEMPT))?;
    // Each message goes out at once.
    stream.set_nodelay(true)?;
    Ok(stream)
}

/// Opens a connection as a [`Connector`]. Windows has pipes in the place of sockets, for
/// which its layer has a way of its own.
///
/// # Errors
///
/// As [`patiently`].
pub(crate) fn connect(address: &Address, is_gone: &AtomicBool) -> io::Result<Ends> {
    match address {
        Address::Port(port) => {
            let stream = over_port(*port, is_gone)?;
            Ok((Box::new(stream.try_clone()?), Box::new(stream)))
        }
        #[cfg(unix)]
        Address::Own(path) => {
            use std::os::unix::net::UnixStream;
            let stream = patiently(is_gone, || UnixStream::connect(path))?;
            Ok((Box::new(stream.try_clone()?), Box::new(stream)))
        }
        #[cfg(not(unix))]
        Address::Own(_) => Err(io::ErrorKind::Unsupported.into()),
    }
}

/// What the threads and the window share.
#[derive(Debug, Default)]
struct Shared {
    messages: Mutex<Vec<Json>>,
    /// The last of what it wrote beside its messages, such as why it cannot
    /// start.
    aside: Mutex<Vec<u8>>,
    /// Whether the window knows of news that it has not taken yet.
    is_told: AtomicBool,
    has_ended: AtomicBool,
}

/// A line. Its threads end with the streams, or when nobody has it any more.
#[derive(Debug)]
pub(crate) struct Line {
    to_debugger: Sender<Vec<u8>>,
    shared: Arc<Shared>,
}

impl Line {
    /// A line over the pipes `ends` of a program, which writes `aside` what is
    /// no message. `tell` is called from a thread when there are messages or
    /// the line has ended.
    ///
    /// # Errors
    ///
    /// If the system gives no thread.
    pub(crate) fn over_pipes(
        ends: Ends,
        aside: Option<Box<dyn Read + Send>>,
        tell: impl Fn() + Send + 'static,
    ) -> io::Result<Self> {
        Self::new(|_| Ok(ends), aside.into_iter().collect(), true, tell)
    }

    /// The same over `address`, which `connector` opens on the thread. `aside` is
    /// everything that the program behind it writes, and once that ends nobody
    /// listens there any more.
    ///
    /// # Errors
    ///
    /// As [`Self::over_pipes`].
    pub(crate) fn over(
        connector: Connector,
        address: Address,
        aside: Vec<Box<dyn Read + Send>>,
        tell: impl Fn() + Send + 'static,
    ) -> io::Result<Self> {
        let open = move |is_gone: &AtomicBool| connector(&address, is_gone);
        Self::new(open, aside, false, tell)
    }

    fn new(
        open: impl FnOnce(&AtomicBool) -> io::Result<Ends> + Send + 'static,
        aside: Vec<Box<dyn Read + Send>>,
        ends_with_aside: bool,
        tell: impl Fn() + Send + 'static,
    ) -> io::Result<Self> {
        let shared = Arc::<Shared>::default();
        let (to_debugger, said) = mpsc::channel();
        let line = Self {
            to_debugger,
            shared: Arc::clone(&shared),
        };
        let is_gone = Arc::new(AtomicBool::new(false));
        // The last one to end says that the program is gone.
        let left = Arc::new(AtomicUsize::new(aside.len()));
        let mut listeners = Vec::new();
        for aside in aside {
            let (shared, is_gone) = (Arc::clone(&shared), Arc::clone(&is_gone));
            let left = Arc::clone(&left);
            listeners.push(thread(move || {
                streams::read(aside, |bytes| shared.note(bytes));
                if left.fetch_sub(1, Ordering::AcqRel) == 1 {
                    is_gone.store(true, Ordering::Release);
                }
            })?);
        }
        thread(move || {
            match open(&is_gone) {
                Ok((from, to)) => {
                    // Without a thread nothing is written, and the debugger
                    // says nothing either.
                    let _ = thread(move || streams::write(to, &said, |_| {}));
                    read(from, &shared, &tell);
                }
                // What the program itself says of it says more.
                Err(error) if lock(&shared.aside).is_empty() => {
                    shared.note(error.to_string().as_bytes());
                }
                Err(_) => {}
            }
            // The last words of a program count for its end.
            if ends_with_aside {
                for listener in listeners {
                    let _ = listener.join();
                }
            }
            shared.has_ended.store(true, Ordering::Release);
            tell();
        })?;
        Ok(line)
    }

    /// Sends `messages`; nobody hears them once the line has ended.
    pub(crate) fn send(&self, messages: &[Json]) {
        for message in messages {
            let _ = self.to_debugger.send(wire::encode(message));
        }
    }

    /// Takes what has come since the last time.
    pub(crate) fn take(&self) -> Vec<Json> {
        self.shared.is_told.store(false, Ordering::Release);
        std::mem::take(&mut *lock(&self.shared.messages))
    }

    pub(crate) fn has_ended(&self) -> bool {
        self.shared.has_ended.load(Ordering::Acquire)
    }

    /// What the debugger wrote last beside its messages.
    pub(crate) fn aside(&self) -> String {
        let aside = lock(&self.shared.aside);
        String::from_utf8_lossy(&aside).trim().to_owned()
    }
}

impl Shared {
    fn note(&self, bytes: &[u8]) {
        let mut aside = lock(&self.aside);
        aside.extend_from_slice(bytes);
        let over = aside.len().saturating_sub(KEPT);
        aside.drain(..over);
    }
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

fn read(from: impl Read, shared: &Shared, tell: &impl Fn()) {
    let mut decoder = Decoder::default();
    streams::read(from, |bytes| {
        let messages = decoder.feed(bytes);
        if messages.is_empty() {
            return;
        }
        lock(&shared.messages).extend(messages);
        if !shared.is_told.swap(true, Ordering::AcqRel) {
            tell();
        }
    });
}

#[cfg(test)]
mod tests {
    use super::{Address, Connector, Ends, Json, KEPT, Line, connect, wire};
    use std::io::{self, Cursor, Read, Write};
    use std::net::TcpListener;
    use std::sync::Arc;
    use std::sync::mpsc::{self, Receiver, Sender};
    use std::time::{Duration, Instant};

    /// The end of a line that a test holds: what is written there, and what is
    /// read from there until the sender goes.
    struct Heard(Sender<Vec<u8>>);
    struct Said(Receiver<Vec<u8>>, Cursor<Vec<u8>>);

    impl Write for Heard {
        fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
            let sent = self.0.send(bytes.to_vec());
            sent.map_err(|_| io::ErrorKind::BrokenPipe)?;
            Ok(bytes.len())
        }

        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    impl Read for Said {
        fn read(&mut self, bytes: &mut [u8]) -> io::Result<usize> {
            let count = self.1.read(bytes)?;
            if count > 0 {
                return Ok(count);
            }
            let Ok(more) = self.0.recv() else {
                return Ok(0);
            };
            self.1 = Cursor::new(more);
            self.1.read(bytes)
        }
    }

    const LONG: Duration = Duration::from_secs(20);

    #[test]
    fn messages_go_both_ways_until_the_line_ends() {
        let (heard, hears) = mpsc::channel();
        let (says, said) = mpsc::channel();
        let (told, tells) = mpsc::channel();
        let ends: Ends = (
            Box::new(Said(said, Cursor::default())),
            Box::new(Heard(heard)),
        );
        let tell = move || {
            let _ = told.send(());
        };
        let line = Line::over_pipes(ends, None, tell).expect("a line");
        let message = |number: i64| Json::object([("seq", number.into())]);
        line.send(&[message(1), message(2)]);
        let mut all = Vec::new();
        while all.len() < 2 * wire::encode(&message(1)).len() {
            all.extend(hears.recv_timeout(LONG).expect("a message"));
        }
        assert_eq!(
            all,
            [wire::encode(&message(1)), wire::encode(&message(2))].concat()
        );
        says.send([wire::encode(&message(3)), wire::encode(&message(4))].concat())
            .expect("the line listens");
        tells.recv_timeout(LONG).expect("news");
        assert_eq!(line.take(), [message(3), message(4)]);
        assert!(line.take().is_empty() && !line.has_ended());
        // It is told once until somebody looks.
        for number in [5, 6] {
            says.send(wire::encode(&message(number)))
                .expect("the line listens");
        }
        tells.recv_timeout(LONG).expect("news");
        drop(says);
        tells.recv_timeout(LONG).expect("the end");
        assert!(line.has_ended());
        assert_eq!(line.take(), [message(5), message(6)]);
    }

    #[test]
    fn what_a_debugger_says_beside_its_messages_is_kept_to_the_end() {
        let (told, tells) = mpsc::channel();
        let tell = move || {
            let _ = told.send(());
        };
        let ends: Ends = (Box::new(io::empty()), Box::new(io::sink()));
        let long = "x".repeat(2 * KEPT) + "\nNo module named debugpy\r\n";
        let aside = Box::new(Cursor::new(long.into_bytes()));
        let line = Line::over_pipes(ends, Some(aside), tell).expect("a line");
        tells.recv_timeout(LONG).expect("the end");
        assert!(line.has_ended());
        assert!(line.aside().ends_with("x\nNo module named debugpy"));
        assert!(line.aside().len() < KEPT);
    }

    #[test]
    fn a_line_that_does_not_open_says_why() {
        let (told, tells) = mpsc::channel();
        let tell = move || {
            let _ = told.send(());
        };
        let nobody: Connector = Arc::new(|address, _| {
            let nobody = format!("nobody at {address:?}");
            Err(io::Error::other(nobody))
        });
        let line = Line::over(nobody, Address::Port(7), Vec::new(), tell).expect("a line");
        tells.recv_timeout(LONG).expect("the end");
        assert!(line.has_ended());
        assert_eq!(line.aside(), "nobody at Port(7)");
        // Nobody hears it, and nothing fails.
        line.send(&[Json::Null]);
    }

    #[test]
    fn a_line_over_a_port_waits_for_somebody_there() {
        let free = TcpListener::bind(("127.0.0.1", 0)).expect("a port");
        let port = free.local_addr().expect("an address").port();
        drop(free);
        let (told, tells) = mpsc::channel();
        let tell = move || {
            let _ = told.send(());
        };
        let address = Address::Port(port);
        let line = Line::over(Arc::new(connect), address, Vec::new(), tell).expect("a line");
        // The debugger takes a moment until it listens.
        std::thread::sleep(Duration::from_millis(40));
        let listener = TcpListener::bind(("127.0.0.1", port)).expect("the port");
        let (mut stream, _) = listener.accept().expect("a line");
        line.send(&[Json::Bool(true)]);
        let expected = wire::encode(&Json::Bool(true));
        let mut heard = vec![0; expected.len()];
        stream.read_exact(&mut heard).expect("a message");
        assert_eq!(heard, expected);
        stream
            .write_all(&wire::encode(&Json::Null))
            .expect("the line");
        tells.recv_timeout(LONG).expect("news");
        assert_eq!(line.take(), [Json::Null]);
        drop(stream);
        tells.recv_timeout(LONG).expect("the end");
        assert!(line.has_ended());
    }

    /// Nobody else can open the folder of the socket.
    #[test]
    #[cfg(unix)]
    fn a_line_over_a_socket_goes_both_ways() {
        let place = crate::testing::Place::new("line-socket");
        let path = place.join("s");
        let (told, tells) = mpsc::channel();
        let tell = move || {
            let _ = told.send(());
        };
        let address = Address::Own(path.clone());
        let line = Line::over(Arc::new(connect), address, Vec::new(), tell).expect("a line");
        std::thread::sleep(Duration::from_millis(40));
        let listener = std::os::unix::net::UnixListener::bind(&path).expect("a socket");
        let (mut stream, _) = listener.accept().expect("a line");
        line.send(&[Json::Null]);
        let expected = wire::encode(&Json::Null);
        let mut heard = vec![0; expected.len()];
        stream.read_exact(&mut heard).expect("a message");
        assert_eq!(heard, expected);
        stream.write_all(&expected).expect("the line");
        tells.recv_timeout(LONG).expect("news");
        assert_eq!(line.take(), [Json::Null]);
    }

    #[test]
    fn nobody_waits_for_a_program_that_has_ended() {
        let free = TcpListener::bind(("127.0.0.1", 0)).expect("a port");
        let port = free.local_addr().expect("an address").port();
        drop(free);
        let (told, tells) = mpsc::channel();
        let tell = move || {
            let _ = told.send(());
        };
        let words = |text: &str| -> Box<dyn Read + Send> {
            Box::new(Cursor::new(text.to_owned().into_bytes()))
        };
        let aside = vec![words("no such module\n"), words("")];
        let begun = Instant::now();
        let address = Address::Port(port);
        let line = Line::over(Arc::new(connect), address, aside, tell).expect("a line");
        tells.recv_timeout(LONG).expect("the end");
        assert!(line.has_ended() && begun.elapsed() < super::PATIENCE / 2);
        // What the program says of it is all that is told.
        assert_eq!(line.aside(), "no such module");
    }
}
