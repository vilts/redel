//! PMC parameter backups in CNC tape format (`N60000 P25000` lines), as
//! punched out from a PMC-RB control: timer presets, counters, keep relays,
//! the data-table layout and the data-table values.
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
    #[error("not a PMC parameter file (no N60000-N64999 lines)")]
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
    pub unit_ms: u32,
}

impl TimerPreset {
    pub fn millis(self) -> i64 {
        self.raw * i64::from(self.unit_ms)
    }
}

/// A parsed parameter backup.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PmcParams {
    /// Values by area letter and byte address (T, C, K and D).
    values: BTreeMap<(char, u32), Stored>,
    pub data_groups: Vec<DataGroup>,
}

/// Timers 1–8 count in 8 ms steps, the others in 48 ms steps (inferred).
pub fn timer_unit_ms(timer: u32) -> u32 {
    if timer <= 8 { 8 } else { 48 }
}

impl PmcParams {
    /// Parse a backup. Lines outside N60000–N64999 are ignored.
    pub fn parse(bytes: &[u8]) -> Result<Self, ParamsError> {
        let text = String::from_utf8_lossy(bytes);
        let mut lines: Vec<(u32, String)> = Vec::new();
        for line in text.lines() {
            let mut words = line.split_whitespace();
            let (Some(n), Some(p)) = (words.next(), words.next()) else {
                continue;
            };
            let (Some(n), Some(p)) = (n.strip_prefix('N'), p.strip_prefix('P')) else {
                continue;
            };
            if let Ok(n) = n.parse::<u32>() {
                if (60_000..65_000).contains(&n) {
                    lines.push((n, p.to_string()));
                }
            }
        }
        if lines.is_empty() {
            return Err(ParamsError::NotParams);
        }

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
        let control: BTreeMap<u32, &str> = lines
            .iter()
            .filter(|(n, _)| (63_000..64_000).contains(n))
            .map(|(n, p)| (*n - 63_000, p.as_str()))
            .collect();
        let mut data_groups = Vec::new();
        if let Some(count) = control.get(&0) {
            let count = number(63_000, count)?;
            for g in 0..u32::try_from(count).unwrap_or(0) {
                let base = 2 + 8 * g;
                let field = |offset: u32| control.get(&(base + offset)).copied();
                let (Some(flags), Some(kind), Some(length), Some(start)) =
                    (field(0), field(1), field(2), field(4))
                else {
                    break;
                };
                let n = 63_000 + base;
                data_groups.push(DataGroup {
                    start: number(n + 4, start)? as u32,
                    length: number(n + 2, length)? as u32,
                    data_type: match number(n + 1, kind)? {
                        1 => DataType::Word,
                        2 => DataType::DoubleWord,
                        _ => DataType::Byte,
                    },
                    flags: bits(n, flags)? as u8,
                });
            }
        }

        let mut values = BTreeMap::new();
        for (n, p) in &lines {
            let (area, byte, stored) = match n / 1000 {
                60 => (
                    'T',
                    n - 60_000,
                    Stored {
                        value: number(*n, p)?,
                        bytes: 2,
                    },
                ),
                61 => (
                    'C',
                    n - 61_000,
                    Stored {
                        value: number(*n, p)?,
                        bytes: 2,
                    },
                ),
                62 => (
                    'K',
                    n - 62_000,
                    Stored {
                        value: bits(*n, p)?,
                        bytes: 1,
                    },
                ),
                64 => {
                    let byte = n - 64_000;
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
            values,
            data_groups,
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
        Some(TimerPreset {
            raw,
            unit_ms: timer_unit_ms(n),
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
        // Timer 1 counts in 8 ms, timer 9 in 48 ms.
        assert_eq!(p.timer(1).unwrap().millis(), 200_000);
        assert_eq!(p.timer(9).unwrap().millis(), 60_000);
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
