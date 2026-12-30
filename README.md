# Bracefly

A small, fast code editor for Windows and macOS, written in Rust.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="assets/screenshot-dark.png">
  <img src="assets/screenshot.png" alt="Bracefly on Windows with a Rust project and the terminal">
</picture>

Bracefly highlights about fifty languages and completes names from your project and the
standard library. A terminal and Git are built in, and you can run and debug your code with
debuggers such as debugpy or LLDB. The shortcuts are those of the JetBrains IDEs. There are no
plug-ins, and it doesn't use language servers.

It isn't built on Electron. The interface is drawn with Direct3D on Windows and Metal on
macOS, the download is a few megabytes, and on my machines it starts in less than a tenth of a
second.

This is a preview release. Expect a few rough edges, and please open an
[issue](../../issues) when you run into one.

## Installation

Get the installer from the [releases page](../../releases/latest). You need Windows 11 (x64)
or macOS 27 (Apple Silicon).

The installers aren't signed yet, so your system will warn you. On Windows, click *More info*
and then *Run anyway*. On macOS, go to *System Settings > Privacy & Security* and click
*Open Anyway*.

Bracefly checks GitHub for updates and installs them when you close it. You can turn that off
in the settings. Apart from that, it only goes online when you use Git, GitHub or GitLab.

## Building

Install [Rust](https://rustup.rs) and run

```sh
cargo run --release
```

On Windows you also need the C++ build tools from Visual Studio, on macOS the Xcode command
line tools. The scripts for the installers are in `scripts`. The one for Windows needs
[Inno Setup 7](https://jrsoftware.org/isinfo.php).

`crates/bracefly-core` is the editor itself and has no platform code. The parts for the two
systems are in `bracefly-windows` and `bracefly-macos`. The only dependencies are the `windows`
and `objc2` crates.

## Contributing

Bug reports and suggestions are welcome, but I don't take pull requests. Please report
security problems [privately](../../security/advisories/new).

## License

[MIT](LICENSE). The licenses of third-party components are in
[THIRD-PARTY-NOTICES.md](THIRD-PARTY-NOTICES.md).
