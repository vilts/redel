# FANUC PMC-RB2 ROM format — findings from STAR.ROM (Star RNC-16B)

Reverse-engineering notes from the first ROM analysed (28 Nov 2026). Source files: `STAR.ROM` (ROM image) and `STAR_LADDER.TXT` (FAPT-style printout of the same program). Both are private and must not be committed.

## Summary

STAR.ROM is a 128 KB PMC-RB2 EPROM image wrapped in 80-byte text-card records. Every section is located, and the ladder code decodes cleanly against the printout. It is a complete, single-program image: A401 edition D, drawing 11104/00-001, dated 4 Nov 1994, PMC control software series 4070 edition 01. That matches the title page of the printout exactly.

| Part | Status | Confidence |
| --- | --- | --- |
| Record framing and unwrap | Solved | High |
| Section map | Solved | High |
| Title data | Solved, field offsets measured | High |
| Alarm messages | Solved: index table plus reversed text block | High |
| Symbol table | Entry layout solved; one 2-byte field unknown | Medium–high |
| Comment text | Located (reversed text block); link to symbols not yet proven | Medium |
| Basic ladder instructions | Opcode and address format solved, verified on several nets | High |
| Functional instructions (SUB) | Framing solved; parameter layouts confirmed for ADDB, TMRB, DISPB | Medium |
| Address map | Solved for G, R, X, F, K, D; two encodings coexist | Medium–high |
| Step numbering vs printout | Rule found, verified on nets 1–3 and 16–18 only | Medium |
| Header block 0x0000–0x04FF | Partly: magic word, software series; rest unknown | Low |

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

## Section map

Only 0x0000–0xC70B holds data (about 50 KB); the rest is erased `FF`. Multi-byte values are **little-endian** throughout (e.g. `E8 03` = 1000).

| Image offset | Size | Content |
| --- | --- | --- |
| 0x0000–0x007F | 128 B | Header: word 0x0002 at 0x00, magic `5A A5` at 0x08, ASCII `407001` (PMC software series 4070 ed. 01) at 0x78 |
| 0x0080–0x0127 | 168 B | Table of 8-byte entries, unknown purpose (values like 1000 and 0x4700) |
| 0x0128–0x04FF | 984 B | Mostly zero; 195 non-zero bytes between 0x0178 and 0x0475, unknown |
| 0x0500–0x05FF | 256 B | Title data, fixed-width ASCII |
| 0x0600–0x078F | 400 B | Message index: 200 × u16 offsets into the message text |
| 0x0790–0x0BBD | — | Empty (`FF`) |
| 0x0BBE–0x0FFF | 1 090 B | Message text, stored byte-reversed |
| 0x1000–0x3DA7 | 11 688 B | Symbol table, 10-byte entries (≈ 1 168) |
| 0x3DA8–0x8A83 | — | Empty (`FF`) |
| 0x8A84–0x8FFF | ≈ 1.4 KB | Comment text, stored byte-reversed |
| 0x9000–0xC70B | 14 092 B | Ladder program, ends with SUB2 (END2) at 0xC708 |
| 0xC70C–0x1FFFF | — | Empty (`FF`) |

The gaps suggest fixed section start addresses (0x0500, 0x0600, 0x1000, 0x9000). Check against a second ROM before hard-coding; the table at 0x0080 is the most likely place for section pointers.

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

10-byte entries from 0x1000, sorted by address. First entry: MFIN = G5.0.

| Entry bytes | Content |
| --- | --- |
| 0–1 | Bit address (u16) |
| 2–7 | Symbol name, 6 ASCII characters, space-padded |
| 8–9 | u16 rising from 0x0000 to 0x057C; very likely a running offset into the comment text (that block is 0x057C bytes long) |

Verified: ESPA = R0.0, \*SPMX = R0.1, TM14 = R6.5, \*ESPDI = X1008.4, ESP = G8.4, ESPS = G1008.4, RST = F1.1, ST.M = X60.6, H2STHD = R502.3, ALLZRN = R41.0, TMB1 = R515.0, JOG.P = K1.0, ZEROM = D1.1.

### Address encoding

Every bit operand is one u16 **bit address = byte × 8 + bit** into one PMC memory map. X0 and F0 have **different bases in the symbol table and in the ladder code**; all other types match.

| Address type | Base byte, symbol table | Base byte, ladder code | Evidence |
| --- | --- | --- | --- |
| G0– | 0x0000 | 0x0000 | G8.4 = 0x0044 |
| G1000– | 0x0100 | 0x0100 | G1008.4 = 0x0844 |
| F0– | 0x0200 | 0x1D40 | F1.1 = 0x1009 (symbol); F1.7 = 0xEA0F, F70.4 = 0xEC34 (ladder) |
| X0– | 0x0480 | 0x1F40 | X60.6 = 0x25E6 (symbol), 0xFBE6 (ladder) |
| X1000– | 0x0640 | 0x0640 | X1008.4 = 0x3244 |
| R0– | 0x069A | 0x069A | R0.0 = 0x34D0 |
| R9000– | 0x1C5C | 0x1C5C | R9000.0 = 0xE2E0 (ZERO), R9000.1 = 0xE2E1 (MINUS) |
| K0– | 0x0D50 | 0x0D50 | K1.0 = 0x6A88 |
| D0– | 0x0DB4 | 0x0DB4 | D1.1 = 0x6DA9 |

Not yet pinned down: Y, A, T, C, E and range limits. Build the full table automatically by pairing every printout symbol with its ROM entry.

## Alarm messages

1. Take 0x0BBE–0x0FFF (1 090 bytes) and reverse it.
2. Index at 0x0600: 200 × u16 offsets (0, 19, 47, 68, 94 … 1 090).
3. Message *k* = reversed text from offset[k] to offset[k+1]; equal offsets = no message.

Messages start with the 4-digit alarm number (1000–1144, 2000–2085 seen), e.g. `1000 EMERGENCY STOP`. Assumption to verify: slot k = bit A(k/8).(k%8).

## Ladder code

Flat stream of little-endian u16 words from 0x9000 to END2 at 0xC708. Basic instructions: opcode word + bit-address word. Functional instructions: `0x8000`, SUB number, then fixed parameter words.

| Opcode (u16) | Instruction | Status |
| --- | --- | --- |
| 0x0008 | RD | Verified |
| 0x0208 | RD.NOT | Verified |
| 0x0068 | RD.STK | Verified |
| 0x0268 | RD.NOT.STK | Inferred |
| 0x3108 | AND | Verified |
| 0x3308 | AND.NOT | Verified |
| 0x0908 | OR | Verified |
| 0x0B08 | OR.NOT | Inferred |
| 0x0198 | WRT | Verified |
| 0x1940 + 0x0000 | AND.STK or OR.STK | Seen, not assigned |
| 0x8000 + n | SUB n | Verified; END1 at 0x9106, END2 at 0xC708 |
| 0xFC00 + 0x0000 | Unknown | Seen once near 0x93A0 |

Low byte looks like the class (0x08 bit read, 0x98 bit write, 0x68 stack read), high byte like a modifier (0x02 NOT, 0x30 AND, 0x08 OR).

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
0x9120  68 00 0F EA   RD.STK  F1.7     (MA -> ACT input)
0x9124  00 80 24 00   SUB 36  ADDB
0x9128  01 00         format  0001
0x912A  64 0A         R970   (byte address 0x0A64)
0x912C  00 00 00 00   constant 0 (u32)
0x9130  48 10         D660   (byte address 0x1048)
0x9132  98 01 B8 45   WRT     R541.0
```

Net 159 (TMRB): `RD R41.0 · SUB 24 · 0001 (timer no.) · 0x00000060 (preset 96) · WRT R515.0`.

Rules found so far:

- SUB parameters use **byte addresses** with the same base table (R970 = 0x069A + 970 = 0x0A64).
- Constants are **u32**.
- **Steps:** one per instruction and one per parameter regardless of width. Verified on nets 1–3 and 16–18; check program-wide (net 158 begins at word 2013 and must land on step 1056).
- SUB kinds in this program: ADDB (SUB36, 20×), COMPB (SUB32, 12×), DECB (SUB25, 31×), MULB (SUB38, 6×), TMRB (SUB24, 6×), DIVB (SUB39, 2×), SUBB (SUB37), DISPB (SUB41), JMP (SUB10), JMPE (SUB30), WINDR (SUB51), XMOVB (SUB35). Single-use pairings are by FANUC convention; only DISPB = SUB41 is byte-confirmed.

## Printout format (test oracle)

`STAR_LADDER.TXT`: 7 481 lines, 98 ladder pages, 564 nets.

- Page header `[STAR]` then section title: TITLE DATA, SYSTEM & PARAMATER (sic), LADDER DIAGRAM.
- Net header `N00001|` in the left margin; next line has row letter and step number (`A    1*`, `A 1056*`).
- Each contact/coil spans three lines: symbol, graphic (`||`, `|/|`, `()`), address; a fourth line gives cross-reference net numbers.
- Coils carry cross-reference lists on the right and sometimes a comment.
- SUB boxes drawn with `.------.`: number and name left, parameters right.
- Fixed 64-character ladder grid.

## Open questions

- 0x0080–0x0127: section pointers, system parameters, or both?
- Content of 0x0178–0x0475?
- Is the X0/F0 base split an RB2 rule or this machine's I/O configuration?
- Are section offsets fixed for all RB2 ROMs? A second RB2 ROM would answer this.
