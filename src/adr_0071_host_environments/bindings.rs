//! Reviewed operation names, grants and adapter entries for revision 1.
//! Only compiler-owned declarations and instructions can select a row.
use crate::adr_0069_compilation_targets::Backend;

pub struct Binding {
    pub service: &'static str,
    pub method: &'static str,
    grant: &'static str,
    pub source: &'static str,
    pub entry: &'static str,
}

macro_rules! bindings {
    ($($service:ident.$method:ident => $entry:ident in $file:literal, $grant:literal;)*) => {
        &[$(Binding {
            service: stringify!($service),
            method: stringify!($method),
            grant: $grant,
            source: concat!("src/", $file),
            entry: stringify!($entry),
        }),*]
    };
}

const NATIVE: &[Binding] = bindings! {
    Stdin.read => read_input in "adr_0039_native_backend/runtime.c", "inherited stdin";
    Stdout.line => Stdout_line in "adr_0071_host_environments/native.c", "inherited stdout";
    Stderr.line => Stderr_line in "adr_0071_host_environments/native.c", "inherited stderr";
    Stdout.write => Stdout_write in "adr_0071_host_environments/native.c", "inherited stdout";
    Stderr.write => Stderr_write in "adr_0071_host_environments/native.c", "inherited stderr";
    Stdout.writeWhenReady => Stdout_writeWhenReady in "adr_0071_host_environments/native.c", "inherited stdout";
    Stderr.writeWhenReady => Stderr_writeWhenReady in "adr_0071_host_environments/native.c", "inherited stderr";
    Entropy.fill => Entropy_fill in "adr_0071_host_environments/native.c", "system random source";
    MonoNow.now => MonoNow_now in "adr_0071_host_environments/native.c", "monotonic clock";
    WallNow.now => WallNow_now in "adr_0071_host_environments/native.c", "wall clock";
    SharedInspect.size => shared_range in "adr_0071_host_environments/shared.c", "ALUNAN_SHARED_INSPECT=sysv:N";
    SharedAttach.readOnly => attach_shared in "adr_0071_host_environments/shared.c", "ALUNAN_SHARED_ATTACH=sysv:N";
    SharedRead.byte => SharedRead_byte in "adr_0071_host_environments/shared.c", "ALUNAN_SHARED_READ=sysv:N:offset:length";
    SharedDetach.release => detach_shared in "adr_0071_host_environments/shared.c", "owned read-only attachment";
    Spawn.run => Spawn_run in "adr_0071_host_environments/child.c", "ALUNAN_SPAWN=absolute executable path";
    Spawn.capture => Spawn_capture in "adr_0071_host_environments/child.c", "ALUNAN_TOOLS=1, ALUNAN_TOOL_<id>=absolute executable path, ALUNAN_ARGV_<id>=all for arguments, ALUNAN_ENV_<id>=all for environment";
    Spawn.capturePair => Spawn_capturePair in "adr_0071_host_environments/child.c", "ALUNAN_TOOLS=1, ALUNAN_PARALLEL_TOOLS=1, ALUNAN_TOOL_<id>=absolute executable path, ALUNAN_ARGV_<id>=all for arguments, ALUNAN_ENV_<id>=all for environment";
    ChildWait.wait => wait_child in "adr_0071_host_environments/child.c", "owned child";
    SignalSend.cancel => cancel_child in "adr_0071_host_environments/child.c", "owned child on shutdown";
    Threads.consumeOnWorker => consume_worker in "adr_0071_host_environments/native.c", "ALUNAN_THREADS=one or all";
    Threads.mutateOnWorker => mutate_worker in "adr_0071_host_environments/native.c", "ALUNAN_THREADS=one or all";
    Threads.splitOnWorkers => split_workers in "adr_0071_host_environments/native.c", "ALUNAN_THREADS=all";
    Threads.partitionOnWorkers => partition_workers in "adr_0071_host_environments/native.c", "ALUNAN_THREADS=all";
    Threads.cutOnWorkers => cut_workers in "adr_0071_host_environments/native.c", "ALUNAN_THREADS=all";
    Threads.parallel => run_parallel in "adr_0071_host_environments/native.c", "ALUNAN_THREADS=all";
    Threads.post => Threads_post in "adr_0071_host_environments/native.c", "scoped worker inbox";
    Threads.receiveWord => Threads_receiveWord in "adr_0071_host_environments/native.c", "scoped worker inbox";
    Threads.count => Threads_count in "adr_0071_host_environments/native.c", "available CPUs";
    Threads.stopping => Threads_stopping in "adr_0071_host_environments/native.c", "shutdown flag";
    NetAccept.poll => NetAccept_poll in "adr_0071_host_environments/network.c", "active connection scope";
    NetAccept.pollFor => NetAccept_pollFor in "adr_0071_host_environments/network.c", "active connection scope";
    NetAccept.ready => NetAccept_ready in "adr_0071_host_environments/network.c", "active connection scope";
    NetAccept.resume => NetAccept_resume in "adr_0071_host_environments/network.c", "active connection scope";
    NetAccept.next => serve_connections in "adr_0071_host_environments/network.c", "ALUNAN_LISTEN=IPv4:port or [IPv6]:port";
    Resolve.lookup => with_resolved_connection in "adr_0071_host_environments/network.c", "ALUNAN_RESOLVE=hostname:port, up to 8 numeric ALUNAN_CONNECT grants";
    Resolve.matches => Resolve_matches in "adr_0071_host_environments/network.c", "ALUNAN_RESOLVE=hostname:port";
    NetConnect.open => with_connection in "adr_0071_host_environments/network.c", "ALUNAN_CONNECT=IPv4:port or [IPv6]:port";
    NetClose.close => close_stream in "adr_0071_host_environments/network.c", "scoped TcpStream owner";
    NetReceive.read => NetReceive_read in "adr_0071_host_environments/network.c", "scoped TcpStream loan";
    NetReceive.wait => NetReceive_wait in "adr_0071_host_environments/network.c", "scoped TcpStream loan";
    NetReceive.deadline => NetReceive_deadline in "adr_0071_host_environments/network.c", "scoped TcpStream loan";
    NetReceive.readBefore => NetReceive_readBefore in "adr_0071_host_environments/network.c", "scoped TcpStream loan";
    NetReceive.readUntilBefore => NetReceive_readUntilBefore in "adr_0071_host_environments/network.c", "scoped TcpStream loan";
    NetSend.deadline => NetSend_deadline in "adr_0071_host_environments/network.c", "scoped TcpStream loan";
    NetSend.writeBefore => NetSend_writeBefore in "adr_0071_host_environments/network.c", "scoped TcpStream loan";
    NetSend.write => NetSend_write in "adr_0071_host_environments/network.c", "scoped TcpStream loan";
    HandleExport.transfer => HandleExport_transfer in "adr_0071_host_environments/transfer.c", "ALUNAN_HANDLE_EXPORT=fd:N";
    HandleImport.acceptRead => accept_read in "adr_0071_host_environments/transfer.c", "ALUNAN_HANDLE_IMPORT=fd:N";
    SocketPair.local => transfer_pair in "adr_0071_host_environments/transfer.c", "private Unix datagram pair";
    NetSend.sendHandle => send_handle in "adr_0071_host_environments/transfer.c", "private sender";
    NetReceive.receiveHandle => receive_handle in "adr_0071_host_environments/transfer.c", "private receiver";
    HandleClose.releasePair => release_pair in "adr_0071_host_environments/transfer.c", "both socket owners";
    FsRead.readReceived => read_received in "adr_0071_host_environments/transfer.c", "ALUNAN_HANDLE_READ=fd:N";
    FsClose.closeReceived => close_received in "adr_0071_host_environments/transfer.c", "received files";
    FsOpenWrite.replace => FsOpenWrite_replace in "adr_0071_host_environments/publish.c", "new sibling under ALUNAN_DIR_CREATE";
    FsCreate.reserve => reserve_sibling in "adr_0071_host_environments/publish.c", "ALUNAN_DIR_CREATE=managed:/absolute/directory";
    FsWrite.populate => populate_sibling in "adr_0071_host_environments/publish.c", "exclusive sibling";
    FsSync.syncSibling => sync_publication in "adr_0071_host_environments/publish.c", "exclusive sibling";
    FsSync.syncDirectory => sync_publication in "adr_0071_host_environments/publish.c", "ALUNAN_DIR_SYNC=managed:/absolute/directory";
    FsClose.release => close_publication in "adr_0071_host_environments/publish.c", "publication owners";
    FsRemove.removeSibling => remove_sibling in "adr_0071_host_environments/publish.c", "temporary cleanup and destination replacement";
    FsRename.publish => publish_sibling in "adr_0071_host_environments/publish.c", "ALUNAN_DIR_RENAME=managed:/absolute/directory";
    FsList.scan => scan_entry in "adr_0071_host_environments/walk.c", "ALUNAN_DIR_LIST=managed:/absolute/directory";
    FsInspect.beginTree => FsInspect_beginTree in "adr_0071_host_environments/walk.c", "ALUNAN_DIR_INSPECT=managed:/absolute/directory";
    FsInspect.nextTree => FsInspect_nextTree in "adr_0071_host_environments/walk.c", "ALUNAN_DIR_INSPECT=managed:/absolute/directory";
    FsInspect.endTree => FsInspect_endTree in "adr_0071_host_environments/walk.c", "ALUNAN_DIR_INSPECT=managed:/absolute/directory";
    FsInspect.walk => FsInspect_walk in "adr_0071_host_environments/walk.c", "ALUNAN_DIR_INSPECT=managed:/absolute/directory";
    FsOpenRead.descend => descend in "adr_0071_host_environments/walk.c", "ALUNAN_DIR_DESCEND=managed:/absolute/directory";
    FsList.entries => FsList_entries in "adr_0071_host_environments/list.c", "ALUNAN_DIR_LIST=managed:/absolute/directory";
    FsOpenRead.openRead => grant_read in "adr_0071_host_environments/files.c", "ReadDir loan";
    FsOpenAppend.openAppend => grant_append in "adr_0071_host_environments/files.c", "AppendDir loan";
    FsRead.read => read_regular in "adr_0071_host_environments/files.c", "ReadFile loan";
    FsRead.readAt => read_regular_at in "adr_0071_host_environments/files.c", "ReadFile loan";
    FsAppend.append => append_regular in "adr_0071_host_environments/files.c", "AppendFile loan";
    FsAppend.appendSome => append_prefix in "adr_0071_host_environments/files.c", "AppendFile loan";
    FsSync.sync => sync_regular in "adr_0071_host_environments/files.c", "AppendFile loan";
    FsClose.close => close_regular in "adr_0071_host_environments/files.c", "file owner";
};

pub(super) const LOOPBACK: &[Binding] = bindings! {
    Environment.peer => get_environment in "adr_0071_host_environments/wasi_tcp.c", "cli/environment";
    Network.instance => instance_network in "adr_0071_host_environments/wasi_tcp.c", "sockets/instance-network";
    TcpCreate.create => create_tcp_socket in "adr_0071_host_environments/wasi_tcp.c", "sockets/tcp-create-socket";
    TcpConnect.exchange => TcpConnect_exchange in "adr_0071_host_environments/wasi_tcp.c", "sockets/tcp";
    Poll.block => block_tcp in "adr_0071_host_environments/wasi_tcp.c", "io/poll";
    TcpSend.send => exchange_bytes in "adr_0071_host_environments/wasi_tcp.c", "io/streams";
    TcpReceive.receive => exchange_bytes in "adr_0071_host_environments/wasi_tcp.c", "io/streams";
};

const LOOPBACK_STREAMS: &[Binding] = bindings! {
    Environment.peer => get_environment in "adr_0071_host_environments/wasi_tcp.c", "cli/environment";
    Network.instance => connect_loopback in "adr_0071_host_environments/wasi_tcp.c", "sockets/types";
    TcpCreate.create => create_tcp_socket in "adr_0071_host_environments/wasi_tcp.c", "sockets/types";
    TcpConnect.exchange => TcpConnect_exchange in "adr_0071_host_environments/wasi_tcp.c", "sockets/types";
    Poll.block => connect_loopback in "adr_0071_host_environments/wasi_tcp.c", "sockets/types";
    TcpSend.send => send_request in "adr_0071_host_environments/wasi_tcp.c", "sockets/types";
    TcpReceive.receive => receive_reply in "adr_0071_host_environments/wasi_tcp.c", "sockets/types";
};

const COMPONENT: &[Binding] = bindings! {
    WasiPreopens.directories => wasi_directories in "adr_0071_host_environments/wasi_file.c", "filesystem/preopens";
    WasiOpen.openAt => wasi_open_at in "adr_0071_host_environments/wasi_file.c", "filesystem/types";
    WasiFileRead.load => WasiFileRead_load in "adr_0071_host_environments/wasi_file.c", "filesystem/types";
    Stdin.read => read_input in "adr_0071_host_environments/wasi.c", "cli/stdin";
    Stdout.line => Stdout_line in "adr_0071_host_environments/wasi.c", "cli/stdout";
    Stderr.line => Stderr_line in "adr_0071_host_environments/wasi.c", "cli/stderr";
    Stdout.write => Stdout_write in "adr_0071_host_environments/wasi.c", "cli/stdout";
    Stderr.write => Stderr_write in "adr_0071_host_environments/wasi.c", "cli/stderr";
    Entropy.fill => Entropy_fill in "adr_0071_host_environments/wasi.c", "random/random";
    MonoNow.now => MonoNow_now in "adr_0071_host_environments/wasi.c", "clocks/monotonic-clock";
    WallNow.now => WallNow_now in "adr_0071_host_environments/wasi.c", "clocks/wall-clock";
};

const BOARD: &[Binding] = bindings! {
    ProbeRead.sample => ProbeRead_sample in "adr_0071_host_environments/chip_a.c", "SensorPort 0x40000000";
    ProbeWrite.request => ProbeWrite_request in "adr_0071_host_environments/chip_a.c", "SensorPort 0x40000020..0x40000030";
    LampWrite.set => LampWrite_set in "adr_0071_host_environments/chip_a.c", "Lamp 0x40000004, status 0x40000008 bit 0";
    EventDma.capture => EventDma_capture in "adr_0071_host_environments/chip_a.c", "Events DMA 0x40000030..0x4000003c";
    EventsQuery.overrun => EventsQuery_overrun in "adr_0071_host_environments/chip_a.c", "Events 0x40000010 bit 1";
    OverrunAck.clear => OverrunAck_clear in "adr_0071_host_environments/chip_a.c", "Events 0x40000010 bit 1";
    LineConfigure.enable => LineConfigure_enable in "adr_0071_host_environments/chip_a.c", "Irq0 0x40000014";
    LineConfigure.disable => LineConfigure_disable in "adr_0071_host_environments/chip_a.c", "Irq0 0x40000014";
};

// Standalone files using the original glob prelude lower line directly
// to the runtime writer. Modular commands receive a service table.
pub const FLAT_LINE: Binding = Binding {
    service: "Stdout",
    method: "line",
    grant: "inherited stdout",
    source: "src/adr_0039_native_backend/runtime.c",
    entry: "write_line",
};

pub const FLAT_DIAGNOSTIC: Binding = Binding {
    service: "Stderr",
    grant: "inherited stderr",
    ..FLAT_LINE
};

impl Backend {
    pub fn bindings(self) -> impl Iterator<Item = &'static Binding> {
        let rows = match self {
            Self::Darwin | Self::Linux(_) => NATIVE,
            Self::Wasi(_) => COMPONENT,
            Self::Thumb => BOARD,
        };
        let tcp = match self {
            Self::Wasi("0.2.12") => LOOPBACK,
            Self::Wasi("0.3.3") => LOOPBACK_STREAMS,
            _ => &[],
        };
        rows.iter().chain(tcp)
    }

    pub fn binding(self, service: &str, method: &str) -> Option<&'static Binding> {
        let mut matches = self
            .bindings()
            .filter(|row| row.service == service && row.method == method);
        let row = matches.next()?;
        matches.next().is_none().then_some(row)
    }

    pub fn adapter(self, service: &str, method: &str) -> Result<&'static str, String> {
        self.binding(service, method)
            .map(|row| row.entry)
            .ok_or_else(|| format!("no binding for {service}.{method}"))
    }
}

impl Binding {
    pub fn declaration(&self) -> &'static str {
        if self.entry == "write_line" {
            return "src/adr_0036_compiler_architecture/lower.rs";
        }
        match (self.service, self.method) {
            ("Stdin", _) => "src/adr_0036_compiler_architecture/lower.rs",
            ("SharedInspect" | "SharedAttach" | "SharedRead" | "SharedDetach", _) => {
                "src/adr_0071_host_environments/shared.alu"
            }
            ("Spawn" | "ChildWait" | "SignalSend", _) => "src/adr_0071_host_environments/child.alu",
            (
                "Threads",
                "parallel" | "consumeOnWorker" | "mutateOnWorker" | "splitOnWorkers"
                | "partitionOnWorkers" | "cutOnWorkers",
            ) => "src/adr_0071_host_environments/parallel.alu",
            ("NetAccept", "next") => "src/adr_0071_host_environments/serve.alu",
            ("NetConnect" | "Resolve", _) => "src/adr_0071_host_environments/connect.alu",
            ("ProbeRead" | "ProbeWrite", _) => "src/library/sensor.alu",
            ("LampWrite", _) => "src/library/lamp.alu",
            ("EventDma" | "EventsQuery" | "LineConfigure" | "OverrunAck", _) => {
                "src/adr_0071_host_environments/chip_a.alu"
            }
            _ if self.source == "src/adr_0071_host_environments/transfer.c" => {
                "src/adr_0071_host_environments/transfer.alu"
            }
            _ if self.source == "src/adr_0071_host_environments/publish.c" => {
                "src/adr_0071_host_environments/publish.alu"
            }
            _ if self.source == "src/adr_0071_host_environments/wasi_tcp.c" => {
                "src/adr_0071_host_environments/wasi_tcp.alu"
            }
            ("WasiPreopens" | "WasiOpen" | "WasiFileRead", _) => {
                "src/adr_0071_host_environments/wasi_file.alu"
            }
            ("FsList" | "FsInspect", _) | ("FsOpenRead", "descend") => {
                "src/adr_0071_host_environments/list.alu"
            }
            (s, _) if s.starts_with("Fs") => "src/adr_0036_compiler_architecture/lower/append.rs",
            _ => "src/adr_0071_host_environments/services.alu",
        }
    }

    pub fn grant(&self, backend: Backend) -> &'static str {
        match (backend, self.service, self.method) {
            (Backend::Wasi("0.3.3"), "WallNow", _) => "clocks/system-clock",
            (Backend::Darwin, "Threads", "count") => "online CPUs via sysconf",
            (Backend::Linux(_), "Threads", "count") => "CPU affinity via sched_getaffinity",
            _ => self.grant,
        }
    }
}
