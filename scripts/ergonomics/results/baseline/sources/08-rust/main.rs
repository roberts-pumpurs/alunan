use std::env;
use std::io::{self, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::thread;

fn greet(listener: &TcpListener) -> io::Result<TcpStream> {
    let (mut client, _) = listener.accept()?;
    client.write_all(b"+")?;
    Ok(client)
}

fn send(mut client: TcpStream, update: &[u8]) -> io::Result<()> {
    client.write_all(update)
}

fn main() -> io::Result<()> {
    let address = env::args().nth(1).expect("expected 127.0.0.1:port");
    let listener = TcpListener::bind(address)?;
    let first = greet(&listener)?;
    let second = greet(&listener)?;
    drop(listener);

    let mut update = Vec::new();
    io::stdin().read_to_end(&mut update)?;

    thread::scope(|scope| {
        let writer = scope.spawn(|| send(first, &update));
        send(second, &update)?;
        writer.join().unwrap()
    })
}
