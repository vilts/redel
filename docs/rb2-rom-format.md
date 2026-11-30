# FANUC PMC-RB2 ROM format — findings from STAR.ROM (Star RNC-16B)

Reverse-engineering notes from the first ROM analysed (28 Nov 2026). Source files, all private (never commit them):

| File | Content |
| --- | --- |
| `STAR.ROM` | ROM image in 80-byte card records |
| `ParamLadder.bin` | The same program punched out from the CNC as Motorola S-records; data identical to `STAR.ROM` |
| `PRTDAT.DMP` | Full FAPT-style printout: title, parameters, symbol & comment table, ladder, cross reference, bit address map. **Main test oracle.** |
| `STAR_LADDER.TXT` | Subset of `PRTDAT.DMP` (title, parameters, ladder only); ladder pages identical apart from whitespace |
| `ParamPMC` | PMC parameters (timers, counters, keep relays, data table) as an NC tape file |

`ParamMain`, `ParamSub`, `ProgramMain`, `ProgramSUB` and `OffsetSUB` from the same machine are CNC parameters, part programs and tool offsets; they are not needed by the decoder.

## Summary

STAR.ROM is a 128 KB PMC-RB2 EPROM image wrapped in 80-byte text-card records. Every section is located, and the ladder code decodes cleanly against the printout. It is a complete, single-program image: A401 edition D, drawing 11104/00-001, dated 4 Nov 1994, PMC control software series 4070 edition 01. That matches the title page of the printout exactly.

| Part | Status | Confidence |
| --- | --- | --- |
| Record framing and unwrap | Solved | High |
| Section map | Solved | High |
| Title data | Solved, field offsets measured | High |
| Alarm messages | Solved: index, reversed text, slot k = A(k/8).(k%8) verified on all 42 | High |
| Symbol table | Solved; all 1 168 entries decode to the printout's address, name and comment | High |
| Comment text | Solved: reversed block, per-symbol start offsets | High |
| Basic ladder instructions | Solved: 12 opcodes incl. AND.STK/OR.STK; all 564 nets match the printout | High |
| Functional instructions (SUB) | Solved for the 16 SUBs in this program, every parameter matches | High |
| Address map | One map for symbols and ladder; all bases verified; F/X live plus level-2 copy blocks; most sizes inferred; T, C, E not located | High |
| Step numbering vs printout | Solved; all 564 nets (printout misnumbers 4, explained) | High |
| Header block 0x0000–0x007F | Section pointer table found (0x18–0x58); magic word, software series | Medium–high |
| Area 0x0080–0x04FF | Unknown | Low |
| S-record container | Solved | High |

All offsets below are **image offsets** (after unwrapping) unless marked as file offsets.

## Container framing

The file is 150 080 bytes = 1 876 records of exactly 80 bytes, like punched cards.

| Bytes | Content |
| --- | --- |
| 0–1 | `40 40` marker ("@@" in ASCII, two spaces in EBCDIC) |
| 2–71 | 70 bytes of payload |
| 72–79 | `FF` × 8 filler (all 1 876 records; no checksum seen) |

- **Records 0–1: job header in EBCDIC.** Record 0 reads `0110000…000/000/360/O 00000000`, record 1 reads `0000110\00000\1FFFF\LT` (looks like a ROM-writer job card giving address range 0–1FFFF = 128 KB).
- **Records 2–1874: the image.** Concatenated payloads give 131 110 bytes; the first 131 072 (0x20000) are the EPROM image, the rest is padding.
- **Record 1875: `END` in EBCDIC.**

```
image = concat(record[2:72] for record in records[2:-1])[:0x20000]
file_offset(image_offset) = (image_offset // 70 + 2) * 80 + 2 + image_offset % 70
```

### Motorola S-record (punched out from the CNC)

`ParamLadder.bin` holds the same program as ASCII S-records. **Verified:** its data is byte-identical to `STAR.ROM` image 0x0000–0xC70B.

- One `S0` header record, 1 593 `S2` data records (24-bit address, 32 data bytes each), one `S9` end record.
- Load address **0x280000** = image offset 0. Only the used part of the image is present; the erased `FF` tail is not.
- `ParamLadder` is the raw punch file: the same records with an `H0:` + `DC2` (0x12) lead-in and a `DC4` (0x14) after the `S9` record. A reader skips anything before the first `S` record and stops at the end record (`S7`/`S8`/`S9`). All record checksums are valid.
- Image offset = record address − 0x280000. Whether 0x280000 is fixed for RB2 or depends on the control is unknown.

## Section map

Only 0x0000–0xC70B holds data (about 50 KB); the rest is erased `FF`. Multi-byte values are **little-endian** throughout (e.g. `E8 03` = 1000).

| Image offset | Size | Content |
| --- | --- | --- |
| 0x0000–0x007F | 128 B | Header: bytes `00 02` (u16 0x0200) at 0x00, magic `5A A5` at 0x08, section pointer table 0x18–0x5B (see below), ASCII `407001` (PMC software series 4070 ed. 01) at 0x78 |
| 0x0080–0x0127 | 168 B | Table of 8-byte entries, unknown purpose (values like 1000 and 0x4700) |
| 0x0128–0x04FF | 984 B | Mostly zero; 195 non-zero bytes between 0x0178 and 0x0475, unknown |
| 0x0500–0x05FF | 256 B | Title data, fixed-width ASCII |
| 0x0600–0x078F | 400 B | Message index: 200 × u16 offsets into the message text |
| 0x0790–0x0BBD | — | Empty (`FF`) |
| 0x0BBE–0x0FFF | 1 090 B | Message text, stored byte-reversed |
| 0x1000–0x3D9F | 11 680 B | Symbol table, 1 168 × 10-byte entries |
| 0x3DA0–0x3DA9 | 10 B | Symbol table sentinel (closing comment offset) |
| 0x3DAA–0x8A83 | — | Empty (`FF`) |
| 0x8A84–0x8FFF | ≈ 1.4 KB | Comment text, stored byte-reversed |
| 0x9000–0xC70B | 14 092 B | Ladder program, ends with SUB2 (END2) at 0xC708 |
| 0xC70C–0x1FFFF | — | Empty (`FF`) |

### Section pointer table (header 0x0018–0x005B)

The header holds u32 little-endian section pointers. Every value agrees with the section map above, so the **values are verified on this ROM; the field meanings are inferred** and a decoder should cross-check them against the data. Reversed text blocks are given by their last byte and a length.

| Header offset | Value | Meaning (inferred) |
| --- | --- | --- |
| 0x0018 | 0x0500 | Title data start |
| 0x0020 | 0x0600 | Message index start |
| 0x0024 | 0x0FFF | Message text, last byte (text grows downwards) |
| 0x0028 | −1 090 (`BE FB FF FF`) | Message text length, negative = stored reversed; 0x0FFF − 1 090 + 1 = 0x0BBE |
| 0x0030 | 0x1000 | Symbol table start |
| 0x0034 | 1 166 | Number of bit-address symbols |
| 0x0038 | 0x3D8C | End of bit symbols = 0x1000 + 1 166 × 10 |
| 0x003C | 2 | Number of byte-address symbols following them (to 0x3DA0; sentinel after) |
| 0x0040 | 0x8FFF | Comment text, last byte (grows downwards) |
| 0x0044 | 1 404 (0x057C) | Comment text length; 0x8FFF − 1 404 + 1 = 0x8A84 |
| 0x0050 | 14 092 | Ladder length in bytes |
| 0x0054 | 0x9000 | Ladder start |
| 0x0058 | 266 | Unknown |
| 0x0070 | 1 936 | Unknown |
| 0x0074 | 0x044FFF | Unknown |

Other non-zero words: 0x00 = 0x0200, 0x08 = `5A A5` (magic), 0x60 = 1, 0x64 = 0x030000, 0x78 = ASCII `407001`. Use the pointers instead of fixed addresses; a second ROM will show whether the layout itself moves.

## Title data

Space-padded ASCII at 0x0500, one-to-one with the printout's TITLE DATA page.

| Offset | Length | Printout field | Value |
| --- | --- | --- | --- |
| 0x0500 | 32 | 1) Machine tool builder | STAR MICRONICS CO.,LTD. |
| 0x0520 | 32 | 2) Machine tool name | RNC-16 B |
| 0x0540 | 32 | 3) PMC & NC name | PMC-RB2 & FS16-TTA |
| 0x0560 | 4 | 4) PMC program no. | A401 |
| 0x0564 | 2 | 5) Edition no. | D |
| 0x0566 | 32 | 6) Program drawing no. | 11104/00-001 |
| 0x0586 | 16 | 7) Date of programming | NOV. 4.'94 |
| 0x0596 | 32 | 8) Program designed by | T.NAGANO |
| 0x05B6 | 32 | 9) ROM written by | T.NAGANO |
| 0x05D6 | 42 | 10) Remarks | FROM M/C NO.940620 |

The last two lengths are inferred; treat as provisional. The SYSTEM & PARAMETER page (counter data type 0 = binary, operator panel 0 = no) is not located yet; candidates are 0x0080 and 0x0178–0x0475.

## Symbol table and address map

10-byte entries from 0x1000, sorted by address. First entry: MFIN = G5.0. **Verified:** 1 168 entries in total, the same count as the SYMBOL & COMMENT pages of `PRTDAT.DMP` (662 R, 148 G, 86 X, 80 Y, 65 A, 53 F, 43 D, 31 K; 99 with a comment, including byte symbol "9.5" with comment TM38).

- Entries 1–1 166 have **bit addresses**, sorted (the last is MINUS = R9000.1).
- Entries 1 167–1 168 have **byte addresses**: `9A 06` "9.5" = R0 (0x069A = R base) and `58 07` DATA0 = R190 (0x069A + 190). The printout lists them as `R0000` and `R0190`, with no bit number. Verified by agreement with the printout; that byte symbols always follow bit symbols is inferred from the header counts.
- The printout numbers symbols in its own order (X first), not ROM order.

| Entry bytes | Content |
| --- | --- |
| 0–1 | Bit address (u16); byte address for the trailing byte symbols |
| 2–7 | Symbol name, 6 ASCII characters, space-padded |
| 8–9 | Start offset of this symbol's comment in the reversed comment block |

**Comments (verified, all 99):** reverse the comment block (header 0x40/0x44, here 0x8A84–0x8FFF). Symbol *k*'s comment is the text from its offset to the next entry's offset; equal offsets mean no comment. Comments are not padded (lengths 4–34 seen).

**Sentinel (verified):** a 10-byte entry follows the last symbol (here at 0x3DA0): `FF` × 8 in place of operand and name, then the comment block length (0x057C) as the closing offset. The table with sentinel spans 0x1000–0x3DA9.

**Decoder check:** `fanuc-pmc` decodes all 1 168 entries, and every address, name and comment equals `PRTDAT.DMP` (private test `symbol_table_matches_printout`).

Verified: ESPA = R0.0, \*SPMX = R0.1, TM14 = R6.5, \*ESPDI = X1008.4, ESP = G8.4, ESPS = G1008.4, RST = F1.1, ST.M = X60.6, H2STHD = R502.3, ALLZRN = R41.0, TMB1 = R515.0, JOG.P = K1.0, ZEROM = D1.1.

### Address encoding

Every bit operand is one u16 **bit address = byte × 8 + bit** into one PMC memory map of 0x2000 bytes; byte operands are the byte number. The symbol table and the ladder code share **one memory map** (`fanuc-pmc::address_map::RB2`).

**F and X exist twice (verified).** The live signals sit at 0x0200–0x067F; a second copy of F0, F1000, X0 and X1000 sits at 0x1D40–0x1FFF. The symbol table and the first program level (before END1 at 0x9106) use the live block. The second level uses only the copy, which is most likely a snapshot taken when level 2 starts, so that its inputs stay consistent during one scan. Evidence from a scan of all contact/coil operands:

| Block | Uses in level 1 | Uses in level 2 |
| --- | --- | --- |
| F live (0x0200–0x03FF) | 3 | 0 |
| X live (0x0480–0x04FF, 0x0640–0x067F) | 9 | 0 |
| F copy (0x1D40–0x1F3F) | 0 | 184 |
| X copy (0x1F40–0x1FFF) | 0 | 240 |

G, Y, A, R, K and D have one block, used by both levels.

| Area | Live base | Size | Level-2 copy base | Symbols checked |
| --- | --- | --- | --- | --- |
| G0– | 0x0000 | 0x100 (inferred) | — | 79 |
| G1000– | 0x0100 | 0x100 (inferred) | — | 69 |
| F0– | 0x0200 | 256 | 0x1D40 | 27 |
| F1000– | 0x0300 | 256 | 0x1E40 | 26 |
| Y0– | 0x0400 | 0x80 (inferred) | — | 45 |
| X0– | 0x0480 | 128 | 0x1F40 | 52 |
| *unknown* | 0x0500 | 0x100 | — | — |
| Y1000– | 0x0600 | 0x40 (inferred) | — | 35 |
| X1000– | 0x0640 | 64 | 0x1FC0 | 34 |
| A0– | 0x0680 | 0x1A (inferred) | — | 65 |
| R0– | 0x069A | 0x6B6 (inferred) | — | 660 |
| K0– | 0x0D50 | 0x64 (inferred) | — | 31 |
| D0– | 0x0DB4 | 0xEA8 (inferred) | — | 43 |
| R9000– | 0x1C5C | 0xE4 (inferred) | — | 2 |

- **Bases are verified** for every row: all 1 168 symbols decode to their printout addresses. All 3 000-odd contact/coil operands decode to addresses in the printout's cross reference, as contact or coil to match. All 899 bit addresses in the cross reference are used (private test `ladder_operands_match_cross_reference`).
- **F and X sizes are verified**: the four copies (256 + 256 + 128 + 64 bytes) fill 0x1D40–0x1FFF exactly, so the live blocks have the same sizes. X0 therefore ends at 0x04FF, leaving 0x0500–0x05FF unexplained.
- **Other sizes are inferred**: each block runs to the next one. A is 26 bytes, though 200 message bits need only 25. R0 to K0 spans 1 718 bytes, where T (timers) and C (counters) probably sit. The SUB parameters will show where T, C and E live.

Seen on the way: TMR (SUB 3) has one parameter word, the timer number. `SUB 3, 0x0008` is followed by `WRT R5.7`, and R5.7's symbol is TM8.

## Alarm messages

1. Take the message text block (header 0x24/0x28; here 0x0BBE–0x0FFF, 1 090 bytes) and reverse it.
2. Index at the header's message-index pointer (0x0600): 200 × u16 start offsets (0, 19, 47, 68, 94 …). Unused slots at the end repeat the block length.
3. Message *k* = reversed text from offset[k] to offset[k+1], the last one to the end of the block; equal offsets = no message.
4. **Slot k belongs to bit A(k/8).(k%8)** (A0.0–A24.7). **Verified:** 42 messages; each starts with the alarm number in the symbol of its A bit (A0.0 = AL1000 = `1000 EMERGENCY STOP`, A14.4 = AL1144). The other 23 A symbols have no message text. Private test `alarm_messages_belong_to_their_a_bits`.

Messages start with the 4-digit alarm number (1000–1144, 2000–2085 seen). The printout has no message section, so the texts themselves are checked only against the symbol names. The DISPB instruction (SUB 41) in net 16 has the parameter 200, the same as the slot count.

## Ladder code

Flat stream of little-endian u16 words from 0x9000 to END2 at 0xC708. **Fully decoded and verified:** `fanuc-pmc::ladder` decodes the whole stream with no words left over. All 564 nets match the printout in contacts, coils, SUB numbers, names and every parameter. First steps match too, apart from four nets the printout numbers wrongly (see below); private test `every_net_matches_the_printout`.

### Basic instructions

Opcode word + operand word (a bit address, or 0 for stack operations). One step each.

| Opcode (u16) | Instruction | Uses |
| --- | --- | --- |
| 0x0008 | RD | 461 |
| 0x0208 | RD.NOT | 100 |
| 0x0068 | RD.STK | 120 |
| 0x0268 | RD.NOT.STK | 47 |
| 0x3108 | AND | 370 |
| 0x3308 | AND.NOT | 747 |
| 0x0908 | OR | 573 |
| 0x0B08 | OR.NOT | 51 |
| 0x0198 | WRT | 592 (= the printout's 592 coils) |
| 0x2140 + 0 | AND.STK | 39 |
| 0x1940 + 0 | OR.STK | 97 |
| 0xFC00 + 0 | JMPE (SUB 30) | 1 |
| 0x8000 + n | SUB n, parameters follow | 113 |

All verified. AND.STK and OR.STK were assigned from the drawings. Net 45 combines two parallel blocks with `0x1940`: (R45.0 ∥ D634.0)·¬F0.6, then (R535.5 ∥ D634.0)·¬F1000.6. Net 140 joins (R45.1 ∥ K1.1) in series with (F54.1 ∥ ¬D0.6) using `0x2140`. JMPE is the one function stored as an opcode. No WRT.NOT, SET or RST appear in this program, so their codes are unknown.

Low byte looks like the class (0x08 bit read, 0x98 bit write, 0x68 stack read, 0x40 stack combine), high byte like a modifier (0x02 NOT, 0x30 AND, 0x08 OR). This is inferred; the decoder uses the table, not the bit pattern.

### Functional instructions (SUB)

`0x8000`, the SUB number, then parameter words. **Steps: 1 for the SUB plus 1 per parameter, whatever its width.** Layouts were found by pairing the k-th SUB in the ROM with the k-th SUB box in the printout.

| Parameter kind | Words | Printed as |
| --- | --- | --- |
| Number | 1 | 4 decimal digits (`0031` = 0x001F) |
| Hex code (format, mask) | 1 | 4 hex digits (`1001` = 0x1001) |
| Address | 1 | byte address, same memory map (`R970` = 0x0A64) |
| Constant | 2 | signed i32, sign + 10 digits (`-0000000010` = `FFF6 FFFF`) |
| Constant or address | 2 | constant, or **address + zero word when the format word's top hex digit is 1** (`1001`, `1002`, `1004`) |

| SUB | Name | Parameters | Uses |
| --- | --- | --- | --- |
| 1 | END1 | — | 1 (0x9106) |
| 2 | END2 | — | 1 (0xC708) |
| 3 | TMR | number (timer) | 23 |
| 8 | MOVE | hex, hex (masks), address, address | 6 |
| 10 | JMP | number; then 3 words that are not steps | 1 |
| 24 | TMRB | number (timer), constant (preset) | 6 |
| 25 | DECB | hex (format), address, constant, address | 31 |
| 30 | JMPE | — (stored as opcode 0xFC00) | 1 |
| 32 | COMPB | hex (format), constant or address, address | 12 |
| 35 | XMOVB | hex (format), address × 4 | 1 |
| 36 | ADDB | hex (format), address, constant or address, address | 20 |
| 37 | SUBB | same as ADDB | 1 |
| 38 | MULB | same as ADDB | 6 |
| 39 | DIVB | same as ADDB | 2 |
| 41 | DISPB | number (message count, 200) | 1 |
| 51 | WINDR | address | 1 |

All numbers, names and layouts are verified on this program. JMP's extra words are `003D 0000 0000`: 0x3D (61) is the word distance from that word to the JMPE. The meaning of the two zero words is unknown. A SUB number not in the table is reported as an error, since its length is unknown.

### Nets

Nets are not delimited in the ROM. A new net starts at the first non-output instruction after a WRT or a SUB (WRTs straight after a SUB belong to its net). This gives exactly the printout's 564 nets.

Program levels: level 1 runs from 0x9000 to END1 (net 15), level 2 from there to END2 (net 564). Level 2 reads F and X from their copies (see *Address encoding*).

### Printout step errors

Four printed first steps are wrong: nets 121, 149, 153 and 157. In each, the printout shows the step of an instruction in the *previous* net that reads the same operand with the same polarity. Example: net 121 starts with `RD.NOT R502.1` at step 764, but is printed as 761, the step of `AND.NOT R502.1` in net 120. Net 122 is printed correctly at 767. So the old printing tool must have looked up the step by operand. The private test accepts exactly this pattern, for exactly these nets.

### Examples

Net 1, steps 1–4:

```
0x9000  08 02 44 32   RD.NOT  X1008.4
0x9004  08 31 05 35   AND     R6.5
0x9008  08 09 D0 34   OR      R0.0
0x900C  98 01 D0 34   WRT     R0.0
```

Net 17, steps 77–84 (ADDB):

```
0x911C  08 00 E7 34   RD      R2.7     (RESET -> RST input)
0x9120  68 00 0F EA   RD.STK  F1.7     (MA -> ACT input; F copy, level 2)
0x9124  00 80 24 00   SUB 36  ADDB
0x9128  01 00         format  0001
0x912A  64 0A         R970   (byte address 0x0A64)
0x912C  00 00 00 00   constant 0 (i32)
0x9130  48 10         D660   (byte address 0x1048)
0x9132  98 01 B8 45   WRT     R541.0
```

`cargo run -p fanuc-pmc --example listing -- <rom> [first net] [last net]` prints the decoded listing.

## PMC parameter backup (tape format)

Not part of the ROM: the PMC parameters (timer presets, counters, keep
relays, data table) are punched out from the control as a separate text
file. The Star backup (`ParamPMC`) starts with `ESC & H E :`, then `%`,
then one `Nnnnnn Pvalue` line per entry (CR LF, values sometimes followed
by a space). Read by `fanuc-pmc::params`.

| N numbers | Content | Status |
|---|---|---|
| 60000 + byte | Timer presets, 2 bytes per timer: timer n at N60000 + 2(n−1). 40 timers. | **Verified**: the 23 timers the ladder's TMR instructions use are the only ones with a non-zero preset (timers 10 and 19 are used and set to 0). |
| 61000 + byte | Counters, 2-byte entries (preset and current value, 4 bytes per counter). | Inferred: the Star ladder has no counters and all 40 entries are 0. |
| 62000 + byte | Keep relays K0–K19, one byte as 8 binary digits, **bit 7 first**. | **Verified**: K5 = `00001000` sets K5.3, a defined keep relay (WKEJ.P); read the other way it would set the undefined K5.4. |
| 63000 | Number of data-table groups (10). | **Verified** with the groups below. |
| 63002 + 8g | Group g: +0 flags (binary digits), +1 type (0 byte, 1 word, 2 double word), +2 length in bytes, +4 start address. | **Verified**: the 10 groups lie back to back from D0 (start + length = next start). |
| 64000 + byte | Data-table values, one entry per value, as wide as its group's type. | **Verified**: every entry follows the previous one by the data width or starts a group (e.g. D10, D14, … in the double-word group). |

Timer units: the stored value counts steps, **48 ms for timers 1–8 and
8 ms for the others**. This is the rule a 31i-A's PMC timer screen shows
(`docs/31i-pmc-format.md`); it is not checked on an RB control, but the
backup fits it: 25000 × 48 ms = 20 min, 375 × 48 ms = 18 s, 1250 × 8 ms =
10 s, 125 × 8 ms = 1 s, and 12, 25, 37 are 0.1 s, 0.2 s, 0.3 s divided by
8 ms and rounded down. (An earlier reading had the two units swapped.)

## Printout format (test oracle)

`PRTDAT.DMP`: 1.7 MB, about 27 900 lines with CRLF endings. Sections in order, with page counts: TITLE DATA (1), SYSTEM & PARAMATER (1, sic), SYMBOL & COMMENT (24), LADDER DIAGRAM (98, 564 nets), CROSS REFERENCE (80), BIT ADDRESS MAP (213). There is **no alarm-message section**, so message decoding has no oracle. `STAR_LADDER.TXT` (7 481 lines) is the title, parameter and ladder part only.

- Printer control codes: `ESC 2 ESC l 0x01` appears before page headers in a few places (3×); strip `ESC` sequences before parsing.
- Page header `[STAR]` then section title in `***` markers (SYMBOL & COMMENT ends with `****`).
- SYMBOL & COMMENT: columns `NO.`, `ADDRESS` (`X0051.0`, zero-padded to 4 digits, or `R0190` for byte symbols), `SYMBOL`, `COMMENT`. **Verified** on all 1 168 lines: address at column 8 and symbol at column 21 (1-based, under their header words), symbol at most 6 characters, comment at column 36, not under the `COMMENT` header word (column 46). Comments are up to 34 characters. Parsed by `fanuc-printout::symbols`.
- CROSS REFERENCE (parsed by `fanuc-printout::xref`): 1 007 entries. Each entry has a heading line with address, symbol (column 15) and comment (column 24, both under their header words), then net lists of `N.nnnnn` numbers, wrapped onto indented continuation lines.
  - 899 bit addresses, with separate contact (`-||- -|/|- :`) and coil (`-()- -(/)- :`) lists.
  - 79 byte addresses (SUB parameters, e.g. `R0970`), with a plain indented net list.
  - 29 functions (`TMR   No.1`, `TMRB  No.4`), with a plain net list.
- BIT ADDRESS MAP: one 8-bit grid row per byte address, `1` marking used bits.
- LADDER DIAGRAM (parsed by `fanuc-printout::ladder`): net header `N00001|` in the left margin. The margin differs between files (column 1 in `STAR_LADDER.TXT`, column 0 in `PRTDAT.DMP`), so the parser measures it per net. The next line has the row letter and step number (`A    1*`, `A 1056*`). Row letters restart at A on each page; only a net's first row carries a step number.
- Each contact/coil spans three lines: symbol, graphic (`||`, `|/|`, `()`), address; a fourth line gives cross-reference net numbers.
- Coils carry cross-reference lists on the right and sometimes a comment.
- SUB boxes drawn with `.------.`: number and name left, one parameter per row on the right. Boxes without parameters (`*SUB30 *`, `*SUB 2 *`) have no right column.
- Addresses of neighbouring cells can touch (`R535.5F1000.6`); box names on the address line (`END1`) must not be read as addresses.
- Fixed 64-character ladder grid.

## Open questions

- 0x0080–0x0127: system parameters? (The section pointers turned out to be in the header at 0x18–0x58.)
- Content of 0x0178–0x0475?
- Header words 0x58 (266), 0x70 (1 936) and 0x74 (0x044FFF).
- Is the S-record load address 0x280000 fixed?
- Is the live/level-2 copy split of F and X an RB2 rule? (Very likely, since it follows the program levels.)
- Opcodes for WRT.NOT, SET, RST and the other SUBs (CTR, ROT, COD, …) need a program that uses them.
- JMP's two zero words after the jump distance.
- Are section offsets fixed for all RB2 ROMs? A second RB2 ROM would answer this.
- Parameter backup: counter layout and units, and the meaning of the data-table group flags.
