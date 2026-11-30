//! The Listing tab: the mnemonic instruction list, linked to the ladder.

use eframe::egui::{self, Sense};
use egui_extras::{Column, TableBuilder};
use redel_core::XrefKey;

use crate::document::{Document, ListingRow};

/// Where a double-click in the listing asks the ladder to go.
pub enum Jump {
    /// The top of a net.
    Net(u32),
    /// One instruction's operand, as a cross-reference use.
    Use(XrefKey, redel_core::Use),
}

/// Show the listing. A click selects the instruction's operand (every row
/// using it is highlighted); a double-click shows the row in the ladder.
pub fn show(ui: &mut egui::Ui, doc: &Document, selection: &mut Option<XrefKey>) -> Option<Jump> {
    ui.weak(
        "Click an instruction to select its operand, double-click a row to show it in the ladder",
    );
    let mut jump = None;
    let row_height = ui.text_style_height(&egui::TextStyle::Monospace) + 4.0;
    TableBuilder::new(ui)
        .id_salt("listing_table")
        .striped(true)
        .resizable(true)
        .sense(Sense::click())
        .column(Column::exact(56.0))
        .column(Column::initial(300.0).at_least(120.0))
        .column(Column::initial(80.0).at_least(50.0))
        .column(Column::remainder())
        .header(row_height, |mut h| {
            for title in ["Step", "Instruction", "Symbol", "Comment"] {
                h.col(|ui| {
                    ui.strong(title);
                });
            }
        })
        .body(|body| {
            body.rows(row_height, doc.listing.len(), |mut row| {
                let item = &doc.listing[row.index()];
                let key = match item {
                    ListingRow::Instruction {
                        operand: Some(a), ..
                    } => Some(XrefKey::Address(*a)),
                    _ => None,
                };
                row.set_selected(key.is_some() && *selection == key);
                // Labels take the click themselves, so a click on the text
                // counts for the row too.
                let mut clicked = false;
                let mut double = false;
                let mut cell = |r: egui::Response| {
                    clicked |= r.clicked();
                    double |= r.double_clicked();
                };
                match item {
                    ListingRow::Net { number } => {
                        row.col(|ui| cell(ui.strong(format!("N{number:05}"))));
                        row.col(|_| {});
                        row.col(|_| {});
                        row.col(|_| {});
                    }
                    ListingRow::Instruction {
                        step,
                        text,
                        operand,
                        ..
                    } => {
                        let symbol = operand.and_then(|a| doc.symbol(a));
                        row.col(|ui| cell(ui.monospace(step.to_string())));
                        row.col(|ui| cell(ui.monospace(text)));
                        row.col(|ui| {
                            if let Some(s) = symbol {
                                cell(ui.monospace(&s.name));
                            }
                        });
                        row.col(|ui| {
                            if let Some(s) = symbol {
                                cell(ui.label(&s.comment));
                            }
                        });
                    }
                }
                let r = row.response();
                if (clicked || r.clicked()) && key.is_some() {
                    *selection = key.clone();
                }
                if double || r.double_clicked() {
                    jump = Some(target(doc, item, key));
                }
            });
        });
    jump
}

/// The ladder place of a listing row: the instruction's own use of its
/// operand when it has one, else the top of its net.
fn target(doc: &Document, item: &ListingRow, key: Option<XrefKey>) -> Jump {
    match item {
        ListingRow::Net { number } => Jump::Net(*number),
        ListingRow::Instruction { net, step, .. } => key
            .and_then(|key| {
                let u = doc
                    .xref
                    .uses(&key)
                    .iter()
                    .find(|u| u.net == *net && u.step == *step)?
                    .clone();
                Some(Jump::Use(key, u))
            })
            .unwrap_or(Jump::Net(*net)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rows_point_at_their_net_and_use() {
        for name in ["STAR.ROM", "robodrill-31i/PMC1_LAD.000"] {
            if let Some(bytes) = test_support::read_private(name) {
                check_rows(&Document::load(name.into(), &bytes).unwrap());
            }
        }
    }

    fn check_rows(doc: &Document) {
        // Every instruction row with an operand finds its own use.
        for item in &doc.listing {
            let key = match item {
                ListingRow::Instruction {
                    operand: Some(a), ..
                } => Some(XrefKey::Address(*a)),
                _ => None,
            };
            let has_key = key.is_some();
            match (target(doc, item, key), item) {
                (Jump::Net(n), ListingRow::Net { number }) => assert_eq!(n, *number),
                (Jump::Use(_, u), ListingRow::Instruction { net, step, .. }) => {
                    assert_eq!((u.net, u.step), (*net, *step));
                }
                (Jump::Net(n), ListingRow::Instruction { net, .. }) => {
                    assert!(!has_key, "row with an operand fell back to its net");
                    assert_eq!(n, *net);
                }
                _ => panic!("net row gave a use"),
            }
        }
    }
}
