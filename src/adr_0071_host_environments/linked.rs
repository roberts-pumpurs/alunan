//! Inspect dynamic references before replacing a native executable.
//! The admitted adapter still determines arguments (for example the
//! openat2 operation passed to syscall) and the scope of each resource.
use super::{Program, Ty, native, reachable, requests};
use crate::adr_0069_compilation_targets::{Backend, LinuxAbi, Target};
use object::{Architecture, BinaryFormat, NameOrOrdinal, Object, ObjectKind};
use std::{collections::BTreeSet, path::Path};

pub fn verify(
    program: Option<&Program>,
    path: &Path,
    target: Target,
    bridge: Option<&crate::adr_0091_cargo_integration::Bridge>,
) -> Result<(), String> {
    let native_std = bridge.filter(|b| b.archive.native_std);
    let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
    let image = object::File::parse(&*bytes).map_err(|e| e.to_string())?;
    let (format, arch, libraries): (_, _, &[&str]) = match target.backend {
        Backend::Darwin => (
            BinaryFormat::MachO,
            Architecture::Aarch64,
            &["/usr/lib/libSystem.B.dylib"],
        ),
        Backend::Linux(LinuxAbi::Aarch64) => (
            BinaryFormat::Elf,
            Architecture::Aarch64,
            &["libc.so.6", "libpthread.so.0", "ld-linux-aarch64.so.1"],
        ),
        Backend::Linux(LinuxAbi::X86_64) => (
            BinaryFormat::Elf,
            Architecture::X86_64,
            &["libc.so.6", "libpthread.so.0", "ld-linux-x86-64.so.2"],
        ),
        Backend::Wasi(_) | Backend::Thumb => {
            return Err(format!("no native import profile for {}", target.name));
        }
    };
    if image.format() != format
        || image.architecture() != arch
        || !image.is_little_endian()
        || !image.is_64()
        || image.kind() != ObjectKind::Executable
    {
        return Err(format!("expected a {} executable", target.name));
    }
    for library in image.import_libraries().map_err(|e| e.to_string())? {
        let library = library.map_err(|e| e.to_string())?;
        let name = std::str::from_utf8(library.name()).map_err(|e| e.to_string())?;
        let backtrace = native_std.is_some() && format == BinaryFormat::Elf && name == "libdl.so.2";
        if !libraries.contains(&name) && !backtrace {
            return Err(format!("unexpected native library {name}"));
        }
    }
    let mut allowed = imports(program, target.backend)?;
    if native_std.is_some() {
        // The pinned Rust panic handler formats diagnostics and can read debug
        // images even under panic=abort. These are process-wide imports.
        allowed.extend([
            "close", "getcwd", "getenv", "malloc", "munmap", "realloc", "strlen", "write", "writev",
        ]);
        if format == BinaryFormat::MachO {
            allowed.extend([
                "_Unwind_Backtrace",
                "_Unwind_GetDataRelBase",
                "_Unwind_GetIP",
                "_Unwind_GetIPInfo",
                "_Unwind_GetLanguageSpecificData",
                "_Unwind_GetRegionStart",
                "_Unwind_GetTextRelBase",
                "_Unwind_Resume",
                "_Unwind_SetGR",
                "_Unwind_SetIP",
                "_dyld_get_image_header",
                "_dyld_get_image_name",
                "_dyld_get_image_vmaddr_slide",
                "_dyld_image_count",
                "_tlv_atexit",
                "closedir",
                "dirfd",
                "dispatch_release",
                "dispatch_semaphore_create",
                "dispatch_semaphore_signal",
                "dispatch_semaphore_wait",
                "fstat",
                "mmap",
                "open",
                "opendir",
                "pthread_mutex_destroy",
                "pthread_mutex_init",
                "pthread_mutex_lock",
                "pthread_mutex_trylock",
                "pthread_mutex_unlock",
                "pthread_mutexattr_destroy",
                "pthread_mutexattr_init",
                "pthread_mutexattr_settype",
                "pthread_threadid_np",
                "readdir",
                "strerror_r",
            ]);
        } else {
            allowed.extend([
                "__cxa_thread_atexit_impl",
                "__fxstat64",
                "__xpg_strerror_r",
                "__xstat64",
                "dl_iterate_phdr",
                "dladdr",
                "dlsym",
                "fflush",
                "fprintf",
                "fwrite",
                "gettid",
                "lseek64",
                "mmap64",
                "open64",
                "pthread_key_create",
                "pthread_key_delete",
                "pthread_rwlock_rdlock",
                "pthread_rwlock_unlock",
                "pthread_rwlock_wrlock",
                "pthread_setspecific",
                "read",
                "readlink",
                "realpath",
                "snprintf",
                "statx",
                "stderr",
                "syscall",
            ]);
        }
    }
    let mut actual = BTreeSet::new();
    for import in image.imports().map_err(|e| e.to_string())? {
        let import = import.map_err(|e| e.to_string())?;
        let NameOrOrdinal::Name(bytes) = import.name() else {
            return Err("expected named native import".into());
        };
        let mut name = std::str::from_utf8(bytes).map_err(|e| e.to_string())?;
        if format == BinaryFormat::MachO {
            name = name
                .strip_prefix('_')
                .ok_or_else(|| format!("unexpected native import {name}"))?;
        }
        actual.insert(name);
    }
    if let Some(bridge) = native_std {
        let entropy = if format == BinaryFormat::MachO {
            "CCRandomGenerateBytes"
        } else {
            "getrandom"
        };
        if actual.contains(entropy) {
            if bridge.native_entropy {
                allowed.insert(entropy);
                if format == BinaryFormat::Elf {
                    allowed.insert("poll");
                }
            } else if !allowed.contains(entropy) {
                return Err(format!(
                    "unexpected native import {entropy}: Rust std needs rust.native-entropy in the root package naming the sole Rust dependency"
                ));
            }
        }
    }
    if let Some(name) = actual.difference(&allowed).next() {
        return Err(format!("unexpected native import {name}"));
    }
    Ok(())
}

fn imports(program: Option<&Program>, backend: Backend) -> Result<BTreeSet<&'static str>, String> {
    let darwin = backend == Backend::Darwin;
    // The compiler can lower ordinary copies, comparisons and failure
    // paths to these calls even in a core-only command.
    let mut names = BTreeSet::from([
        "abort",
        "_Exit",
        "bcmp",
        "bzero",
        "memcmp",
        "memchr",
        "memcpy",
        "memmove",
        "memset",
        "__stack_chk_fail",
        "__stack_chk_guard",
    ]);
    if darwin {
        names.extend([
            "__chkstk_darwin",
            "__memcpy_chk",
            "__memmove_chk",
            "__memset_chk",
            "__error",
            "_tlv_bootstrap",
        ]);
    } else {
        names.extend(["__libc_start_main", "__errno_location", "__tls_get_addr"]);
    }
    let Some(program) = program else {
        names.extend(["posix_memalign", "free"]);
        return Ok(names);
    };
    if let Some(crate::adr_0091_cargo_integration::Allocator::System) =
        program.aliases.visibility.rust.allocator
    {
        names.extend(["posix_memalign", "free"]);
    }
    let entry = program.command.ok_or(crate::compiler::ENTRY_ERROR)?;
    let mut directory = false;
    for (_, ty) in &program.signatures[entry].params {
        match ty {
            Ty::Arguments => {
                names.insert("strlen");
            }
            Ty::Allocator(_) => names.extend(["malloc", "free"]),
            Ty::AppendDir(_) if native(program) => {
                directory = true;
                if darwin {
                    names.insert("_availability_version_check");
                }
                names.extend(["getenv", "strncmp", "open", "close"]);
            }
            Ty::AppendFile(_) | Ty::AppendDir(_) | Ty::Capability(..) => {
                names.insert("signal");
            }
            _ => {}
        }
    }
    for i in reachable(program, entry) {
        for request in requests(program, i).into_iter().filter(|r| r.host) {
            if directory && matches!(request.service, "Stdin" | "Stdout" | "Stderr") {
                names.insert("fcntl");
            }
            match request.service {
                "Stdin" => names.extend(["read"]),
                "Stdout" | "Stderr" => {
                    names.extend(["write", "signal"]);
                    if request.method == Some("writeWhenReady") {
                        names.insert("poll");
                    }
                }
                "Entropy" => names.extend([if darwin { "getentropy" } else { "getrandom" }]),
                "MonoNow" | "WallNow" => names.extend(["clock_gettime"]),
                "HandleExport" | "HandleImport" => {
                    names.extend(["getenv", "strcmp", "strncmp", "strtol", "fcntl"]);
                    names.insert(if darwin { "fstat" } else { "__fxstat" });
                }
                "SocketPair" => names.extend(["socketpair"]),
                "HandleClose" => names.extend(["close"]),
                "FsInspect" => {
                    if request.method == Some("beginTree") {
                        names.extend(["sigaction", "sigemptyset", "malloc", "free"]);
                    }
                    names.insert(if darwin { "fstatat" } else { "__fxstatat" });
                }
                "FsOpenRead" if request.method == Some("descend") => {
                    names.insert("openat");
                }
                "FsOpenRead" | "FsOpenAppend" => {
                    names.extend(["strchr", "fcntl", "close"]);
                    if darwin {
                        names.extend(["openat", "fstat"]);
                    } else {
                        names.extend(["syscall", "__fxstat"]);
                    }
                }
                "FsOpenWrite" => {
                    names.extend(["getenv", "strncmp", "strlen", "strcmp", "open", "fcntl"])
                }
                "FsCreate" => names.extend(["openat"]),
                "FsWrite" => names.extend(["write"]),
                "FsRename" => names.extend(["renameat"]),
                "FsRemove" => names.extend(["unlinkat"]),
                "FsList" => names.extend([
                    "getenv",
                    "strncmp",
                    "strlen",
                    "open",
                    "close",
                    "fdopendir",
                    "readdir",
                    "closedir",
                    "strcmp",
                    "fcntl",
                ]),
                "FsRead" if request.method == Some("readAt") => names.extend(["pread"]),
                "FsRead" => names.extend(["read"]),
                "FsAppend" => names.extend(["write"]),
                "FsSync" => names.extend(["fsync"]),
                "FsClose" => names.extend(["close"]),
                "SharedAttach" => names.extend([
                    "getenv",
                    "strcmp",
                    "strncmp",
                    "strlen",
                    "strtoul",
                    "shmat",
                    "sigaction",
                    "sigemptyset",
                ]),
                "SharedInspect" => names.extend(["shmctl"]),
                "SharedDetach" => names.extend(["shmdt"]),
                "SharedRead" => (),
                "ChildWait" => names.extend(["waitpid", "poll"]),
                "SignalSend" => names.extend(["kill"]),
                "Spawn" => {
                    if matches!(request.method, Some("capture" | "capturePair")) {
                        names.extend(["strcmp", "strncmp", "strlen"]);
                        if darwin {
                            names.extend([
                                "pipe",
                                "fcntl",
                                "close",
                                "read",
                                "posix_spawn_file_actions_adddup2",
                            ]);
                        }
                    }
                    names.extend([
                        "getenv",
                        "sigaction",
                        "sigemptyset",
                        "sigismember",
                        "sigprocmask",
                    ]);
                    if darwin {
                        names.extend([
                            "sigaddset",
                            "posix_spawn",
                            "posix_spawnattr_init",
                            "posix_spawnattr_destroy",
                            "posix_spawnattr_setsigmask",
                            "posix_spawnattr_setsigdefault",
                            "posix_spawnattr_setflags",
                            "posix_spawn_file_actions_init",
                            "posix_spawn_file_actions_destroy",
                            "posix_spawn_file_actions_addopen",
                        ]);
                    } else {
                        names.extend([
                            "opendir", "dirfd", "readdir", "closedir", "strtol", "open", "close",
                            "fcntl", "dup2", "signal", "pipe2", "fork", "execve", "read", "write",
                        ]);
                    }
                }
                "Threads" => {
                    match request.method {
                        Some("post") => {
                            names.insert("write");
                        }
                        Some("receiveWord") => {
                            names.extend(["pipe", "close", "poll"]);
                        }
                        _ => {}
                    }
                    if matches!(request.method, Some("post" | "receiveWord")) {
                        names.extend(["pthread_mutex_lock", "pthread_mutex_unlock"]);
                    }
                    if matches!(request.method, Some("count" | "parallel")) {
                        if darwin {
                            names.insert("sysconf");
                        } else {
                            names.extend([
                                "sched_getaffinity",
                                "__sched_cpualloc",
                                "__sched_cpucount",
                                "__sched_cpufree",
                            ]);
                        }
                    }
                    let single =
                        matches!(request.method, Some("consumeOnWorker" | "mutateOnWorker"));
                    let split = request.method == Some("splitOnWorkers");
                    let partition =
                        matches!(request.method, Some("partitionOnWorkers" | "cutOnWorkers"));
                    let parallel = request.method == Some("parallel");
                    if single || split || partition || parallel {
                        names.extend([
                            "getenv",
                            "strcmp",
                            "pthread_attr_init",
                            "pthread_attr_setstacksize",
                            "pthread_attr_destroy",
                            "pthread_create",
                            "pthread_join",
                        ]);
                    }
                    if single || split || partition {
                        names.extend(["sigaction", "sigemptyset"]);
                    }
                    if parallel || partition {
                        names.extend(["calloc", "free"]);
                    }
                    if parallel || split || partition {
                        names.extend([
                            "pthread_mutex_destroy",
                            "pthread_mutex_lock",
                            "pthread_mutex_unlock",
                        ]);
                    }
                }
                "Resolve" => names.extend(["getaddrinfo", "freeaddrinfo", "memcmp", "bcmp"]),
                "NetAccept" | "NetConnect" => {
                    // Both scopes configure cancellation, deadlines and nonblocking sockets.
                    names.extend([
                        "getenv",
                        "strchr",
                        "inet_pton",
                        "signal",
                        "sigaction",
                        "sigemptyset",
                        "socket",
                        "fcntl",
                        "setsockopt",
                        "poll",
                        "clock_gettime",
                    ]);
                    if request.service == "NetAccept" {
                        if request.method == Some("pollFor") {
                            names.extend(["pipe", "pthread_mutex_lock", "pthread_mutex_unlock"]);
                        }
                        names.extend([
                            "bind",
                            "listen",
                            "accept",
                            "sysconf",
                            "mmap",
                            "mprotect",
                            "munmap",
                            "getcontext",
                            "makecontext",
                            "swapcontext",
                        ]);
                    } else {
                        names.extend(["connect", "getsockopt"]);
                    }
                }
                "NetReceive" => match request.method {
                    Some("receiveHandle") => names.extend(["recvmsg"]),
                    Some("read" | "readBefore" | "readUntilBefore") => names.extend(["recv"]),
                    Some("wait" | "deadline") => {}
                    _ => return Err("unrecognized NetReceive operation".into()),
                },
                "NetSend" => match request.method {
                    Some("sendHandle") => names.extend(["sendmsg"]),
                    Some("write" | "writeBefore") => names.extend(["send"]),
                    Some("deadline") => {}
                    _ => return Err("unrecognized NetSend operation".into()),
                },
                "NetClose" => names.extend(["close"]),
                other => return Err(format!("no native import profile for {other}")),
            }
        }
    }
    Ok(names)
}
