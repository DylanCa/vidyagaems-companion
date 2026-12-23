# Vidyagaems Helper

A small Windows program for [Vidyagaems](https://vidyagaems.dylanca.dev). It reads your games, playtime and achievements from Steam's files on your PC and sends them to the site. It can also show the step of your guide you're at over your game.

## Install

1. Run the installer from the [latest release](https://github.com/DylanCa/vidyagaems-companion/releases/latest). Windows may warn that the publisher is unknown: it isn't signed.
2. Type the code it shows on the site, in **Settings › Account**.

## Is it safe?

- **Reads** only Steam's files and settings, and changes nothing in them.
- **Sends** your PC's name, the game you play, your playtime and your achievements, only to the site, encrypted. Its window shows what is sent, as it's sent.
- **Never** touches your password, messages or friends.
- **Updates itself** only from the releases here, after checking they are signed with our key ([`src/update.rs`](src/update.rs)). You can turn that off in its menu.
- **The site can** show text in the overlay while it's open. It can't change the helper's settings or anything else on your PC.
- **Never** listens to your keyboard: Windows only tells it when one of the overlay's three shortcuts is pressed ([`src/keys.rs`](src/keys.rs)). You can change them or turn them off.
- **Never** touches your games: the overlay is an ordinary window above them. It doesn't show over exclusive fullscreen: use borderless or windowed.

All it reads is in [`src/steam.rs`](src/steam.rs), all it sends is in [`src/link.rs`](src/link.rs).

## Build

`cargo build --release` on Windows. The installer is `installer/helper.nsi` ([NSIS](https://nsis.sourceforge.io)).
