# enth

`enth` is an open-source (MIT) modular synthesizer written in Rust, shipped first as a CLAP plugin, built for its author and friends first. It combines a game that has you recreate a random patch by ear, a deep modular synth that stays light on CPU, GPU and RAM, lessons that teach sound design on the same instrument, and a sound-to-patch model that turns a sound into editable patches, all running locally. It is also built to be driven by AI agents through a CLI: an agent can create a patch, render it, read a structured description of how it sounds, and adjust parameters until it meets a goal.

The project name is a working name (see [docs/naming.md](docs/naming.md)).

## Build

On Linux, install the system libraries listed in [docs/first-hour.md](docs/first-hour.md) and Rust through [rustup](https://rustup.rs); the repository pins its toolchain.

```sh
cargo build --release -p enth-cli      # the `enth` command-line tool, in target/release/
cargo xtask install --release          # builds the plugin and installs the CLAP and VST3 bundles
```

## Where to go next

- [docs/first-hour.md](docs/first-hour.md): a first hour for a person in the plugin's window and for an agent at the command line, each step a command or a click and what you should see.
- [docs/README.md](docs/README.md): the documentation index (vision, architecture, the CLI, the module pages).

## Licence

MIT, see [LICENSE](LICENSE). Third-party notices are in [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md).
