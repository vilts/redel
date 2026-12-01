//! Loading a whole ROM file in one call.

use redel_core::{InfoField, Program};

use crate::container::{self, ContainerKind, Image};
use crate::header::Header;
use crate::ladder::{RB2_TABLES, Tables};
use crate::ladder30i::SERIES30I_TABLES;
use crate::messages::MessageIndex;
use crate::{Error, ladder, ladder30i, messages, series30i, symbols, title};

/// PMC family of a decoded file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PmcKind {
    Rb2,
    /// 30i-series PMC memory-card save.
    Series30i,
}

/// A decoded ROM file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rom {
    pub container: ContainerKind,
    pub kind: PmcKind,
    /// Size of the unwrapped image in bytes.
    pub image_size: usize,
    pub header: Header,
    pub program: Program,
    /// Symbols left out because their address class is not known yet.
    pub undecoded_symbols: usize,
}

impl Rom {
    /// PMC type name.
    pub fn pmc_type(&self) -> &'static str {
        match self.kind {
            PmcKind::Rb2 => "PMC-RB2",
            PmcKind::Series30i => "30i-series PMC",
        }
    }

    /// Instruction tables, for mnemonics.
    pub fn tables(&self) -> &'static Tables {
        match self.kind {
            PmcKind::Rb2 => &RB2_TABLES,
            PmcKind::Series30i => &SERIES30I_TABLES,
        }
    }
}

/// Detect the container, then decode header, title, symbols and ladder.
pub fn load(raw: &[u8]) -> Result<Rom, Error> {
    let image = container::load(raw)?;
    if image.kind == ContainerKind::MemoryCard {
        return load_series30i(raw, image);
    }
    let data = &image.data;
    let header = Header::parse(data)?;

    let mut info: Vec<InfoField> = title::decode(data, header.title)?;
    info.push(InfoField {
        label: "PMC control software".into(),
        value: format_software(&header.software),
    });

    let mut program = ladder::decode(data, &header)?;
    program.info = info;
    program.symbols = symbols::decode(data, &header)?;
    program.messages = messages::decode(data, &header)?;

    Ok(Rom {
        container: image.kind,
        kind: PmcKind::Rb2,
        image_size: data.len(),
        header,
        program,
        undecoded_symbols: 0,
    })
}

/// A 30i-series memory-card save.
fn load_series30i(raw: &[u8], image: Image) -> Result<Rom, Error> {
    let data = &image.data;
    let header = Header::parse_with(data, series30i::SYMBOL_ENTRY_LEN)?;

    let mut info: Vec<InfoField> = title::decode(data, header.title)?;
    if let Some(name) = container::memory_card_pmc_name(raw) {
        info.push(InfoField {
            label: "PMC".into(),
            value: name,
        });
    }
    // Unset (NUL bytes) on the 0i-F.
    if !header.software.trim_matches(['\0', ' ']).is_empty() {
        info.push(InfoField {
            label: "PMC control software".into(),
            value: format_software(&header.software),
        });
    }

    let symbols = series30i::decode(data, &header)?;
    let mut program = ladder30i::decode(data, &header)?;
    program.info = info;
    program.symbols = symbols.symbols;
    program.messages = messages::decode_with(data, &header, MessageIndex::SERIES_30I)?;
    Ok(Rom {
        container: image.kind,
        kind: PmcKind::Series30i,
        image_size: data.len(),
        header,
        program,
        undecoded_symbols: symbols.undecoded,
    })
}

/// `407001` → `series 4070, edition 01`; `40A202` → `series 40A2, edition 02`.
fn format_software(s: &str) -> String {
    if s.len() == 6 && s.bytes().all(|b| b.is_ascii_alphanumeric()) {
        format!("series {}, edition {}", &s[..4], &s[4..])
    } else {
        s.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn software_text() {
        assert_eq!(format_software("407001"), "series 4070, edition 01");
        assert_eq!(format_software("40A202"), "series 40A2, edition 02");
        assert_eq!(format_software("40?0"), "40?0");
    }

    #[test]
    fn garbage_gives_a_readable_error() {
        let err = load(b"not a rom").unwrap_err();
        assert!(
            err.to_string().starts_with("not a recognised PMC ROM file"),
            "{err}"
        );
    }
}
