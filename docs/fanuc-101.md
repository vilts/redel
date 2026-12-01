# FANUC CNC 101: how the control works

**Work in progress.** A general overview of how a FANUC CNC is put together and how
the parts talk to each other, written for people who open a PMC ladder in redel and
want to know what they are looking at. It is written from general knowledge and
from what we checked on real controls (a Series 16-TT, a 31i-A and a 0i-TF); it is
not taken from FANUC manuals. Details differ between generations and models.

Markers used below:

- 🚧 **To expand**: section is a stub or needs more detail.
- ❓ **To verify**: stated from general knowledge, not checked on a control.
- ✅ **Checked**: seen on one of our controls (which one is named).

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
16. [Glossary](#16-glossary)
17. [Open questions](#17-open-questions)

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
decides what "M08" means on this machine. That is why most of a ladder is decoding
codes (DECB) and handshakes. ✅ Seen in all three of our ladders.

Axis motion, on the other hand, is entirely the CNC's: the PMC only allows it
(interlocks, feed hold, override) and never computes positions (except for PMC axis
control, an option ❓).

## 5. The PMC

The PMC is a PLC built into the CNC. It runs the ladder over and over in a fixed
cycle:

```mermaid
flowchart TB
    subgraph CYCLE["One PMC cycle (a few ms) ❓"]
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
- Larger controls have **several PMCs**: on the 31i-A we saw PMC1 (main), PMC2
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
| **E** | Extra relay | PMC internal | more internal relays; on newer PMCs can be shared between PMCs ❓ | ✅ 0i-TF (E7000+ used for DCS signals) |
| **A** | Message request | PMC → screen | one bit per alarm / operator message | section 12 |
| **T** | Timer | PMC parameter | presets of `TMR` timers (2 bytes each) | ✅ 0i-TF |
| **C** | Counter | PMC parameter | preset and current value of `CTR` counters (4 bytes each) | ✅ 0i-TF |
| **K** | Keep relay | PMC parameter | settings that survive power-off; machine options; K900+ are system keep relays | |
| **D** | Data table | PMC parameter | tables of numbers: tool pot table, speeds, positions | |
| **L** | Label | ladder | jump targets (`LBL`, `JMPB`, `JMPC`) | |
| **P** | Subprogram | ladder | `P1`, `P2` …; the control lists them by symbol name ✅ 0i-TF | |
| **M / N** | Input from / output to another PMC ❓ | multi-PMC | communication between PMC paths | ✅ N used on the 0i-TF (as relays) |
| **Z** | ❓ | | | 🚧 |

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
offset by 1000 (path 2 = `G1000`, `F1000` …). ❓ Check on a two-path control.

🚧 To expand: size of each area per PMC type; which K and D bytes the CNC itself uses; the "B" area of the 30i ❓.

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
  must be wired to the bytes the CNC expects. ❓ exact bytes vary by model.

### Electrical side

- 24 V DC inputs and outputs. Inputs are usually **sinking or sourcing** by a
  common pin; outputs drive relays and valves directly or through interface relays.
- Signal names with a leading `*` are **active low** (`*ESP`, `*SP`, `*DEC`): 0
  means "stop" / "active", so a broken wire stops the machine. ✅ Standard FANUC
  naming, seen in all our ladders.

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
| G43 | MD1, MD2, MD4 … | Mode select (EDIT, MEM, MDI, JOG, HANDLE, REF) ❓ |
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
    subgraph SERVO["Servo control (CNC servo processor ❓)"]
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
  stage. ❓ Check against αi documentation.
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

🚧 To expand: safe speed monitoring in setup mode, door lock sequence, the safety I/O.

## 12. Alarms and messages

| Source | Where it shows | Examples |
| --- | --- | --- |
| CNC alarms | ALARM screen, fixed FANUC numbers by group | PS (program), SV (servo), SP (spindle), OT (overtravel), OH (overheat), SR (communication) |
| PMC messages | ALARM / MESSAGE screens, text written by the machine builder | Set by **A** bits in the ladder: one A bit = one message |

The ladder sets an A bit when something is wrong; the PMC shows that bit's text.
By convention message numbers **1000–1999** are **alarms** (they stop the machine,
the CNC enters alarm state) and **2000–2999** are **operator messages** (information
only). ❓ Ranges as a convention; verify per PMC type. ✅ Both ranges in the
31i-A and 0i-TF ladders, which redel lists on the Alarms tab.

## 13. Parameters: CNC vs PMC

Two completely different things share the word "parameter":

| | CNC parameters | PMC parameters |
| --- | --- | --- |
| Numbered | No. 0000–… (four or five digits) | by address: T, C, K, D |
| Meaning fixed by | FANUC | the machine builder's ladder |
| Examples | 1320 stroke limits, 1420 rapid rates, servo gains | timer presets, counter presets, keep-relay options, tool tables |
| Backup file | `CNC-PARA.TXT` ❓ | `PMC1_PRM.000` (`N6xxxxx Pnnn` lines) ✅ |
| Shown in redel | no | yes (Parameters tab, and timer presets in the ladder) |

Changing a CNC parameter can make the machine unsafe; most are protected by the
parameter write switch. Keep relays (K) often switch machine options on and off.

## 14. Backups and files

🚧 To expand. What we have seen so far:

| Control | Files | How saved |
| --- | --- | --- |
| Series 16 (RB2) | ROM image, card-record or S-record punch-out, PMC parameters as tape file | ROM writer, RS-232 punch |
| 31i-A ✅ | `PMC1_LAD.000`, `PMC1.000`, `PMC2.000`, `PMCS.000`, `PMC1_PRM.000`, `SYS-CONF.TXT` | memory card |
| 0i-TF ✅ | `PMC1.001`, `PMC1_PRM.001`, `IOCONF.000` | memory card |

On i-series and later, the **boot menu** (keys held at power-on) can also copy
whole flash files and the SRAM image to a memory card. ❓ Exact keys per model.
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

❓ Years approximate.

## 16. Glossary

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

## 17. Open questions

- PMC cycle and level-1 times per generation.
- M and N areas: inter-PMC signals or general relays? (Used as relays on the 0i-TF.)
- What class 0x70 (placeholder J in redel) is.
- Exact fixed X addresses the CNC reads directly, per model.
- Mode-select bits in G43 and the full reference-return signal sequence.
- Where the servo loops run on αi systems (CNC vs amplifier).
