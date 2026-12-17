use std::env;
use std::net::{Ipv4Addr, SocketAddr, SocketAddrV4};
use std::process::ExitCode;
use wasmtime::component::{Component, Linker, ResourceTable, types::ComponentItem};
use wasmtime::{Config, Engine, Result, Store, bail, ensure, format_err};
use wasmtime_wasi::{WasiCtx, WasiCtxView, WasiView, p2, p3, sockets::SocketAddrUse};

const GRANT: &str = "ALUNAN_WASI_CONNECT";

struct Host {
    ctx: WasiCtx,
    table: ResourceTable,
}

impl WasiView for Host {
    fn ctx(&mut self) -> WasiCtxView<'_> {
        WasiCtxView {
            ctx: &mut self.ctx,
            table: &mut self.table,
        }
    }
}

fn grant(value: &str) -> Option<SocketAddrV4> {
    let peer = value.parse::<SocketAddrV4>().ok()?;
    (peer.ip() == &Ipv4Addr::LOCALHOST && peer.port() != 0 && value == peer.to_string())
        .then_some(peer)
}

fn permits(peer: SocketAddrV4, addr: SocketAddr, usage: SocketAddrUse) -> bool {
    match usage {
        SocketAddrUse::TcpConnect => addr == SocketAddr::V4(peer),
        SocketAddrUse::TcpBind => addr == SocketAddr::from((Ipv4Addr::UNSPECIFIED, 0)),
        _ => false,
    }
}

async fn run() -> Result<ExitCode> {
    let mut args = env::args_os().skip(1);
    let (Some(path), None) = (args.next(), args.next()) else {
        bail!("usage: alunan-wasi-loopback COMPONENT.wasm");
    };
    let peer = env::var(GRANT)
        .ok()
        .and_then(|value| grant(&value))
        .ok_or_else(|| {
            format_err!("expected {GRANT}=127.0.0.1:port with a decimal port in 1..=65535")
        })?;

    let mut config = Config::new();
    config
        .wasm_component_model_async(true)
        .wasm_component_model_more_async_builtins(true);
    let engine = Engine::new(&config)?;
    let component = Component::from_file(&engine, path)?;
    let ty = component.component_type();
    // Wasmtime reports the same TcpBind for connect and an explicit bind to 0.0.0.0:0.
    for (_, import) in ty.imports(&engine) {
        if let ComponentItem::ComponentInstance(instance) = import.ty {
            for method in ["[method]tcp-socket.start-bind", "[method]tcp-socket.bind"] {
                ensure!(
                    instance.get_export(&engine, method).is_none(),
                    "explicit TCP bind is unavailable"
                );
            }
        }
    }

    let ctx = WasiCtx::builder()
        .env(GRANT, peer.to_string())
        .allow_tcp(true)
        .allow_udp(false)
        .allow_ip_name_lookup(false)
        .socket_addr_check(move |addr, usage| Box::pin(async move { permits(peer, addr, usage) }))
        .build();
    let mut store = Store::new(
        &engine,
        Host {
            ctx,
            table: ResourceTable::new(),
        },
    );
    let mut linker = Linker::new(&engine);
    let result = if ty.get_export(&engine, "wasi:cli/run@0.2.12").is_some() {
        p2::add_to_linker_async(&mut linker)?;
        let command =
            p2::bindings::Command::instantiate_async(&mut store, &component, &linker).await?;
        command.wasi_cli_run().call_run(&mut store).await?
    } else if ty.get_export(&engine, "wasi:cli/run@0.3.3").is_some() {
        p3::add_to_linker(&mut linker)?;
        let command =
            p3::bindings::Command::instantiate_async(&mut store, &component, &linker).await?;
        store
            .run_concurrent(async move |store| command.wasi_cli_run().call_run(store).await)
            .await??
    } else {
        bail!("expected a WASI 0.2.12 or 0.3.3 command");
    };
    Ok(match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(()) => ExitCode::FAILURE,
    })
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> ExitCode {
    run().await.unwrap_or_else(|error| {
        eprintln!("alunan-wasi-loopback: {error:#}");
        ExitCode::from(2)
    })
}

#[test]
fn restrict_address_and_operation_independently() {
    use SocketAddrUse::*;
    let peer = SocketAddrV4::new(Ipv4Addr::LOCALHOST, 8080);
    for (usage, addr) in [
        (TcpConnect, "127.0.0.2:8080"),
        (TcpConnect, "[::ffff:127.0.0.1]:8080"),
        (TcpBind, "127.0.0.1:0"),
        (TcpBind, "0.0.0.0:8080"),
        (TcpBind, "[::]:0"),
        (TcpListen, "0.0.0.0:0"),
        (TcpAccept, "127.0.0.1:8080"),
        (UdpSend, "127.0.0.1:8080"),
    ] {
        assert!(
            !permits(peer, addr.parse().unwrap(), usage),
            "{usage:?} {addr}"
        );
    }
}
