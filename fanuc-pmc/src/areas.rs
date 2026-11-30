//! What the PMC memory areas hold, for explaining where a signal comes
//! from when no coil in the ladder sets it.

use redel_core::Address;

/// First byte of the system relays (R9000 and up), set by the PMC itself,
/// e.g. the result flags of functional instructions.
pub const SYSTEM_RELAYS: u32 = 9000;

/// A short description of what holds address `a`, or `None` if unknown.
pub fn describe(a: Address) -> Option<&'static str> {
    Some(match a.area.letter() {
        'X' => "input from the machine",
        'Y' => "output to the machine",
        'F' => "signal from the CNC",
        'G' => "signal to the CNC",
        'R' if a.byte >= SYSTEM_RELAYS => "system relay, set by the PMC",
        'R' => "internal relay",
        'A' => "alarm message request",
        'K' => "keep relay, set in the PMC parameters",
        'D' => "data table, set in the PMC parameters",
        'T' => "timer preset, set in the PMC parameters",
        'C' => "counter, set in the PMC parameters",
        'P' => "subprogram",
        'L' => "label",
        // 30i-series classes not identified yet (series30i::PLACEHOLDER_AREAS).
        'B' | 'H' | 'J' | 'Q' | 'U' | 'V' | 'W' => "area not identified yet (placeholder letter)",
        _ => return None,
    })
}

/// Whether `a` is written from outside the ladder (machine inputs, CNC
/// signals, parameters, system relays), so reading it without a coil is
/// normal.
pub fn set_outside_ladder(a: Address) -> bool {
    match a.area.letter() {
        'X' | 'F' | 'K' | 'D' | 'T' | 'C' => true,
        // 30i-series placeholders the ladder only reads: likely system
        // relays (Q) and inputs (W).
        'Q' | 'W' => true,
        'R' => a.byte >= SYSTEM_RELAYS,
        _ => false,
    }
}

/// Direction of a machine I/O signal.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Io {
    Input,
    Output,
}

/// Whether `a` is a machine input (X) or output (Y).
pub fn io(a: Address) -> Option<Io> {
    match a.area.letter() {
        'X' => Some(Io::Input),
        'Y' => Some(Io::Output),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn a(s: &str) -> Address {
        s.parse().unwrap()
    }

    #[test]
    fn known_areas() {
        assert_eq!(describe(a("X1008.4")), Some("input from the machine"));
        assert_eq!(describe(a("R9000.0")), Some("system relay, set by the PMC"));
        assert_eq!(describe(a("S1.0")), None);
        assert!(describe(a("U1.0")).is_some_and(|d| d.contains("placeholder")));
        assert!(set_outside_ladder(a("F1.0")) && set_outside_ladder(a("R9000.1")));
        assert!(!set_outside_ladder(a("R70.0")));
        assert_eq!(io(a("X1008.4")), Some(Io::Input));
        assert_eq!(io(a("Y1002.3")), Some(Io::Output));
        assert_eq!(io(a("R0.0")), None);
    }
}
