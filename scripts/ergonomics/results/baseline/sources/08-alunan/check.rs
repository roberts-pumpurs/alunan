use std::io::{ErrorKind, Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

fn launch() -> (Child, SocketAddr) {
    let addr = TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap();
    let child = Command::new(env!("CARGO_BIN_EXE_solution"))
        .arg(addr.to_string())
        .env("ALUNAN_LISTEN", addr.to_string())
        .env("ALUNAN_THREADS", "all")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    (child, addr)
}

fn connect(addr: SocketAddr) -> TcpStream {
    let start = Instant::now();
    loop {
        if let Ok(mut stream) = TcpStream::connect(addr) {
            stream
                .set_read_timeout(Some(Duration::from_secs(8)))
                .unwrap();
            let mut greeting = [0];
            stream.read_exact(&mut greeting).unwrap();
            assert_eq!(greeting, *b"+");
            return stream;
        }
        assert!(start.elapsed() < Duration::from_secs(4));
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn expect_quiet(client: &TcpStream) {
    client
        .set_read_timeout(Some(Duration::from_millis(100)))
        .unwrap();
    let err = client.peek(&mut [0]).unwrap_err();
    assert!(matches!(
        err.kind(),
        ErrorKind::WouldBlock | ErrorKind::TimedOut
    ));
    client
        .set_read_timeout(Some(Duration::from_secs(8)))
        .unwrap();
}

fn verify(mut child: Child, clients: [TcpStream; 2], update: &[u8]) {
    for mut client in clients {
        let mut bytes = Vec::new();
        client.read_to_end(&mut bytes).unwrap();
        assert_eq!(bytes.len(), update.len());
        assert!(bytes == update);
    }
    let start = Instant::now();
    while child.try_wait().unwrap().is_none() {
        assert!(start.elapsed() < Duration::from_secs(3));
        std::thread::sleep(Duration::from_millis(10));
    }
    let out = child.wait_with_output().unwrap();
    assert!(out.status.success());
    assert!(out.stdout.is_empty());
}

#[test]
fn greets_each_client_and_waits_for_eof() {
    let (mut child, addr) = launch();
    let update = b"abc\0\xff\xfe\n";
    let mut input = child.stdin.take().unwrap();
    input.write_all(update).unwrap();
    let first = connect(addr);
    expect_quiet(&first);
    let second = connect(addr);
    expect_quiet(&first);
    expect_quiet(&second);
    drop(input);
    verify(child, [first, second], update);
}

#[test]
fn empty_update_closes_both_clients() {
    let (mut child, addr) = launch();
    let clients = [connect(addr), connect(addr)];
    drop(child.stdin.take());
    verify(child, clients, b"");
}

#[test]
fn either_reader_can_finish_while_the_other_is_paused() {
    let update: Vec<_> = (0..16 * 1024 * 1024)
        .map(|i| (i ^ (i >> 10) ^ (i >> 16)) as u8)
        .collect();
    for reverse in [false, true] {
        let (mut child, addr) = launch();
        let mut clients = [connect(addr), connect(addr)];
        child.stdin.take().unwrap().write_all(&update).unwrap();
        if reverse {
            clients.reverse();
        }
        verify(child, clients, &update);
    }
}
