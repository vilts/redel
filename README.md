# redel

A viewer for PLC ladder programs stored in ROM images: an open-source replacement for old DOS-era tools.

It runs in the browser (Rust compiled to WebAssembly) or as a desktop program. The ROM file you open is read on your own computer and never uploaded.

**Supports FANUC PMC-RB2 ROMs** (Series 16 controls) and **30i-series PMC memory-card saves** (seen on a 31i-A and a 0i-TF). More PMC types, and other PLC brands, can be added later as separate format modules.

## Supported controls

✅ supported · ⚠️ probably close, needs a sample file to confirm · ❌ not supported

The PMC names per family are a rough guide, not taken from FANUC documents; the status column is what redel has been tested with.

| Control family | Era | PMC types | Ladder file | redel |
| --- | --- | --- | --- | --- |
| Series 0 (0-A … 0-C) | 1985–1995 | PMC-L, PMC-M | ROM | ❌ |
| Series 10/11/12, 15 | 1985–1995 | PMC-N, PMC-NA/NB | ROM | ❌ |
| **Series 16/18 (A/B/C)** | 1990–2000 | PMC-RA1/RA2, RB, **RB2**, RB3, RB4, RB5/RB6, RC | ROM image, card records, S-records | ✅ **RB2** (tested on a 16-TT) · ⚠️ RB3/RB4 · ❌ RC (C language) |
| Series 20/21, Power Mate | 1990s | PMC-SA1/SA3, PMC-SB | ROM | ❌ |
| Series 16i/18i/21i, 0i-A/B/C, Power Mate i | 1997–2010 | PMC-SA1/SA5, SB5/SB6/SB7 | memory card, ROM | ❌ |
| 0i-D, 0i Mate-D | 2008–2015 | 0i-D PMC, 0i-D PMC/L | memory card | ⚠️ |
| **30i/31i/32i-A** | 2003–2010 | 30i PMC: PMC1–3 and the DCS safety PMC | memory card (`PMC1_LAD.000`, `PMC1.000`, `PMCS.000`) | ✅ tested on a 31i-A, checked on the control |
| 30i/31i/32i-B, 35i-B, Power Motion i | 2010– | 30i-B PMC | memory card | ⚠️ the 0i-F's program calls itself a 32i-B PMC |
| **0i-F**, 0i-F Plus | 2015– | 0i-F PMC | memory card (`PMC1.001`) | ✅ 0i-F (tested on a 0i-TF, checked on the control) · ⚠️ 0i-F Plus |

What works, and what not yet:

| Item | redel |
| --- | --- |
| PMC parameter backups (`N60000 P…`, `N600000 P…`) | ✅ timers, counters, keep relays, data table · ⚠️ C5000 (CTRB counters), non-default timer precision units and the `N69xxxx` block are not read |
| Address areas X Y F G R A K D T C E N P L | ✅ all checked on a control except P and L (inferred) · ⚠️ one 30i-series class shows as placeholder J |
| Functional instructions | ✅ every one used by the test programs (18 on RB2, 44 on the 30i series) · ⚠️ a program using another one stops with "unknown SUB" until it is added |
| I/O Link assignment (`IOCONF.000`) | ❌ not decoded yet |
| System configuration (`SYS-CONF.TXT`) | ❌ |
| LADDER-III project files (`.LAD`) | ❌ |
| Password-protected ladders | ❌ not handled, on purpose |
| Live monitoring over the network (FOCAS) | ❌ planned, as a separate project |
| Other PLC brands | ❌ the design allows them as separate format modules |

A memory-card save from an untested family is the most useful contribution: it usually takes one sample file to confirm or add support.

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

Accepted files: ROM writer card-record files (80-byte records), Motorola S-record files punched out from the control, raw ROM images, and 30i-series PMC ladder files saved to a memory card (`PMC1.000` and similar); and, once a ladder is open, its PMC parameter backup in tape format (`N60000 P…` lines, or `N600000 P…` on the 30i series). On 30i-series files one address class is not identified yet; it shows with the placeholder letter J, listed on the Info tab.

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

The RB2 ROM format is described in [docs/rb2-rom-format.md](docs/rb2-rom-format.md) and the 30i-series memory-card format in [docs/31i-pmc-format.md](docs/31i-pmc-format.md), with each fact marked as verified or inferred. Ideas not built yet are in [docs/roadmap.md](docs/roadmap.md). New to FANUC controls? [docs/fanuc-101.md](docs/fanuc-101.md) is a general overview (work in progress): the main components, the PMC and its address areas (X, Y, G, F …), I/O, and how the CNC drives the servos.

## Test data

No machine ROMs or printouts are included; they are the machine builders' work. Tests that need them look in `testdata/private/` (git-ignored) and skip when the files are absent.

## Licence

Apache-2.0. The viewer bundles these fonts, with their licences in `viewer/assets/fonts/`:
- Hack Bold (MIT and Bitstream Vera licences);
- Inter, JetBrains Mono and Fira Mono (SIL Open Font License 1.1).

This project is not affiliated with FANUC; "FANUC" and "PMC" are used only to say which ROMs it reads.
