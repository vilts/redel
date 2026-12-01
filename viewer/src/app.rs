use std::sync::{Arc, Mutex};

use eframe::egui;
use fanuc_pmc::container::ContainerKind;

use crate::document::Document;
use crate::export::Export;
use crate::ladder_view::{self, LadderLayout, LadderState};
use crate::save::{self, Notice};
use crate::search::{self, SearchState};
use crate::{
    alarms_view, checks_view, compare_view, fonts, io_view, listing_view, params_view,
    symbols_view, theme, xref_view,
};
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
        let ctx = &cc.egui_ctx;
        crate::theme::apply(ctx, crate::theme::look(ctx));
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
                self.ladder_state.scroll_to_top();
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

    /// The toolbar; returns a back/forward button press (Some(true) = back).
    fn top_bar(&mut self, ui: &mut egui::Ui) -> Option<bool> {
        let mut nav = None;
        ui.horizontal(|ui| {
            ui.label(egui::RichText::new("redel").font(fonts::strong(16.0)));
            ui.add_space(6.0);
            if ui
                .button("Open…")
                .on_hover_text("Open a ROM, or its PMC parameter backup")
                .clicked()
            {
                self.pick_file(ui.ctx(), Target::Main);
            }
            match &self.document {
                Some(doc) => {
                    ui.label(egui::RichText::new(&doc.file_name).font(fonts::bold(13.0)));
                    if let Some((name, _)) = &doc.params {
                        ui.weak(format!("+ {name}"));
                    }
                }
                None => {
                    ui.weak("No file open");
                }
            }
            if self.document.is_some() {
                ui.separator();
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
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.menu_button(egui::RichText::new("About").small(), about);
                theme_menu(ui);
                if let Some(doc) = &self.document {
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
                }
            });
        });
        nav
    }

    /// The row of tabs, with counts where they help.
    fn tab_bar(&mut self, ui: &mut egui::Ui) {
        let Some(doc) = &self.document else { return };
        let p = &doc.rom.program;
        let findings = self.findings.as_ref().map(checks_view::Findings::total);
        let changes = self.compare.as_ref().map(|c| c.changes().count());
        let io = self.io.count(doc);
        let tabs: [(Tab, &str, Option<usize>); 11] = [
            (Tab::Info, "Info", None),
            (Tab::Ladder, "Ladder", Some(p.nets.len())),
            (Tab::Listing, "Listing", None),
            (Tab::Symbols, "Symbols", Some(p.symbols.len())),
            (Tab::Xref, "Cross-reference", None),
            (Tab::Alarms, "Alarms", Some(p.messages.len())),
            (Tab::Params, "Parameters", None),
            (Tab::Io, "I/O", Some(io)),
            (Tab::Checks, "Checks", findings),
            (Tab::Compare, "Compare", changes),
            (Tab::Search, "Search", None),
        ];
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            for (tab, label, count) in tabs {
                if tab_button(ui, self.tab == tab, label, count) {
                    self.tab = tab;
                }
            }
        });
    }

    /// The status bar: what is open, and what is selected.
    fn status_bar(&self, ui: &mut egui::Ui) {
        let Some(doc) = &self.document else { return };
        let p = &doc.rom.program;
        ui.horizontal(|ui| {
            let small = |ui: &mut egui::Ui, text: String| {
                ui.label(egui::RichText::new(text).small().weak());
            };
            small(ui, doc.rom.pmc_type().to_string());
            small(ui, format!("{} nets · {} steps", p.nets.len(), p.steps()));
            small(
                ui,
                match &doc.params {
                    Some((name, _)) => format!("parameters: {name}"),
                    None => "no parameter backup".to_owned(),
                },
            );
            if let Some(key) = &self.selection {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let uses = xref_view::uses_with_bits(doc, key).len();
                    let name = match key {
                        XrefKey::Address(a) => doc
                            .symbol(*a)
                            .map_or_else(|| a.to_string(), |s| format!("{a} {}", s.name)),
                        other => xref_view::key_text(other),
                    };
                    ui.label(
                        egui::RichText::new(format!(
                            "{name} · {uses} use{}",
                            if uses == 1 { "" } else { "s" }
                        ))
                        .font(egui::FontId::monospace(11.0)),
                    );
                });
            }
        });
    }
}

/// One tab: Modern draws a label with an underline and a count pill;
/// Classic a plain selectable label. Returns whether it was clicked.
fn tab_button(ui: &mut egui::Ui, selected: bool, label: &str, count: Option<usize>) -> bool {
    let Some(pal) = theme::Palette::of(ui) else {
        return ui.selectable_label(selected, label).clicked();
    };
    let font = if selected {
        fonts::strong(13.5)
    } else {
        egui::FontId::proportional(13.5)
    };
    let ink = if selected { pal.ink } else { pal.ink2 };
    let text = ui.painter().layout_no_wrap(label.to_owned(), font, ink);
    let pill = count.map(|n| {
        let color = if selected { pal.blue } else { pal.ink3 };
        ui.painter()
            .layout_no_wrap(n.to_string(), fonts::strong(11.0), color)
    });
    let pad = 12.0;
    let pill_w = pill.as_ref().map_or(0.0, |g| g.size().x + 12.0 + 6.0);
    let size = egui::vec2(text.size().x + pill_w + 2.0 * pad, 36.0);
    let (rect, response) = ui.allocate_exact_size(size, egui::Sense::click());
    let painter = ui.painter();
    if response.hovered() && !selected {
        painter.rect_filled(rect.shrink2(egui::vec2(0.0, 4.0)), 6.0, pal.hover_bg);
    }
    let y = rect.center().y;
    let text_pos = egui::pos2(rect.left() + pad, y - text.size().y / 2.0);
    let text_w = text.size().x;
    painter.galley(text_pos, text, ink);
    if let Some(g) = pill {
        let r = egui::Rect::from_min_size(
            egui::pos2(text_pos.x + text_w + 6.0, y - 9.0),
            egui::vec2(g.size().x + 12.0, 18.0),
        );
        painter.rect_filled(r, 9.0, if selected { pal.tint } else { pal.surface2 });
        painter.galley(
            egui::pos2(r.left() + 6.0, y - g.size().y / 2.0),
            g,
            pal.ink3,
        );
    }
    if selected {
        let bar = egui::Rect::from_min_max(
            egui::pos2(rect.left() + 4.0, rect.bottom() - 2.0),
            egui::pos2(rect.right() - 4.0, rect.bottom()),
        );
        painter.rect_filled(bar, 1.0, pal.blue);
    }
    response.clicked()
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

        let modern = theme::Palette::of(ui);
        let base_frame = egui::Frame::side_top_panel(ui.style());
        let bar_frame = |margin: egui::Margin| {
            let mut f = base_frame.inner_margin(margin);
            if let Some(p) = &modern {
                f = f.fill(p.surface);
            }
            f
        };
        let nav = egui::Panel::top("top_bar")
            .frame(bar_frame(egui::Margin::symmetric(12, 8)))
            .show(ui, |ui| self.top_bar(ui))
            .inner;
        if self.document.is_some() {
            let margin = if modern.is_some() {
                egui::Margin::symmetric(8, 0)
            } else {
                egui::Margin::symmetric(8, 4)
            };
            egui::Panel::top("tab_bar")
                .frame(bar_frame(margin))
                .show(ui, |ui| self.tab_bar(ui));
            egui::Panel::bottom("status_bar")
                .frame(bar_frame(egui::Margin::symmetric(12, 4)))
                .show(ui, |ui| self.status_bar(ui));
        }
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
                Tab::Xref | Tab::Alarms | Tab::Symbols | Tab::Params | Tab::Io | Tab::Checks => {
                    let jump = match self.tab {
                        Tab::Xref => {
                            xref_view::show(ui, doc, &mut self.xref_filter, &mut self.selection)
                        }
                        Tab::Alarms => {
                            alarms_view::show(ui, doc, &mut self.alarm_filter, &mut self.selection)
                        }
                        Tab::Symbols => symbols_view::show(
                            ui,
                            doc,
                            &mut self.symbol_filter,
                            &mut self.selection,
                        ),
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
                Tab::Listing => {
                    let jump = listing_view::show(ui, doc, &mut self.selection);
                    if let (Some(jump), Some(layout)) = (jump, &self.ladder) {
                        self.tab = Tab::Ladder;
                        match jump {
                            listing_view::Jump::Net(n) => self.ladder_state.jump(layout, n),
                            listing_view::Jump::Use(key, u) => {
                                self.ladder_state.jump_to_use(doc, layout, &key, &u);
                                self.selection = Some(key);
                            }
                        }
                    }
                }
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

    let current = theme::look(ui.ctx());
    let mut look = current;
    egui::ComboBox::from_id_salt("look")
        .selected_text(format!("Look: {}", look.label()))
        .show_ui(ui, |ui| {
            for l in theme::Look::ALL {
                ui.selectable_value(&mut look, l, l.label());
            }
        });
    if look != current {
        theme::set_look(ui.ctx(), look);
    }
}

/// The About popup: version, build and the main libraries.
fn about(ui: &mut egui::Ui) {
    ui.set_min_width(260.0);
    ui.strong(format!("redel {}", env!("CARGO_PKG_VERSION")));
    ui.label(env!("CARGO_PKG_DESCRIPTION"));
    ui.hyperlink(env!("CARGO_PKG_REPOSITORY"));
    ui.hyperlink_to(
        "FANUC 101: how the control works",
        concat!(env!("CARGO_PKG_REPOSITORY"), "/blob/main/docs/fanuc-101.md"),
    );
    ui.separator();
    egui::Grid::new("about").num_columns(2).show(ui, |ui| {
        let target = if cfg!(target_arch = "wasm32") {
            "web"
        } else {
            std::env::consts::OS
        };
        for (what, value) in [
            ("Built", env!("REDEL_BUILD_TIME")),
            ("Commit", env!("REDEL_COMMIT")),
            ("Runs on", target),
            ("Compiler", env!("REDEL_RUSTC")),
            ("eframe", env!("REDEL_EFRAME")),
            ("egui", env!("REDEL_EGUI")),
            ("egui_extras", env!("REDEL_EGUI_EXTRAS")),
            ("rfd", env!("REDEL_RFD")),
        ] {
            ui.weak(what);
            ui.monospace(value);
            ui.end_row();
        }
    });
    ui.separator();
    ui.weak(format!("Licence {}", env!("CARGO_PKG_LICENSE")));
}

/// Supported controls: family, what it runs on, and which files to open.
const SUPPORTED: &[(&str, &str, &str)] = &[
    (
        "FANUC PMC-RB2",
        "Series 16 / 18 controls",
        "ROM writer card-record file, S-record punch-out or raw ROM image",
    ),
    (
        "FANUC 30i-series PMC",
        "31i-A, 0i-F (0i-TF)",
        "memory-card save of the ladder: PMC1.000, PMC1_LAD.000, PMC1.001, PMCS.000 …",
    ),
    (
        "PMC parameters",
        "either family",
        "parameter backup in tape format: N60000 P… (RB2) or N600000 P… (30i series)",
    ),
];

/// Short how-to: (step, explanation).
const HOW_TO: &[(&str, &str)] = &[
    (
        "Open the ladder",
        "Click Open… or drop the ROM or PMC1 file onto this window.",
    ),
    (
        "Add the parameters",
        "Open or drop the parameter backup (e.g. PMC1_PRM.000) to see timer \
         presets, counters, keep relays and the data table.",
    ),
    (
        "Read the ladder",
        "Hover a contact or coil for its symbol and uses. Double-click it to \
         jump to the coil that sets it; right-click for every place it is \
         used. Ctrl+F finds an address or symbol; Alt+Left goes back.",
    ),
    (
        "Look around",
        "Symbols, Alarms, I/O and Parameters list what the program holds; \
         Checks finds suspicious bits; Compare shows what changed against a \
         second ladder file. Export writes PDF, CSV or text.",
    ),
];

fn welcome(ui: &mut egui::Ui) {
    egui::ScrollArea::vertical()
        .id_salt("welcome")
        .show(ui, |ui| {
            ui.vertical_centered(|ui| {
                ui.add_space((ui.available_height() / 8.0).max(16.0));
                ui.heading("redel");
                ui.label("Viewer for PLC ladder programs from machine-tool controls.");
                ui.add_space(16.0);
            });

            let width = ui.available_width().min(640.0);
            let margin = (ui.available_width() - width) / 2.0;
            ui.horizontal(|ui| {
                ui.add_space(margin);
                ui.vertical(|ui| {
                    ui.set_max_width(width);

                    ui.strong("Supported");
                    ui.add_space(4.0);
                    egui::Grid::new("supported")
                        .num_columns(2)
                        .spacing([16.0, 10.0])
                        .show(ui, |ui| {
                            for (family, models, files) in SUPPORTED {
                                ui.vertical(|ui| {
                                    ui.set_min_width(180.0);
                                    ui.add(egui::Label::new(*family).extend());
                                    ui.add(
                                        egui::Label::new(egui::RichText::new(*models).weak())
                                            .extend(),
                                    );
                                });
                                ui.add(egui::Label::new(*files).wrap());
                                ui.end_row();
                            }
                        });

                    ui.add_space(16.0);
                    ui.strong("How to");
                    ui.add_space(4.0);
                    egui::Grid::new("how_to")
                        .num_columns(2)
                        .spacing([16.0, 8.0])
                        .show(ui, |ui| {
                            for (n, (step, text)) in HOW_TO.iter().enumerate() {
                                ui.label(format!("{}. {step}", n + 1));
                                ui.add(egui::Label::new(*text).wrap());
                                ui.end_row();
                            }
                        });

                    ui.add_space(16.0);
                    ui.weak("Files are read on this computer and never uploaded.");
                });
            });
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
                    ContainerKind::MemoryCard => "PMC memory-card save",
                }
                .to_string(),
            ),
            ("PMC type", rom.pmc_type().to_string()),
            ("Image size", format!("{} bytes", rom.image_size)),
            ("Nets", p.nets.len().to_string()),
            ("Steps", p.steps().to_string()),
            (
                "Symbols",
                match rom.undecoded_symbols {
                    0 => format!("{} ({symbols_with_comment} with comment)", p.symbols.len()),
                    n => format!(
                        "{} ({symbols_with_comment} with comment); {n} more in an address class not \
                         decoded yet",
                        p.symbols.len()
                    ),
                },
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

        if rom.kind == fanuc_pmc::rom::PmcKind::Series30i {
            ui.add_space(12.0);
            ui.heading("Placeholder areas");
            ui.label(
                "These letters stand for address classes of this PMC type that are not \
                 identified yet. No FANUC area uses them.",
            );
            egui::Grid::new("placeholders")
                .num_columns(2)
                .striped(true)
                .show(ui, |ui| {
                    for (letter, class) in fanuc_pmc::series30i::PLACEHOLDER_AREAS {
                        ui.monospace(letter.to_string());
                        ui.label(*class);
                        ui.end_row();
                    }
                });
        }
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
        // 6 steps of 48 ms.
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
        assert_eq!(doc.param_value(call, 0).as_deref(), Some("= 288 ms"));
        let tmr9 = XrefKey::Numbered {
            name: "TMR".into(),
            number: 9,
        };
        assert_eq!(doc.key_value(&tmr9).as_deref(), Some("Preset: 10 s"));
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
