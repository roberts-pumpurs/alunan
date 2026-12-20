use std::io::{self, Read, Write};
use std::net::{Ipv4Addr, SocketAddrV4, TcpListener, TcpStream};
use std::{env, thread};

fn greet(listener: &TcpListener) -> io::Result<TcpStream> {
    let (mut client, _) = listener.accept()?;
    client.write_all(b"+")?;
    Ok(client)
}

fn main() -> io::Result<()> {
    let address = env::args().nth(1).ok_or(io::ErrorKind::InvalidInput)?;
    let socket: SocketAddrV4 = address.parse().map_err(|_| io::ErrorKind::InvalidInput)?;
    if *socket.ip() != Ipv4Addr::LOCALHOST || env::var("ALUNAN_LISTEN").as_ref() != Ok(&address) {
        return Err(io::ErrorKind::PermissionDenied.into());
    }

    let listener = TcpListener::bind(socket)?;
    let mut first = greet(&listener)?;
    let mut second = greet(&listener)?;
    drop(listener);

    let mut update = Vec::new();
    io::stdin().lock().read_to_end(&mut update)?;
    let bytes = update.as_slice();
    thread::scope(|scope| {
        let writer = scope.spawn(move || first.write_all(bytes));
        let result = second.write_all(bytes);
        drop(second);
        writer.join().unwrap()?;
        result
    })
}
