# Can grep append only to names matching `*/*.log`?

Search for `FsWrite("*/*.log")` in a hypothetical Alunan program. It
tells us which names the author had in mind. To predict the outcome of
a call, we also need the directory, the allowed operation and the point
at which the host checks the name.

## The closest designs

[Tauri's filesystem plugin](https://v2.tauri.app/reference/javascript/fs/)
accepts glob patterns in a scope. A scope can apply to a specific
filesystem command. This is close to the proposed spelling. An Alunan
signature could make the same restriction visible to callers of a
particular function.

[Shill's file search example](https://shill.seas.harvard.edu/shill-osdi-2014.pdf#page=4)
gives the output file just the append privilege. The caller chooses
the output file. The search code can report matches without the power
to choose another destination. This fits grep's `Output.line` handler.

[Pony's `FilePath`](https://stdlib.ponylang.io/files-FilePath/) pairs
a path with permitted operations. When deriving a path, Pony intersects
the requested permissions with those on the original path. Alunan can
apply the same rule to a host grant. A declaration asking to create
files cannot add that permission to an append-only grant.

[Unison's indexed abilities](https://www.unison-lang.org/docs/fundamentals/abilities/indexed-abilities/)
use type arguments to distinguish requests. [Effekt's compiler example](https://effekt-lang.org/docs/casestudies/frontend)
groups several effects under the name `Pretty`. Together these suggest
two separate jobs for names in Alunan. `Logs` identifies the path
policy in `FsAppend<Logs>`. An alias like `LogWriter` groups the effects
for opening, appending and closing.

## What does a write grant authorize?

Can grep truncate `/logs/api/today.log`? Search for
[`needs Output`](../adr/0001-typed-effects.md) and follow `Output.line` to
the handler the caller installs. The compiler checks that `report` can
request a line of output. To answer the question, find where the handler
gets its file and which mode it uses to open it.

In [Deno](https://docs.deno.com/runtime/reference/permissions/#file-system-access),
`--allow-write=/logs` grants write access to that directory and its
descendants. [Every module on the same thread](https://docs.deno.com/runtime/fundamentals/security/)
shares the grant. It lets a dependency
[create or overwrite a file](https://docs.deno.com/api/deno/file-system/#Deno.writeTextFile)
or [remove it](https://docs.deno.com/api/deno/file-system/#Deno.remove).
The operating system can still refuse the operation.

Suppose `/logs/api/today.log` is an existing symbolic link to
`../../private/notes.txt`. [Deno checks the link's location](https://docs.deno.com/runtime/reference/permissions/#symbolic-links),
so the grant can allow a write to `/private/notes.txt`. Deno applies
extra checks to certain system paths.

On Unix, Go's [`os.Root`](https://pkg.go.dev/os#Root) opens a directory
and keeps its file descriptor. With `/logs` as the root,
`root.Create("api/today.log")` rejects that link because it escapes
the directory. Go [resolves the path during the operation](https://go.dev/blog/osroot).
If a program checks a path first and opens it separately, another process
can replace a directory with a link between those steps.

The pattern `*/*.log` leaves the starting directory unspecified.
Does `api/today.log` refer to a file under `/logs` or under the process's
current directory? Even the number of directories depends on the matcher.
Rust's [`globset`](https://docs.rs/globset/latest/globset/struct.GlobBuilder.html#method.literal_separator)
lets `*` match `/` by default, so `api/archive/today.log` matches.
With `literal_separator(true)`, that path fails to match. Either way,
`api/today.log` matches. If that link points to `notes.txt` in the same directory,
Go's `root.Create` can truncate `notes.txt` without leaving the root.

The pattern also leaves open whether the caller can create a missing file
or truncate an existing one. For an append-only logger, have the host choose
the directory and open the file for append. Give the handler an operation
that appends a line. Callers supply the bytes and have no reason to
choose a path or request truncation.

## What can the compiler check?

I tried one small matcher in Rust 1.96.1. For this experiment the
pattern matches one directory and a filename with a nonempty stem and
the exact suffix `.log`. A leading dot in either component is forbidden.
Names are Unix bytes. Slash separates components and NUL is invalid.
The same function runs in a constant expression and on command arguments.

```rust
use std::os::unix::ffi::OsStrExt;

const fn log_name(s: &[u8]) -> bool {
    if s.len() < 7 || s[0] == b'.' { return false; }
    let mut slash = 0;
    let mut i = 0;
    while i < s.len() {
        if s[i] == 0 { return false; }
        if s[i] == b'/' {
            if slash != 0 || i == 0 { return false; }
            slash = i;
        }
        i += 1;
    }
    let end = s.len();
    slash != 0 && slash < end - 5 && s[slash + 1] != b'.'
        && s[end - 4] == b'.' && s[end - 3] == b'l'
        && s[end - 2] == b'o' && s[end - 1] == b'g'
}

const _: () = assert!(log_name(b"api/today.log"));

fn main() {
    for name in std::env::args_os().skip(1) {
        println!("{}", log_name(name.as_bytes()));
    }
}
```

Changing the constant to `b"api/today.txt"` failed compilation with
E0080. At runtime the same matcher rejected that name, `today.log`,
`api/archive/today.log`, `../today.log` and `api/.hidden.log`.
I ran 17 argument cases. Four matched, including a filename containing
`0xFF`, and 13 failed. Both forms check the spelling without touching
the filesystem.

## What must the host check?

An open directory handle fixes the starting point. On Linux,
[`openat2`](https://man7.org/linux/man-pages/man2/openat2.2.html)
can constrain resolution beneath it, reject symbolic links throughout
the path and forbid crossing mounts, including bind mounts. These are
separate choices. A host that lacks the required guarantees must refuse
the grant or operation. A string prefix check cannot substitute for them.

Even a confined open gives a narrower guarantee than "only log files
can change." Two [hard links](https://man7.org/linux/man-pages/man2/link.2.html)
can point to one file. An [open descriptor](https://man7.org/linux/man-pages/man2/open.2.html)
continues to refer to its file after a rename. In a temporary directory
on macOS, I opened `api/today.log` for append, renamed it to
`api/old.txt` and created a new `api/today.log`. Appending through the
original handle changed `old.txt`. The new log stayed empty.

[ADR 0029](../adr/0029-scoped-io.md) therefore proposes checking the path
at open time and tracking the resulting handle. A deployment that needs
exclusive control over file contents must also control who can create
links and rename entries in the directory.
