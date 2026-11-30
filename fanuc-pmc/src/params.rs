//! PMC parameter backups in CNC tape format (`N60000 P25000` lines), as
//! punched out from a PMC-RB control: timer presets, counters, keep relays,
//! the data-table layout and the data-table values.
//!
//! 30i-series backups (e.g. `PMC1_PRM.000`, headed `(PMC=31I-A,…)`) use the
//! same blocks ten times wider: `N600000` + T byte, `N610000` + C byte, and
//! so on, which reach K900 and D9999. They add a timer precision block
//! (`N609000` + 2(n−1), one setting per timer, 0 = the default unit); the
//! C5000 block and the `N69xxxx` block are not read.
//!
//! Layout (see docs/rb2-rom-format.md for what is verified):
//!
//! | N numbers      | Content                                             |
//! |----------------|-----------------------------------------------------|
//! | 60000 + T byte | timer preset, 2 bytes per timer (timer n at T 2n−2) |
//! | 61000 + C byte | counter preset and current value, 2 bytes each      |
//! | 62000 + K byte | keep relay byte as 8 binary digits, bit 7 first     |
//! | 63000          | number of data-table groups                         |
//! | 63002 + 8g     | group g: flags, type (+1), length (+2), start (+4)  |
//! | 64000 + D byte | data-table value, as wide as its group's type       |

use std::collections::BTreeMap;

/// Why a file is not a PMC parameter backup.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ParamsError {
    #[error("not a PMC parameter file (no N60000-N64999 or N600000-N649999 lines)")]
    NotParams,
    #[error("line N{number}: cannot read value {value:?}")]
    BadValue { number: u32, value: String },
}

/// Width of a data-table group's values.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DataType {
    Byte,
    Word,
    DoubleWord,
}

impl DataType {
    pub fn bytes(self) -> u32 {
        match self {
            DataType::Byte => 1,
            DataType::Word => 2,
            DataType::DoubleWord => 4,
        }
    }
}

/// One data-table group: `length` bytes of D starting at `start`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DataGroup {
    pub start: u32,
    pub length: u32,
    pub data_type: DataType,
    /// Group flags as stored (bit 7 first in the file).
    pub flags: u8,
}

/// A value stored at a byte address, `bytes` wide.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Stored {
    pub value: i64,
    pub bytes: u32,
}

/// A timer's preset.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TimerPreset {
    /// The value as stored, in units of `unit_ms`.
    pub raw: i64,
    /// Step in milliseconds; `None` when the timer has a precision
    /// setting other than the default, whose unit is not known yet.
    pub unit_ms: Option<u32>,
    /// The timer's precision setting (30i series; 0 = default unit).
    pub precision: i64,
}

impl TimerPreset {
    pub fn millis(self) -> Option<i64> {
        Some(self.raw * i64::from(self.unit_ms?))
    }

    /// The preset as text: `1.2 s`, or the raw value when its unit is not
    /// known.
    pub fn describe(self) -> String {
        match self.millis() {
            Some(ms) => format_millis(ms),
            None => format!("{} (precision setting {})", self.raw, self.precision),
        }
    }
}

/// Which N numbering a backup uses.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Numbering {
    /// `N60000` + byte (PMC-RB).
    #[default]
    Rb,
    /// `N600000` + byte (30i series).
    Series30i,
}

/// A parsed parameter backup.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PmcParams {
    pub numbering: Numbering,
    /// Values by area letter and byte address (T, C, K and D).
    values: BTreeMap<(char, u32), Stored>,
    pub data_groups: Vec<DataGroup>,
    /// Non-zero timer precision settings by timer number (30i series).
    precision: BTreeMap<u32, i64>,
}

/// Default step of TMR timer `timer` in milliseconds: 48 ms for timers 1–8,
/// 8 ms for the others. Checked on a 31i-A's PMC timer screen (its ACC
/// column); the PMC-RB backup's presets give round times the same way
/// (e.g. 12 and 37 steps of 8 ms are 0.1 s and 0.3 s rounded down).
pub fn timer_unit_ms(timer: u32) -> u32 {
    if timer <= 8 { 48 } else { 8 }
}

impl PmcParams {
    /// Parse a backup. Lines outside N60000–N64999 (RB) and
    /// N600000–N649999 (30i series) are ignored.
    pub fn parse(bytes: &[u8]) -> Result<Self, ParamsError> {
        let text = String::from_utf8_lossy(bytes);
        // (N number, block 60–64, offset in the block, value)
        let mut lines: Vec<(u32, u32, u32, String)> = Vec::new();
        for line in text.lines() {
            let mut words = line.split_whitespace();
            let (Some(n), Some(p)) = (words.next(), words.next()) else {
                continue;
            };
            let (Some(n), Some(p)) = (n.strip_prefix('N'), p.strip_prefix('P')) else {
                continue;
            };
            let Ok(n) = n.parse::<u32>() else {
                continue;
            };
            let (block, offset) = match n {
                60_000..65_000 => (n / 1000, n % 1000),
                600_000..650_000 => (n / 10_000, n % 10_000),
                _ => continue,
            };
            lines.push((n, block, offset, p.to_string()));
        }
        if lines.is_empty() {
            return Err(ParamsError::NotParams);
        }
        let numbering = if lines.iter().any(|(n, ..)| *n >= 600_000) {
            Numbering::Series30i
        } else {
            Numbering::Rb
        };

        let number = |n: u32, p: &str| {
            p.parse::<i64>().map_err(|_| ParamsError::BadValue {
                number: n,
                value: p.into(),
            })
        };
        let bits = |n: u32, p: &str| {
            if p.len() == 8 && p.bytes().all(|b| b == b'0' || b == b'1') {
                Ok(i64::from(
                    u8::from_str_radix(p, 2).expect("8 binary digits"),
                ))
            } else {
                Err(ParamsError::BadValue {
                    number: n,
                    value: p.into(),
                })
            }
        };

        // Data-table control first: it gives the width of each D value.
        let control: BTreeMap<u32, (u32, &str)> = lines
            .iter()
            .filter(|(_, block, _, _)| *block == 63)
            .map(|(n, _, offset, p)| (*offset, (*n, p.as_str())))
            .collect();
        let mut data_groups = Vec::new();
        if let Some(&(n, count)) = control.get(&0) {
            let count = number(n, count)?;
            for g in 0..u32::try_from(count).unwrap_or(0) {
                let base = 2 + 8 * g;
                let field = |offset: u32| control.get(&(base + offset)).copied();
                let (Some(flags), Some(kind), Some(length), Some(start)) =
                    (field(0), field(1), field(2), field(4))
                else {
                    break;
                };
                data_groups.push(DataGroup {
                    start: number(start.0, start.1)? as u32,
                    length: number(length.0, length.1)? as u32,
                    data_type: match number(kind.0, kind.1)? {
                        1 => DataType::Word,
                        2 => DataType::DoubleWord,
                        _ => DataType::Byte,
                    },
                    flags: bits(flags.0, flags.1)? as u8,
                });
            }
        }

        let mut values = BTreeMap::new();
        let mut precision = BTreeMap::new();
        for (n, block, byte, p) in &lines {
            let byte = *byte;
            let (area, byte, stored) = match block {
                60 if numbering == Numbering::Series30i && byte >= 9000 => {
                    let setting = number(*n, p)?;
                    if setting != 0 && byte % 2 == 0 {
                        precision.insert((byte - 9000) / 2 + 1, setting);
                    }
                    continue;
                }
                60 | 61 if byte >= 5000 => continue,
                60 => (
                    'T',
                    byte,
                    Stored {
                        value: number(*n, p)?,
                        bytes: 2,
                    },
                ),
                61 => (
                    'C',
                    byte,
                    Stored {
                        value: number(*n, p)?,
                        bytes: 2,
                    },
                ),
                62 => (
                    'K',
                    byte,
                    Stored {
                        value: bits(*n, p)?,
                        bytes: 1,
                    },
                ),
                64 => {
                    let width = data_groups
                        .iter()
                        .find(|g| (g.start..g.start + g.length).contains(&byte))
                        .map_or(1, |g| g.data_type.bytes());
                    (
                        'D',
                        byte,
                        Stored {
                            value: number(*n, p)?,
                            bytes: width,
                        },
                    )
                }
                _ => continue,
            };
            values.insert((area, byte), stored);
        }
        Ok(Self {
            numbering,
            values,
            data_groups,
            precision,
        })
    }

    /// The value stored at byte `byte` of area `area` (T, C, K or D).
    pub fn value(&self, area: char, byte: u32) -> Option<Stored> {
        self.values.get(&(area, byte)).copied()
    }

    /// Bit `bit` of byte `byte`, from the 1-byte value there.
    pub fn bit(&self, area: char, byte: u32, bit: u8) -> Option<bool> {
        let v = self.value(area, byte)?;
        (v.bytes == 1 && bit < 8).then_some(v.value >> bit & 1 == 1)
    }

    /// Preset of timer `n` (TMR), counted from 1.
    pub fn timer(&self, n: u32) -> Option<TimerPreset> {
        let byte = 2 * n.checked_sub(1)?;
        let raw = self.value('T', byte)?.value;
        let precision = self.precision.get(&n).copied().unwrap_or(0);
        Some(TimerPreset {
            raw,
            unit_ms: (precision == 0).then(|| timer_unit_ms(n)),
            precision,
        })
    }

    /// Preset and current value of counter `n` (CTR), counted from 1.
    pub fn counter(&self, n: u32) -> Option<(i64, i64)> {
        let byte = 4 * n.checked_sub(1)?;
        Some((
            self.value('C', byte)?.value,
            self.value('C', byte + 2)?.value,
        ))
    }

    /// Number of entries in area `area`.
    pub fn count(&self, area: char) -> usize {
        self.values.keys().filter(|(a, _)| *a == area).count()
    }

    /// All entries of area `area`, by byte address.
    pub fn entries(&self, area: char) -> impl Iterator<Item = (u32, Stored)> + '_ {
        self.values
            .iter()
            .filter(move |((a, _), _)| *a == area)
            .map(|((_, b), v)| (*b, *v))
    }
}

/// Format a time in milliseconds for display: `48 ms`, `1.2 s`, `60 s`.
pub fn format_millis(ms: i64) -> String {
    if ms.abs() < 1000 {
        format!("{ms} ms")
    } else {
        let s = format!("{:.3}", ms as f64 / 1000.0);
        format!("{} s", s.trim_end_matches('0').trim_end_matches('.'))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = "\u{1b}&HE:%\r\nN60000 P25000\r\nN60002 P0\r\nN60016 P1250 \r\n\
        N61000 P5\r\nN61002 P3\r\nN62000 P00000000 \r\nN62005 P00001000 \r\n\
        N63000 P2 \r\nN63002 P00000000 \r\nN63003 P0\r\nN63004 P10 \r\nN63006 P0\r\n\
        N63010 P00000010 \r\nN63011 P2\r\nN63012 P8 \r\nN63014 P10 \r\n\
        N64000 P9\r\nN64010 P100\r\nN64014 P200\r\n%\r\n";

    #[test]
    fn reads_every_section() {
        let p = PmcParams::parse(SAMPLE.as_bytes()).unwrap();
        // Timer 1 counts in 48 ms, timer 9 in 8 ms.
        assert_eq!(p.timer(1).unwrap().millis(), Some(1_200_000));
        assert_eq!(p.timer(9).unwrap().millis(), Some(10_000));
        assert_eq!(p.timer(2).unwrap().raw, 0);
        assert_eq!(p.timer(3), None);
        assert_eq!(p.counter(1), Some((5, 3)));
        // Keep relays: bit 7 first, so K5 = 00001000 sets K5.3.
        assert_eq!(p.bit('K', 5, 3), Some(true));
        assert_eq!(p.bit('K', 5, 4), Some(false));
        // Data table: group 2 holds double words from D10.
        assert_eq!(p.data_groups.len(), 2);
        assert_eq!(p.data_groups[1].data_type, DataType::DoubleWord);
        assert_eq!(p.data_groups[1].flags, 0b10);
        assert_eq!(p.value('D', 0), Some(Stored { value: 9, bytes: 1 }));
        assert_eq!(
            p.value('D', 14),
            Some(Stored {
                value: 200,
                bytes: 4
            })
        );
        assert_eq!(p.count('D'), 3);
    }

    /// The 30i-series numbering: the same blocks ten times wider.
    const SAMPLE_30I: &str = "%\n(PMC=31I-A,MSID=1)\nN600000 P1000\nN600002 P0\nN600016 P50\n\
        N609000 P0\nN609016 P3\nN610000 P20\nN610002 P7\nN620003 P00000110\n\
        N620905 P10000000\nN630000 P1\nN630002 P00000000\nN630003 P0\n\
        N630004 P10000\nN630006 P0\nN640000 P42\nN649999 P-3\nN695000 P5\n%\n";

    #[test]
    fn reads_30i_numbering() {
        let p = PmcParams::parse(SAMPLE_30I.as_bytes()).unwrap();
        assert_eq!(p.numbering, Numbering::Series30i);
        assert_eq!(p.timer(1).unwrap().millis(), Some(48_000));
        assert_eq!(p.timer(1).unwrap().describe(), "48 s");
        // Timer 9 has a precision setting: its unit is not known.
        let t9 = p.timer(9).unwrap();
        assert_eq!((t9.unit_ms, t9.precision), (None, 3));
        assert_eq!(t9.describe(), "50 (precision setting 3)");
        assert_eq!(timer_unit_ms(8), 48);
        assert_eq!(timer_unit_ms(9), 8);
        assert_eq!(p.counter(1), Some((20, 7)));
        assert_eq!(p.bit('K', 3, 1), Some(true));
        assert_eq!(p.bit('K', 3, 2), Some(true));
        assert_eq!(p.bit('K', 905, 7), Some(true));
        assert_eq!(p.data_groups.len(), 1);
        assert_eq!(p.data_groups[0].length, 10_000);
        assert_eq!(
            p.value('D', 0),
            Some(Stored {
                value: 42,
                bytes: 1
            })
        );
        assert_eq!(
            p.value('D', 9999),
            Some(Stored {
                value: -3,
                bytes: 1
            })
        );
        // The precision block is not a preset; N69xxxx is not read.
        assert_eq!(p.count('T'), 3);
        assert_eq!(p.count('D'), 2);
    }

    #[test]
    fn rejects_other_files() {
        assert_eq!(
            PmcParams::parse(b"O0001\nG00 X0\n%"),
            Err(ParamsError::NotParams)
        );
        assert!(matches!(
            PmcParams::parse(b"N62000 P0012"),
            Err(ParamsError::BadValue { number: 62000, .. })
        ));
    }

    #[test]
    fn formats_times() {
        assert_eq!(format_millis(48), "48 ms");
        assert_eq!(format_millis(1200), "1.2 s");
        assert_eq!(format_millis(1776), "1.776 s");
        assert_eq!(format_millis(60_000), "60 s");
    }
}
