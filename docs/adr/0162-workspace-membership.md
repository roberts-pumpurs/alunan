# 0162. Find the same workspace lock from every member

Status: Accepted for the prototype

## Question

Does `alunan run --locked` in `examples/weather/simulation/src` use the
same lock as `alunan run --locked -p simulation` in `examples/weather`?
Does the WebSocket relay share a workspace with the client?

```sh
rg -n 'members|^station =|^websocket =' examples -g alunan.toml
rg -n 'WorkspaceIndex|fn owner|fn workspace_members|fn resolve' src/adr_0068_packages.rs
```

[Weather](../../examples/weather/alunan.toml) lists the simulation as
a member. Both commands use [weather/alunan.lock](../../examples/weather/alunan.lock).
The [relay](../../examples/websocket-relay/alunan.toml) depends on the
WebSocket library by path. Building the relay uses
[its own lock](../../examples/websocket-relay/alunan.lock).
A dependency declaration answers which library the program can import.
To find its workspace, follow the package directory up to the manifest
that lists it. Resolve any symlinks along the way.

## Decision

[Package discovery](0068-packages.md#discovery-and-commands) checks the
membership of every listed package before selecting roots, resolving
dependencies or writing the lock. Report the package manifest and both
workspace manifests when two workspaces claim the same package.
Nested workspaces can coexist if they have disjoint members.

A member's canonical directory must be the workspace root or a
descendant. The root package already belongs to its workspace. Listing
it again or listing one directory under two names is an error.

This rule excludes a sibling directory as a member. A command in that
directory cannot discover the sibling workspace by walking up the tree.
Put the workspace manifest in a common ancestor to share a lock. A
[path dependency](0068-packages.md#dependency-resolution-and-identity)
can still refer to an external library.

Only a package can declare dependencies. A workspace manifest without
`[package]` used to accept dependency entries that disappeared from
the lock. Report the unused key before resolution.

## Evidence

Run `cargo test --locked --test packages workspace_`. The
[tests](../../tests/packages.rs) give two independent workspaces valid
locks, then add a symlink to a package in the nested workspace.
Check, build and run must report the same conflict from both roots,
the shared package and a sibling member. Neither lock may change.
The external library case runs with a locked path dependency after
rejecting the same directory as a member.
