<p align="center">
  <img src="app/icons/128x128@2x.png" alt="NexoDrop logo" width="128">
</p>

<h1 align="center">NexoDrop</h1>

<p align="center">
  Send files and folders between Windows computers on the same local network.<br>
  No accounts, no cloud, no servers.
</p>

<p align="center">
  <a href="https://github.com/vgarcias/NexoDrop/releases/latest"><strong>Download NexoDrop</strong></a>
</p>

<p align="center"><strong>English</strong> · <a href="README.es.md">Español</a></p>

## How to use it

1. Open NexoDrop on both computers. They find each other in a few seconds.
2. Drag files or folders onto the window and choose the destination computer.
3. Accept on the other computer. Received files are saved in `Downloads\NexoDrop`.

## Download

For 64-bit Windows 10 and 11. Get it from the [latest release](https://github.com/vgarcias/NexoDrop/releases/latest):

| File | What it is for |
|---|---|
| `NexoDrop_…_instalador.exe` | Installer. Installs the program and sets up the firewall. Asks for administrator permission. |
| `NexoDrop_…_portable.zip` | No installation. Unzip it to a folder or a USB drive and open `NexoDrop.exe`. |

The program is not digitally signed, so Windows will warn that the publisher is
unknown. To continue, click **More info → Run anyway**.

More details in the [installation guide](app/docs/INSTALACION.md) (in Spanish).

## Features

- Send files and whole folders, in both directions at once.
- Pause, cancel, and resume if the network drops.
- Every file is checked with SHA-256 when it arrives.
- Choose what to do with duplicate files: keep both, replace or skip.
- History, notifications, and light or dark theme.
- Ten languages, switched instantly.
- Nothing in the background: when you close the window, it closes completely.

## Languages

NexoDrop opens in English. To change it, click **Settings** (top right) and
choose from **Language**, the first setting.

English · Español · 简体中文 · हिन्दी · العربية · Português (Brasil) · Français · Русский · Deutsch · 日本語

Each computer can use a different language. The texts are in
[`app/locales`](app/locales), one file per language: corrections are welcome.

## Privacy and security

- Files go directly from one computer to the other, encrypted with TLS 1.3.
- By default, every transfer needs your approval.
- The first time you use a computer, both screens show a 6-digit code to confirm it is the right one.
- Only connections from the local network are accepted.
- Nobody can see or request your files: the protocol only allows offering transfers.

The full security model is in the [design document](app/docs/SDD.md#6-modelo-de-seguridad) (in Spanish).

## If the other computer does not appear

- Check that NexoDrop is open and visible on both.
- Connect them to the same router. Guest networks usually isolate computers.
- If a firewall notice appears, click **Allow**.
- Turn off your VPN for a moment.

Computers on different subnets cannot find each other.

## Build from source

You need Windows, [Rust](https://rustup.rs) and [Node.js](https://nodejs.org).

```powershell
cd app
npm install
npm run entrega
```

The installer and the ZIP are left in `app/entrega/`. To run the tests, use
`cargo test`; the rest are in [PRUEBAS.md](app/docs/PRUEBAS.md) (in Spanish).

Made with [Tauri 2](https://tauri.app), Rust and TypeScript.

## License

[MIT](LICENSE)
