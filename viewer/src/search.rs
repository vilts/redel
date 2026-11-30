//! Text search over symbols, alarm messages and instructions.

use fanuc_pmc::ladder::mnemonic;
use redel_core::{Address, Op, Param};

use crate::document::Document;

/// Where a hit was found.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HitKind {
    Symbol,
    Message,
    Instruction,
}

/// One search result.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Hit {
    pub kind: HitKind,
    /// The address the hit is about (operand, symbol or alarm bit).
    pub address: Option<Address>,
    /// Net to show: the instruction's net, or the first use of the address.
    pub net: Option<u32>,
    pub location: String,
    pub text: String,
}

/// Case-insensitive substring search. Instructions also match on the
/// symbol names of their addresses, so searching a symbol finds its uses.
pub fn search(doc: &Document, query: &str) -> Vec<Hit> {
    let needle = query.trim().to_uppercase();
    if needle.is_empty() {
        return Vec::new();
    }
    let has = |s: &str| s.to_uppercase().contains(&needle);
    let first_use = |a: Address| doc.xref.uses_of(a).first().map(|u| u.net);
    let p = &doc.rom.program;
    let mut hits = Vec::new();

    for s in &p.symbols {
        if has(&s.address.to_string()) || has(&s.name) || has(&s.comment) {
            let text = if s.comment.is_empty() {
                s.name.clone()
            } else {
                format!("{}  {}", s.name, s.comment)
            };
            hits.push(Hit {
                kind: HitKind::Symbol,
                address: Some(s.address),
                net: first_use(s.address),
                location: s.address.to_string(),
                text,
            });
        }
    }

    for m in &p.messages {
        if has(&m.text) {
            hits.push(Hit {
                kind: HitKind::Message,
                address: Some(m.address),
                net: first_use(m.address),
                location: m.address.to_string(),
                text: m.text.clone(),
            });
        }
    }

    for net in &p.nets {
        for ins in &net.instructions {
            let addresses: Vec<Address> = match &ins.op {
                Op::Load(b)
                | Op::LoadPush(b)
                | Op::And(b)
                | Op::Or(b)
                | Op::Out(b)
                | Op::Set(b)
                | Op::Reset(b) => {
                    vec![b.address]
                }
                Op::Function(f) => f
                    .params
                    .iter()
                    .filter_map(|p| match p {
                        Param::Address(a) => Some(*a),
                        _ => None,
                    })
                    .collect(),
                Op::AndBlock | Op::OrBlock => Vec::new(),
            };
            let mut text = mnemonic(&ins.op, doc.rom.tables());
            let names: Vec<&str> = addresses
                .iter()
                .filter_map(|a| doc.symbol(*a).map(|s| s.name.as_str()))
                .filter(|n| !n.is_empty())
                .collect();
            if !names.is_empty() {
                text = format!("{text}   ({})", names.join(", "));
            }
            if has(&text) {
                hits.push(Hit {
                    kind: HitKind::Instruction,
                    address: addresses.first().copied(),
                    net: Some(net.number),
                    location: format!("N{:05} step {}", net.number, ins.step),
                    text,
                });
            }
        }
    }
    hits
}

#[cfg(test)]
mod tests {
    use super::*;

    fn doc() -> Option<Document> {
        let bytes = test_support::read_private("STAR.ROM")?;
        Some(Document::load("STAR.ROM".into(), &bytes).unwrap())
    }

    #[test]
    fn empty_query_finds_nothing() {
        let Some(doc) = doc() else { return };
        assert!(search(&doc, "  ").is_empty());
    }

    #[test]
    fn finds_message_symbol_and_uses() {
        let Some(doc) = doc() else { return };
        let hits = search(&doc, "emergency");
        let msg = hits.iter().find(|h| h.kind == HitKind::Message).unwrap();
        assert_eq!(msg.location, "A0.0");
        assert_eq!(msg.net, Some(446), "first use of A0.0 is its coil");

        // A symbol name finds the symbol and every instruction using it.
        let hits = search(&doc, "*ESPDI");
        let kinds: Vec<HitKind> = hits.iter().map(|h| h.kind).collect();
        assert_eq!(kinds[0], HitKind::Symbol);
        let uses = hits
            .iter()
            .filter(|h| h.kind == HitKind::Instruction)
            .count();
        let xref = doc.xref.uses_of("X1008.4".parse().unwrap()).len();
        assert_eq!(uses, xref);
    }

    #[test]
    fn finds_function_parameters_by_symbol() {
        let Some(doc) = doc() else { return };
        // D100 is a parameter of ADDB/COMPB/MULB in nets 8-10.
        let hits = search(&doc, "D100");
        assert!(
            hits.iter()
                .any(|h| h.kind == HitKind::Instruction && h.net == Some(8))
        );
    }
}

/// Search tab state.
#[derive(Default)]
pub struct SearchState {
    pub query: String,
    /// Query the current hits were computed for.
    searched: String,
    hits: Vec<Hit>,
    pub focus: bool,
}

/// The Search tab. Returns (net, address) the user picked, if any.
pub fn show(
    ui: &mut eframe::egui::Ui,
    doc: &Document,
    state: &mut SearchState,
) -> Option<(u32, Option<Address>)> {
    use eframe::egui::{self, Sense};
    use egui_extras::{Column, TableBuilder};

    ui.horizontal(|ui| {
        ui.label("Search:");
        let resp = ui.add(
            egui::TextEdit::singleline(&mut state.query)
                .hint_text("symbol, address, comment, alarm text or mnemonic")
                .desired_width(360.0),
        );
        if std::mem::take(&mut state.focus) {
            resp.request_focus();
        }
        if !state.query.is_empty() && ui.small_button("Clear").clicked() {
            state.query.clear();
        }
    });
    if state.query != state.searched {
        state.hits = search(doc, &state.query);
        state.searched = state.query.clone();
    }
    if state.searched.trim().is_empty() {
        ui.weak("Type to search. Ctrl+F comes back here from any tab except Ladder, which has its own find bar.");
        return None;
    }
    let count = |k: HitKind| state.hits.iter().filter(|h| h.kind == k).count();
    ui.weak(format!(
        "{} symbols, {} messages, {} instructions · click a result to show it in the ladder",
        count(HitKind::Symbol),
        count(HitKind::Message),
        count(HitKind::Instruction)
    ));

    let mut picked = None;
    let row_height = ui.text_style_height(&egui::TextStyle::Monospace) + 4.0;
    TableBuilder::new(ui)
        .id_salt("search_table")
        .striped(true)
        .resizable(true)
        .sense(Sense::click())
        .column(Column::initial(90.0).at_least(60.0))
        .column(Column::initial(130.0).at_least(80.0))
        .column(Column::remainder())
        .header(row_height, |mut h| {
            for title in ["Found in", "Where", "Text"] {
                h.col(|ui| {
                    ui.strong(title);
                });
            }
        })
        .body(|body| {
            body.rows(row_height, state.hits.len(), |mut row| {
                let hit = &state.hits[row.index()];
                // Labels are selectable and take the click themselves, so
                // a click on the text counts for the row too.
                let mut clicked = false;
                row.col(|ui| {
                    clicked |= ui
                        .label(match hit.kind {
                            HitKind::Symbol => "symbol",
                            HitKind::Message => "alarm",
                            HitKind::Instruction => "instruction",
                        })
                        .clicked();
                });
                row.col(|ui| {
                    clicked |= ui.monospace(&hit.location).clicked();
                });
                row.col(|ui| {
                    clicked |= ui.monospace(&hit.text).clicked();
                });
                let resp = row.response();
                if hit.net.is_none() {
                    resp.on_hover_text("Not used in the ladder");
                } else if clicked || resp.clicked() {
                    picked = hit.net.map(|n| (n, hit.address));
                }
            });
        });
    picked
}
