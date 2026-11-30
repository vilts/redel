# Roadmap

Ideas for the viewer that are not built yet, and things to check on a real
control. Nothing here is promised; the order is a suggestion.

## To check on a 30i-series control

The 30i-series support was worked out without a mnemonic listing, so a few
points are inferred (see `docs/31i-pmc-format.md`). Each can be settled on the
CNC's PMC maintenance screens, which are read-only:

- **Timer unit.** redel reads every 30i timer preset as 8 ms steps. Compare a
  few presets on the PMC timer screen with the Parameters tab; if they are
  six times longer on the control, timers above 8 count in 48 ms as on RB2.
- **Keep relays and data table.** Compare a couple of K bytes (one below K100,
  one from K900) and a few D values with the Parameters tab.
- **Placeholder areas.** Search a symbol of class 0xA0 (shown as U) and one of
  class 0x30 (shown as Q) on the signal-status screen, and note which address
  the control shows. Then look for candidates for H, J and B, which have no
  symbols.
- **Subprograms and labels.** Compare P and L numbers with the control's
  subprogram list.
- **Function names.** Compare a few functional instructions (DECB, COMPB,
  XMOVB, TMRC, COIN) with the control's ladder display, if it can be viewed.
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

- **Other PMC types.** The 30i series is in (0.2.0); others, such as RB3/RB4,
  0i or the newer 30i-B, each need a ladder backup to work out the format
  from.
- **Live monitoring.** Contacts and coils shown on or off in real time while
  connected to a running control over its network interface (FOCAS). Works
  on networked controls, not really on the Series 16. A separate project.
