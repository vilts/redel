//! Where a signal is set: the coils that write a bit, or, when there are
//! none, function instructions using its byte and what the area holds.

use eframe::egui;
use fanuc_pmc::areas;
use redel_core::{Address, Use, UseKind, XrefKey};

use crate::document::Document;
use crate::xref_view::kind_text;

/// The coils writing `key`, in program order.
pub fn coils<'a>(doc: &'a Document, key: &XrefKey) -> Vec<&'a Use> {
    doc.xref
        .uses(key)
        .iter()
        .filter(|u| u.kind == UseKind::Coil)
        .collect()
}

/// How far before a bit's byte a function parameter may start and still
/// cover it (parameters are up to 4 bytes wide).
const PARAM_REACH: u32 = 3;

/// A function instruction parameter that may write a bit.
pub struct FunctionWriter<'a> {
    /// The byte address parameter.
    pub key: XrefKey,
    pub use_: &'a Use,
    /// Bytes from the parameter to the bit's byte: 0 = the same byte.
    pub offset: u32,
}

/// Function instructions with the bit's byte, or one of the 3 bytes before
/// it, as a parameter: they may write bit `a`. Nearest first.
pub fn function_writers(doc: &Document, a: Address) -> Vec<FunctionWriter<'_>> {
    if a.bit.is_none() {
        return Vec::new();
    }
    let mut found = Vec::new();
    for offset in 0..=PARAM_REACH.min(a.byte) {
        let key = XrefKey::Address(Address::byte(a.area, a.byte - offset));
        for u in doc.xref.uses(&key) {
            if matches!(u.kind, UseKind::Function { .. }) {
                found.push(FunctionWriter {
                    key: key.clone(),
                    use_: u,
                    offset,
                });
            }
        }
    }
    found
}

/// Short note on the nearest function that may write bit `a`, if any.
pub fn function_note(doc: &Document, a: Address) -> Option<String> {
    let w = function_writers(doc, a).into_iter().next()?;
    let what = kind_text(&w.use_.kind);
    let XrefKey::Address(p) = &w.key else {
        return None;
    };
    Some(if w.offset == 0 {
        format!("byte {p} used by {what} in N{:05}", w.use_.net)
    } else {
        format!(
            "{p} used by {what} in N{:05}, may cover {}{}",
            w.use_.net, a.area, a.byte
        )
    })
}

/// Menu line for a function that may write bit `a`, e.g.
/// `SUB25 DECB in N00171: byte R20 (bits R20.0-R20.7)`.
fn writer_text(w: &FunctionWriter<'_>, a: Address) -> String {
    let name = match &w.use_.kind {
        UseKind::Function { number, name, .. } => format!("SUB{number} {name}"),
        other => kind_text(other),
    };
    let XrefKey::Address(p) = &w.key else {
        return name;
    };
    if w.offset == 0 {
        format!(
            "{name} in N{:05}: byte {p} (bits {p}.0\u{2013}{p}.7)",
            w.use_.net
        )
    } else {
        format!(
            "{name} in N{:05}: {p}, may reach {}{}",
            w.use_.net, a.area, a.byte
        )
    }
}

/// Bits of byte address `a` that the ladder uses, with their use counts.
pub fn used_bits(doc: &Document, a: Address) -> Vec<(Address, usize)> {
    if a.bit.is_some() {
        return Vec::new();
    }
    (0..8)
        .map(|bit| Address::bit(a.area, a.byte, bit))
        .map(|b| (b, doc.xref.uses_of(b).len()))
        .filter(|(_, n)| *n > 0)
        .collect()
}

/// One line saying where `key` is set, for tooltips.
pub fn summary(doc: &Document, key: &XrefKey) -> Option<String> {
    let XrefKey::Address(a) = key else {
        return None;
    };
    if a.bit.is_none() {
        let bits = used_bits(doc, *a);
        return (!bits.is_empty()).then(|| {
            let list: Vec<String> = bits.iter().map(|(b, _)| b.to_string()).collect();
            format!("Bits used: {} · right-click to list", list.join(" "))
        });
    }
    let coils = coils(doc, key);
    Some(match coils.as_slice() {
        [] => {
            let from = areas::describe(*a).unwrap_or("not set by a coil");
            if function_writers(doc, *a).is_empty() {
                format!("No coil sets it: {from}")
            } else {
                format!("No coil sets it ({from}); a function may, right-click")
            }
        }
        [one] => format!("Set in N{:05} · double-click to go there", one.net),
        many => format!(
            "Set in {} places · right-click to pick, double-click for the first",
            many.len()
        ),
    })
}

/// What the user picked in the context menu.
pub enum Pick {
    /// Show this use of this key in the ladder.
    Use(XrefKey, Use),
    /// List the key's uses.
    Uses(XrefKey),
}

/// Context menu of a ladder element: go to the coils that set it, or to
/// function instructions that may, and list its uses.
pub fn menu(ui: &mut egui::Ui, doc: &Document, key: &XrefKey) -> Option<Pick> {
    let mut pick = None;
    ui.set_min_width(240.0);
    let byte = match key {
        XrefKey::Address(a) if a.bit.is_none() => Some(*a),
        _ => None,
    };
    if let Some(a) = byte {
        // A byte: the bits of it that the ladder uses.
        let name = doc.symbol(a).map_or("", |s| s.name.as_str());
        ui.strong(format!("{a}  {name}"));
        let bits = used_bits(doc, a);
        if bits.is_empty() {
            ui.weak(format!("No bit of {a} is used by a contact or coil."));
        } else {
            ui.weak(format!("Bits of {a} used in the ladder:"));
            for (b, n) in bits {
                let name = doc.symbol(b).map_or("", |s| s.name.as_str());
                let text = format!("{b}  {name}  ({n} use{})", if n == 1 { "" } else { "s" });
                if ui.button(text).clicked() {
                    pick = Some(Pick::Uses(XrefKey::Address(b)));
                }
            }
        }
        ui.separator();
    } else if let XrefKey::Address(a) = key {
        let name = doc.symbol(*a).map_or("", |s| s.name.as_str());
        ui.strong(format!("{a}  {name}"));
        let coils = coils(doc, key);
        if coils.is_empty() {
            let from = areas::describe(*a).unwrap_or("not set in the ladder");
            ui.weak(format!("No coil sets it: {from}"));
            let writers = function_writers(doc, *a);
            if !writers.is_empty() {
                ui.separator();
                ui.weak("Function instructions that may write it:");
                for w in writers {
                    let text = writer_text(&w, *a);
                    if ui.button(text).clicked() {
                        pick = Some(Pick::Use(w.key.clone(), w.use_.clone()));
                    }
                }
            }
        } else {
            for u in coils {
                if ui.button(format!("Go to coil in N{:05}", u.net)).clicked() {
                    pick = Some(Pick::Use(key.clone(), u.clone()));
                }
            }
        }
        ui.separator();
    }
    if ui.button("Show all uses").clicked() {
        pick = Some(Pick::Uses(key.clone()));
    }
    if pick.is_some() {
        ui.close();
    }
    pick
}

#[cfg(test)]
mod tests {
    use super::*;

    fn doc() -> Option<Document> {
        let bytes = test_support::read_private("STAR.ROM")?;
        Some(Document::load("STAR.ROM".into(), &bytes).unwrap())
    }

    #[test]
    fn finds_the_coil_or_explains_why_there_is_none() {
        let Some(doc) = doc() else { return };
        // ESPA (R0.0) is set by its coil in net 1.
        let espa = XrefKey::Address("R0.0".parse().unwrap());
        let nets: Vec<u32> = coils(&doc, &espa).iter().map(|u| u.net).collect();
        assert_eq!(nets, [1]);
        assert!(summary(&doc, &espa).unwrap().starts_with("Set in N00001"));

        // *ESPDI (X1008.4) is an input: no coil.
        let espdi = XrefKey::Address("X1008.4".parse().unwrap());
        assert!(coils(&doc, &espdi).is_empty());
        assert_eq!(
            summary(&doc, &espdi).unwrap(),
            "No coil sets it: input from the machine"
        );

        // R20.0 has no coil: the decoder DECB in net 171 writes byte R20.
        let r20 = "R20.0".parse().unwrap();
        let writers = function_writers(&doc, r20);
        assert_eq!(writers.len(), 1);
        assert_eq!(writers[0].key, XrefKey::Address("R20".parse().unwrap()));
        assert_eq!((writers[0].use_.net, writers[0].offset), (171, 0));
        assert!(
            summary(&doc, &XrefKey::Address(r20))
                .unwrap()
                .contains("a function may")
        );
        assert_eq!(
            function_note(&doc, r20).unwrap(),
            "byte R20 used by SUB25 DECB, parameter 4 in N00171"
        );
        // R55.0: the word move XMOVB in net 288 has R54 as a parameter.
        assert_eq!(
            function_note(&doc, "R55.0".parse().unwrap()).unwrap(),
            "R54 used by SUB35 XMOVB, parameter 4 in N00288, may cover R55"
        );
        // Menu wording for the decoder and for the wider word move.
        assert_eq!(
            writer_text(&writers[0], r20),
            "SUB25 DECB in N00171: byte R20 (bits R20.0\u{2013}R20.7)"
        );
        let r55 = "R55.0".parse().unwrap();
        assert_eq!(
            writer_text(&function_writers(&doc, r55)[0], r55),
            "SUB35 XMOVB in N00288: R54, may reach R55"
        );

        // The byte R20 lists the bits of it the ladder uses.
        let byte: Address = "R20".parse().unwrap();
        let bits = used_bits(&doc, byte);
        assert!(bits.iter().any(|(b, n)| *b == r20 && *n > 0));
        assert!(
            summary(&doc, &XrefKey::Address(byte))
                .unwrap()
                .starts_with("Bits used: R20.0 ")
        );
        assert!(used_bits(&doc, r20).is_empty(), "a bit has no bits");

        // R70.0 is read, but nothing in the ladder writes it.
        assert!(function_writers(&doc, "R70.0".parse().unwrap()).is_empty());
    }
}
