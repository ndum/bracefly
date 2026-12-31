//! How the editor reaches a debugger that does not speak over the pipes of its own
//! program. A named pipe whose name nobody else knows is the user's alone. Every user
//! of the computer reaches a port, so there the editor looks who answers before it says
//! a word: a debugger is told which programs to start, and tells the editor to start
//! some.

use std::io::{self, ErrorKind, Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::os::windows::io::{FromRawHandle as _, OwnedHandle};
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::time::{Duration, Instant};

use bracefly_core::debug::line::{Address, Connector, Ends, over_port, patiently};

use crate::ipc::has_same_rights;
use crate::win32::{
    AF_INET, CreateEventW, CreateFileW, ERROR_BROKEN_PIPE, ERROR_INSUFFICIENT_BUFFER,
    ERROR_IO_PENDING, FILE_FLAG_OVERLAPPED, FILE_SHARE_NONE, GENERIC_READ, GENERIC_WRITE,
    GetExtendedTcpTable, GetOverlappedResult, MIB_TCPROW_OWNER_PID, NO_ERROR, OPEN_EXISTING,
    OVERLAPPED, PCWSTR, ReadFile, SECURITY_IDENTIFICATION, SECURITY_SQOS_PRESENT,
    TCP_TABLE_OWNER_PID_CONNECTIONS, WriteFile,
};
use crate::{handle_of, wide};

/// How long Windows has to note whose a new connection is.
const PATIENCE: Duration = Duration::from_secs(2);

/// What opens a connection to a debugger.
pub(crate) fn connector() -> Connector {
    Arc::new(|address, is_gone| match address {
        Address::Port(port) => over_port_of_user(*port, is_gone),
        Address::Own(name) => over_pipe(name, is_gone),
    })
}

/// Opens a connection to `port`, where a program of this user has to answer.
fn over_port_of_user(port: u16, is_gone: &AtomicBool) -> io::Result<Ends> {
    let stream = over_port(port, is_gone)?;
    let begun = Instant::now();
    let other = loop {
        match other_end(&stream)? {
            None if begun.elapsed() < PATIENCE => std::thread::sleep(Duration::from_millis(5)),
            other => break other,
        }
    };
    if !other.is_some_and(has_same_rights) {
        return Err(ErrorKind::PermissionDenied.into());
    }
    Ok((Box::new(stream.try_clone()?), Box::new(stream)))
}

/// The number of the process at the other end of `stream`, which is on this computer;
/// `None` while Windows knows none.
fn other_end(stream: &TcpStream) -> io::Result<Option<u32>> {
    let mut size = 0_u32;
    // Whole u32, of which the first is the number of the rows behind it.
    let mut table: Vec<u32> = Vec::new();
    loop {
        // SAFETY: a buffer of `size` bytes, or none for the question how many it takes.
        let error = unsafe {
            GetExtendedTcpTable(
                (!table.is_empty()).then(|| table.as_mut_ptr().cast()),
                &raw mut size,
                false,
                u32::from(AF_INET.0),
                TCP_TABLE_OWNER_PID_CONNECTIONS,
                0,
            )
        };
        if error == NO_ERROR.0 {
            break;
        }
        if error != ERROR_INSUFFICIENT_BUFFER.0 {
            return Err(io::Error::from_raw_os_error(error.cast_signed()));
        }
        // Others can come until the next question.
        size += 1024;
        table = vec![0; (size as usize).div_ceil(4)];
    }
    Ok(owner_in(&table, stream.peer_addr()?, stream.local_addr()?))
}

/// The number of the process whose connection goes from `from` to `to`, by `table`, that of
/// Windows. Another one can have one between the same two ports at another address of this
/// computer.
fn owner_in(table: &[u32], from: SocketAddr, to: SocketAddr) -> Option<u32> {
    /// How many u32 a row has.
    const FIELDS: usize = size_of::<MIB_TCPROW_OWNER_PID>() / 4;
    let count = table.first().map_or(0, |count| *count as usize);
    let rows = table.get(1..).unwrap_or_default().as_chunks::<FIELDS>().0;
    // An address and a port stand there in the order of the network.
    let port_of = |field: u32| u16::from_be_bytes([field.to_ne_bytes()[0], field.to_ne_bytes()[1]]);
    let end =
        |address: u32, port: u32| -> SocketAddr { (address.to_ne_bytes(), port_of(port)).into() };
    let mut owners = rows.iter().take(count).filter_map(|row| {
        let [_, local, local_port, remote, remote_port, process] = *row;
        let is_meant = end(local, local_port) == from && end(remote, remote_port) == to;
        is_meant.then_some(process)
    });
    owners.next().filter(|process| *process != 0)
}

/// Opens a connection to the pipe `name`, once somebody has made it.
fn over_pipe(name: &Path, is_gone: &AtomicBool) -> io::Result<Ends> {
    let name = wide(name);
    let pipe = patiently(is_gone, || {
        // SAFETY: the name ends in a zero; the new handle belongs to the value.
        unsafe {
            let pipe = CreateFileW(
                PCWSTR(name.as_ptr()),
                (GENERIC_READ | GENERIC_WRITE).0,
                FILE_SHARE_NONE,
                None,
                OPEN_EXISTING,
                FILE_FLAG_OVERLAPPED | SECURITY_SQOS_PRESENT | SECURITY_IDENTIFICATION,
                None,
            )?;
            Ok(OwnedHandle::from_raw_handle(pipe.0))
        }
    })?;
    let pipe = Arc::new(pipe);
    Ok((
        Box::new(Side::new(Arc::clone(&pipe))?),
        Box::new(Side::new(pipe)?),
    ))
}

/// One direction of a pipe. Both go on at the same time, which Windows allows only when
/// each call has an event of its own to wait for.
struct Side {
    pipe: Arc<OwnedHandle>,
    done: OwnedHandle,
}

impl Side {
    fn new(pipe: Arc<OwnedHandle>) -> io::Result<Self> {
        // SAFETY: a new event of this process; its handle belongs to the value.
        let done = unsafe {
            let done = CreateEventW(None, true, false, PCWSTR::null())?;
            OwnedHandle::from_raw_handle(done.0)
        };
        Ok(Self { pipe, done })
    }

    /// Lets `begin` begin a call and waits for its end; returns how many bytes went over.
    fn whole(&self, begin: impl FnOnce(*mut OVERLAPPED) -> io::Result<()>) -> io::Result<usize> {
        let mut state = OVERLAPPED {
            hEvent: handle_of(&self.done),
            ..OVERLAPPED::default()
        };
        let place = &raw mut state;
        let mut count = 0;
        let begun = match begin(place) {
            Err(error) if ERROR_IO_PENDING.is(&error) => Ok(()),
            begun => begun,
        };
        // SAFETY: the pipe is open, and the state lives until the call is at its end,
        // because this waits for it.
        let ended = begun.and_then(|()| unsafe {
            GetOverlappedResult(handle_of(&self.pipe), place, &raw mut count, true)
        });
        ended?;
        Ok(count as usize)
    }
}

impl Read for Side {
    fn read(&mut self, bytes: &mut [u8]) -> io::Result<usize> {
        // SAFETY: the buffer and the state live until the call is at its end.
        let read = self
            .whole(|state| unsafe { ReadFile(handle_of(&self.pipe), bytes, None, Some(state)) });
        match read {
            // The other side is closed, which is the end.
            Err(error) if error.raw_os_error() == Some(ERROR_BROKEN_PIPE.0.cast_signed()) => Ok(0),
            read => read,
        }
    }
}

impl Write for Side {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        // SAFETY: the bytes and the state live until the call is at its end.
        self.whole(|state| unsafe { WriteFile(handle_of(&self.pipe), bytes, None, Some(state)) })
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::{connector, has_same_rights, other_end, owner_in};
    use crate::win32::{
        ConnectNamedPipe, CreateNamedPipeW, PCWSTR, PIPE_ACCESS_DUPLEX, PIPE_TYPE_BYTE, PIPE_WAIT,
        ReadFile, WriteFile,
    };
    use bracefly_core::debug::line::Address;
    use std::io::{Read as _, Write as _};
    use std::net::{TcpListener, TcpStream};
    use std::os::windows::io::{FromRawHandle as _, OwnedHandle};
    use std::sync::atomic::AtomicBool;
    use std::time::Duration;

    use crate::{handle_of, wide};

    /// A debugger says something while the editor waits for its next words, so neither
    /// direction may hold the other one up.
    #[test]
    fn both_directions_of_a_pipe_go_on_at_the_same_time() {
        let name = format!(r"\\.\pipe\bracefly-test-debug-{}", std::process::id());
        let made = wide(&name);
        let server = std::thread::spawn(move || {
            // The editor waits until somebody listens there.
            std::thread::sleep(Duration::from_millis(60));
            // SAFETY: the name ends in a zero, the handle belongs to the value, and the
            // buffers live as long as the calls.
            unsafe {
                let mode = PIPE_TYPE_BYTE | PIPE_WAIT;
                let name = PCWSTR(made.as_ptr());
                let pipe = CreateNamedPipeW(name, PIPE_ACCESS_DUPLEX, mode, 1, 512, 512, 0, None);
                let pipe = OwnedHandle::from_raw_handle(pipe.0);
                let handle = handle_of(&pipe);
                let _ = ConnectNamedPipe(handle, None);
                let mut heard = [0_u8; 3];
                ReadFile(handle, &mut heard, None, None).expect("a word");
                WriteFile(handle, &heard, None, None).expect("an answer");
                WriteFile(handle, &[b'x'; 5000], None, None).expect("more");
            }
        });
        let connect = connector();
        let address = Address::Own(name.into());
        let (mut from, mut to) = connect(&address, &AtomicBool::new(false)).expect("a line");
        let reader = std::thread::spawn(move || {
            let mut all = Vec::new();
            from.read_to_end(&mut all).expect("the end");
            all
        });
        // The reader waits already.
        std::thread::sleep(Duration::from_millis(60));
        to.write_all(b"one").expect("sent");
        server.join().expect("the server");
        let all = reader.join().expect("all of it");
        assert!(
            all.starts_with(b"onexx") && all.len() == 5003,
            "{}",
            all.len()
        );
    }

    #[test]
    fn nobody_waits_for_a_pipe_that_never_comes() {
        let name = r"\\.\pipe\bracefly-test-none";
        let gone = connector()(&Address::Own(name.into()), &AtomicBool::new(true));
        let error = gone.map(|_| ()).expect_err("nobody");
        assert_eq!(error.kind(), std::io::ErrorKind::NotFound);
    }

    #[test]
    fn a_port_is_answered_by_a_program_of_the_user() {
        let listener = TcpListener::bind(("127.0.0.1", 0)).expect("a port");
        let port = listener.local_addr().expect("an address").port();
        let server = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().expect("a line");
            stream.write_all(b"hello").expect("sent");
        });
        let line = connector()(&Address::Port(port), &AtomicBool::new(false));
        let (mut from, _to) = line.expect("a line");
        let mut said = String::new();
        from.read_to_string(&mut said).expect("the end");
        assert_eq!(said, "hello");
        server.join().expect("the server");
    }

    /// A service of Windows listens there on nearly every computer, under a name of its own.
    #[test]
    fn a_program_of_somebody_else_is_no_debugger() {
        const SERVICE: u16 = 135;
        if TcpStream::connect(("127.0.0.1", SERVICE)).is_err() {
            return;
        }
        let line = connector()(&Address::Port(SERVICE), &AtomicBool::new(false));
        let error = line.map(|_| ()).expect_err("it is of somebody else");
        assert_eq!(error.kind(), std::io::ErrorKind::PermissionDenied);
    }

    #[test]
    fn a_connection_is_known_by_its_addresses_as_well() {
        let field = |address: [u8; 4]| u32::from_ne_bytes(address);
        // A port has the first two bytes, the larger one first.
        let row = |from: u8, to: u8, process: u32| {
            let port = |port: [u8; 2]| field([port[0], port[1], 0, 0]);
            let address = |last: u8| field([127, 0, 0, last]);
            let (one, other) = (port([0x12, 0x34]), port([0xC0, 0x01]));
            [5, address(from), one, address(to), other, process]
        };
        let rows = [row(2, 2, 7), row(1, 2, 8), row(1, 1, 9), row(3, 3, 0)];
        let owner = |count: u32, from: u8, to: u8| {
            let table = [&[count][..], rows.as_flattened()].concat();
            let ends = (([127, 0, 0, from], 0x1234), ([127, 0, 0, to], 0xC001));
            owner_in(&table, ends.0.into(), ends.1.into())
        };
        assert_eq!(owner(4, 1, 1), Some(9));
        assert_eq!((owner(4, 2, 2), owner(4, 1, 2)), (Some(7), Some(8)));
        // There is none, Windows does not know whose it is, or the row is an old one.
        let none = (owner(4, 2, 1), owner(4, 3, 3), owner(2, 1, 1));
        assert_eq!(none, (None, None, None));
        assert_eq!(owner_in(&[], ([0; 4], 0).into(), ([0; 4], 0).into()), None);
    }

    #[test]
    fn windows_says_whose_the_other_end_of_a_connection_is() {
        let listener = TcpListener::bind(("127.0.0.1", 0)).expect("a port");
        let address = listener.local_addr().expect("an address");
        let stream = TcpStream::connect(address).expect("a line");
        let (_held, _) = listener.accept().expect("a line");
        let other = other_end(&stream).expect("a table");
        assert_eq!(other, Some(std::process::id()));
        assert!(has_same_rights(std::process::id()));
    }
}
