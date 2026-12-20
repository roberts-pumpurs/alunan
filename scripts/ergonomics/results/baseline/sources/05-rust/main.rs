use std::env;
use std::io::{self, BufRead, BufReader, Write};
use std::net::TcpStream;
use std::process::ExitCode;

fn start(address: &str, request: &[u8]) -> io::Result<TcpStream> {
    let mut socket = TcpStream::connect(address)?;
    socket.write_all(request)?;
    Ok(socket)
}

fn succeeded(socket: TcpStream) -> io::Result<bool> {
    let mut reply = String::new();
    BufReader::new(socket).read_line(&mut reply)?;
    Ok(reply == "ok\n")
}

fn run(address: &str) -> io::Result<bool> {
    let a = start(address, b"a\n")?;
    let b = start(address, b"b\n")?;
    let a_ok = succeeded(a)?;
    let b_ok = succeeded(b)?;
    if !a_ok || !b_ok {
        return Ok(false);
    }
    succeeded(start(address, b"c\n")?)
}

fn main() -> ExitCode {
    if let Some(address) = env::args().nth(1) {
        if let Ok(true) = run(&address) {
            println!("ok");
            return ExitCode::SUCCESS;
        }
    }
    ExitCode::from(2)
}
