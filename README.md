# redel

A viewer for PLC ladder programs stored in ROM images: an open-source replacement for old DOS-era tools.

It runs in the browser (Rust compiled to WebAssembly) or as a desktop program. The ROM file you open is read on your own computer and never uploaded.

**Supports FANUC PMC-RB2 ROMs** (Series 16 controls) and **30i-series PMC memory-card saves** (seen on a 31i-A and a 0i-TF). More PMC types, and other PLC brands, can be added later as separate format modules.

## Features

- **Ladder diagram** of every net, with symbols, addresses and coil comments.
- **Cross-reference**: click a contact, coil or parameter to see every place it is used, and jump there.
- **Mnemonic listing**, **symbol table**, **alarm messages**, and a **search** across all of them (Ctrl+F).
- **Where is it set**: double-click a contact to jump to the coil that writes it; right-click for every coil, or for the function instructions that may write it when no coil does.
- **PMC parameters**: open the parameter backup punched out from the control (`N60000 P…` lines) next to the ROM to see timer presets in the ladder, keep relays and the data table.
- **Checks**: bits read but never written, coils written in several places, unused symbols and addresses without a symbol.
- **I/O list**: every input (X) and output (Y) with symbol, comment and the nets using it; export as CSV or a printable PDF.
- **Compare**: open a second version of the ROM to see which nets changed, were added or removed, both versions of a changed net side by side, and symbol and title differences.
- **Navigation**: back/forward (Alt+Left/Right, mouse side buttons), a minimap of the whole ladder, find in the ladder.
- **Looks**: Modern (default) or Classic, each light or dark, following the system theme unless you pick one.
- **Export**: ladder diagram as PDF (A4), listing as text, symbols, cross-reference, alarms and I/O list as CSV, I/O list as PDF.

Accepted files: ROM writer card-record files (80-byte records), Motorola S-record files punched out from the control, raw ROM images, and 30i-series PMC ladder files saved to a memory card (`PMC1.000` and similar); and, once a ladder is open, its PMC parameter backup in tape format (`N60000 P…` lines, or `N600000 P…` on the 30i series). On 30i-series files a few address classes are not identified yet; they show with placeholder letters listed on the Info tab.

## Use it

- **Browser:** open the published page and drop a ROM file onto it, or click **Open…**.
- **Desktop:** `cargo run --release -p redel-viewer -- <rom file> [parameter file] [--net N] [--compare <other rom>]`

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
| `fanuc-pmc` | ROM containers, the PMC-RB2 decoder and the 30i-series decoder |
| `fanuc-printout` | Parser for FAPT LADDER-style text printouts, used to check the decoder |
| `viewer` | The desktop and web user interface |

The RB2 ROM format is described in [docs/rb2-rom-format.md](docs/rb2-rom-format.md) and the 30i-series memory-card format in [docs/31i-pmc-format.md](docs/31i-pmc-format.md), with each fact marked as verified or inferred. Ideas not built yet are in [docs/roadmap.md](docs/roadmap.md).

## Test data

No machine ROMs or printouts are included; they are the machine builders' work. Tests that need them look in `testdata/private/` (git-ignored) and skip when the files are absent.

## Licence

Apache-2.0. The viewer bundles these fonts, with their licences in `viewer/assets/fonts/`:
- Hack Bold (MIT and Bitstream Vera licences);
- Inter, JetBrains Mono and Fira Mono (SIL Open Font License 1.1).

This project is not affiliated with FANUC; "FANUC" and "PMC" are used only to say which ROMs it reads.
