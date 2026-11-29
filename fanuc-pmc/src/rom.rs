//! Loading a whole ROM file in one call.

use redel_core::{InfoField, Program};

use crate::container::{self, ContainerKind};
use crate::header::Header;
use crate::{Error, ladder, messages, symbols, title};

/// A decoded ROM file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rom {
    pub container: ContainerKind,
    /// Size of the unwrapped image in bytes.
    pub image_size: usize,
    pub header: Header,
    pub program: Program,
}

impl Rom {
    /// PMC type name.
    pub fn pmc_type(&self) -> &'static str {
        "PMC-RB2"
    }
}

/// Detect the container, then decode header, title, symbols and ladder.
pub fn load(raw: &[u8]) -> Result<Rom, Error> {
    let image = container::load(raw)?;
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
        image_size: data.len(),
        header,
        program,
    })
}

/// `407001` → `series 4070, edition 01`.
fn format_software(s: &str) -> String {
    if s.len() == 6 && s.bytes().all(|b| b.is_ascii_digit()) {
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
