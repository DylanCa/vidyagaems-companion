# Vidyagaems Helper

A small Windows program for [Vidyagaems](https://vidyagaems.dylanca.dev). It reads your games, playtime and achievements from Steam's files on your PC and sends them to the site.

## Install

1. Run `Vidyagaems-Helper-Setup.exe` from the [latest release](https://github.com/DylanCa/vidyagaems-companion/releases/latest). Windows may warn that the publisher is unknown: it isn't signed.
2. Type the code it shows on the site, in **Settings › Account**.

## Is it safe?

- **Reads** only Steam's files and settings, and changes nothing in them.
- **Sends** your PC's name, the game you play, your playtime and your achievements, only to the site, encrypted. Its window shows what is sent, as it's sent.
- **Never** touches your password, messages or friends, and never downloads anything.
- **The site can only** turn sending and starting with Windows on or off.

All it reads is in [`src/steam.rs`](src/steam.rs), all it sends is in [`src/link.rs`](src/link.rs).

## Build

`cargo build --release` on Windows. The installer is `installer/helper.nsi` ([NSIS](https://nsis.sourceforge.io)).
