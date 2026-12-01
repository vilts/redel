# FANUC 30i-series PMC memory-card format — findings from a Robodrill α-T21iE (31i-A) and a 0i-TF

Reverse-engineering notes for the second PMC family, started 30 Nov 2026. The goal
is to let redel view these ladders; this is a **separate format module** from
PMC-RB2, not an extension of it.

Source files, all private (never commit them; they live in
`testdata/private/robodrill-31i/`, which is git-ignored):

| File | Content |
| --- | --- |
| `PMC1_LAD.000` | First PMC ladder (main), card save. **Primary subject.** |
| `PMC1.000` | Same ladder; differs from `PMC1_LAD.000` only in a few header bytes (see below) |
| `PMC2.000` | Second PMC; almost empty |
| `PMCS.000` | Dual Check Safety PMC |
| `PMC1_PRM.000` | PMC parameters as an NC tape file (`N6xxxxx Pnnn`) — **already human-readable, see below** |
| `SYS-CONF.TXT` | System configuration printout; the version oracle |

No mnemonic listing of this ladder is available: LADDER-III asks for the
machine builder's program password when it decompiles the file, and that is
left alone. The oracles used instead are the CNC's PMC SIGNAL STATUS screen
(symbol names shown per address, read-only) and the ladder's own consistency:
every net must replay as a valid stack program, and well-known FANUC circuits
(always-on bit, self-holding rungs, set/reset pairs) must come out as such.

Control: ROBODRILL α-T14&21iE, FS **31i-A**. From `SYS-CONF.TXT`:
PMC(SYSTEM) 40A2 ed 02.0, PMC(LADDER1) 471Q ed 11, PMC(LADDER2) 471S ed 01,
PMC(LAD DCS) 471T ed 11. The embedded title block carries the LADDER1
program number and edition.

## Status

| Part | Status | Confidence |
| --- | --- | --- |
| Memory-card container framing | Solved: raw binary, no card/S-record wrapping | High |
| `FANUCROM` file header 0x000–0x180 | Located; fields not all decoded | Medium |
| PMC image header at 0x1a0 | Solved: same layout as the RB2 header | High |
| Title / version block at 0x21a0 | Solved: ASCII title + program id + date | High |
| Section layout (same block pattern in all 3 files) | Solved | High |
| Operator-message table | Solved: reversed block, numbers 1000–1084 / 2000–2035 | High |
| Symbol + comment table | Solved: length-prefixed records; 4798 entries | High |
| Message index | Solved: 2000 u32 offsets, slot k = A(k/8).(k%8) | High |
| Symbol address encoding (G / F) | Solved: flat bit address, 18/18 anchors verified | High |
| Symbol address encoding (R / X / Y / A / K) | Solved, checked on the control's screen | High |
| Symbol address encoding (P, L) | Inferred from use (SP/CALL operands, label records) | Medium |
| Symbol address encoding (second I/O channel X200/Y200) | Solved, checked on the control's screen | High |
| Symbol address encoding (system relays R9000+, class 0x30) | Solved, checked on the control's screen | High |
| Symbol address encoding (data table D, class 0xA0) | Solved, checked on the control's screen | High |
| Timers T (0x40), counters C (0x80), E (0xC0), N (0x120) | Solved, checked on a 0i-TF's screen | High |
| Other address class (0x70) | Open; shown with placeholder letter J | Low |
| Ladder code | Solved: all 33 893 words decode; 3 633 nets all replay as rungs | High |
| Functional instruction names | 44 functions (31i-A and 0i-TF); CODB, EQB, GTW, NUMEB and WINDR checked on a 0i-TF's ladder screen, the rest by SUB number | Medium–High |
| 0i-TF saves | Same format; differences below | High |
| PMC parameter tape file | Solved: plain `N6xxxxx Pnnn`; area map below | High |

Offsets are **file offsets** unless they say *image*: the image starts at file
offset 0x1a0. Little-endian where numeric. Implemented in redel by
`fanuc-pmc/src/series30i.rs` (symbols, addresses), `ladder30i.rs` (ladder) and
`rom.rs` (title, messages).

## Image header (verified)

The PMC image starts at **file offset 0x1a0**. Its header has the RB2 layout
(`docs/rb2-rom-format.md`): magic `5A A5` at +0x08, pointers relative to the
image start. Fields seen in `PMC1_LAD.000`:

| Image offset | Value | Meaning |
| --- | --- | --- |
| +0x08 | `A55A` | magic, as RB2 |
| +0x18 | 0x2000 | title (RB2 title field layout, all ten fields line up) |
| +0x20 | 0x2100 | message index |
| +0x24, +0x28 | 0x50ff, −0xe07 | last byte and (negative) length of the reversed message text |
| +0x30…+0x44 | 0 | RB2 symbol table and comments: empty in the main PMC |
| +0x50, +0x54 | 0x21194, 0x24500 | ladder code length and start |
| +0x78 | `40A202` | PMC control software (40A2 ed 02) |
| +0xD8, +0xDC, +0xE0 | 0x5100, 6, 0x5130 | a 6-entry table after the messages (unknown) |
| +0xE4, +0xE8, +0xEC | 4798, 0xe720, 0x15c60 | symbol record table: count, start, length |

The safety PMC (`PMCS.000`) uses the RB2 symbol fields instead (+0x30 start,
+0x34 count, +0x38 end, +0x40/+0x44 reversed comments) with **24-byte
entries**: `u32 address`, 16-character name, `u32` comment start. Its +0xE4…
words are unset. The second PMC has neither table filled.

### Message index (verified)

At +0x20: 2000 `u32` offsets into the reversed message text, one per bit
A0.0–A249.7 (slot k = A(k/8).(k%8)), as RB2's 200 `u16` offsets. A message runs
to the next slot's offset; equal offsets mean no message. All 121 messages land
on the A bit whose symbol carries the same message number (message 1000 on
A0.0, message 2000 on A50.0).

## Container framing

Unlike RB2 (80-byte text cards), these are **raw binary memory-card saves**. No
record wrapping, no S-records. `PMC1_LAD.000` is 393 344 bytes = 0x60080.

Layout (verified; byte 0x00–0x17F is `FANUCROM` padded with spaces, then 0xFF):

```
0x00000  "FANUCROM" + spaces + "00", then 0xFF fill            file header
0x00180  directory block: "PMC1    00", then u32 fields        (meanings TBD)
0x00580  text/version table (title at 0x21a0 lives just below) 0xa00
0x02180  block A (binary)                                      0x2100
0x04480  text area: messages & comments, mostly forward ASCII  0x20100
0x24680  code area: compiled ladder (binary + operands)        0x21200
0x45880  0xFF fill to end of file
```

The same section pattern (header, directory, text table, block A, then the big
areas) appears in `PMC2.000` and `PMCS.000`, with the big areas shrinking to a
few hundred bytes for the nearly-empty second PMC. That consistency is the main
evidence the block boundaries are real and not coincidence.

### `PMC1.000` vs `PMC1_LAD.000`

Identical except **7 header bytes**. The ladder/message/code areas are
byte-for-byte equal. The differences are at file offsets ~0x21c and ~0x26d
(1-based `cmp` char 540/621…): the recorded **PMC system software id** reads
`40A202` in `PMC1_LAD.000` vs `40A006` in `PMC1.000`, plus a 4-byte field (likely
a checksum/stamp) and one byte. `40A2 ed 02` is what `SYS-CONF.TXT` lists, so
`PMC1_LAD.000` is the one whose header matches the live control.

### Title / version block (verified)

At 0x21a0, fixed-width ASCII fields:

```
+0x00  builder        +0x20  machine name   +0x40  "… FS 31I-A / PMC"
+0x60  program no.    +0x64  edition        +0x66  drawing no.
+0x86  date (yy/mm/dd)                      +0x96  designed by
+0xB6  written by                           +0xD6  remarks (ladder kind)
```

These are exactly the RB2 title fields. The second and safety PMCs carry
their own program numbers (471S, 471T) and remarks.

## Text area (messages & comments) — solved

0x04480–0x24580. Two parts: a small reversed operator-message block at the start,
then the length-prefixed symbol/comment record table that fills the rest.

### Operator-message table (reversed) — solved

~0x04499–0x0529f, stored **reversed** (last text byte lowest). Reversing the block
yields the operator messages as `<4-digit number><text>` concatenated, each
text starting with its own number and no separator. Numbers run **1000–1084** and
**2000–2035** (118 non-empty; a handful of 1044–1047 slots are blank). RB2 also
stored alarm/comment text reversed, so the two formats share that convention for
this one table. These numbers are the operator-message (address `A`) display text.

### Symbol + comment record table — solved

From ~0x0e8c0 forward to ~0x22ad4, a flat array of variable-length records. Each:

```
offset  size  field
 +0      u16   total_len   (whole record incl. this header; next rec = off+total_len)
 +2      u16   type        (0 = normal; 1, 0xfe, 0xff seen rarely)
 +4      u32   id          (little-endian; encodes the PMC address — see below)
 +8      …     name        ASCII symbol, then 0x09 (TAB), then comment ASCII
                           (comment omitted if none), then 0x00, padded to total_len
```

4798 records (the count at +0xE4) fill the table exactly. 4091 have a name
(957 of them a comment), 59 only a comment, and 648 neither (address only).
The `kind` word is 0 for bit symbols; 1, 0xFE and 0xFF name bytes, which start
on a bit 0. The
TAB (0x09) splits symbol name from comment; a missing TAB means name-only. (A
printable low byte of the *next* record's `total_len` can look like a trailing
char on the previous name — e.g. `*AFV` reads as `*AFV$` — so always honour
`total_len`, never scan for the terminator.)

### Symbol address encoding (`id`)

The `id` is a flat **bit address** plus a class tag in the high 16 bits.

For the CNC interface class (high-16 = `0x0140`) the low 16 bits are a flat bit
number `byte*8 + bit`:

```
id = 0x01400000 + flat_bit
  flat_bit 0x0000..0x17ff  ->  G0.0 .. G767.7   (PMC -> CNC)
  flat_bit 0x1800..0x2fff  ->  F0.0 .. F767.7   (CNC -> PMC)
```

Verified exactly against 18 standard FANUC assignments, e.g. `*ESP`=G8.4,
`*SP`=G8.5, `ST`=G7.2, `ERS`=G8.7, `FIN`=G4.3, `BDT1`=G44.0, `SBK`=G46.1;
`OP`=F0.7, `SA`=F0.6, `STL`=F0.5, `SPL`=F0.4, `AL`=F1.0, `RST`=F1.1, `MA`=F1.7,
`MF`=F7.0, `SF`=F7.2, `TF`=F7.3, `BF`=F7.7. The `#1000…` message-request symbols
sit in this class too (G54.0+ and a second bank at F54.0+).

The other classes, checked against the control's PMC SIGNAL STATUS screen
(30 Nov 2026). Within each class the low 16 bits are `byte*8 + bit` minus a base:

| id high-16 | count | class | rule | evidence |
| --- | --- | --- | --- | --- |
| `0x0140` | 340 | G / F | G: `lo`; F: `lo-0x1800` | 18 standard signals; G8–G13 on screen |
| `0x0020` | 3084 | R | `lo` | three R bytes on screen, every bit |
| `0x00d0` | 318 | Y then X | Y: `lo` (<0x400); X: `lo-0x400` | five X bytes on screen, every bit |
| `0x0000` | 119 | A | `lo-0x20` | ten A bytes on screen, every bit |
| `0x0060` | 19 | K | `lo` | K0 on screen |
| `0x003c` | 14 | P (inferred) | `lo` (byte) | operand of every SP and CALL; record type 0xFF |
| `0x0038` | 8 | L (inferred) | `lo` (byte) | label-like names; record type 0xFE |
| `0x00e0` | 174 | Y200 then X200 | as `0x00d0`, from byte 200 | second I/O channel; two bytes each of X200 and Y200 on screen |
| `0x00a0` | 53 | D (data table) | `lo` | three symbols checked on screen; the bytes shown there match the parameter backup |
| `0x0030` | 1 | R9000 on (system relays) | `lo + 9000*8` | the one symbol shows at R9015.1 on screen; on the 0i-TF the standard R9000.0/.1/.5 flags and R9091.0/.1/.6 clock bits carry their usual names |
| `0x0040` | 0 | T (timer presets) | `lo` (byte) | 0i-TF: T0 and T84 on screen; timer n at T 2(n−1) |
| `0x0080` | 0 | C (counters) | `lo` (byte) | 0i-TF: C8 and C60 on screen; counter n at C 4(n−1) |
| `0x00c0` | 0 | E (extra relays) | `lo` | 0i-TF only: E1001 and E7000 on screen |
| `0x0120` | 0 | N | `lo` | 0i-TF only: N0 and N100 on screen |
| `0x0070` | 0 | placeholder J | `lo` | only in the ladder; NUMEB writes 4-byte values to it |

Counts are the 31i-A main PMC's. The placeholder letter J is used by no
FANUC area; redel lists it on the Info tab so it is never taken for a real
address. T, C, E and N were checked on the 0i-TF's PMC signal-status screen
(1 Dec 2026); the same classes apply to the 31i-A ladder, where T and C
appeared only as operands.

So output-side areas come first and input-side areas follow (G before F, Y before
X). Also checked: one bit each in X18 and Y20.

Record `type` 1 marks a **byte** symbol rather than a bit: `*FV` (G12) and
`*AFV` (G13) show as whole-byte names on the control.

This table **is** the symbol & comment export; redel's Symbols tab shows it.

## Ladder code (verified)

Image +0x54 / +0x50 give the start and length (image 0x24500, 0x21194 bytes in
`PMC1_LAD.000`). The code is a stream of **little-endian u32 words**; all
33 893 words fall on instruction boundaries and the stream ends exactly at the
stated length.

### Basic instructions: one word

```
bits 31-25  opcode (top byte with bit 0 masked off)
bits 24-0   operand: the symbol-table address (class in bits 16-24, bit number below)
```

The G/F class `0x0140` sets bit 24, which is why `WRT G…` reads `0x39…`.

| Top byte | Mnemonic | Top byte | Mnemonic |
| --- | --- | --- | --- |
| `04` | RD | `1C` | AND.STK (operand 0) |
| `08` | RD.NOT | `20` | OR |
| `0C` | RD.STK | `24` | OR.NOT |
| `10` | RD.NOT.STK | `28` | OR.STK (operand 0) |
| `14` | AND | `38` | WRT |
| `18` | AND.NOT | `3C` | WRT.NOT |
| `40` | SET | `44` | RST |

Evidence: net 1 is `RD b`, `OR.NOT b`, `WRT b` on one bit (the usual
always-on bit); self-holding rungs read `RD start, OR self, AND hold, WRT self`;
`WRT.NOT` drives active-low interlock outputs from a door signal; `SET`/`RST`
come in pairs on the same bits. With this table all 3 633 nets replay into valid rungs.

### Synchronised input copies

The second-level ladder (after END1) reads X and F through copies at a fixed
offset: X at bit 0x1000 instead of 0x400, F at 0x3000 instead of 0x1800 (the
second I/O channel, class `0x00e0`, has the same X copy). 2 853 of 2 858 such X reads and
927 of 955 F reads land on a named symbol once mapped back; level 1 reads the
banks directly. redel maps the copies back to the plain addresses.

### Functional instructions

A header word with bit 31 set: SUB number in bits 0–15. When bit 30 is clear,
bits 16–23 hold the instruction length in words (header included); with bit 30
set (COM, COME, JMPE, MOVB, MOVW, END, SP) those bits hold something else
(`MOVB` 0x31, `MOVW` 0x32, `JMPE`/`END` 0x80) and the length follows from the
function. Bit 29 is set on MOVE, JMP, COMPB, MOVN, CALL and OR; its meaning is
unknown. Each parameter is one word: numbers and constants as 32-bit values,
byte addresses in the symbol-table encoding (bit number of bit 0). As on RB2,
a format word with top hex digit 1 makes the following "constant or address"
parameter an address.

| SUB | Name | Parameters | SUB | Name | Parameters |
| --- | --- | --- | --- | --- | --- |
| 1 | END1 | – | 36–39 | ADDB SUBB MULB DIVB | fmt, adr, const/adr, adr |
| 2 | END2 | – | 41 | DISPB | number |
| 3 | TMR | timer | 42 | EXIN | adr |
| 5 | CTR | counter | 43 | MOVB | adr, adr |
| 8 | MOVE | mask, mask, adr, adr | 44 | MOVW | adr, adr |
| 9 | COM | – | 45 | MOVN | bytes, adr, adr |
| 10 | JMP | number, +distance | 51 | WINDR | adr |
| 11 | PARI | adr | 52 | WINDW | adr |
| 14 | DCNV | adr, adr | 54 | TMRC | fmt, adr, adr |
| 24 | TMRB | timer, preset | 61 | OR | fmt, adr, const/adr, adr |
| 25 | DECB | fmt, adr, const, adr | 64 | END | – |
| 29 | COME | – | 65 | CALL | P, +offset |
| 30 | JMPE | – | 71 | SP | P |
| 32 | COMPB | fmt, const/adr, adr | 72 | SPE | – |
| 35 | XMOVB | fmt, adr ×4 | | | |

SUB 14 was first named COIN; its two address parameters fit DCNV, and the
0i-TF has COIN as SUB 16 with the usual format word.

Seen only on the 0i-TF:

| SUB | Name | Parameters | SUB | Name | Parameters |
| --- | --- | --- | --- | --- | --- |
| 15 | COMP | fmt, const/adr, adr | 56 | CTRB | counter, preset |
| 16 | COIN | fmt, const/adr, adr | 57 | DIFU | number |
| 18 | XMOV | size, adr, adr, adr | 58 | DIFD | number |
| 23 | NUME | const, adr | 66 | CALLU | P, +offset |
| 27 | CODB | fmt, size, adr, adr, table | 77 | TMRBF | timer, preset |
| 40 | NUMEB | fmt, const, adr | 200 | EQB | fmt, data 1, data 2 |
| 47 | MOVD | adr, adr | 207 | GTW | fmt, data 1, data 2 |

- **COMP / COIN**: format word 1 makes the reference value an address
  (format bit 0, not the top hex digit as for COMPB).
- **CODB**: the conversion table follows the four parameters inline, not
  counted in the stored length: `size` entries, 2 bytes each for formats 1
  and 2 (a 1-byte table still takes 2 bytes per entry), 4 bytes for format
  4, padded to a whole word.
- **Comparisons (200–217)**: fixed length (bit 30 set). Format bit 0 makes
  data 1 an address, bit 4 data 2. EQB (bits 16–23 = 0x81) and GTW (0x88)
  are seen; redel also accepts the rest of the family (EQ/NE/GT/LT/GE/LE ×
  B/W/D) with the same layout, unverified.
- **NUME, NUMEB, MOVD** are fixed length too (bits 16–23 = 0xE2, 0xE1,
  0x34; MOVD fits the MOVB 0x31 / MOVW 0x32 pattern).

Layouts fit every occurrence; names follow the SUB numbering (the same as RB2
where both have the function). Example sanity checks: DECB decodes F10 (M
code) into R bits; a COMPB against a constant drives a coil whose symbol names
that constant; DISPB
shows message 2000.

Program order: level 1, END1, level 2, END2, END, then 19 subprograms
(`SP P…` … `SPE`).

## PMC parameter file (`PMC1_PRM.000`) — solved

Plain NC tape text, 254 100 bytes:

```
%
(PMC=31I-A,MSID=1)
N600000 Pnnnn
N600002 Pnnnn
…
N699999 Pnnnn
%
```

21 005 records in N order, no duplicates. It is the RB2 backup layout
(`docs/rb2-rom-format.md`) with every block **ten times wider**: N = 600000 +
10000 × block + byte, where RB2 has 60000 + 1000 × block + byte. redel reads it
with the RB2 reader (`fanuc-pmc/src/params.rs`).

| N range | Area | Records | Notes |
| --- | --- | --- | --- |
| 600000–600498 | T, timer presets | 250 | 2 bytes per timer, timer n at T 2(n−1) |
| 609000–609498 | timer precision | 250 | one setting per timer at 9000 + 2(n−1); 0 = default unit (all zero here) |
| 610000–610398 | C, counters | 200 | preset and current value, 2 bytes each |
| 615000–615198 | C5000… | 100 | all zero; not read |
| 620000–620099, 620900–620999 | K0–K99, K900–K999 | 200 | 8 binary digits, bit 7 first |
| 630000–630006 | data-table control | 5 | one group: byte type, D0, length 10000 |
| 640000–649999 | D0–D9999 | 10 000 | one value per byte |
| 690000–699999 | ? | 10 000 | four non-zero values; not read |

Checks against the ladder (verified): 55 of the 56 non-zero timer presets
belong to a timer the ladder runs with TMR, and every CTR counter has a preset.

**Timer unit (verified): 48 ms for timers 1–8, 8 ms for the others.** The
CNC's PMC timer screen shows each timer's preset in milliseconds with its
accuracy (ACC column): 48 for timers 1–8, 8 from timer 9, with every precision
setting 0. The presets it shows are the backup's values times those steps.
A non-zero precision setting selects another unit; redel does not know those
units yet and shows such a timer's raw value.

## 0i-TF saves (Victor Vturn NP-20, Dec 2026)

A 0i-TF memory-card backup (`PMC1.001`, `PMC1_PRM.001`, `IOCONF.000`; private,
in `testdata/private/victor-0i-f/`) uses the same format. Title block:
"0i-TF,32i-B PMC". Differences from the 31i-A main PMC:

- **Symbols** are in the fixed 24-byte table (like the 31i-A safety PMC),
  with the byte symbols counted at image +0x3C after the bit symbols at
  +0x34: 2 220 bit and 270 byte entries. The record table at +0xE4 is unset.
- **PMC software** field (+0x78) is NUL bytes; redel leaves it off the Info tab.
- **Directory block** word at file 0x18a is 2 (3 on the 31i-A).
- **Address classes** 0xC0 (E) and 0x120 (N) appear, and class
  0x40/0x80 byte symbols name timers and counters (table above).
- **Ladder**: 1 955 nets, all replay; 14 functions not seen on the 31i-A.
- **Parameter file** headed `(PMC=0I-F,MSID=1)`, same blocks: 250 timers,
  200 counters, 200 K bytes, 6 data-table groups over 140 D bytes. The C5000
  block holds non-zero values here (likely CTRB counters, SUB 56).
- `IOCONF.000` (I/O Link configuration, `IOCF` block) is not decoded.

Checked on the control (1 Dec 2026): signal-status names at T0, T84, C8, C60,
E1001.0, E7000.0/.1, N0.0, N100.0; timer screen presets and ACC for timers
1–28 match the backup with the 48/8 ms units; the ladder screen shows CODB
(nets 730, 731, 740, 742), GTW and NUMEB (1665), WINDR and EQB (1929–1932)
with the parameters and coils redel decodes. The control numbers nets through
the whole program (P7 spans 693–744), as redel does.

## Next steps

1. Identify class 0x70 (no symbols; only in the ladder).
2. Confirm P and L numbering (byte = bit number / 8) against the control's
   subprogram list.
3. The units of non-zero timer precision settings, and what the C5000 and
   N69xxxx blocks hold.
4. Meaning of the header bit 29 and of bits 16–23 of the fixed-length
   functional instructions.
