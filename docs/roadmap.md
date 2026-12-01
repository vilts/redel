# Roadmap

Ideas for the viewer that are not built yet, and things to check on a real
control. Nothing here is promised; the order is a suggestion.

## To check on a 30i-series control

The 30i-series support was worked out without a mnemonic listing, so a few
points are inferred (see `docs/31i-pmc-format.md`). Each can be settled on the
CNC's PMC maintenance screens, which are read-only:

- **Timer precision.** Timer units are checked (48 ms for timers 1–8, 8 ms
  above). A timer with a non-zero precision setting (ACC on the timer screen
  other than 48 or 8) needs its unit read off the screen.
- **Data table and high keep relays.** K0–K27 match the keep-relay screen;
  still compare one K byte from K900 and a few D values.
- **Placeholder area.** J (class 0x70) appears only as a ladder operand
  (NUMEB writes 4-byte values to it). All other classes are checked, T, C,
  E and N on the 0i-TF.
- **Subprograms and labels.** Compare P and L numbers with the control's
  subprogram list.
- **Function names.** Compare a few functional instructions (DECB, COMPB,
  XMOVB, TMRC, DCNV; on the 0i-TF COMP, COIN, XMOV, CTRB, TMRBF) with the
  control's ladder display. CODB, EQB, GTW, NUMEB and WINDR are checked.
- **Unread parameter blocks.** What the T9000, C5000 and N69xxxx blocks of
  the parameter backup hold.

## Smaller

- **Notes.** Your own notes on any address or net, saved locally and
  exportable, and shown in Uses, the I/O list and the PDF exports, so what
  you work out about a machine stays with its ladder.
- **Bookmarks and zoom.** Mark the nets you keep coming back to and jump to
  them from a short list. Zoom out to see a big net whole, or zoom in.
- **Links to a net (web).** An address such as `…/redel/#net=436` opens that
  net, so a net can be shared as a link. Built on the browser's history, it
  also makes the browser's Back button move through the viewer's history.

## Bigger

- **Other PMC types.** The 30i series is in (0.2.0), and 0i-F saves load
  with it; others, such as RB3/RB4 or the newer 30i-B, each need a ladder
  backup to work out the format from.
- **Live monitoring.** Contacts and coils shown on or off in real time while
  connected to a running control over its network interface (FOCAS). Works
  on networked controls, not really on the Series 16. A separate project.
