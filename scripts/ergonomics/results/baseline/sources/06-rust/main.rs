use std::env;
use std::io::{self, ErrorKind, Read, Write};
use std::net::{SocketAddrV4, TcpStream};
use std::process::ExitCode;
use std::time::{Duration, Instant};

fn content_length(headers: &[u8]) -> io::Result<u64> {
    let mut lines = std::str::from_utf8(headers)
        .map_err(|_| ErrorKind::InvalidData)?
        .lines();
    let status = lines.next().ok_or(ErrorKind::InvalidData)?;
    if status.split_ascii_whitespace().nth(1) != Some("200") {
        return Err(ErrorKind::InvalidData.into());
    }

    for line in lines {
        let (name, value) = line.split_once(':').ok_or(ErrorKind::InvalidData)?;
        if name.eq_ignore_ascii_case("Content-Length") {
            return value.trim().parse().map_err(|_| ErrorKind::InvalidData.into());
        }
    }
    Err(ErrorKind::InvalidData.into())
}

fn fetch() -> io::Result<()> {
    let address: SocketAddrV4 = env::args()
        .nth(1)
        .ok_or(ErrorKind::InvalidInput)?
        .parse()
        .map_err(|_| ErrorKind::InvalidInput)?;
    let timeout = Duration::from_millis(1750);
    let deadline = Instant::now() + timeout;
    let mut stream = TcpStream::connect_timeout(&address.into(), timeout)?;
    write!(stream, "GET / HTTP/1.1\r\nHost: {address}\r\n\r\n")?;

    let mut buffer = [0; 8192];
    let mut response = Vec::new();
    let end = loop {
        let remaining = deadline
            .checked_duration_since(Instant::now())
            .ok_or(ErrorKind::TimedOut)?;
        stream.set_read_timeout(Some(remaining))?;
        let n = stream.read(&mut buffer)?;
        if n == 0 {
            return Err(ErrorKind::UnexpectedEof.into());
        }
        // The delimiter can start in the last three bytes of the previous read.
        let start = response.len().saturating_sub(3);
        response.extend_from_slice(&buffer[..n]);
        if let Some(i) = response[start..].windows(4).position(|w| w == b"\r\n\r\n") {
            break start + i;
        }
    };

    let length = content_length(&response[..end])?;
    stream.set_read_timeout(None)?;
    let mut body = response[end + 4..].chain(stream).take(length);
    let mut out = io::stdout().lock();
    while body.limit() > 0 {
        let n = body.read(&mut buffer)?;
        if n == 0 {
            return Err(ErrorKind::UnexpectedEof.into());
        }
        out.write_all(&buffer[..n])?;
        out.flush()?;
    }
    Ok(())
}

fn main() -> ExitCode {
    match fetch() {
        Ok(()) => ExitCode::SUCCESS,
        Err(_) => ExitCode::from(2),
    }
}
