<img src="assets/icon.svg" width="64" height="64" alt="">

# Alunan

Alunan is a programming language in design. Our first design question is
[what an agent can learn by searching and reading the source](docs/adr/0008-source-readability.md).
We prefer [compile-time enforcement](docs/adr/0032-compile-time-enforcement.md)
and make necessary runtime checks explicit.
Our [tooling principle](docs/adr/0058-tooling-defaults.md) is that
correctness checks run by default.

Read the [first Alunan program](examples/grep.alu), a literal grep over
standard input. The [pilot cases](docs/grep.md) describe its expected
behavior. The compiler is still at the [design stage](docs/README.md).

[Ideas to explore](IDEAS.md)
