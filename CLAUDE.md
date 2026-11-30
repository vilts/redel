# CLAUDE.md

## Project

A modern, open-source viewer for PLC ladder programs stored in ROM images, replacing old DOS-era tools. It starts with FANUC PMC-RB2 (Series 16 controls); more PMC types and other PLC brands come later as plug-in format crates.

First target: the ladder ROM from a Star RNC-16B Swiss lathe (FANUC 16-TT, PMC-RB2).

## Goals

- Decode a ROM image into a brand-neutral program model: title data, parameters, symbols, comments, alarm messages, nets (contacts, coils, functional blocks).
- Viewer features: graphical ladder with symbols, mnemonic listing, symbol/I-O table, live cross-reference, alarm table, search, export (PDF/CSV/text).
- Runs fully in the browser (Rust → WebAssembly, hosted on GitHub Pages). Optional native desktop build from the same code.
- ROM files never leave the user's machine.

## Architecture

Cargo workspace:

- `core`: program model, address types, shared traits. No I/O, no platform calls (must compile to wasm32).
- `fanuc-pmc`: container reader, PMC-RB2 decoder (opcode table, SUB parameter tables, address map) and 30i-series decoder (memory-card saves; `series30i.rs`, `ladder30i.rs`). Later: RB3/RB4/RC, 0i.
- `fanuc-printout`: parser for FAPT LADDER-style text printouts. Used as the test oracle and as an import format.
- `viewer`: eframe/egui UI. Web: `cd viewer && trunk serve` (or `trunk build --release` into `viewer/dist/`). Native: `cargo run -p redel-viewer -- <rom> [--net N]`.
- `test-support`: dev-only helpers to locate private test files and skip when they are absent (`require_private!`).

Crate package names: `redel-core` (directory `core`; the name `core` clashes with Rust's built-in crate), `fanuc-pmc`, `fanuc-printout`, `redel-viewer` (binary `redel`).

## Format knowledge

`docs/31i-pmc-format.md` does the same for 30i-series memory-card saves; its private test expectations live in a git-ignored file next to the reference files, so builder symbol names, alarm texts and program words stay out of the repo.

`docs/rb2-rom-format.md` holds everything known about the RB2 ROM layout: record framing, section map, symbol/address encoding, opcodes, SUB parameter rules, step numbering, open questions. Keep it up to date as findings are confirmed or corrected. Mark each fact as verified or inferred.

## Test data

- Private reference files go in `testdata/private/` (git-ignored). Main ones: `STAR.ROM` (card-record ROM image), `ParamLadder.bin` (same program as S-records) and `PRTDAT.DMP` (full printout including symbol table and cross reference, the main oracle). `docs/rb2-rom-format.md` lists them all.
- **Never commit them**, or any other real machine ROM or printout. They are the machine builder's work.
- Tests using private data must skip cleanly when the files are absent, so public CI passes.
- Public tests use small synthetic ROM images built from the documented format.
- Don't copy text from FANUC manuals into the repo; describe formats in our own words.

## Workflow

1. Build the printout parser first so every decoder step has an answer key.
2. Decode the ROM and compare net by net with the printout: instructions, addresses, symbols, SUB parameters, step numbers.
3. Prefer data-driven tables (opcodes, SUB layouts, address bases) over hard-coded logic, so new PMC types are mostly new tables.

## Conventions

- Rust stable, `cargo fmt`, `cargo clippy -- -D warnings`.
- Metric units in any UI or docs.
- Little-endian parsing via explicit helpers; no `unsafe` transmutes.
- Errors: `thiserror` in libraries, readable messages in the viewer (bad file, unknown PMC type, truncated section).

## Naming

Don't use FANUC or other vendor trademarks in the project name or logo. "Supports FANUC PMC ROMs" in descriptions is fine.
