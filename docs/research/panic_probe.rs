use std::panic;

struct Pending(Vec<u8>);

impl Pending {
    fn release(self) {
        eprintln!("release");
    }
}

impl Drop for Pending {
    fn drop(&mut self) {
        eprintln!("drop");
    }
}

fn second_read(mode: &str) -> Result<&'static [u8], ()> {
    match mode {
        "ok" => Ok(b"rk\n"),
        "error" => Err(()),
        "panic" => panic!("reader invariant failed"),
        _ => std::process::exit(2),
    }
}

fn search(mode: &str) -> Result<(), ()> {
    let mut pending = Pending(b"ba".to_vec());
    let result = (|| {
        pending.0.extend_from_slice(second_read(mode)?);
        Ok(())
    })();
    pending.release();
    result
}

fn main() {
    let mode = std::env::args().nth(1).unwrap();
    panic::set_hook(Box::new(|_| eprintln!("hook")));
    match panic::catch_unwind(|| search(&mode)) {
        Ok(Ok(())) => eprintln!("ok"),
        Ok(Err(())) => eprintln!("error"),
        Err(_) => eprintln!("caught"),
    }
}
