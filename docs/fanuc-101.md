# FANUC CNC 101: how the control works

**Work in progress.** A general overview of how a FANUC CNC is put together and how
the parts talk to each other, written for people who open a PMC ladder in redel and
want to know what they are looking at. It is written from general knowledge and
from what was checked on real machines (a Series 16-TT, a 31i-A and a 0i-TF); it is
not taken from FANUC manuals. Details differ between generations and models.

Markers used below:

- 🚧 **To expand**: section is a stub or needs more detail.
- ✅ **Checked**: seen on a real machine (which control is named).

## Contents

1. [The big picture](#1-the-big-picture)
2. [Main components](#2-main-components)
3. [Software inside the control](#3-software-inside-the-control)
4. [What happens when a program runs](#4-what-happens-when-a-program-runs)
5. [The PMC](#5-the-pmc)
6. [PMC address areas (X, Y, G, F …)](#6-pmc-address-areas)
7. [I/O: how signals get in and out](#7-io-how-signals-get-in-and-out)
8. [The CNC–PMC interface (G and F signals)](#8-the-cncpmc-interface)
9. [Servo axes: from program to motor](#9-servo-axes-from-program-to-motor)
10. [Spindle](#10-spindle)
11. [Safety: emergency stop and DCS](#11-safety-emergency-stop-and-dcs)
12. [Alarms and messages](#12-alarms-and-messages)
13. [Parameters: CNC vs PMC](#13-parameters-cnc-vs-pmc)
14. [Backups and files](#14-backups-and-files)
15. [Generations at a glance](#15-generations-at-a-glance)
16. [From start to end: one MDI program, traced](#16-from-start-to-end-one-mdi-program-traced)
17. [Tool change (M6), traced](#17-tool-change-m6-traced)
18. [Glossary](#18-glossary)
19. [Open questions](#19-open-questions)

---

## 1. The big picture

A FANUC control is really **two computers in one box** plus the power electronics:

- The **CNC** reads the part program (G-code), plans the motion and tells the axes
  where to be, thousands of times a second.
- The **PMC** (Programmable Machine Controller, FANUC's built-in PLC) runs the
  machine builder's ladder program: buttons, lamps, doors, coolant, tool changer,
  chuck, lubrication, interlocks.
- The **amplifiers** turn the CNC's commands into motor current; **encoders** report
  back where the motors are.

The CNC knows how to cut metal but nothing about *this* machine's doors or turret.
The PMC knows the machine but cannot interpolate a circle. They meet in a shared
block of signals (G and F, section 8).

```mermaid
flowchart LR
    OP["Operator<br/>panel, MDI, screen"] --> CNC
    PRG["Part program<br/>(G-code)"] --> CNC
    CNC["CNC<br/>motion planning,<br/>interpolation"] <-->|"G / F signals"| PMC["PMC<br/>machine-builder ladder"]
    CNC -->|"position / speed commands<br/>(FSSB fibre)"| AMP["Servo and spindle<br/>amplifiers"]
    AMP --> MOT["Motors"]
    MOT -->|"encoder feedback"| AMP
    PMC <-->|"X / Y signals<br/>(I/O Link)"| IO["I/O units"]
    IO <--> MACH["Machine: switches, sensors,<br/>valves, contactors, lamps"]
```

## 2. Main components

```mermaid
flowchart TB
    subgraph CAB["Electrical cabinet / operator pendant"]
        CNCU["CNC unit<br/>(main board, CPU, memory,<br/>servo card, PMC)"]
        DISP["Display + MDI keys"]
        MOP["Machine operator panel<br/>(mode switch, cycle start,<br/>overrides, MPG)"]
        PS["Power supply module (PS)"]
        SV["Servo amplifiers (SV)"]
        SP["Spindle amplifier (SP)"]
        IOU["I/O units / modules"]
    end
    CNCU --- DISP
    CNCU -->|"I/O Link"| MOP
    CNCU -->|"I/O Link"| IOU
    CNCU -->|"FSSB (optical fibre)"| SV
    SV -->|"FSSB"| SP
    PS -->|"DC link"| SV
    PS -->|"DC link"| SP
    SV --> AXM["Axis motors<br/>with encoders"]
    SP --> SPM["Spindle motor"]
    IOU --> FIELD["Field devices"]
    MAINS["Mains 3-phase<br/>via MCC contactor"] --> PS
```

| Component | What it does |
| --- | --- |
| **CNC unit** | The computer: CPU, flash memory (system software, ladder), battery-backed SRAM (parameters, programs, offsets), the servo control processor, the PMC. On i-series and later it often sits behind the display as one unit. |
| **Display and MDI** | Screen and keys for programs, offsets, parameters, diagnostics, the PMC screens. |
| **Machine operator panel** | Mode switch, cycle start / feed hold, override knobs, jog keys, MPG (handwheel). Usually connected as an I/O device, so its keys are **X inputs** to the PMC, not wired into the CNC directly. |
| **Power supply module (PS)** | Rectifies the mains into a common DC link (several hundred volts) that feeds all amplifiers; returns braking energy to the mains on regenerative models. Switched on by the **MCC** (main contactor). |
| **Servo amplifiers (SV)** | One per axis or multi-axis modules. Power stage (inverter) that drives the motor current. |
| **Spindle amplifier (SP)** | Same idea for the spindle motor. |
| **Motors and encoders** | AC servo motors with serial absolute or incremental encoders ("Pulsecoder"); spindle motor with its own sensor. Optional linear scales on the axes. |
| **I/O units** | Collect 24 V inputs (switches, sensors) and drive 24 V outputs (valves, relays, lamps) for the PMC. Connected by **I/O Link** (section 7). |

🚧 To expand: photos or sketches of a typical cabinet; αi vs βi amplifier lines; where the battery for absolute encoders sits.

## 3. Software inside the control

| Layer | Who writes it | Where it lives | Examples |
| --- | --- | --- | --- |
| CNC system software | FANUC | flash | interpolation, servo control, screens |
| CNC parameters | FANUC defaults, set by machine builder | SRAM | axis count, travel limits, gains (No. 1000 …) |
| PMC system software | FANUC | flash | ladder executor, PMC screens |
| **PMC ladder** | **machine builder** | flash (`PMC1` etc.) | everything machine-specific |
| PMC parameters | machine builder / user | SRAM | timer presets, counters, keep relays, data table |
| Custom macros, C apps | machine builder (optional) | flash / SRAM | tool changer macros (`O9xxx`), custom screens |
| Part programs | user | SRAM / memory | `O1234` … |

The ladder is what redel shows.

## 4. What happens when a program runs

A simplified trace of one block, `G01 X50. F200 M08`:

```mermaid
sequenceDiagram
    participant Op as Operator
    participant PMC
    participant CNC
    participant Servo as Servo amps / motors
    participant Mach as Machine (coolant)

    Op->>PMC: presses Cycle Start (X input)
    PMC->>CNC: ST (G7.2) — if interlocks allow
    CNC->>CNC: read block, look ahead, plan feed
    CNC->>Servo: position commands every few ms (FSSB)
    Servo-->>CNC: actual position (encoder)
    CNC->>PMC: M code 08 in F10–F13, then MF (F7.0)
    PMC->>Mach: coolant valve on (Y output)
    PMC->>CNC: FIN (G4.3)
    CNC->>PMC: MF off
    PMC->>CNC: FIN off
    CNC->>CNC: next block
```

Key idea: **M, S, T and B codes are not executed by the CNC**. The CNC hands the
number to the PMC with a strobe (MF, SF, TF, BF) and waits for **FIN**. The ladder
decides what "M08" means on this machine. Section 16 follows a whole program
through the ladder, net by net. That is why most of a ladder is decoding
codes (DECB) and handshakes. ✅ Seen in all three ladders from real machines.

Axis motion, on the other hand, is entirely the CNC's: the PMC only allows it
(interlocks, feed hold, override) and never computes positions (except for PMC axis
control, an option).

## 5. The PMC

The PMC is a PLC built into the CNC. It runs the ladder over and over in a fixed
cycle:

```mermaid
flowchart TB
    subgraph CYCLE["One PMC cycle (a few ms)"]
        direction TB
        IN["Copy inputs<br/>X (from I/O Link), F (from CNC)"] --> L1
        L1["Level 1 (high-speed)<br/>runs completely every cycle<br/>e.g. emergency stop, overtravel"] --> L2
        L2["Level 2 (normal)<br/>split into slices, one slice<br/>per cycle"] --> OUT
        OUT["Copy outputs<br/>Y (to I/O Link), G (to CNC)"]
    end
    OUT --> IN
    L2 -.->|"CALL / CALLU"| SUB["Subprograms P1, P2 …<br/>(after END2)"]
```

- **Level 1** ends at `END1`, **level 2** at `END2`. Some PMCs have **level 3** (low
  priority) ending at `END3`. Subprograms (`SP` … `SPE`) come after and run only
  when called (`CALL`, conditional; `CALLU`, always).
- Level 2 is long, so it is cut into slices; a full pass of level 2 takes several
  cycles. Level 1 runs every cycle, so time-critical logic goes there.
- Level 2 sees **synchronised copies** of X and F: an input cannot change halfway
  through a level 2 pass. ✅ The 30i-series files keep separate copy banks for this
  (see `docs/31i-pmc-format.md`).
- Instructions: **basic** (contacts and coils: RD, AND, OR, WRT, SET, RST …) and
  **functional** (boxes: timers TMR/TMRB, counters CTR, compare COMPB/EQB,
  decode DECB, code tables CODB, moves MOVB/MOVW, jumps, calls …). Each functional
  instruction has a SUB number; redel shows both.
- Larger controls have **several PMCs**: the 31i-A has PMC1 (main), PMC2
  (almost empty) and PMCS (the dual check safety PMC). ✅

🚧 To expand: scan times per generation; how the 1 ms / 4 ms / 8 ms numbers fit; step counts and ladder size limits; what "STOP / RUN" of the PMC does; the PMC screens (STATUS, TRACE, LADDER, TIMER, COUNTER, KEEP RELAY, DATA).

## 6. PMC address areas

Every PMC address is an **area letter**, a **byte number** and, for single bits, a
**bit 0–7**: `X8.4` is bit 4 of input byte 8. Byte-wide data (timers, numbers) are
written without a bit: `D100`, `R330`.

| Letter | Name | Direction / owner | Typical use | Notes |
| --- | --- | --- | --- | --- |
| **X** | Input from machine | I/O → PMC | switches, sensors, panel keys | Some X bits are read **directly by the CNC** too, e.g. `*ESP` X8.4, reference-return decel `*DEC`, skip inputs ✅ X8.4 on the 0i-TF |
| **Y** | Output to machine | PMC → I/O | valves, relays, lamps | |
| **F** | Signal from CNC | CNC → PMC | CNC status: `OP` in cycle, `AL` alarm, M/S/T codes and strobes | Read-only for the ladder |
| **G** | Signal to CNC | PMC → CNC | mode, cycle start, feed hold, overrides, interlocks, FIN | The ladder is the CNC's "operator" |
| **R** | Internal relay | PMC internal | intermediate logic | Lost at power-off |
| **R9000+** | System relay | set by the PMC | always-on/off bits, clock pulses, instruction result flags | e.g. R9091.1 always 1, R9091.6 1-second clock ✅ 0i-TF |
| **E** | Extra relay | PMC internal | more internal relays; on newer PMCs can be shared between PMCs | ✅ 0i-TF (E7000+ used for DCS signals) |
| **A** | Message request | PMC → screen | one bit per alarm / operator message | section 12 |
| **T** | Timer | PMC parameter | presets of `TMR` timers (2 bytes each) | ✅ 0i-TF |
| **C** | Counter | PMC parameter | preset and current value of `CTR` counters (4 bytes each) | ✅ 0i-TF |
| **K** | Keep relay | PMC parameter | settings that survive power-off; machine options; K900+ are system keep relays | |
| **D** | Data table | PMC parameter | tables of numbers: tool pot table, speeds, positions | |
| **L** | Label | ladder | jump targets (`LBL`, `JMPB`, `JMPC`) | |
| **P** | Subprogram | ladder | `P1`, `P2` …; the control lists them by symbol name ✅ 0i-TF | |
| **M / N** | Input from / output to another PMC | multi-PMC | communication between PMC paths | ✅ N used on the 0i-TF (as relays) |
| **Z** | unknown | | | 🚧 |

How the areas connect:

```mermaid
flowchart LR
    FIELD["Machine<br/>(24 V devices)"] <-->|"I/O Link"| XY["X inputs<br/>Y outputs"]
    XY <--> LAD["Ladder<br/>(uses R, E, A, L, P)"]
    PAR["PMC parameters<br/>T, C, K, D<br/>(battery-backed)"] --> LAD
    LAD <--> GF["G to CNC<br/>F from CNC"]
    GF <--> CNC["CNC"]
    LAD --> AMSG["A → alarm and<br/>operator messages"]
```

Multi-path controls (e.g. twin-turret lathes) get a second set of G/F signals,
offset by 1000 (path 2 = `G1000`, `F1000` …). Check on a two-path control.

🚧 To expand: size of each area per PMC type; which K and D bytes the CNC itself uses; the "B" area of the 30i.

## 7. I/O: how signals get in and out

### I/O Link

Field signals don't go to the CNC on individual wires. They go to **I/O units**
that are daisy-chained on a serial bus, the **I/O Link** (newer: **I/O Link i**),
with the CNC as master:

```mermaid
flowchart LR
    CNC["CNC (master)<br/>JD51A / JD1A"] -->|"I/O Link"| G0["Group 0<br/>operator panel I/O"]
    G0 --> G1["Group 1<br/>I/O module"]
    G1 --> G2["Group 2<br/>I/O module"]
    G2 --> G3["Group 3<br/>e.g. MPG interface"]
```

- Each unit is a **group** (0, 1, 2 … in chain order); a unit can have several
  **slots** / bases. Some controls have two or more channels (chains).
- The **I/O assignment** maps each group/slot to X and Y bytes: "group 1 inputs →
  X0–X11, outputs → Y0–Y7". On i-series and later it is set in the PMC
  configuration screens and saved in the ladder or a separate file. ✅ On the 0i-TF
  it is `IOCONF.000`, with named units and X/Y ranges.
- The CNC reads the I/O Link every cycle and copies the bytes into X; it copies Y
  out the same way. The ladder never talks to the hardware directly.
- Some inputs are **fixed addresses** the CNC reads itself without the ladder:
  emergency stop, reference-return deceleration, skip and measuring inputs. Those
  must be wired to the bytes the CNC expects. exact bytes vary by model.

### Electrical side

- 24 V DC inputs and outputs. Inputs are usually **sinking or sourcing** by a
  common pin; outputs drive relays and valves directly or through interface relays.
- Signal names with a leading `*` are **active low** (`*ESP`, `*SP`, `*DEC`): 0
  means "stop" / "active", so a broken wire stops the machine. ✅ Standard FANUC
  naming, seen in all three ladders.

🚧 To expand: I/O Link vs I/O Link i (speed, number of points); connector names; how to read an I/O module's LEDs; what happens on an I/O Link alarm.

## 8. The CNC–PMC interface

The G and F areas are the contract between CNC and ladder. FANUC fixes the
meaning of most of these bits; the machine builder decides *when* to set them.

Some common signals (path 1; ✅ = matched against the 0i-TF's or 31i-A's symbols):

| Address | Name | Meaning |
| --- | --- | --- |
| G4.3 | FIN | M/S/T/B function finished ✅ |
| G7.2 | ST | Cycle start ✅ |
| G8.4 | \*ESP | Emergency stop (active low) ✅ |
| G8.5 | \*SP | Feed hold (active low) ✅ |
| G8.7 | ERS | External reset ✅ |
| G10–G11 | \*JV | Jog / manual feed override ✅ |
| G12 | \*FV | Feed override ✅ |
| G30 | SOV | Spindle speed override ✅ |
| G43 | MD1, MD2, MD4, ZRN, DNCI | Mode select; the bit table is in section 16.2 ✅ Robodrill ladder |
| G96 | \*HROV | 1 % rapid traverse override ✅ |
| F0.7 | OP | Automatic operation running ✅ |
| F0.5 | STL | Cycle start lamp ✅ |
| F0.4 | SPL | Feed hold lamp ✅ |
| F1.0 | AL | CNC alarm ✅ |
| F1.1 | RST | Resetting ✅ |
| F7.0 | MF | M code strobe ✅ |
| F7.2 / F7.3 | SF / TF | S / T code strobe ✅ |
| F10–F13 | M00–M31 | M code number (binary) |
| F22–F25 | S00–S31 | S code number ✅ |
| F26–F29 | T00–T31 | T code number |

Overrides are a good example of how the pieces fit: the operator's override knob is
wired as **X** inputs, the ladder turns the knob position into a percentage with a
**CODB** table, and writes it to **G12** (feed) or **G30** (spindle). ✅ Seen on the
0i-TF's ladder screen (subprogram MODE).

🚧 To expand: a fuller table grouped by function (modes, manual operation, reference return, interlocks, spindle, tool); the reference-return sequence.

## 9. Servo axes: from program to motor

```mermaid
flowchart LR
    PRG["Block<br/>G01 X50 F200"] --> INT["Interpolation<br/>(CNC)"]
    INT -->|"position command<br/>every few ms"| POS
    subgraph SERVO["Servo control (CNC servo processor)"]
        POS["Position loop"] --> VEL["Velocity loop"] --> CUR["Current loop"]
    end
    CUR -->|"FSSB"| AMP["Servo amplifier<br/>power stage"]
    AMP --> MOT["Servo motor"]
    MOT --> ENC["Encoder (Pulsecoder)"]
    ENC -->|"position, speed"| AMP
    AMP -->|"FSSB"| POS
    ENC -.-> VEL
    SCALE["Linear scale<br/>(optional)"] -.->|"via separate detector unit"| POS
```

- The CNC **interpolates**: it turns "go to X50 at F200" (or a circle, a thread)
  into a stream of small position targets for every axis, every interpolation
  period. Acceleration, look-ahead and corner slowdown happen here.
- Three nested loops keep the motor on target: **position** (where am I vs where
  should I be) → **velocity** → **current** (torque). On FANUC digital servo these
  loops run on the CNC's servo processor, and the amplifier is mostly the power
  stage. Check against αi documentation.
- **FSSB** (FANUC Serial Servo Bus) is an optical fibre ring from the CNC to the
  amplifiers carrying commands one way and feedback the other.
- The **encoder** on the motor gives position; with an absolute encoder plus a
  battery the control knows where the axis is after power-off and needs no
  reference return. A **linear scale** measures the slide directly (more accurate,
  ignores ballscrew errors).
- **Following error** (the gap between command and actual position) is what servo
  alarms watch: too large while moving or standing still → SV alarm.

🚧 To expand: gains and tuning (SERVO GUIDE), reference return types, overtravel (soft and hard limits), brakes on vertical axes, what the servo diagnostic screen shows.

## 10. Spindle

- The S code goes to the CNC, which computes the spindle speed (with override,
  gear range and limits) and sends it to the **spindle amplifier** over the same
  serial link (serial spindle), or as a 0–10 V **analog** signal to a third-party
  drive.
- The PMC handles the rest: spindle start/stop (`M03`/`M04`/`M05` via M codes),
  gear changes, clamping, orientation requests (`M19`), and the speed-arrival and
  zero-speed signals. ✅ The 0i-TF's ladder compares the S code (F22) in its
  spindle high/low coil subprogram.
- Modes the CNC drives directly: **rigid tapping** (spindle and Z synchronised),
  **Cs contour / C axis** (spindle used as a rotary axis on lathes), spindle
  orientation.

🚧 To expand: spindle signals in G/F (SFR, SRV, ORCM, SAR …), load meter, live tooling on lathes.

## 11. Safety: emergency stop and DCS

```mermaid
flowchart LR
    ESP["E-stop buttons<br/>(series, NC contacts)"] --> RLY["Safety relay"]
    RLY -->|"*ESP X8.4"| CNC["CNC: stops motion,<br/>servo off"]
    RLY -->|"*ESP"| AMP["Amplifiers: MCC off,<br/>dynamic brake"]
    CNC --> PMC["PMC sees *ESP<br/>(G8.4 / X8.4)"]
```

- Emergency stop is **hardwired** as well as signalled: it drops the main
  contactor (MCC) and the amplifiers stop the motors, independent of software.
  The CNC and ladder see it too (`*ESP`). ✅ X8.4 is the first contact in the
  0i-TF's ladder.
- **Dual Check Safety (DCS)**: two independent processors (the CNC and a separate
  safety PMC) both check door switches, safe speeds and safe positions and must
  agree; a mismatch stops the machine. It has its own ladder (the **PMCS** /
  DCS PMC). ✅ The 31i-A backup has `PMCS.000`; the 0i-TF's ladder uses DCS
  signals in E7000+.

The door lock sequence on a DCS machine is traced in section 16.4 and 16.9.

🚧 To expand: safe speed monitoring in setup mode, the safety I/O.

## 12. Alarms and messages

| Source | Where it shows | Examples |
| --- | --- | --- |
| CNC alarms | ALARM screen, fixed FANUC numbers by group | PS (program), SV (servo), SP (spindle), OT (overtravel), OH (overheat), SR (communication) |
| PMC messages | ALARM / MESSAGE screens, text written by the machine builder | Set by **A** bits in the ladder: one A bit = one message |

The ladder sets an A bit when something is wrong; the PMC shows that bit's text.
By convention message numbers **1000–1999** are **alarms** (they stop the machine,
the CNC enters alarm state) and **2000–2999** are **operator messages** (information
only). Ranges as a convention; verify per PMC type. ✅ Both ranges in the
31i-A and 0i-TF ladders, which redel lists on the Alarms tab.

## 13. Parameters: CNC vs PMC

Two completely different things share the word "parameter":

| | CNC parameters | PMC parameters |
| --- | --- | --- |
| Numbered | No. 0000–… (four or five digits) | by address: T, C, K, D |
| Meaning fixed by | FANUC | the machine builder's ladder |
| Examples | 1320 stroke limits, 1420 rapid rates, servo gains | timer presets, counter presets, keep-relay options, tool tables |
| Backup file | `CNC-PARA.TXT` | `PMC1_PRM.000` (`N6xxxxx Pnnn` lines) ✅ |
| Shown in redel | no | yes (Parameters tab, and timer presets in the ladder) |

Changing a CNC parameter can make the machine unsafe; most are protected by the
parameter write switch. Keep relays (K) often switch machine options on and off.

## 14. Backups and files

🚧 To expand. Seen on real machines so far:

| Control | Files | How saved |
| --- | --- | --- |
| Series 16 (RB2) | ROM image, card-record or S-record punch-out, PMC parameters as tape file | ROM writer, RS-232 punch |
| 31i-A ✅ | `PMC1_LAD.000`, `PMC1.000`, `PMC2.000`, `PMCS.000`, `PMC1_PRM.000`, `SYS-CONF.TXT` | memory card |
| 0i-TF ✅ | `PMC1.001`, `PMC1_PRM.001`, `IOCONF.000` | memory card |

On i-series and later, the **boot menu** (keys held at power-on) can also copy
whole flash files and the SRAM image to a memory card. Exact keys per model.
Back up SRAM before changing batteries: it holds parameters, programs and offsets.

## 15. Generations at a glance

See the README's "Supported controls" table for which ones redel reads.

| Generation | Years | Notes |
| --- | --- | --- |
| Series 0 | mid-80s–90s | separate boards, PMC-L/M |
| Series 15 / 16 / 18 / 21 | 90s | 16/18 with PMC-RA/RB/RC, ladder in EPROM or flash |
| 16i / 18i / 21i, 0i-A/B/C | ~1997–2010 | CNC behind the display, FSSB, PMC-SA/SB |
| 30i / 31i / 32i-A, 0i-D | 2000s | up to three PMCs plus DCS PMC, memory-card saves |
| 30i-B, 0i-F, 0i-F Plus | 2010s– | 0i-F's PMC is 32i-B compatible ✅ (its title block says so) |

Years approximate.

## 16. From start to end: one MDI program, traced

This section follows one short program from the Cycle Start button to the door
unlocking at the end, through the I/O, the ladder, the CNC, the safety system and
the drives. It uses a **Robodrill on a 31i-A with Dual Check Safety** (backup
from a real machine): the addresses, symbol names and net numbers are from its
ladder as redel shows them.

- G and F signals are given with FANUC's standard names (ST, MF, FIN, SFR …).
- X, Y, R and K addresses carry the symbol names from the ladder (`ST_S`,
  `SPGLCK` …), with a description in words. Where the ladder has no symbol for
  an address, only the description is given.
- The ladder examples are **simplified**: contacts that have nothing to do with
  this path (robot interface, remote operation, options) are left out. Open the
  net in redel to see all of it.
- This was read from the ladder, not traced live on the machine.

### 16.1 The program and the starting point

Typed in MDI:

```
M3 S1000;
G1 X100.0 F500;
M5;
M30;
```

The first three blocks are enough to run. **M30 is added** to show the end of a
program: without it the CNC simply stops after `M5` and stays as it is. With it
the CNC signals "program end" (DM30, F9.4), resets, and on this machine the ladder
can use that signal to unlock the door (16.9).

Starting point: power on, servo ready (SA, F0.6), all axes referenced, no alarm,
**MDI** mode, spindle stopped, X axis somewhere left of X100, **door closed but not
yet locked**.

The whole run at a glance:

```mermaid
flowchart TB
    A["Operator presses Cycle Start"] --> B["X21.6 = 1<br/>(I/O Link, operator panel)"]
    B --> C{"Door closed<br/>and locked?"}
    C -->|"closed, not locked"| D["Lock-then-start:<br/>cancel unlock, wait for lock,<br/>64 ms start pulse"]
    C -->|"locked"| E
    D --> E["Ladder sets ST (G7.2)"]
    E --> F["CNC starts on ST falling edge<br/>STL (F0.5) and OP (F0.7) on"]
    F --> G["M3 S1000: MF + M code 3,<br/>ladder sets SFR, waits for<br/>speed arrival, returns FIN"]
    G --> H["G1 X100 F500: CNC interpolates,<br/>servo drives X, ladder only<br/>holds interlocks and overrides"]
    H --> I["M5: ladder waits for DEN,<br/>drops SFR, waits for zero speed,<br/>returns FIN"]
    I --> J["M30: DM30 + MF, FIN,<br/>CNC resets, STL off"]
    J --> K["Ladder: machine at rest,<br/>unlock command, ORQ to DCS"]
    K --> L["DCS allows opening,<br/>ladder releases the lock (Y6.2)"]
```

And as a timeline between the parts:

```mermaid
sequenceDiagram
    participant Op as Operator
    participant IO as I/O (X, Y)
    participant L as Ladder (PMC)
    participant C as CNC
    participant S as DCS (safety)
    participant D as Drives

    Op->>IO: press Cycle Start
    IO->>L: ST_S X21.6 = 1
    L->>L: door closed, not locked: lock-then-start
    L->>IO: unlock command off, GDLOCK Y6.2 off
    IO->>L: guard locked SPGLCK X8.0 = 1
    L->>C: ORQ off, door closed and locked
    C->>S: door locked, full speed allowed
    L->>C: ST pulse (G7.2)
    C->>L: STL, OP on
    C->>L: M code 3 in F10, MF (F7.0), S 1000
    L->>C: SFR (G70.5)
    C->>D: spindle speed command
    D->>C: speed reached
    C->>L: SAR (F45.3)
    L->>C: FIN (G4.3)
    C->>L: MF off
    L->>C: FIN off
    C->>D: X position commands every interpolation period
    D->>C: encoder feedback
    C->>L: DEN (F1.3) when X has arrived
    C->>L: M code 5, MF
    L->>C: SFR off
    D->>C: spindle stopped
    C->>L: SST zero speed (F45.1)
    L->>C: FIN
    C->>L: M code 30, DM30 (F9.4), MF
    L->>C: FIN
    C->>L: reset, STL and OP off
    L->>C: ORQ (G191.3) open request
    C->>S: check axes and spindle at rest
    S->>L: opening allowed (F191.0)
    L->>IO: lock solenoid GDLOCK Y6.2 on
    IO->>L: guard locked SPGLCK X8.0 = 0
    Op->>IO: opens the door
```

### 16.2 Before the start: the mode

The mode switch on the operator panel is a set of **X inputs**. The ladder turns
the switch position into the three mode bits the CNC reads in **G43**. From the
Robodrill ladder (nets 1483–1486):

| Mode | MD4 (G43.2) | MD2 (G43.1) | MD1 (G43.0) | Extra |
| --- | --- | --- | --- | --- |
| MDI | 0 | 0 | 0 | |
| Memory (AUTO) | 0 | 0 | 1 | |
| Edit | 0 | 1 | 1 | |
| Handle (MPG) | 1 | 0 | 0 | |
| Jog | 1 | 0 | 1 | |
| Reference return | 1 | 0 | 1 | ZRN (G43.7) |
| DNC | 0 | 0 | 1 | DNCI (G43.5) |

So "MDI mode" is simply all three bits at 0. ✅ Robodrill ladder.

### 16.3 The button press reaches the PMC

1. The Cycle Start button closes a 24 V contact into an input of the operator
   panel's I/O module.
2. The CNC polls the I/O Link and copies the module's input bytes into the X area.
   On the Robodrill the button is **X21.6** (`ST_S`).
3. The ladder sees the bit at its next scan. Level 2 sees the synchronised copy,
   so the bit doesn't change halfway through a pass.

The CNC itself never looks at X21.6: until the ladder acts, the button means
nothing. The first net that uses it (net 122) turns it into a "start switch"
relay, unless the operator panel is not available:

```
Net 122
      X21.6          R239.0                                       R213.1
      ST_S           NOTOPR                                       R_STSW
  ├────┤ ├────────────┤/├──────────────────────────────────────────( )──┤
     Cycle Start     panel not                                    start switch
     button          available
```

Net 907 ORs `R_STSW` with the external start (R213.2, `R_STEX`) into a second
relay, R114.1 (no symbol), that the door logic uses.

### 16.4 Door check and lock-then-start

The front guard has a **safety interlock switch with a lock**:

| Signal | Symbol | Meaning |
| --- | --- | --- |
| X8.1 | `SPGOPN` | guard closed (1 = closed; the symbol says "splash guard open", read as active low) |
| X8.0 | `SPGLCK` | guard locked (1 = locked) |
| Y6.2 | `GDLOCK` | lock solenoid: **1 releases** the lock; with 0 a spring keeps a closed door locked |
| Y7.3 | `DCSOUT1` | output to the safety circuit |
| X9.3 | `DCSFLG1` | release signal back from the safety circuit (both must agree before Y6.2 can switch) |
| R121.0 | `SGULCK` | ladder relay: guard unlocked (= not X8.0) |
| R12.4 | `DOROPN` | ladder relay: door open |

Locking is the default: as soon as the ladder stops asking to unlock, the lock
closes by itself on a shut door. That's the safe direction: a lost signal or a
broken wire leaves the door locked, not open.

If the door is closed but still **unlocked** when Start is pressed (for example the
operator just shut it), the ladder doesn't start straight away. It runs a
**lock-then-start** sequence first (nets 345–374):

```
Net 353 — lock-then-start is possible
      K12.7    X8.0     X8.1                                          R119.7
               SPGLCK   SPGOPN
  ├────┤ ├──────┤/├──────┤ ├──────────────────────────────────────────( )──┤
     option    guard    guard                                         shut but
               locked   closed                                        not locked

Net 359 — remember the request (self-holding)
      R114.1   R119.5   R115.7          R167.0    R118.7   R118.1       R115.6
                                        R_AUTO                          DLCKS1
  ├──┬─┤ ├──────┤ ├──────┤/├─────┬──┬────┤ ├──┬───┤ ├──────┤/├─────────( )──┤
     │ start   shut,    previous │  │   AUTO  │   no reset, check      lock-then-
     │ pressed not      scan     │  │         │   no alarm  failed     start
     │         locked            │  │  R161.1 │
     │ R115.6                    │  │  R_MDI  │
     │ DLCKS1                    │  └───┤ ├───┘
     └─┤ ├───────────────────────┘      MDI
        (holds itself)
```

The symbol comment of `DLCKS1` reads "door lock → start at start button"; the
ladder has two more of these, `DLCKS2` (start from the menu) and `DLCKS3` (start
from the ATC button). Most of the helper relays here (R114.1, R115.7, R118.x,
R119.x) have no symbol.

`R114.1 AND NOT R115.7` is a rising-edge detector: R115.7 is R114.1 copied one
scan later (net 360), so the pair is true for exactly one scan when the button
goes down.

The same button edge also cancels any pending **unlock command** (nets 345, 351,
352). The ladder stops asking for the door to open, the safety circuit drops its
release, Y6.2 goes to 0 and the spring locks the door. Then:

- **Net 367**: timer 9 starts and gives the lock time to engage.
- **Net 368**: when the timer runs out, the ladder checks the result. It fails the
  sequence (R118.1) if the guard is open or not locked, if the open request ORQ is
  still on, or if the button is still held.
- **Net 371**: if the check passes, R118.0 gives a **start pulse**. Net 374 limits
  it to 64 ms (TMRB, 64 ms).

If the door is already locked when the button is pressed, the start switch goes
straight through:

```
Net 1362 — START (simplified)
      R213.1                                  R205.1                 R10.3
      R_STSW                                                         START
  ├──┬─┤ ├──┬──── further conditions ──────────┤ ├────────────────────( )──┤
     │ start│                                start not              start
     │switch│                                locked out             signal
     │R118.0│                                (STLOCK R1019.3 off)
     └─┤ ├──┘
    lock-then-start pulse

Net 1363 — ST to the CNC
      R10.3                       R1034.3                             G7.2
      START                       SRV_D1                              ST
  ├──┬─┤ ├──┬────────────────────────┤/├──────────────────────────────( )──┤
     │START │                     robot is
     │ …    │                     servicing
     └──────┘ (robot, DMMC and other start sources ORed in)
```

Two more things happen on the safety side once the door is shut and locked:

- **Net 2031**: ORQ (G191.3, "guard open request") is on while the guard isn't
  locked, or not yet locked for 100 ms (net 2029), or the ladder wants to unlock.
  Once locked, ORQ goes to 0 and DCS knows the guard is meant to stay shut.
- **Net 2027**: the safety check requests (*VLDV1–5 in G750, *VLDP1 in G751) go
  to 1, so DCS stops limiting the axes and spindle to the setup-mode safe speeds.

With the door open, DCS would still let the machine move, but only at the safe
speeds and with the spindle limited, checked by both CNC and safety PMC (section 11).

### 16.5 The CNC starts the program

The CNC starts automatic operation when **ST goes from 1 back to 0** (the falling
edge, like a button release). That's why a short pulse is enough. The CNC itself
checks that:

- the mode is MDI or AUTO;
- there is no alarm and no reset in progress;
- feed hold (*SP, G8.5) is 1;
- emergency stop (*ESP, G8.4) is 1.

It then sets **STL** (F0.5, cycle start lamp) and **OP** (F0.7, automatic
operation). The ladder uses these for the lamp and in many interlocks.

### 16.6 Block 1: `M3 S1000;`

The CNC reads the block. **S1000** and **M3** are both handed to the ladder.

**The S code.** With a serial spindle the CNC itself turns S1000 into a speed
command: it applies the spindle override (SOV, G30), the gear range and the
limits, and sends the result to the spindle amplifier over the serial spindle
link. It also puts 1000 in F22–F25 with the strobe **SF** (F7.2), for ladders
that need the number. The Robodrill ladder doesn't do anything with it here: in
net 1267, SF on its own lets FIN through.

**The M code.** The CNC puts **3** in F10–F13 (binary), waits a short time for the
data to settle, then sets the strobe **MF** (F7.0). The CNC does nothing with M3
itself; it waits for FIN.

Keep relay **K0.0** (`P_MF`, "MF interface change") chooses the M-code handshake on this machine. With 1 it is the
normal **FIN** (G4.3) handshake described here; with 0 it is the high-speed
interface (MFIN, G5.0), where FIN is a toggle instead of a level. The ladder also
handles up to three M codes per block (MF, MF2 F8.4, MF3 F8.5; codes in F10, F14,
F16); only the first is used here.

Decode, start the spindle, wait, answer:

```
Net 471 — the first M code is being read
      F7.0                                                            R9.0
      MF                                                              MMF1ST
  ├────┤ ├─────────── (handshake details left out) ───────────────────( )──┤
     M strobe                                                         1st M
                                                                      function

Net 474 — decode the number
      R9.0     ┌──────────────────────────────────────┐
      MMF1ST   │                                       │
  ├────┤ ├─────┤ DECB   4-byte code in F10             │
               │        8 numbers from 3: 3, 4 … 10    │
               │        result bits in R130            │
               └──────────────────────────────────────┘
               R130.0 M03-1, R130.1 M04-1, R130.2 M05-1, R130.4 M07-1 …

Net 525
      R130.0                                                          R50.0
      M03-1                                                           M03X
  ├────┤ ├────────────────────────────────────────────────────────────( )──┤
     decoded M03                                                      M03 active

Net 722 — spindle CW, self-holding (simplified)
      R240.6           R4.4                    R100.3                 R4.5
                       SPR                                            SPF
  ├──┬─┤ ├──────────────┤/├──────┬──────────────┤ ├────────────────────( )──┤
     │ M03 and guard   spindle   │             no M05/M04 stop        spindle
     │ not open (721)  CCW       │             condition              CW
     │ R4.5                      │
     │ SPF                       │
     └─┤ ├───────────────────────┘

Net 728 — SFR to the CNC
      R4.5       R7.5                                                 G70.5
      SPF        SPOF                                                 SFR
  ├──┬─┤ ├────────┤/├────┬────────────────────────────────────────────( )──┤
     │ spindle   spindle │                                            spindle
     │ CW        off     │                                            forward
     │ G61.0             │
     │ RGTAP             │
     └─┤ ├───────────────┘
      rigid tapping
```

Net 721 also checks that the guard isn't open (R12.4, `DOROPN`). The ladder won't start the
spindle with the door unlocked, whatever DCS would allow.

With **SFR** (spindle forward) on, the CNC enables the spindle amplifier, which
accelerates the motor to the commanded speed. When the actual speed is within the
tolerance of the command, the CNC sets **SAR** (speed arrival, F45.3).

```
Net 726 — CW speed reached (self-holding)
      R4.5       F45.3                                                R4.3
      SPF        SAR                                                  FAR
  ├──┬─┤ ├────────┤ ├────┬────────────────────────────────────────────( )──┤
     │ spindle   speed   │                                            CW speed
     │ CW        arrival │                                            arrival
     │ R4.3              │
     │ FAR               │
     └─┤ ├───────────────┘

Net 1133 — M03 finished
      R4.3       G70.5      R50.0                                     R92.2
      FAR        SFR        M03X                                      M03FIN
  ├────┤ ├────────┤ ├────────┤ ├──────────────────────────────────────( )──┤
     speed       spindle    M03                                       M03 done
     reached     forward    active

Net 1245 — is the decoded M code done? (one branch per M code)
      R130.0     R92.2                                                R24.0
      M03-1      M03FIN
  ├──┬─┤ ├────────┤ ├───┬─────────────────────────────────────────────( )──┤
     │ M03       M03    │                                             a 1st-M
     │           done   │                                             code done
     │ R130.2    R92.4  │
     │ M05-1     M05FIN │
     ├─┤ ├────────┤ ├───┤
     │ M05       M05    │
     │           done   │
     └── …  ────────────┘

Net 1257 — M function finished
      R16.5                         F7.0                              R10.7
                                    MF                                MMFIN
  ├────┤ ├──── (2nd, 3rd codes) ─────┤ ├──────────────────────────────( )──┤
     1st code done                  M strobe                          M function
                                                                      finished

Net 1267 — FIN (normal interface, K0.0 = 1, simplified)
      F7.0       R10.7      K0.0                                      G4.3
      MF         MMFIN      P_MF                                      FIN
  ├────┤ ├────────┤ ├────────┤ ├──────────────────────────────────────( )──┤
     M strobe   M finished  normal                                    finished
                            interface
```

The CNC sees **FIN**, drops **MF**, and the ladder drops FIN in turn. MF going off
makes R10.7, and with it FIN, go off. Only then does the CNC take the next block.
If the spindle never reaches speed, FIN never comes and the program waits on this
block: that is what "stuck on an M code" looks like from the operator's side.

### 16.7 Block 2: `G1 X100.0 F500;`

This block is entirely the CNC's. The ladder isn't asked anything. It only keeps
the permissions in place:

| Signal | Effect if the ladder changes it |
| --- | --- |
| *IT (G8.0), *ITX (G130.0) | interlock: 0 stops all axes / the X axis |
| *SP (G8.5) | feed hold: 0 stops the motion, STL off, SPL on |
| *FV (G12) | feed override: the knob, through the ladder; 0 % stops |
| *ESP (G8.4) | emergency stop |

Inside the CNC:

1. **Plan.** Linear move to X100.0 at 500 mm/min (8.33 mm/s), with acceleration
   and deceleration as set in the parameters.
2. **Interpolate.** Every interpolation period (a millisecond or so), work out
   where X should be now: about 0.008 mm further each millisecond at full feed.
3. **Position loop.** Compare that target with the encoder position. The
   difference, the **following error**, drives the velocity command. With a
   typical position gain of 30 /s the error at 8.33 mm/s is 8.33 / 30 ≈ 0.28 mm:
   the axis runs a little behind the command all the way, by design.
4. **Velocity and current loops.** These turn the velocity command into motor
   current. The amplifier's power stage drives the motor, and the encoder reports
   back over FSSB.
5. **Arrive.** At the end the command stops, the following error decays to
   nearly zero, and the CNC reports the end of distribution (**DEN**, F1.3) and
   in-position (INP1, F104.0).

While X is moving, MV1 (F102.0, "axis moving") is on. The ladder uses this later
to decide when the door may open.

### 16.8 Block 3: `M5;`

The same handshake as M3, with a different "done" condition. M5 is in its own
block, so the CNC sends it after the X move has finished. The ladder still checks
DEN, so that the spindle cannot stop while an axis is cutting:

```
Net 718 — M05, but only after distribution end
      R50.2      F1.3                                                 R49.0
      M05X       DEN                                                  M05XD
  ├────┤ ├────────┤ ├─────────────────────────────────────────────────( )──┤
     M05        distribution                                          M05 and
     active     end                                                   axes done
```

R49.0 (`M05XD`) breaks the self-holding of the spindle-CW relay `SPF` (nets 719
and 722), so SFR (G70.5) drops. The CNC commands the spindle to stop, and when
the speed is close to zero it sets **SST** (zero speed, F45.1). The ladder turns
that into a steady "spindle stopped" relay (R3.5, `R_SST`).

```
Net 1135 — M05 finished
      R3.5       R49.0                                                R92.4
      R_SST      M05XD                                                M05FIN
  ├────┤ ├────────┤ ├─────────────────────────────────────────────────( )──┤
     spindle    M05 and                                               M05 done
     stopped    axes done
```

From there the FIN path is the same as for M3 (nets 1245 → 1257 → 1267).

### 16.9 Block 4: `M30;` and the end of the program

**M30** goes out like any M code (30 in F10, MF). The CNC also decodes M30
itself and sets **DM30** (F9.4) as a separate signal. Ladders use it without
decoding the number, and the Robodrill ladder does so in several places. After
FIN, the CNC ends the program:

- STL and OP go off.
- In AUTO mode the program is rewound to its start. In MDI the typed program is
  normally cleared (a CNC parameter decides).
- Modal states are reset or kept as the reset parameters say.

Net 132 makes an "end of program" relay (R7.3, `ENDA`) from DM30 (or M00, M01, M02), as long as
the spindle has stopped. The ladder uses it for the cycle-end lamps and resets.

**Unlocking the door at the end.** On this machine, unlocking after M30 (or M02)
is an option in keep relay **K12.6**. When it is set, the chain is:

```
Net 389 — program end asks for the door (simplified)
      F9.4                     K12.6                                  R301.6
  ├──┬─┤ ├──┬───────────────────┤ ├───────────────────────────────────( )──┤
     │ DM30 │                  unlock at                              unlock
     │ F9.5 │                  program end                            wanted
     └─┤ ├──┘
       DM02

Net 404 — machine at rest
      F0.5     F102.0–4        R303.6                                 R302.4
      STL      MV1–MV5
  ├────┤/├──────┤/├─────────────┤ ├───────────────────────────────────( )──┤
     cycle     axes moving     spindle stopped (R_SST) and            at rest
     start                     axes in position (INP1–3)
     lamp
```

None of the relays in this chain (R301.6, R302.x, R303.6, R304.4) has a symbol
in the ladder, apart from R302.0 (`DLCKUP`).

- **Nets 395–406**: the request and the "at rest" condition latch into R302.5.
- **Net 352**: that becomes the **unlock command** (R304.4), which holds until a
  start-button edge, a completed opening, or a timeout clears it.
- **Net 407**: timer 41 watches the unlock. If the door is not unlocked in time,
  R302.0 (`DLCKUP`, "door lock timer up") drops the request and an alarm message
  is shown.

Then the ladder asks the safety system:

```
Net 2031 — ask DCS for permission to open
      R304.4                                                          G191.3
  ├──┬─┤ ├──────┬─────────────────────────────────────────────────────( )──┤
     │ unlock   │                                                     ORQ
     │ command  │
     │ X8.0     │
     │ SPGLCK   │
     └─┤/├──────┘   (also on while the lock is not yet confirmed)
       guard not locked
```

**DCS** checks independently, in the CNC and in the safety PMC, that every axis
is standing still and the spindle has stopped. It then sets the "guard open
prohibit" signal **\*OPIHB** (F191.0, active low) to 1, meaning opening is now
allowed. It reports the safe state of each axis and the spindle in F750 (RSV1–5)
and F751 (RSP1). The ladder combines those into one relay (R668.4, `WAT_RES`,
net 2041) and switches the safety circuit output Y7.3 (`DCSOUT1`, net 2042).

```
Net 2043 — release the lock
      X9.3        F191.0       R668.4                                 Y6.2
      DCSFLG1     *OPIHB       WAT_RES                                GDLOCK
  ├────┤ ├─────────┤ ├──────────┤ ├───────────────────────────────────( )──┤
     safety       *OPIHB       axes and spindle                       lock
     circuit      opening      report safe                            solenoid
     release      allowed      (F750, F751)                           (1 = release)
```

The solenoid pulls, the lock opens, and **X8.0** (`SPGLCK`, guard locked) goes
to 0. From that scan on:

- The ladder's "guard unlocked" relay (R121.0, `SGULCK`, net 79) and "door open"
  relay (R12.4, `DOROPN`, net 930) are set.
- Net 721 blocks the spindle from starting.
- When the door is actually opened (X8.1 `SPGOPN` = 0), the safety check requests in G750
  and G751 go to 0 (net 2027), and DCS monitors the setup-mode safe speeds again.

Without the K12.6 option, or without M30 in the program, the door stays locked
after the program until the operator asks for it with the door unlock button.
That goes through the same chain from net 395 onwards.

### 16.10 What can interrupt it

| Event | Path |
| --- | --- |
| Feed hold button | X input → ladder → *SP (G8.5) = 0. Motion stops, STL off, SPL on; Cycle Start resumes |
| Reset key / ERS | the ladder's reset handling → ERS (G8.7) or the MDI reset key. The CNC stops, clears the buffer and sets RST (F1.1); the ladder drops its M-code relays on RST |
| Emergency stop | hardwired: drops the MCC and the amplifiers stop the motors. X8.4 (`*ESP_M`) and *ESP (G8.4) tell the CNC and ladder (section 11) |
| Door opened during the run | not possible while locked. Forcing it trips the safety circuit, and DCS stops the machine |
| Spindle never reaches speed | M03 is never done, so FIN never comes and the program waits in block 1 |

## 17. Tool change (M6), traced

The same Robodrill 31i-A ladder (backup from a real machine), this time for a
tool change typed in MDI:

```
T5 M6;
```

Starting point as in 16.1: MDI mode, door closed and locked, no alarm. The
spindle may still be running from an earlier `M3`; the tool change stops it.

### 17.1 Who does what

On many machining centres the ladder runs the whole tool change: it indexes the
magazine, moves the arm, unclamps and clamps the tool, and answers FIN at the
end. **The Robodrill is different.** Its CNC has the tool-change cycle built in.
The CNC:

- moves Z;
- positions the spindle;
- runs the turret;
- reports what it is doing to the ladder.

The ladder supervises: it holds spindle signals, blows air on the taper, counts
tool changes and watches the clamp switch.

Signs of this in the ladder:

- M06 is decoded like every other M code (R130.3, `M06-1`), but **no net reads
  that bit**.
- There are **no outputs** for a magazine motor, an arm or a tool unclamp valve.
  The Y area only has the air blow, coolant, lamps, the door and the safety
  outputs.
- Instead the CNC reports the cycle in **F89**:

| Signal | Symbol | Meaning |
| --- | --- | --- |
| F89.0 | `EXM06` | ATC cycle running |
| F89.4–F89.7 | `CYCLE4` … `CYCLE1` | step number of the ATC cycle, as a 4-bit code |
| F89.1 | `SPRDY` | spindle position control initialised |
| F89.2 | `SPMTN` | spindle moving (in position control) |
| F89.3 | `SPSLP` | spindle excess position error |

The tool is unclamped and clamped mechanically. The spindle head rises into the
turret and the drawbar is released by that motion, so no valve is needed. That
is how the Robodrill is built; the ladder only confirms that nothing else is
switched.

```mermaid
sequenceDiagram
    participant L as Ladder (PMC)
    participant C as CNC
    participant Sp as Spindle
    participant Z as Z axis and turret
    participant IO as I/O (X, Y)

    C->>L: T code 5, TF (F7.3)
    L->>C: FIN, when tool control allows
    C->>L: EXM06 (F89.0) on, step number in F89.4-7
    L->>C: *SSTP (G29.6) 0, TLMHA (G70.1) on, SFR kept on
    C->>Sp: speed command off
    Sp->>C: zero speed
    L->>C: SPSTP (G28.6) and SPST (G65.1) on
    C->>Sp: position loop, spindle turned to the tool-change angle
    C->>Z: Z up into the turret, tool released by the motion
    IO->>L: TCZSW X6.3 changes, ladder sets TCZ and ATCZ
    C->>Z: turret indexes to tool 5
    L->>IO: S-BLOW (Y26.6) on during the air-blow steps
    C->>Z: Z down, new tool clamped
    IO->>L: TOOLCP (X10.4) tool clamped
    C->>L: EXM06 off
    L->>L: tool-change counter +1, clamp watch active again
```

### 17.2 The T code

The CNC sends **T5** like an M code: the number in F26–F29 and the strobe **TF**
(F7.3). On this machine the ladder doesn't pick the tool; the CNC's own ATC
cycle does, from the T number. The ladder only answers the strobe:

```
Net 1260 — T function finished (high-speed interface)
      F7.3       R1018.6                                              G5.3
      TF         TLCONT                                               TFIN
  ├────┤ ├────────┤ ├─────────────────────────────────────────────────( )──┤
     T strobe   tool control                                          T finished
                function
```

Net 1267 (FIN, normal interface) has the same `TF AND TLCONT` branch. R1018.6
(`TLCONT`) is **not written anywhere in the ladder**. The R1000+ area on this
machine is shared with a C-executor application; R1012.7's comment says "for
C-executor". So the tool-control program that runs beside the ladder most likely
sets it, for example after checking tool life or that tool 5 exists.

### 17.3 The cycle starts: the ladder follows EXM06

The first ladder net to see the cycle is in **level 1**, so the copy is fresh
every PMC cycle:

```
Net 80 (level 1)
      F89.0                                                           R1.7
      EXM06                                                           R_EXM6
  ├────┤ ├────────────────────────────────────────────────────────────( )──┤
     ATC cycle                                                        ATC running
     running                                                          (copy)
```

Level 1 also uses EXM06 in nets 65–70, for checks tied to option keep relays
(K2.7, K15.0, K17.3, K22.0). One of them can hold the Z axis through *ITZ
(G130.2, net 66).

In level 2:

```
Net 113 — Z is in the tool-change zone
      X6.3       R1.2                                                 R205.0
      TCZSW      DMYTCZ                                               TCZ
  ├────┤/├────────┤/├─────────────────────────────────────────────────( )──┤
     zone       ignore switch                                         tool change
     switch     after change                                          zone

Net 825 — tool change in progress (self-holding)
      R205.0                   R1.7                                   R10.0
      TCZ                      R_EXM6                                 TCING
  ├──┬─┤/├──┬───────────────────┤ ├───────────────────────────────────( )──┤
     │ not  │                  ATC running                            ATC cycle
     │ in   │                                                         signal
     │ zone │
     │R10.0 │
     │TCING │
     └─┤ ├──┘

Net 831 — spindle head in the ATC zone
      R10.0                    R205.0                                 R7.2
      TCING                    TCZ                                    ATCZ
  ├──┬─┤ ├──┬───────────────────┤ ├───────────────────────────────────( )──┤
     │R7.2  │                  in zone                                auto tool
     │ATCZ  │                                                         change zone
     └─┤ ├──┘
```

`TCING` starts while Z is still below the zone and holds until EXM06 ends.
`ATCZ` is on while the head is up in the turret. Other nets use `ATCZ`:

- the spindle start nets (719, 723) block a spindle start while it is on;
- M03 can't finish (net 1133) while it is on.

### 17.4 The spindle: stop, hold, position

The spindle has to stop at an exact angle so that its drive keys line up with the
tool holder in the turret. The ladder's part:

```
Net 828 — spindle speed command off during the ATC
      R1.7        F89.1                                               G29.6
      R_EXM6      SPRDY                                               *SSTP
  ├────┤/├─────────┤/├────────────────────────────────────────────────( )──┤
     ATC         position                                             spindle stop
     running     control ready                                        (0 = stop)

Net 826 — spindle torque limit
      R1.7                                                            G70.1
      R_EXM6                                                          TLMHA
  ├────┤ ├────────────────────────────────────────────────────────────( )──┤
                                                                      torque limit
                                                                      high

Net 829 / 830 — at zero speed, hand over to position control
      R4.6        R10.0                                               G28.6
      SSTT        TCING                                               SPSTP
  ├──┬─┤ ├──┬──────┤ ├────────────────────────────────────────────────( )──┤
     │ zero │     ATC cycle                                           spindle stop
     │ speed│                                                         complete
     │ G28.6│                                                         (same for
     └─┤ ├──┘                                                         G65.1 SPST,
                                                                      position loop
                                                                      start)
```

**Net 728** (16.6) keeps **SFR** on while `TCING` is on, even with no M3. The
spindle amplifier has to stay enabled to hold the spindle in its position loop.
**Net 832** switches the spindle gain set (CTH2A, G70.2) in certain steps of the
cycle, decoded from F89.4–F89.7.

### 17.5 Air blow, counting, clamp watch

```
Net 833 — air blow steps
      F89.4–7 = certain       R1.7                                    R181.5
      step numbers            R_EXM6                                  R_AIRB
  ├────┤ ├─── (4 step codes ORed) ───┤ ├──────────────────────────────( )──┤

Net 1770 — spindle air blow valve
      R181.5                                                          Y26.6
      R_AIRB                                                          S-BLOW
  ├────┤ ├──── (other blow requests ORed in) ─────────────────────────( )──┤
```

The air blows through the spindle while the taper is empty, so chips don't end
up between the taper and the new holder.

- **Nets 834–837**: at the falling edge of `R_EXM6` (cycle finished) the ladder
  adds 1 to **D2000** (ADDB) and steps counter **C1** (CTR 1): a tool-change
  counter, for maintenance.
- **Nets 846–847**: the tool clamp switch **X10.4** (`TOOLCP`). If it shows no
  clamped tool for longer than timer 35, outside a tool change (`R_EXM6` and
  `ATCZ` both off), the ladder sets **R7.0** (`TCLPAL`, tool clamp alarm). That
  relay holds until reset, and it blocks rigid tapping (net 740) among other
  things.

### 17.6 The end of the cycle

The new tool is clamped and Z is back below the zone. Then:

1. The CNC drops **EXM06**.
2. `R_EXM6` and `TCING` drop. `ATCZ` drops once `TCZ` goes off.
3. The ladder releases the spindle signals: *SSTP back to 1, TLMHA off, SPSTP and
   SPST off.
4. The spindle returns to speed control.
5. The tool-change counter steps, and the clamp watch is active again.
6. The CNC goes on to the next block. There is no M-code FIN to wait for,
   because M6 never reached the ladder as a job to do.

**Manual tool change.** The panel's ATC button (**X24.7**, `ATC_S` → R190.2,
`R_ATCS`) starts the same cycle by hand. It has its own lock-then-start variant,
`DLCKS3` (16.4), so it too locks the door first.

**If it goes wrong.** The ladder has messages for a missing tool, a tool-change
zone switch fault and tool clamp errors. An ATC error code can also come back
from the CNC's cycle (R1026, R1029, R1049.7 in the C-executor area). The ladder
can't fix a stuck turret: recovery is through the CNC's ATC recovery mode
(`ADJATC`, R117.4, "ATC adjust mode"), which disables much of this logic while
it is on.

## 18. Glossary

| Term | Meaning |
| --- | --- |
| CNC | The control computer that runs part programs and drives the axes |
| PMC | FANUC's built-in PLC that runs the machine builder's ladder |
| Ladder | The PMC program, drawn as relay logic |
| Net / rung | One line of ladder logic ending in a coil or function |
| Coil | An output in the ladder (WRT, SET, RST): writes a bit |
| Contact | An input in the ladder (RD, AND, OR): reads a bit |
| SUB | A functional instruction (timer, compare, move …), numbered |
| MDI | Manual Data Input: the keyboard, and the mode to type a block and run it |
| MPG | Manual Pulse Generator: the handwheel |
| FSSB | FANUC Serial Servo Bus: optical link CNC ↔ amplifiers |
| I/O Link | Serial bus CNC ↔ I/O units |
| MCC | Main contactor feeding the amplifier power supply |
| DCS | Dual Check Safety |
| FIN | "Finished" signal from the PMC to the CNC after an M/S/T code |
| Keep relay | A K bit stored in the PMC parameters, kept at power-off |
| Symbol | The name the machine builder gave an address (e.g. `SP2M`) |

## 19. Open questions

- PMC cycle and level-1 times per generation.
- M and N areas: inter-PMC signals or general relays? (Used as relays on the 0i-TF.)
- What class 0x70 (placeholder J in redel) is.
- Exact fixed X addresses the CNC reads directly, per model.
- The full reference-return signal sequence.
- On the Robodrill: what sets TLCONT (R1018.6), and which step numbers in F89.4–7 mean what in the ATC cycle?
- On the Robodrill: is X9.3 the safety circuit's answer to Y7.3, and what does timer 9 (lock wait) hold?
- Where the servo loops run on αi systems (CNC vs amplifier).
