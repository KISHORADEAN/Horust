mod automation;
mod cache;
mod catalog;
mod extensions;
mod kindle;
mod reader;
mod report;
mod shelf;
mod style;

use crate::navigation::{Mode, resume, turn};
use anyhow::{Context as _, Result};
use cache::{Cache, Key as ImageKey};
use eframe::egui::*;
use horust::{BackupReport, Chapter, Library, Report, Series, Store, opds};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    path::PathBuf,
    sync::{Arc, mpsc},
    time::{Duration, Instant},
};
use style::*;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Hash)]
enum Tab {
    #[default]
    Shelf,
    Favorite,
    History,
    Updates,
    Catalog,
    Extensions,
    Kindle,
    Automation,
    Settings,
}
const TABS: [(Tab, &str, Icon); 9] = [
    (Tab::Shelf, "Library", Icon::Books),
    (Tab::Favorite, "Favorites", Icon::Heart),
    (Tab::History, "History", Icon::Clock),
    (Tab::Updates, "Updates", Icon::New),
    (Tab::Catalog, "Catalog", Icon::Globe),
    (Tab::Extensions, "Extensions", Icon::Stack),
    (Tab::Kindle, "Send to Kindle", Icon::File),
    (Tab::Automation, "Automation", Icon::Bolt),
    (Tab::Settings, "Settings", Icon::Settings),
];

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct Prefs {
    light: bool,
    mode: Mode,
    newest: bool,
    fit_width: bool,
    kindle: horust::kindle::Preferences,
}

#[derive(Default)]
struct Catalog {
    url: String,
    user: String,
    password: String,
    stack: Vec<String>,
    entries: Vec<opds::Entry>,
    filter: String,
}
enum Completed {
    Library(Report),
    Catalog(String, Vec<opds::Entry>),
    Extensions(Box<extensions::Response>),
    Backup(BackupReport),
    Kindle(Box<kindle::Finished>),
}
type Work = mpsc::Receiver<Result<Completed>>;

struct AppState {
    store: Store,
    home: PathBuf,
    data: Arc<Library>,
    prefs: Prefs,
    tab: Tab,
    detail: Option<u64>,
    search: String,
    category: String,
    edit: String,
    marked: bool,
    confirm: bool,
    filter: usize,
    images: Cache,
    reader: Option<reader::Reader>,
    progress: reader::Progress,
    catalog: Catalog,
    extensions: extensions::State,
    kindle: kindle::State,
    automation: automation::State,
    _engine: Option<horust::library::automation::WorkflowEngine>,
    work: Option<Work>,
    message: Option<(String, Instant)>,
    last_check: Instant,
    revision: u64,
    importing: bool,
    report: Option<BackupReport>,
}

pub struct App {
    inner: AppState,
    #[cfg(debug_assertions)]
    capture: Option<(std::ffi::OsString, usize)>,
}

impl App {
    pub fn new(ctx: &Context, store: Store, home: PathBuf) -> Result<Self> {
        let home = std::path::absolute(home)?;
        let data = Arc::new(store.snapshot()?);
        let revision = data.revision;
        let prefs: Prefs = fs::read(home.join("settings.json"))
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default();
        theme(ctx, !prefs.light);
        fonts(ctx);
        let progress = reader::Progress::new(store.clone(), ctx.clone());
        let engine = horust::library::automation::WorkflowEngine::start(
            store.clone(),
            horust::library::automation::PermissionLevel::ControlledWrite,
        )?;
        let mut inner = AppState {
            store,
            home,
            data,
            kindle: kindle::State::new(&prefs.kindle),
            prefs,
            tab: Tab::Shelf,
            detail: None,
            search: String::new(),
            category: String::new(),
            edit: String::new(),
            marked: false,
            confirm: false,
            filter: 0,
            images: Cache::new(ctx),
            reader: None,
            progress,
            catalog: Catalog::default(),
            extensions: extensions::State::default(),
            automation: automation::State::default(),
            _engine: Some(engine),
            work: None,
            message: None,
            last_check: Instant::now(),
            revision,
            importing: false,
            report: None,
        };
        if let Some(path) = std::env::args_os()
            .nth(1)
            .map(PathBuf::from)
            .filter(|p| p.exists())
        {
            inner.import(ctx, vec![path], false);
        }
        #[cfg(debug_assertions)]
        if std::env::var_os("HORUST_TEST_SCREENSHOT").is_some()
            && std::env::var("HORUST_TEST_TAB").as_deref() == Ok("extensions")
        {
            inner.go(Tab::Extensions);
        }
        Ok(Self {
            inner,
            #[cfg(debug_assertions)]
            capture: std::env::var_os("HORUST_TEST_SCREENSHOT").map(|p| (p, 0)),
        })
    }
}

impl AppState {
    fn go(&mut self, tab: Tab) {
        self.tab = tab;
        self.detail = None;
        self.search.clear();
        self.category.clear();
        self.filter = 0;
        if tab == Tab::Automation {
            self.automation.last_refresh = None;
        }
    }
    fn details(&mut self, s: &Series) {
        self.detail = Some(s.id);
        self.edit.clear();
        self.confirm = false;
        self.marked = false;
    }
    fn notify(&mut self, message: impl Into<String>) {
        self.message = Some((message.into(), Instant::now()));
    }
    fn refresh(&mut self) {
        match self.store.snapshot() {
            Ok(data) => {
                self.revision = data.revision;
                self.data = Arc::new(data);
            }
            Err(e) => self.notify(format!("{e:#}")),
        }
    }
    fn change(&mut self, result: Result<()>) {
        match result {
            Ok(()) => self.refresh(),
            Err(e) => self.notify(format!("{e:#}")),
        }
    }
    fn save(&mut self) {
        let file = self.home.join("settings.json");
        if let Err(e) = fs::write(file, serde_json::to_vec_pretty(&self.prefs).unwrap()) {
            self.notify(format!("Failed to save settings. {e}"));
        }
    }
    fn is_importing(&self) -> bool {
        self.importing
    }
    fn import_ready(&self) -> bool {
        self.work.is_none() && self.reader.is_none()
    }
    fn launch(
        &mut self,
        ctx: &Context,
        job: impl FnOnce(Store) -> Result<Completed> + Send + 'static,
    ) -> bool {
        if self.work.is_some() {
            self.notify("Wait for the previous process to finish.");
            return false;
        }
        let (tx, rx) = mpsc::channel();
        self.work = Some(rx);
        self.message = None;
        let store = self.store.clone();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let _ = tx.send(job(store));
            ctx.request_repaint();
        });
        true
    }
    fn launch_import(
        &mut self,
        ctx: &Context,
        job: impl FnOnce(Store) -> Result<Completed> + Send + 'static,
    ) -> bool {
        if self.reader.is_some() {
            self.notify("Close the reader before importing a backup.");
            return false;
        }
        if !self.launch(ctx, job) {
            return false;
        }
        self.importing = true;
        true
    }
    fn import_backup(&mut self, ctx: &Context, path: PathBuf) {
        let client = self.extensions.client.clone();
        self.launch_import(ctx, move |store| {
            let mut report = store.import_backup(&path)?;
            horust::suwayomi::check_extensions(client.as_ref(), &mut report.sources);
            Ok(Completed::Backup(report))
        });
    }
    fn poll(&mut self, ctx: &Context) {
        self.images.poll(ctx);
        self.poll_progress(ctx);
        let auto = self.automation.poll(ctx, &self.store);
        if let Some(message) = auto.notify {
            self.notify(message);
        }
        if auto.refresh_library {
            self.refresh();
        }
        if self.tab == Tab::Automation
            && self
                .automation
                .last_refresh
                .is_none_or(|t| t.elapsed() >= Duration::from_secs(1))
        {
            self.automation.request_refresh(ctx, &self.store);
        }
        if self.last_check.elapsed() > Duration::from_secs(1) {
            self.last_check = Instant::now();
            if self.work.is_none() && self.extensions.local.as_mut().is_some_and(|s| s.stopped()) {
                self.extensions = extensions::State::default();
                self.notify("Suwayomi stopped. Check suwayomi-data/server.log.");
            }
            if let Ok(revision) = self.store.revision()
                && revision != self.revision
            {
                self.refresh();
            }
        }
        ctx.request_repaint_after(Duration::from_millis(1100));
        if let Some(rx) = &self.work {
            let result = match rx.try_recv() {
                Ok(r) => r,
                Err(mpsc::TryRecvError::Empty) => return,
                Err(mpsc::TryRecvError::Disconnected) => {
                    Err(anyhow::anyhow!("Background job stopped."))
                }
            };
            self.work = None;
            self.importing = false;
            if self.extensions.progress.take().is_some()
                && result.is_err()
                && self.extensions.client.is_none()
            {
                self.extensions.local.take();
            }
            self.kindle.progress.take();
            match result {
                Ok(Completed::Kindle(result)) => self.kindle.finished(ctx, *result),
                Ok(Completed::Extensions(response)) => self.receive_extension(ctx, *response),
                Ok(Completed::Backup(report)) => {
                    self.refresh();
                    let mut msg = format!(
                        "Backup imported: {} series, {} chapters.",
                        report.series.imported, report.chapters.imported
                    );
                    if report.failed_total() > 0 {
                        msg += &format!(" {} records skipped.", report.failed_total());
                    }
                    self.report = Some(report);
                    self.notify(msg);
                }
                Ok(Completed::Catalog(url, entries)) => {
                    self.catalog.stack.push(url);
                    self.catalog.entries = entries;
                    self.catalog.filter.clear();
                }
                Ok(Completed::Library(r)) => {
                    self.refresh();
                    self.images = Cache::new(ctx);
                    let mut msg = format!("{} new chapters added.", r.added);
                    if let Some(w) = r.warnings.first() {
                        msg += &format!("  {} warnings. {w}", r.warnings.len());
                    }
                    self.notify(msg);
                }
                Err(e) => self.notify(format!("{e:#}")),
            }
        }
    }
    fn import(&mut self, ctx: &Context, paths: Vec<PathBuf>, collection: bool) {
        if paths.is_empty() || self.work.is_some() {
            return;
        }
        self.go(Tab::Shelf);
        self.launch(ctx, move |store| {
            let mut all = Report::default();
            for path in paths {
                let result = if collection {
                    store.import_collection(&path)
                } else {
                    store.import(&path)
                };
                match result {
                    Ok(r) => {
                        all.added += r.added;
                        all.warnings.extend(r.warnings);
                    }
                    Err(e) => all.warnings.push(format!("{} • {e:#}", path.display())),
                }
            }
            Ok(Completed::Library(all))
        });
    }
    fn pick(&mut self, ctx: &Context, which: usize) {
        let dialog = rfd::FileDialog::new();
        let paths = if which == 0 {
            dialog
                .add_filter("Comics", &["cbz", "zip"])
                .pick_files()
                .unwrap_or_default()
        } else {
            dialog.pick_folder().into_iter().collect()
        };
        self.import(ctx, paths, which == 2);
    }
    fn sidebar(&mut self, ctx: &Context) {
        SidePanel::left("nav")
            .exact_width(194.)
            .resizable(false)
            .frame(
                Frame::new()
                    .fill(ctx.style().visuals.window_fill)
                    .inner_margin(Margin::symmetric(15, 26)),
            )
            .show(ctx, |ui| {
                ui.set_width(164.);
                ui.horizontal(|ui| {
                    ui.add_space(4.);
                    let (rect, _) = ui.allocate_exact_size(vec2(36., 36.), Sense::hover());
                    logo(ui.painter(), rect);
                    ui.label(RichText::new("Horust").size(24.).strong());
                });
                ui.add_space(18.);
                for (tab, label, symbol) in TABS {
                    if tab == Tab::Settings {
                        ui.separator();
                        ui.add_space(3.);
                    }
                    let (rect, response) =
                        ui.allocate_exact_size(vec2(ui.available_width(), 39.), Sense::click());
                    let active = self.tab == tab;
                    let color = if active {
                        accent(ui)
                    } else if response.hovered() {
                        ui.visuals().text_color()
                    } else {
                        dim(ui)
                    };
                    if active || response.hovered() {
                        ui.painter().rect_filled(
                            rect,
                            9,
                            if active {
                                CORAL.gamma_multiply(0.13)
                            } else {
                                ui.visuals().widgets.inactive.weak_bg_fill
                            },
                        );
                    }
                    icon(
                        ui.painter(),
                        rect.left_center() + vec2(21., 0.),
                        symbol,
                        color,
                    );
                    ui.painter().text(
                        rect.left_center() + vec2(43., 0.),
                        Align2::LEFT_CENTER,
                        label,
                        FontId::proportional(15.5),
                        color,
                    );
                    if response.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                        self.go(tab);
                    }
                }
                ui.with_layout(Layout::bottom_up(Align::Min), |ui| {
                    note(
                        ui,
                        format!("  Desktop edition   v{}", env!("CARGO_PKG_VERSION")),
                    );
                    ui.separator();
                    if ui
                        .add_enabled(
                            self.work.is_none(),
                            Button::new("Rescan").min_size(vec2(164., 35.)),
                        )
                        .on_hover_text("Find new chapters in imported series")
                        .clicked()
                    {
                        self.launch(ctx, |store| Ok(Completed::Library(store.rescan()?)));
                    }
                });
            });
    }

    fn render(&mut self, ctx: &Context) {
        self.poll(ctx);
        if self.reader.is_some() {
            self.show_reader(ctx);
        } else {
            let paths = ctx.input(|i| {
                i.raw
                    .dropped_files
                    .iter()
                    .filter_map(|f| f.path.clone())
                    .collect::<Vec<_>>()
            });
            if !paths.is_empty() {
                if paths.iter().any(|p| {
                    p.extension()
                        .is_some_and(|ext| ext.eq_ignore_ascii_case("apk"))
                }) {
                    if paths.len() == 1 && self.work.is_none() {
                        self.go(Tab::Extensions);
                        self.extensions.select_apk(paths[0].clone());
                    } else {
                        self.notify("Drop one APK after the other process finishes.");
                    }
                } else {
                    self.import(ctx, paths, false);
                }
            }
            self.sidebar(ctx);
            CentralPanel::default()
                .frame(
                    Frame::new()
                        .fill(ctx.style().visuals.panel_fill)
                        .inner_margin(Margin::symmetric(30, 26)),
                )
                .show(ctx, |ui| {
                    let data = self.data.clone();
                    let current = self
                        .detail
                        .and_then(|id| data.series.iter().find(|s| s.id == id));
                    if let Some(s) = current {
                        self.show_detail(ui, s);
                    } else if self.tab == Tab::Kindle {
                        self.show_kindle(ui, &data);
                    } else if self.tab == Tab::Extensions {
                        self.show_extensions(ui);
                    } else if self.tab == Tab::Catalog {
                        self.show_catalog(ui);
                    } else if self.tab == Tab::Automation {
                        self.show_automation(ui);
                    } else if self.tab == Tab::Settings {
                        self.settings(ui);
                    } else {
                        self.shelf(ui, &data);
                    }
                });
        }
        if self.work.is_some() || self.message.is_some() {
            Area::new("notice".into())
                .order(Order::Foreground)
                .anchor(Align2::CENTER_BOTTOM, [0., -22.])
                .show(ctx, |ui| {
                    Frame::popup(ui.style()).inner_margin(12).show(ui, |ui| {
                        ui.horizontal(|ui| {
                            if self.work.is_some() {
                                ui.spinner();
                                if let Some(progress) = &self.kindle.progress {
                                    ui.label(progress.message());
                                    if ui.small_button("Cancel").clicked() {
                                        progress.cancel();
                                    }
                                    ctx.request_repaint_after(Duration::from_millis(100));
                                } else if let Some(progress) = &self.extensions.progress {
                                    let text = progress.message();
                                    if !text.is_empty() {
                                        ui.label(text);
                                        if ui.small_button("Cancel").clicked() {
                                            progress.cancel();
                                        }
                                    } else {
                                        ui.label("Connecting to Suwayomi…");
                                    }
                                } else {
                                    ui.label("Processing…");
                                }
                            }
                            if let Some((message, when)) = &self.message {
                                ui.add_sized([430., 24.], Label::new(message).truncate())
                                    .on_hover_text(message);
                                if ui.small_button("Close").clicked()
                                    || when.elapsed().as_secs() > 8
                                {
                                    self.message = None;
                                }
                            }
                        });
                    });
                });
        }
    }
}

impl eframe::App for App {
    fn update(&mut self, ctx: &Context, _frame: &mut eframe::Frame) {
        self.inner.render(ctx);
        #[cfg(debug_assertions)]
        if let Some((path, frame)) = &mut self.capture {
            *frame += 1;
            ctx.request_repaint_after(Duration::from_millis(40));
            if *frame == 16 {
                ctx.send_viewport_cmd(ViewportCommand::Screenshot(Default::default()));
            }
            let screenshot = ctx.input(|i| {
                i.events.iter().find_map(|event| match event {
                    Event::Screenshot { image, .. } => Some(image.clone()),
                    _ => None,
                })
            });
            if let Some(image) = screenshot {
                let raw: Vec<u8> = image.pixels.iter().flat_map(|p| p.to_array()).collect();
                image::save_buffer(
                    &*path,
                    &raw,
                    image.width() as u32,
                    image.height() as u32,
                    image::ColorType::Rgba8,
                )
                .unwrap();
                ctx.send_viewport_cmd(ViewportCommand::Close);
            }
        }
    }
}

#[cfg(test)]
mod tests;
