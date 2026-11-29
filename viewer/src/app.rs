use std::sync::{Arc, Mutex};

use eframe::egui;
use egui_extras::{Column, TableBuilder};
use fanuc_pmc::container::ContainerKind;

use crate::document::{Document, ListingRow};
use crate::export::Export;
use crate::ladder_view::{self, LadderLayout, LadderState};
use crate::save::{self, Notice};
use crate::search::{self, SearchState};
use crate::{alarms_view, xref_view};
use redel_core::XrefKey;

/// A file picked or dropped, waiting to be decoded on the UI thread.
type Pending = Arc<Mutex<Option<(String, Vec<u8>)>>>;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Tab {
    Info,
    Ladder,
    Listing,
    Symbols,
    Xref,
    Alarms,
    Search,
}

/// Top-level viewer state.
pub struct ViewerApp {
    document: Option<Document>,
    ladder: Option<LadderLayout>,
    ladder_state: LadderState,
    error: Option<String>,
    tab: Tab,
    symbol_filter: String,
    xref_filter: String,
    alarm_filter: String,
    search: SearchState,
    selection: Option<XrefKey>,
    notice: Notice,
    pending: Pending,
}

impl ViewerApp {
    pub fn new(_cc: &eframe::CreationContext<'_>) -> Self {
        Self {
            document: None,
            ladder: None,
            ladder_state: LadderState::default(),
            error: None,
            tab: Tab::Ladder,
            symbol_filter: String::new(),
            xref_filter: String::new(),
            alarm_filter: String::new(),
            search: SearchState::default(),
            selection: None,
            notice: Notice::default(),
            pending: Arc::default(),
        }
    }

    /// Open a file given at start (native command line).
    #[cfg(not(target_arch = "wasm32"))]
    pub fn open_initial(&mut self, name: String, bytes: Result<Vec<u8>, String>, net: Option<u32>) {
        match bytes {
            Ok(bytes) => self.open(name, &bytes),
            Err(e) => self.error = Some(format!("Cannot read {name}: {e}")),
        }
        if let (Some(n), Some(layout)) = (net, &self.ladder) {
            self.ladder_state.goto = n;
            self.ladder_state.scroll_to = layout.top_of(n);
        }
    }

    fn open(&mut self, name: String, bytes: &[u8]) {
        match Document::load(name, bytes) {
            Ok(doc) => {
                self.ladder = Some(LadderLayout::new(&doc));
                self.ladder_state = LadderState::default();
                self.selection = None;
                self.document = Some(doc);
                self.error = None;
            }
            Err(e) => self.error = Some(e),
        }
    }

    /// Show the file dialog; the result arrives through `pending`.
    fn pick_file(&self, ctx: &egui::Context) {
        let pending = self.pending.clone();
        let ctx = ctx.clone();
        let task = async move {
            let Some(file) = rfd::AsyncFileDialog::new()
                .set_title("Open PMC ROM")
                .pick_file()
                .await
            else {
                return;
            };
            let bytes = file.read().await;
            if let Ok(mut slot) = pending.lock() {
                *slot = Some((file.file_name(), bytes));
            }
            ctx.request_repaint();
        };
        spawn(task);
    }

    /// Read files dropped onto the window.
    fn take_dropped_files(&mut self, ctx: &egui::Context) {
        let dropped = ctx.input(|i| i.raw.dropped_files.clone());
        let Some(file) = dropped.into_iter().next() else {
            return;
        };
        let name = file.path().file_name().map_or_else(
            || "dropped file".to_string(),
            |n| n.to_string_lossy().into_owned(),
        );

        #[cfg(not(target_arch = "wasm32"))]
        match file.bytes() {
            Ok(bytes) => self.open(name, &bytes),
            Err(e) => self.error = Some(format!("Cannot read {name}: {e}")),
        }

        #[cfg(target_arch = "wasm32")]
        {
            let pending = self.pending.clone();
            let ctx = ctx.clone();
            spawn(async move {
                if let Ok(bytes) = file.bytes_async().await {
                    if let Ok(mut slot) = pending.lock() {
                        *slot = Some((name, bytes));
                    }
                    ctx.request_repaint();
                }
            });
        }
    }

    fn take_pending(&mut self) {
        let next = self.pending.lock().ok().and_then(|mut slot| slot.take());
        if let Some((name, bytes)) = next {
            self.open(name, &bytes);
        }
    }

    fn top_bar(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            if ui.button("Open…").clicked() {
                self.pick_file(ui.ctx());
            }
            ui.separator();
            if let Some(doc) = &self.document {
                ui.selectable_value(&mut self.tab, Tab::Info, "Info");
                ui.selectable_value(&mut self.tab, Tab::Ladder, "Ladder");
                ui.selectable_value(&mut self.tab, Tab::Listing, "Listing");
                ui.selectable_value(&mut self.tab, Tab::Symbols, "Symbols");
                ui.selectable_value(&mut self.tab, Tab::Xref, "Cross-reference");
                ui.selectable_value(&mut self.tab, Tab::Alarms, "Alarms");
                ui.selectable_value(&mut self.tab, Tab::Search, "Search");
                ui.separator();
                ui.menu_button("Export", |ui| {
                    for e in Export::ALL {
                        if ui.button(e.label()).clicked() {
                            let bytes = e.render(doc);
                            save::save(
                                e.file_name(&doc.file_name),
                                bytes,
                                self.notice.clone(),
                                ui.ctx().clone(),
                            );
                            ui.close();
                        }
                    }
                });
                ui.label(&doc.file_name);
            } else {
                ui.label("No file open");
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                theme_menu(ui);
            });
        });
    }
}

impl eframe::App for ViewerApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.take_dropped_files(&ctx);
        self.take_pending();
        if self.document.is_some()
            && ui.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, egui::Key::F))
        {
            // In the ladder, Ctrl+F finds in the diagram; elsewhere it
            // opens the Search tab.
            if self.tab == Tab::Ladder {
                self.ladder_state.find.focus = true;
            } else {
                self.tab = Tab::Search;
                self.search.focus = true;
            }
        }

        egui::Panel::top("top_bar").show(ui, |ui| self.top_bar(ui));

        let notice = self.notice.lock().ok().and_then(|n| n.clone());
        if let Some(text) = notice {
            egui::Panel::bottom("notice").show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(text);
                    if ui.small_button("Dismiss").clicked() {
                        if let Ok(mut n) = self.notice.lock() {
                            *n = None;
                        }
                    }
                });
            });
        }

        if let Some(err) = self.error.clone() {
            egui::Panel::bottom("error").show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.colored_label(ui.visuals().error_fg_color, err);
                    if ui.small_button("Dismiss").clicked() {
                        self.error = None;
                    }
                });
            });
        }

        egui::CentralPanel::default().show(ui, |ui| match &self.document {
            None => welcome(ui),
            Some(doc) => match self.tab {
                Tab::Info => info_view(ui, doc),
                Tab::Ladder => {
                    if let Some(layout) = &self.ladder {
                        ladder_view::show(
                            ui,
                            doc,
                            layout,
                            &mut self.ladder_state,
                            &mut self.selection,
                        );
                    }
                }
                Tab::Xref | Tab::Alarms => {
                    let jump = if self.tab == Tab::Xref {
                        xref_view::show(ui, doc, &mut self.xref_filter, &mut self.selection)
                    } else {
                        alarms_view::show(ui, doc, &mut self.alarm_filter, &mut self.selection)
                    };
                    if let (Some(net), Some(layout)) = (jump, &self.ladder) {
                        self.tab = Tab::Ladder;
                        self.ladder_state.goto = net;
                        self.ladder_state.scroll_to = layout.top_of(net);
                    }
                }
                Tab::Search => {
                    if let (Some((net, address)), Some(layout)) =
                        (search::show(ui, doc, &mut self.search), &self.ladder)
                    {
                        self.tab = Tab::Ladder;
                        self.ladder_state.goto = net;
                        self.ladder_state.scroll_to = layout.top_of(net);
                        if let Some(a) = address {
                            self.selection = Some(XrefKey::Address(a));
                        }
                    }
                }
                Tab::Listing => listing_view(ui, doc),
                Tab::Symbols => symbols_view(ui, doc, &mut self.symbol_filter),
            },
        });
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn spawn(task: impl std::future::Future<Output = ()> + Send + 'static) {
    std::thread::spawn(move || pollster::block_on(task));
}

#[cfg(target_arch = "wasm32")]
fn spawn(task: impl std::future::Future<Output = ()> + 'static) {
    wasm_bindgen_futures::spawn_local(task);
}

/// Theme choice as text (the icon buttons need an emoji font we don't ship).
fn theme_menu(ui: &mut egui::Ui) {
    use egui::ThemePreference;
    let mut pref = ui.ctx().options(|o| o.theme_preference);
    let label = |p: ThemePreference| match p {
        ThemePreference::System => "System",
        ThemePreference::Light => "Light",
        ThemePreference::Dark => "Dark",
    };
    egui::ComboBox::from_id_salt("theme")
        .selected_text(format!("Theme: {}", label(pref)))
        .show_ui(ui, |ui| {
            for p in [
                ThemePreference::System,
                ThemePreference::Light,
                ThemePreference::Dark,
            ] {
                ui.selectable_value(&mut pref, p, label(p));
            }
        });
    if pref != ui.ctx().options(|o| o.theme_preference) {
        ui.ctx().set_theme(pref);
    }
}

fn welcome(ui: &mut egui::Ui) {
    ui.vertical_centered(|ui| {
        ui.add_space(ui.available_height() / 3.0);
        ui.heading("redel");
        ui.label("Viewer for PLC ladder programs stored in ROM images.");
        ui.label("Supports FANUC PMC-RB2 ROMs: card-record, S-record and raw images.");
        ui.add_space(12.0);
        ui.label("Click Open… or drop a ROM file here.");
        ui.weak("The file is read on this computer and never uploaded.");
    });
}

fn info_view(ui: &mut egui::Ui, doc: &Document) {
    let rom = &doc.rom;
    let p = &rom.program;
    egui::ScrollArea::vertical().id_salt("info").show(ui, |ui| {
        ui.heading("Title data");
        egui::Grid::new("title")
            .num_columns(2)
            .striped(true)
            .show(ui, |ui| {
                for f in &p.info {
                    ui.label(&f.label);
                    ui.monospace(&f.value);
                    ui.end_row();
                }
            });

        ui.add_space(12.0);
        ui.heading("File");
        let symbols_with_comment = p.symbols.iter().filter(|s| !s.comment.is_empty()).count();
        let rows: [(&str, String); 7] = [
            (
                "File",
                format!("{} ({} bytes)", doc.file_name, doc.file_size),
            ),
            (
                "Container",
                match rom.container {
                    ContainerKind::Cards => "80-byte card records",
                    ContainerKind::SRecord => "Motorola S-records",
                    ContainerKind::Raw => "raw image",
                }
                .to_string(),
            ),
            ("PMC type", rom.pmc_type().to_string()),
            ("Image size", format!("{} bytes", rom.image_size)),
            ("Nets", p.nets.len().to_string()),
            ("Steps", p.steps().to_string()),
            (
                "Symbols",
                format!("{} ({symbols_with_comment} with comment)", p.symbols.len()),
            ),
        ];
        egui::Grid::new("file")
            .num_columns(2)
            .striped(true)
            .show(ui, |ui| {
                for (label, value) in rows {
                    ui.label(label);
                    ui.monospace(value);
                    ui.end_row();
                }
            });
    });
}

fn listing_view(ui: &mut egui::Ui, doc: &Document) {
    let row_height = ui.text_style_height(&egui::TextStyle::Monospace) + 4.0;
    TableBuilder::new(ui)
        .id_salt("listing_table")
        .striped(true)
        .resizable(true)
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
                match &doc.listing[row.index()] {
                    ListingRow::Net { number } => {
                        row.col(|ui| {
                            ui.strong(format!("N{number:05}"));
                        });
                        row.col(|_| {});
                        row.col(|_| {});
                        row.col(|_| {});
                    }
                    ListingRow::Instruction {
                        step,
                        text,
                        operand,
                    } => {
                        let symbol = operand.and_then(|a| doc.symbol(a));
                        row.col(|ui| {
                            ui.monospace(step.to_string());
                        });
                        row.col(|ui| {
                            ui.monospace(text);
                        });
                        row.col(|ui| {
                            if let Some(s) = symbol {
                                ui.monospace(&s.name);
                            }
                        });
                        row.col(|ui| {
                            if let Some(s) = symbol {
                                ui.label(&s.comment);
                            }
                        });
                    }
                }
            });
        });
}

fn symbols_view(ui: &mut egui::Ui, doc: &Document, filter: &mut String) {
    ui.horizontal(|ui| {
        ui.label("Filter:");
        ui.add(
            egui::TextEdit::singleline(filter)
                .hint_text("address, symbol or comment")
                .desired_width(240.0),
        );
        if !filter.is_empty() && ui.small_button("Clear").clicked() {
            filter.clear();
        }
    });

    let needle = filter.trim().to_uppercase();
    let symbols: Vec<&redel_core::Symbol> = doc
        .rom
        .program
        .symbols
        .iter()
        .filter(|s| {
            needle.is_empty()
                || s.address.to_string().contains(&needle)
                || s.name.to_uppercase().contains(&needle)
                || s.comment.to_uppercase().contains(&needle)
        })
        .collect();
    ui.weak(format!(
        "{} of {} symbols",
        symbols.len(),
        doc.rom.program.symbols.len()
    ));

    let row_height = ui.text_style_height(&egui::TextStyle::Monospace) + 4.0;
    TableBuilder::new(ui)
        .id_salt("symbols_table")
        .striped(true)
        .resizable(true)
        .column(Column::initial(90.0).at_least(60.0))
        .column(Column::initial(80.0).at_least(50.0))
        .column(Column::remainder())
        .header(row_height, |mut h| {
            for title in ["Address", "Symbol", "Comment"] {
                h.col(|ui| {
                    ui.strong(title);
                });
            }
        })
        .body(|body| {
            body.rows(row_height, symbols.len(), |mut row| {
                let s = symbols[row.index()];
                row.col(|ui| {
                    ui.monospace(s.address.to_string());
                });
                row.col(|ui| {
                    ui.monospace(&s.name);
                });
                row.col(|ui| {
                    ui.label(&s.comment);
                });
            });
        });
}
