# redel

A viewer for PLC ladder programs stored in ROM images: an open-source replacement for old DOS-era tools.

It runs in the browser (Rust compiled to WebAssembly) or as a desktop program. The ROM file you open is read on your own computer and never uploaded.

**Supports FANUC PMC-RB2 ROMs** (Series 16 controls). More PMC types, and other PLC brands, can be added later as separate format modules.

## Features

- **Ladder diagram** of every net, with symbols, addresses and coil comments.
- **Cross-reference**: click a contact, coil or parameter to see every place it is used, and jump there.
- **Mnemonic listing**, **symbol table**, **alarm messages**, and a **search** across all of them (Ctrl+F).
- **Export**: ladder diagram as PDF (A4), listing as text, symbols, cross-reference and alarms as CSV.

Accepted files: ROM writer card-record files (80-byte records), Motorola S-record files punched out from the control, and raw ROM images.

## Use it

- **Browser:** open the published page and drop a ROM file onto it, or click **Open…**.
- **Desktop:** `cargo run --release -p redel-viewer -- <rom file> [--net N]`

## Build

Needs a stable Rust toolchain.

```sh
cargo test --workspace                     # decoder and parser tests
cargo run -p redel-viewer -- <rom file>    # desktop viewer

rustup target add wasm32-unknown-unknown   # web viewer
cargo install trunk --locked
cd viewer && trunk serve --release         # http://127.0.0.1:8080
```

## Layout

| Crate | Purpose |
| --- | --- |
| `core` (`redel-core`) | Brand-neutral program model: addresses, nets, rung structure, layout, cross-reference |
| `fanuc-pmc` | ROM containers and the PMC-RB2 decoder |
| `fanuc-printout` | Parser for FAPT LADDER-style text printouts, used to check the decoder |
| `viewer` | The desktop and web user interface |

The RB2 ROM format is described in [docs/rb2-rom-format.md](docs/rb2-rom-format.md), with each fact marked as verified or inferred.

## Test data

No machine ROMs or printouts are included; they are the machine builders' work. Tests that need them look in `testdata/private/` (git-ignored) and skip when the files are absent.

## Licence

Apache-2.0. This project is not affiliated with FANUC; "FANUC" and "PMC" are used only to say which ROMs it reads.
