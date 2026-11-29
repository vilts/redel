use std::sync::{Arc, Mutex};

use eframe::egui;
use egui_extras::{Column, TableBuilder};
use fanuc_pmc::container::ContainerKind;

use crate::document::{Document, ListingRow};
use crate::export::Export;
use crate::ladder_view::{self, LadderLayout, LadderState};
use crate::save::{self, Notice};
use crate::search::{self, SearchState};
use crate::{alarms_view, checks_view, compare_view, io_view, params_view, xref_view};
use redel_core::XrefKey;

/// A file picked or dropped, waiting to be decoded on the UI thread.
type Pending = Arc<Mutex<Option<(Target, String, Vec<u8>)>>>;

/// What a picked or dropped file is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Target {
    /// Open it (a ROM, or a parameter backup for the open ROM).
    Main,
    /// The ROM to compare the open one with.
    Compare,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Tab {
    Info,
    Ladder,
    Listing,
    Symbols,
    Xref,
    Alarms,
    Params,
    Io,
    Checks,
    Compare,
    Search,
}

/// Where the user is, for back/forward.
#[derive(Debug, Clone, PartialEq)]
struct Place {
    tab: Tab,
    ladder_offset: f32,
    selection: Option<XrefKey>,
}

/// How many places the back history keeps.
const HISTORY: usize = 100;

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
    /// Checks tab: its state, and its findings once computed.
    checks: checks_view::ChecksState,
    findings: Option<checks_view::Findings>,
    io: io_view::IoState,
    /// A second ROM compared with the open one, and the Compare tab state.
    compare: Option<compare_view::Comparison>,
    compare_state: compare_view::CompareState,
    selection: Option<XrefKey>,
    /// Places to go back to (last is the most recent) and forward to.
    back: Vec<Place>,
    forward: Vec<Place>,
    notice: Notice,
    pending: Pending,
}

impl ViewerApp {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        crate::fonts::install(&cc.egui_ctx);
        Self::empty()
    }

    fn empty() -> Self {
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
            checks: checks_view::ChecksState::default(),
            findings: None,
            io: io_view::IoState::default(),
            compare: None,
            compare_state: compare_view::CompareState::default(),
            selection: None,
            back: Vec::new(),
            forward: Vec::new(),
            notice: Notice::default(),
            pending: Arc::default(),
        }
    }

    /// Open a file given at start (native command line).
    #[cfg(not(target_arch = "wasm32"))]
    pub fn open_initial(
        &mut self,
        files: Vec<(String, Result<Vec<u8>, String>)>,
        net: Option<u32>,
    ) {
        // The ROM first, so a parameter file given before it still attaches.
        let (params, roms): (Vec<_>, Vec<_>) = files.into_iter().partition(|(_, b)| {
            b.as_ref()
                .is_ok_and(|b| fanuc_pmc::params::PmcParams::parse(b).is_ok())
        });
        for (name, bytes) in roms.into_iter().chain(params) {
            match bytes {
                Ok(bytes) => self.open(name, &bytes),
                Err(e) => self.error = Some(format!("Cannot read {name}: {e}")),
            }
        }
        if let (Some(n), Some(layout)) = (net, &self.ladder) {
            self.ladder_state.jump(layout, n);
            self.ladder_state.jumped = false;
        }
    }

    fn open(&mut self, name: String, bytes: &[u8]) {
        // A PMC parameter backup belongs to the ROM already open.
        if let Ok(params) = fanuc_pmc::params::PmcParams::parse(bytes) {
            match &mut self.document {
                Some(doc) => {
                    if let Ok(mut n) = self.notice.lock() {
                        *n = Some(format!(
                            "PMC parameters from {name}: {} timers, {} keep relays, {} data values",
                            params.count('T'),
                            params.count('K'),
                            params.count('D')
                        ));
                    }
                    doc.params = Some((name, params));
                    self.error = None;
                }
                None => {
                    self.error = Some(format!(
                        "{name} is a PMC parameter backup: open the ROM first, then this file."
                    ));
                }
            }
            return;
        }
        match Document::load(name, bytes) {
            Ok(doc) => {
                self.ladder = Some(LadderLayout::new(&doc));
                self.ladder_state = LadderState::default();
                self.selection = None;
                self.findings = None;
                self.io.reset();
                self.compare = None;
                self.compare_state.reset();
                self.back.clear();
                self.forward.clear();
                self.document = Some(doc);
                self.error = None;
            }
            Err(e) => self.error = Some(e),
        }
    }

    /// Show the file dialog; the result arrives through `pending`.
    fn pick_file(&self, ctx: &egui::Context, target: Target) {
        let pending = self.pending.clone();
        let ctx = ctx.clone();
        let title = match target {
            Target::Main => "Open a PMC ROM or its parameter backup",
            Target::Compare => "Open a ROM to compare with",
        };
        let task = async move {
            let Some(file) = rfd::AsyncFileDialog::new()
                .set_title(title)
                .pick_file()
                .await
            else {
                return;
            };
            let bytes = file.read().await;
            if let Ok(mut slot) = pending.lock() {
                *slot = Some((target, file.file_name(), bytes));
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
        // Dropped on the Compare tab: the ROM to compare with.
        let target = if self.tab == Tab::Compare && self.document.is_some() {
            Target::Compare
        } else {
            Target::Main
        };

        #[cfg(not(target_arch = "wasm32"))]
        match file.bytes() {
            Ok(bytes) => self.open_for(target, name, &bytes),
            Err(e) => self.error = Some(format!("Cannot read {name}: {e}")),
        }

        #[cfg(target_arch = "wasm32")]
        {
            let pending = self.pending.clone();
            let ctx = ctx.clone();
            spawn(async move {
                if let Ok(bytes) = file.bytes_async().await {
                    if let Ok(mut slot) = pending.lock() {
                        *slot = Some((target, name, bytes));
                    }
                    ctx.request_repaint();
                }
            });
        }
    }

    fn take_pending(&mut self) {
        let next = self.pending.lock().ok().and_then(|mut slot| slot.take());
        if let Some((target, name, bytes)) = next {
            self.open_for(target, name, &bytes);
        }
    }

    fn open_for(&mut self, target: Target, name: String, bytes: &[u8]) {
        match target {
            Target::Main => self.open(name, bytes),
            Target::Compare => self.open_compare(name, bytes),
        }
    }

    /// Compare the open ROM with another one.
    fn open_compare(&mut self, name: String, bytes: &[u8]) {
        let Some(doc) = &self.document else {
            self.error = Some("Open a ROM first, then the one to compare it with.".into());
            return;
        };
        match Document::load(name, bytes) {
            Ok(other) => {
                self.compare = Some(compare_view::Comparison::new(doc, other));
                self.compare_state.reset();
                self.tab = Tab::Compare;
                self.error = None;
            }
            Err(e) => self.error = Some(e),
        }
    }

    /// Compare with a file given at start (native command line).
    #[cfg(not(target_arch = "wasm32"))]
    pub fn open_compare_initial(&mut self, name: String, bytes: Result<Vec<u8>, String>) {
        match bytes {
            Ok(bytes) => self.open_compare(name, &bytes),
            Err(e) => self.error = Some(format!("Cannot read {name}: {e}")),
        }
    }

    fn place(&self) -> Place {
        Place {
            tab: self.tab,
            ladder_offset: self.ladder_state.offset,
            selection: self.selection.clone(),
        }
    }

    /// Go one step back (or forward) in the history.
    fn go(&mut self, back: bool) {
        let here = self.place();
        let (from, to) = if back {
            (&mut self.back, &mut self.forward)
        } else {
            (&mut self.forward, &mut self.back)
        };
        let Some(place) = from.pop() else { return };
        to.push(here);
        self.tab = place.tab;
        self.selection = place.selection;
        if place.tab == Tab::Ladder {
            self.ladder_state.scroll_to = Some(place.ladder_offset);
        }
    }

    /// After a frame: a tab change or a jump in the ladder is a new place,
    /// so remember `before`, where we came from. `moved` = the frame went
    /// back or forward, which is not recorded.
    fn record(&mut self, before: Place, moved: bool) {
        let jumped = std::mem::take(&mut self.ladder_state.jumped);
        if !moved && (jumped || self.tab != before.tab) {
            self.back.push(before);
            if self.back.len() > HISTORY {
                self.back.remove(0);
            }
            self.forward.clear();
        }
    }

    /// Back/forward asked for by keyboard (Alt+Left/Right, browser keys)
    /// or the mouse's side buttons: Some(true) = back.
    fn history_input(ctx: &egui::Context) -> Option<bool> {
        let typing = ctx.memory(|m| m.focused().is_some());
        ctx.input_mut(|i| {
            let back = i.pointer.button_pressed(egui::PointerButton::Extra1)
                || i.consume_key(egui::Modifiers::NONE, egui::Key::BrowserBack)
                || (!typing && i.consume_key(egui::Modifiers::ALT, egui::Key::ArrowLeft));
            let forward = i.pointer.button_pressed(egui::PointerButton::Extra2)
                || i.consume_key(egui::Modifiers::NONE, egui::Key::BrowserForward)
                || (!typing && i.consume_key(egui::Modifiers::ALT, egui::Key::ArrowRight));
            if back {
                Some(true)
            } else if forward {
                Some(false)
            } else {
                None
            }
        })
    }

    /// The top bar; returns a back/forward button press (Some(true) = back).
    fn top_bar(&mut self, ui: &mut egui::Ui) -> Option<bool> {
        let mut nav = None;
        ui.horizontal(|ui| {
            if ui.button("Open…").clicked() {
                self.pick_file(ui.ctx(), Target::Main);
            }
            ui.separator();
            if self.document.is_some() {
                if ui
                    .add_enabled(!self.back.is_empty(), egui::Button::new("Back"))
                    .on_hover_text("Back to where you came from (Alt+Left, mouse back button)")
                    .clicked()
                {
                    nav = Some(true);
                }
                if ui
                    .add_enabled(!self.forward.is_empty(), egui::Button::new("Forward"))
                    .on_hover_text("Forward again (Alt+Right, mouse forward button)")
                    .clicked()
                {
                    nav = Some(false);
                }
                ui.separator();
            }
            if let Some(doc) = &self.document {
                ui.selectable_value(&mut self.tab, Tab::Info, "Info");
                ui.selectable_value(&mut self.tab, Tab::Ladder, "Ladder");
                ui.selectable_value(&mut self.tab, Tab::Listing, "Listing");
                ui.selectable_value(&mut self.tab, Tab::Symbols, "Symbols");
                ui.selectable_value(&mut self.tab, Tab::Xref, "Cross-reference");
                ui.selectable_value(&mut self.tab, Tab::Alarms, "Alarms");
                ui.selectable_value(&mut self.tab, Tab::Params, "Parameters");
                ui.selectable_value(&mut self.tab, Tab::Io, "I/O");
                ui.selectable_value(&mut self.tab, Tab::Checks, "Checks");
                ui.selectable_value(&mut self.tab, Tab::Compare, "Compare");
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
        nav
    }
}

impl eframe::App for ViewerApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.take_dropped_files(&ctx);
        self.take_pending();

        // History: where we are before this frame's clicks; moving back or
        // forward is not itself recorded.
        let before = self.place();
        let mut moved = false;
        if self.document.is_some() {
            if let Some(back) = Self::history_input(&ctx) {
                self.go(back);
                moved = true;
            }
        }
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

        let nav = egui::Panel::top("top_bar")
            .show(ui, |ui| self.top_bar(ui))
            .inner;
        if let Some(back) = nav {
            self.go(back);
            moved = true;
        }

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

        let mut compare_action = None;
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
                Tab::Xref | Tab::Alarms | Tab::Params | Tab::Io | Tab::Checks => {
                    let jump = match self.tab {
                        Tab::Xref => {
                            xref_view::show(ui, doc, &mut self.xref_filter, &mut self.selection)
                        }
                        Tab::Alarms => {
                            alarms_view::show(ui, doc, &mut self.alarm_filter, &mut self.selection)
                        }
                        Tab::Params => params_view::show(ui, doc, &mut self.selection),
                        Tab::Io => io_view::show(ui, doc, &mut self.io, &mut self.selection),
                        _ => {
                            let findings = self
                                .findings
                                .get_or_insert_with(|| checks_view::Findings::new(doc));
                            checks_view::show(
                                ui,
                                doc,
                                findings,
                                &mut self.checks,
                                &mut self.selection,
                            )
                        }
                    };
                    if let (Some((key, u)), Some(layout)) = (jump, &self.ladder) {
                        self.tab = Tab::Ladder;
                        self.ladder_state.jump_to_use(doc, layout, &key, &u);
                    }
                }
                Tab::Search => {
                    if let (Some((net, address)), Some(layout)) =
                        (search::show(ui, doc, &mut self.search), &self.ladder)
                    {
                        self.tab = Tab::Ladder;
                        self.ladder_state.jump(layout, net);
                        if let Some(a) = address {
                            self.selection = Some(XrefKey::Address(a));
                        }
                    }
                }
                Tab::Listing => listing_view(ui, doc),
                Tab::Symbols => symbols_view(ui, doc, &mut self.symbol_filter),
                Tab::Compare => {
                    if let Some(layout) = &self.ladder {
                        compare_action = compare_view::show(
                            ui,
                            doc,
                            layout,
                            self.compare.as_ref(),
                            &mut self.compare_state,
                        );
                    }
                }
            },
        });
        match compare_action {
            Some(compare_view::Action::Open) => self.pick_file(&ctx, Target::Compare),
            Some(compare_view::Action::Close) => {
                self.compare = None;
                self.compare_state.reset();
            }
            Some(compare_view::Action::ShowNet(net)) => {
                if let Some(layout) = &self.ladder {
                    self.tab = Tab::Ladder;
                    self.ladder_state.jump(layout, net);
                }
            }
            None => {}
        }

        self.record(before, moved);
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
        ui.label("Open the PMC parameter backup as well to see timer presets and keep relays.");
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
        let params = match &doc.params {
            Some((name, p)) => format!(
                "{name}: {} timers, {} keep relays, {} data values",
                p.count('T'),
                p.count('K'),
                p.count('D')
            ),
            None => "none loaded (open or drop the parameter backup)".to_string(),
        };
        let rows: [(&str, String); 8] = [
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
            ("PMC parameters", params),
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parameter_file_attaches_to_the_open_rom() {
        let (Some(rom), Some(params)) = (
            test_support::read_private("STAR.ROM"),
            test_support::read_private("ParamPMC"),
        ) else {
            return;
        };
        let mut app = ViewerApp::empty();
        // Before a ROM is open it is refused with an explanation.
        app.open("ParamPMC".into(), &params);
        assert!(app.document.is_none());
        assert!(app.error.as_ref().unwrap().contains("open the ROM first"));

        app.open("STAR.ROM".into(), &rom);
        app.open("ParamPMC".into(), &params);
        let doc = app.document.as_ref().unwrap();
        assert_eq!(doc.params.as_ref().unwrap().0, "ParamPMC");
        assert!(app.error.is_none());

        // The timer box of TMR 5 (tool breakage timer) shows its preset:
        // 6 steps of 8 ms.
        let call = doc
            .rom
            .program
            .nets
            .iter()
            .flat_map(|n| &n.instructions)
            .find_map(|i| match &i.op {
                redel_core::Op::Function(f)
                    if f.number == 3 && f.params[0] == redel_core::Param::Number(5) =>
                {
                    Some(f)
                }
                _ => None,
            })
            .unwrap();
        assert_eq!(doc.param_value(call, 0).as_deref(), Some("= 48 ms"));
        let tmr9 = XrefKey::Numbered {
            name: "TMR".into(),
            number: 9,
        };
        assert_eq!(doc.key_value(&tmr9).as_deref(), Some("Preset: 60 s"));
        // Keep relay K5.3 is on in the backup; data D14 holds 100.
        let k53 = XrefKey::Address("K5.3".parse().unwrap());
        assert_eq!(doc.key_value(&k53).as_deref(), Some("Parameter backup: 1"));
        assert_eq!(
            doc.stored_value("D14".parse().unwrap()).as_deref(),
            Some("100")
        );
    }

    #[test]
    fn back_returns_to_the_alarm_and_forward_to_the_net() {
        let Some(bytes) = test_support::read_private("STAR.ROM") else {
            return;
        };
        let mut app = ViewerApp::empty();
        app.open("STAR.ROM".into(), &bytes);
        let a0 = XrefKey::Address("A0.0".parse().unwrap());

        // Ladder → Alarms tab (a tab change), select A0.0 (not a place).
        let before = app.place();
        app.tab = Tab::Alarms;
        app.record(before, false);
        app.selection = Some(a0.clone());

        // A use in the side panel jumps to net 446 in the ladder.
        let before = app.place();
        app.tab = Tab::Ladder;
        app.ladder_state.jump(app.ladder.as_ref().unwrap(), 446);
        app.record(before, false);
        app.ladder_state.offset = 12_345.0; // where the jump scrolled to
        assert_eq!(app.back.len(), 2);

        // Back: the Alarms tab with A0.0 still selected.
        app.go(true);
        assert_eq!(app.tab, Tab::Alarms);
        assert_eq!(app.selection, Some(a0));
        // Forward: the ladder at the same scroll position.
        app.go(false);
        assert_eq!(app.tab, Tab::Ladder);
        assert_eq!(app.ladder_state.scroll_to, Some(12_345.0));

        // Back twice reaches the start; more back does nothing.
        app.go(true);
        app.go(true);
        assert_eq!(app.tab, Tab::Ladder);
        assert!(app.back.is_empty());
        app.go(true);
        assert_eq!(app.forward.len(), 2);

        // A new jump clears the forward history.
        let before = app.place();
        app.ladder_state.jump(app.ladder.as_ref().unwrap(), 8);
        app.record(before, false);
        assert!(app.forward.is_empty() && app.back.len() == 1);
    }
}
