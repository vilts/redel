//! File containers around the ROM image.
//!
//! - **Card records**: 80-byte records (`40 40`, 70 payload bytes, `FF` × 8),
//!   two EBCDIC job cards first and an EBCDIC `END` card last.
//! - **Motorola S-records**: ASCII `S1`/`S2`/`S3` data records, as punched
//!   out from the CNC. Anything before the first `S` record (e.g. `H0:` and
//!   `DC2`) and after the `S7`/`S8`/`S9` end record (e.g. `DC4`) is skipped.
//! - **Raw binary**: the image itself.
//! - **Memory-card save** (30i/31i/32i-series PMC): a `FANUCROM` file
//!   header and a directory, then the image at [`MEMORY_CARD_IMAGE`].
//!   See `docs/31i-pmc-format.md`.

use crate::Error;

/// File offset of the image in a memory-card save.
pub const MEMORY_CARD_IMAGE: usize = 0x1A0;
const MEMORY_CARD_MAGIC: &[u8; 8] = b"FANUCROM";

const CARD_LEN: usize = 80;
const CARD_MARK: [u8; 2] = [0x40, 0x40];
const CARD_PAYLOAD: std::ops::Range<usize> = 2..72;
const CARD_HEADER_RECORDS: usize = 2;
/// `END` in EBCDIC.
const CARD_END: [u8; 3] = [0xC5, 0xD5, 0xC4];

/// Which container a file was read from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ContainerKind {
    Cards,
    SRecord,
    Raw,
    /// 30i/31i/32i-series PMC memory-card save.
    MemoryCard,
}

/// A ROM image after unwrapping; offset 0 is the start of the PMC header.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Image {
    pub kind: ContainerKind,
    pub data: Vec<u8>,
    /// For S-records: the address that maps to image offset 0.
    pub load_address: Option<u32>,
}

/// Detect the container format and unwrap the image.
pub fn load(raw: &[u8]) -> Result<Image, Error> {
    if raw.starts_with(MEMORY_CARD_MAGIC) {
        return unwrap_memory_card(raw);
    }
    if looks_like_cards(raw) {
        return unwrap_cards(raw);
    }
    if looks_like_srecord(raw) {
        return parse_srecord(raw);
    }
    if raw.get(8..10) == Some(&[0x5A, 0xA5]) {
        return Ok(Image {
            kind: ContainerKind::Raw,
            data: raw.to_vec(),
            load_address: None,
        });
    }
    Err(Error::UnknownContainer(
        "expected a PMC memory-card save, 80-byte card records, Motorola S-records or a raw image"
            .into(),
    ))
}

/// The image of a memory-card save: everything from [`MEMORY_CARD_IMAGE`].
pub fn unwrap_memory_card(raw: &[u8]) -> Result<Image, Error> {
    match raw.get(MEMORY_CARD_IMAGE..) {
        Some(data) if data.get(8..10) == Some(&[0x5A, 0xA5]) => Ok(Image {
            kind: ContainerKind::MemoryCard,
            data: data.to_vec(),
            load_address: None,
        }),
        _ => Err(Error::BadContainer(format!(
            "memory-card save has no PMC header at {MEMORY_CARD_IMAGE:#x}"
        ))),
    }
}

/// PMC name in a memory-card save's directory, e.g. `PMC1`.
pub fn memory_card_pmc_name(raw: &[u8]) -> Option<String> {
    let name = raw.get(0x180..0x188)?;
    let s: String = name.iter().map(|&b| b as char).collect();
    let s = s.trim();
    (!s.is_empty() && s.chars().all(|c| c.is_ascii_alphanumeric())).then(|| s.to_string())
}

fn looks_like_cards(raw: &[u8]) -> bool {
    !raw.is_empty()
        && raw.len().is_multiple_of(CARD_LEN)
        && raw.chunks(CARD_LEN).all(|r| r[..2] == CARD_MARK)
}

fn looks_like_srecord(raw: &[u8]) -> bool {
    // A few lead-in bytes (e.g. DC2 "H0:") may precede the first record.
    find_first_record(raw).is_some_and(|i| i < 16)
}

fn find_first_record(raw: &[u8]) -> Option<usize> {
    raw.windows(2)
        .position(|w| w[0] == b'S' && w[1].is_ascii_digit())
}

/// Unwrap 80-byte card records.
pub fn unwrap_cards(raw: &[u8]) -> Result<Image, Error> {
    if !looks_like_cards(raw) {
        return Err(Error::BadContainer(
            "card file must be whole 80-byte records starting with 40 40".into(),
        ));
    }
    let records: Vec<&[u8]> = raw.chunks(CARD_LEN).collect();
    let last = records.last().copied().unwrap_or_default();
    if records.len() <= CARD_HEADER_RECORDS + 1 || last[CARD_PAYLOAD][..3] != CARD_END {
        return Err(Error::BadContainer("card file has no END record".into()));
    }

    let mut data: Vec<u8> = records[CARD_HEADER_RECORDS..records.len() - 1]
        .iter()
        .flat_map(|r| r[CARD_PAYLOAD].iter().copied())
        .collect();

    // The last record is padded; the second job card gives the address range.
    if let Some(size) = job_card_size(records[1]) {
        if size > data.len() {
            return Err(Error::BadContainer(format!(
                "job card announces {size} bytes but records hold {}",
                data.len()
            )));
        }
        data.truncate(size);
    }
    Ok(Image {
        kind: ContainerKind::Cards,
        data,
        load_address: None,
    })
}

/// Image size from a job card like `0000110\00000\1FFFF\LT` (EBCDIC):
/// backslash-separated fields, the 2nd and 3rd being start and end address in hex.
fn job_card_size(record: &[u8]) -> Option<usize> {
    let text: String = record[CARD_PAYLOAD]
        .iter()
        .map(|&b| ebcdic_char(b))
        .collect();
    let mut fields = text.split('\\');
    let start = usize::from_str_radix(fields.nth(1)?.trim(), 16).ok()?;
    let end = usize::from_str_radix(fields.next()?.trim(), 16).ok()?;
    (end >= start).then(|| end - start + 1)
}

/// The EBCDIC subset used on job cards: digits, upper-case letters, `\`, space.
fn ebcdic_char(b: u8) -> char {
    match b {
        0xF0..=0xF9 => (b'0' + (b - 0xF0)) as char,
        0xC1..=0xC9 => (b'A' + (b - 0xC1)) as char,
        0xD1..=0xD9 => (b'J' + (b - 0xD1)) as char,
        0xE2..=0xE9 => (b'S' + (b - 0xE2)) as char,
        0xE0 => '\\',
        0x40 => ' ',
        _ => '?',
    }
}

/// Parse Motorola S-records into an image. The lowest data address becomes
/// image offset 0; gaps are filled with `FF` (erased EPROM).
pub fn parse_srecord(raw: &[u8]) -> Result<Image, Error> {
    let start =
        find_first_record(raw).ok_or_else(|| Error::BadContainer("no S-record found".into()))?;
    let text = std::str::from_utf8(&raw[start..])
        .map_err(|_| Error::BadContainer("S-record file is not ASCII".into()))?;

    let mut chunks: Vec<(u32, Vec<u8>)> = Vec::new();
    for (n, line) in text.lines().enumerate() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let bad = |msg: &str| Error::BadContainer(format!("S-record line {}: {msg}", n + 1));
        let kind = line
            .as_bytes()
            .get(1)
            .copied()
            .ok_or_else(|| bad("too short"))?;
        if !line.starts_with('S') {
            return Err(bad("does not start with S"));
        }
        let bytes = hex_bytes(&line[2..]).ok_or_else(|| bad("invalid hex"))?;
        let count = *bytes.first().ok_or_else(|| bad("missing byte count"))? as usize;
        if bytes.len() != count + 1 {
            return Err(bad("byte count does not match record length"));
        }
        let sum = bytes[..count].iter().fold(0u8, |a, &b| a.wrapping_add(b));
        if !sum != bytes[count] {
            return Err(bad("checksum mismatch"));
        }
        let addr_len = match kind {
            b'1' => 2,
            b'2' => 3,
            b'3' => 4,
            b'0' | b'5' | b'6' => continue,
            // End record; punch files may carry tape control codes after it.
            b'7' | b'8' | b'9' => break,
            _ => return Err(bad("unknown record type")),
        };
        if count < addr_len + 1 {
            return Err(bad("record shorter than its address"));
        }
        let addr = bytes[1..=addr_len]
            .iter()
            .fold(0u32, |a, &b| (a << 8) | u32::from(b));
        chunks.push((addr, bytes[addr_len + 1..count].to_vec()));
    }

    let base = chunks
        .iter()
        .map(|(a, _)| *a)
        .min()
        .ok_or_else(|| Error::BadContainer("S-record file has no data records".into()))?;
    let end = chunks
        .iter()
        .map(|(a, d)| (a - base) as usize + d.len())
        .max()
        .unwrap_or(0);
    let mut data = vec![0xFF; end];
    for (addr, d) in &chunks {
        let off = (addr - base) as usize;
        data[off..off + d.len()].copy_from_slice(d);
    }
    Ok(Image {
        kind: ContainerKind::SRecord,
        data,
        load_address: Some(base),
    })
}

fn hex_bytes(s: &str) -> Option<Vec<u8>> {
    if !s.len().is_multiple_of(2) {
        return None;
    }
    (0..s.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(s.get(i..i + 2)?, 16).ok())
        .collect()
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// Wrap an image in card records with job cards for range 0..len-1.
    pub fn to_cards(image: &[u8]) -> Vec<u8> {
        let ebcdic = |s: &str| -> Vec<u8> {
            s.bytes()
                .map(|c| match c {
                    b'0'..=b'9' => 0xF0 + (c - b'0'),
                    b'A'..=b'I' => 0xC1 + (c - b'A'),
                    b'J'..=b'R' => 0xD1 + (c - b'J'),
                    b'S'..=b'Z' => 0xE2 + (c - b'S'),
                    b'\\' => 0xE0,
                    _ => 0x40,
                })
                .collect()
        };
        let card = |payload: &[u8]| {
            let mut r = vec![0x40, 0x40];
            r.extend_from_slice(payload);
            r.resize(72, 0x40);
            r.extend_from_slice(&[0xFF; 8]);
            r
        };
        let mut out = card(&ebcdic("0110000"));
        out.extend(card(&ebcdic(&format!(
            "0000110\\00000\\{:X}\\LT",
            image.len() - 1
        ))));
        for chunk in image.chunks(70) {
            let mut p = chunk.to_vec();
            p.resize(70, 0xFF);
            out.extend(card(&p));
        }
        out.extend(card(&CARD_END));
        out
    }

    /// Encode an image as S2 records at `base`.
    pub fn to_srecord(image: &[u8], base: u32) -> Vec<u8> {
        let mut out = String::from("S00600004844521B\n");
        for (i, chunk) in image.chunks(32).enumerate() {
            let addr = base + (i * 32) as u32;
            let mut rec = vec![(chunk.len() + 4) as u8];
            rec.extend_from_slice(&addr.to_be_bytes()[1..]);
            rec.extend_from_slice(chunk);
            let sum = !rec.iter().fold(0u8, |a, &b| a.wrapping_add(b));
            rec.push(sum);
            out.push_str("S2");
            for b in rec {
                out.push_str(&format!("{b:02X}"));
            }
            out.push('\n');
        }
        out.push_str("S9030000FC\n");
        out.into_bytes()
    }

    fn sample_image() -> Vec<u8> {
        let mut img: Vec<u8> = (0..=255u8).cycle().take(300).collect();
        img[8] = 0x5A;
        img[9] = 0xA5;
        img
    }

    #[test]
    fn unwraps_cards_and_trims_to_job_card_size() {
        let img = sample_image();
        let loaded = load(&to_cards(&img)).unwrap();
        assert_eq!(loaded.kind, ContainerKind::Cards);
        assert_eq!(loaded.data, img);
    }

    #[test]
    fn parses_srecords_with_punch_lead_in_and_trailer() {
        let img = sample_image();
        let mut raw = b"H0:\x12".to_vec();
        raw.extend(to_srecord(&img, 0x28_0000));
        raw.push(0x14); // DC4 after the end record
        let loaded = load(&raw).unwrap();
        assert_eq!(loaded.kind, ContainerKind::SRecord);
        assert_eq!(loaded.load_address, Some(0x28_0000));
        assert_eq!(loaded.data, img);
    }

    #[test]
    fn srecord_checksum_is_checked() {
        let img = sample_image();
        let mut raw = to_srecord(&img, 0);
        // Corrupt one data digit of the first S2 record.
        let pos = raw.windows(2).position(|w| w == b"S2").unwrap() + 12;
        raw[pos] = if raw[pos] == b'0' { b'1' } else { b'0' };
        let err = load(&raw).unwrap_err();
        assert!(err.to_string().contains("checksum"), "{err}");
    }

    #[test]
    fn raw_image_and_unknown_files() {
        let img = sample_image();
        assert_eq!(load(&img).unwrap().kind, ContainerKind::Raw);
        assert!(matches!(
            load(b"hello world"),
            Err(Error::UnknownContainer(_))
        ));
    }

    #[test]
    fn card_file_without_end_record_is_rejected() {
        let img = sample_image();
        let cards = to_cards(&img);
        let err = unwrap_cards(&cards[..cards.len() - CARD_LEN]).unwrap_err();
        assert!(err.to_string().contains("END"), "{err}");
    }

    /// A memory-card save around `image`: `FANUCROM` header, directory name.
    pub fn to_memory_card(image: &[u8]) -> Vec<u8> {
        let mut raw = vec![0xFF; MEMORY_CARD_IMAGE];
        raw[..0x80].fill(b' ');
        raw[..8].copy_from_slice(MEMORY_CARD_MAGIC);
        raw[0x180..0x18A].copy_from_slice(b"PMC1    00");
        raw.extend_from_slice(image);
        raw
    }

    #[test]
    fn unwraps_memory_card_saves() {
        let img = sample_image();
        let raw = to_memory_card(&img);
        let loaded = load(&raw).unwrap();
        assert_eq!(loaded.kind, ContainerKind::MemoryCard);
        assert_eq!(loaded.data, img);
        assert_eq!(memory_card_pmc_name(&raw).as_deref(), Some("PMC1"));

        let mut bad = raw.clone();
        bad[MEMORY_CARD_IMAGE + 8] = 0;
        let err = load(&bad).unwrap_err();
        assert!(matches!(err, Error::BadContainer(_)), "{err}");
    }
}
