mod repository;
use super::*;
use mihon_desktop::suwayomi::{
    Client, Extension, Local, Manga, Progress, RemoteChapter, Results, Source, runtime,
};

#[derive(Default)]
pub(super) struct State {
    pub(super) client: Option<Client>,
    pub(super) local: Option<Local>,
    pub(super) progress: Option<Progress>,
    address: String,
    user: String,
    password: String,
    sources: Vec<Source>,
    selected: usize,
    query: String,
    results: Option<(String, u32, Results)>,
    book: Option<(Manga, Vec<RemoteChapter>)>,
    packages: Option<Vec<Extension>>,
    repositories: repository::View,
    confirm: Option<Change>,
}
enum Change {
    Install(PathBuf),
    Remove(Extension),
    Repository(Box<repository::Edit>),
}
enum Action {
    Setup(Option<PathBuf>),
    Start,
    Connect,
    Packages,
    Repositories,
    Refresh,
    Change(Change),
    Search(String, u32),
    Chapters(Manga),
    Read(Manga, RemoteChapter),
}
pub(super) enum Response {
    Prepared,
    Connected(Client, Vec<Source>),
    Sources(Vec<Source>, &'static str),
    Packages(Vec<Extension>),
    Repositories(
        mihon_desktop::suwayomi::repository::Catalog,
        Option<&'static str>,
    ),
    Results(String, u32, Results),
    Chapters(Manga, Vec<RemoteChapter>),
    Open(u64),
}
impl AppState {
    fn extension_job(
        &mut self,
        ctx: &Context,
        job: impl FnOnce(Store, Progress) -> Result<Response> + Send + 'static,
    ) {
        let progress = Progress::default();
        self.extensions.progress = Some(progress.clone());
        self.launch(ctx, move |store| {
            Ok(Completed::Extensions(Box::new(job(store, progress)?)))
        });
    }
    fn start_local(&mut self, ctx: &Context) {
        match Local::start(&self.home) {
            Ok(local) => {
                let client = local.client.clone();
                self.extensions.local = Some(local);
                self.extension_job(ctx, move |_, progress| {
                    let list = client.wait_ready(&progress)?;
                    Ok(Response::Connected(client, list))
                });
            }
            Err(e) => self.notify(format!("{e:#}")),
        }
    }
    pub(super) fn receive_extension(&mut self, ctx: &Context, response: Response) {
        let ext = &mut self.extensions;
        match response {
            Response::Prepared => self.start_local(ctx),
            Response::Connected(client, sources) => {
                ext.client = Some(client);
                ext.password.clear();
                ext.sources = sources;
            }
            Response::Sources(sources, message) => {
                ext.sources = sources;
                ext.selected = 0;
                ext.book = None;
                ext.results = None;
                ext.packages = None;
                ext.repositories = repository::View::default();
                self.notify(message);
            }
            Response::Repositories(catalog, message) => {
                ext.repositories.receive(catalog, message.is_some());
                if let Some(message) = message {
                    self.notify(message);
                }
            }
            Response::Packages(items) => ext.packages = Some(items),
            Response::Results(q, page, list) => ext.results = Some((q, page, list)),
            Response::Chapters(book, list) => ext.book = Some((book, list)),
            Response::Open(id) => {
                self.refresh();
                self.images = Cache::new(ctx);
                let data = self.data.clone();
                if self.tab == Tab::Extensions && self.reader.is_none() {
                    for s in &data.series {
                        if let Some(ch) = s.chapters.iter().find(|c| c.id == id) {
                            self.open_chapter(s, ch);
                            self.detail = None;
                            return;
                        }
                    }
                }
                self.notify("Bab tersimpan di pustaka.");
            }
        }
    }

    pub(super) fn show_extensions(&mut self, ui: &mut Ui) {
        let mut disconnect = false;
        ui.horizontal(|ui| {
            ui.heading("Ekstensi Android");
            if self.extensions.client.is_some() {
                let local = self.extensions.local.is_some();
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    disconnect = ui
                        .add_enabled(
                            self.work.is_none(),
                            Button::new(if local { "Hentikan" } else { "Putuskan" }),
                        )
                        .clicked();
                    let label = if local {
                        "Suwayomi lokal"
                    } else {
                        &self.extensions.address
                    };
                    short(ui, label, 14., accent(ui));
                });
            }
        });
        if disconnect {
            self.extensions = State::default();
            return;
        }
        let action = ui
            .add_enabled_ui(self.work.is_none(), |ui| {
                if self.extensions.client.is_none() {
                    self.extensions.setup(ui, runtime::installed(&self.home))
                } else {
                    self.extensions.browse(ui)
                }
            })
            .inner;
        let Some(action) = action else { return };
        let ctx = ui.ctx();
        match action {
            Action::Setup(file) => {
                let home = self.home.clone();
                self.extension_job(ctx, move |_, progress| {
                    if let Some(file) = file {
                        runtime::install_archive(&home, &file, &progress)?;
                    } else {
                        runtime::install(&home, &progress)?;
                    }
                    Ok(Response::Prepared)
                });
            }
            Action::Start => self.start_local(ctx),
            Action::Connect => {
                let ext = &mut self.extensions;
                let api = Client::new(&ext.address, ext.user.trim(), &ext.password);
                self.extension_job(ctx, move |_, _| {
                    let client = api?;
                    let list = client.sources()?;
                    Ok(Response::Connected(client, list))
                });
            }
            request => {
                let Some(client) = self.extensions.client.clone() else {
                    return;
                };
                let source = self
                    .extensions
                    .sources
                    .get(self.extensions.selected)
                    .map(|s| s.id.clone());
                self.extension_job(ctx, move |store, progress| {
                    Ok(match request {
                        Action::Repositories => {
                            Response::Repositories(client.repositories()?, None)
                        }
                        Action::Packages => Response::Packages(client.installed_extensions()?),
                        Action::Change(change) => {
                            let message = match change {
                                Change::Repository(edit) => return edit.execute(&client),
                                Change::Install(file) => {
                                    client.install_apk(&file)?;
                                    "APK terpasang. Pilih sumber untuk mulai membaca."
                                }
                                Change::Remove(extension) => {
                                    client.uninstall(&extension.pkg_name)?;
                                    "Ekstensi dilepas. Bab lokal tetap tersimpan."
                                }
                            };
                            Response::Sources(
                                client
                                    .sources()
                                    .context("Operasi selesai. Muat ulang daftar sumber")?,
                                message,
                            )
                        }
                        Action::Refresh => {
                            Response::Sources(client.sources()?, "Daftar sumber diperbarui.")
                        }
                        Action::Search(q, page) => {
                            let list = client.search(&source.context("Pilih sumber")?, &q, page)?;
                            Response::Results(q, page, list)
                        }
                        Action::Chapters(book) => {
                            let list = client.chapters(book.id)?;
                            Response::Chapters(book, list)
                        }
                        Action::Read(book, chapter) => {
                            Response::Open(client.download(&store, &book, &chapter, &progress)?)
                        }
                        _ => unreachable!(),
                    })
                });
            }
        }
    }
}

impl State {
    pub(super) fn select_apk(&mut self, file: PathBuf) {
        self.confirm = Some(Change::Install(file));
    }

    fn setup(&mut self, ui: &mut Ui, installed: bool) -> Option<Action> {
        let mut action = None;
        note(
            ui,
            "Gunakan ekstensi Mihon dan Tachiyomi melalui Suwayomi. Bab yang diunduh bisa dibaca offline.",
        );
        ScrollArea::vertical().id_salt("setup").show(ui,|ui|{
            if let Some(Change::Install(path))=&self.confirm{
                let mut cancel=false;
                ui.horizontal(|ui|{
                    cancel=ui.button("Batal").clicked();
                    short(ui,&format!("Hubungkan server untuk memasang {}",path.file_name().unwrap_or_default().to_string_lossy()),14.,accent(ui));
                });
                if cancel{self.confirm=None;}
            }
            card(ui).show(ui,|ui|{
                ui.set_width(ui.available_width());
                ui.label(RichText::new("Di komputer ini").strong().size(18.));
                if installed{
                    note(ui,"Suwayomi 2.4.2373 siap. Server lokal berhenti saat aplikasi ditutup.");
                    if ui.add(primary("Mulai lokal")).clicked(){action=Some(Action::Start);}
                }else{
                    note(ui,"Unduh Suwayomi 2.4.2373 dan Java sekali dari GitHub (sekitar 330 MB). Server hanya menerima koneksi lokal.");
                    ui.horizontal_wrapped(|ui|{
                        if ui.add(primary("Unduh dan mulai")).clicked(){action=Some(Action::Setup(None));}
                        if ui.button("Pilih arsip resmi…").clicked()
                            && let Some(file)=rfd::FileDialog::new().add_filter("Suwayomi", &["gz","zip"]).pick_file(){
                            action=Some(Action::Setup(Some(file)));
                        }
                    });
                }
            });
            card(ui).show(ui,|ui|{
                ui.set_width(ui.available_width());
                ui.visuals_mut().extreme_bg_color=ui.visuals().panel_fill;
                ui.label(RichText::new("Server Suwayomi sendiri").strong().size(18.));
                if ui.add(TextEdit::singleline(&mut self.address).hint_text("http://127.0.0.1:4567").desired_width(f32::INFINITY)).changed(){
                    self.user.clear();self.password.clear();
                }
                ui.horizontal_wrapped(|ui|{
                    ui.add(TextEdit::singleline(&mut self.user).hint_text("Pengguna (opsional)").desired_width(160.));
                    ui.add(TextEdit::singleline(&mut self.password).password(true).hint_text("Kata sandi").desired_width(155.));
                    if ui.add_enabled(!self.address.trim().is_empty(),Button::new("Hubungkan")).clicked(){
                        action=Some(Action::Connect);
                    }
                });
                note(ui,"Gunakan HTTPS atau HTTP di localhost. Login Basic hanya berlaku selama sesi ini.");
            });
            note(ui,"Setelah terhubung, buka Repositori atau pasang APK dari berkas.");
        });
        action
    }
    fn browse(&mut self, ui: &mut Ui) -> Option<Action> {
        let mut action = None;
        let local = self.local.is_some();
        let server = if local {
            "Suwayomi lokal"
        } else {
            self.address.as_str()
        };
        if let Some(change) = &self.confirm {
            let mut cancel = false;
            let mut apply = false;
            ScrollArea::vertical().id_salt("confirm-extension").show(ui, |ui| {
                card(ui).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    let label = match change {
                        Change::Repository(edit) => edit.confirm(ui, server),
                        Change::Install(path) => {
                            ui.strong("Pasang ekstensi Android?");
                            ui.label(path.to_string_lossy());
                            note(ui, format!("APK dikirim ke {server} dan dapat menjalankan kode dengan izin server."));
                            note(ui, "Pasang hanya berkas dari penerbit yang kamu percaya.");
                            "Percaya dan pasang"
                        }
                        Change::Remove(ext) => {
                            ui.strong(format!("Lepas {} dari {server}?", ext.name));
                            ui.label(&ext.pkg_name);
                            note(ui, "Semua pengguna server kehilangan akses ke ekstensi ini.");
                            note(ui, "Unduhan desktop tetap ada.");
                            "Lepas ekstensi"
                        }
                    };
                    ui.horizontal(|ui| {
                        cancel = ui.button("Batal").clicked();
                        apply = ui.add(primary(label)).clicked();
                    });
                });
            });
            if cancel {
                self.confirm = None;
            }
            if apply {
                return self.confirm.take().map(Action::Change);
            }
            return action;
        }
        if self.repositories.catalog.is_some() {
            return self.repositories.show(ui, &mut self.confirm);
        }
        if let Some(packages) = &self.packages {
            let mut back = false;
            ui.horizontal(|ui| {
                back = ui.button("‹  Kembali").clicked();
                ui.strong(format!("{} ekstensi terpasang", packages.len()));
            });
            ScrollArea::vertical().id_salt("installed").show(ui, |ui| {
                for ext in packages {
                    if row(
                        ui,
                        &format!("{}  ·  {}", ext.name, ext.version_name),
                        "Lepas",
                    )
                    .on_hover_text(&ext.pkg_name)
                    .clicked()
                    {
                        self.confirm = Some(Change::Remove(ext.clone()));
                    }
                }
            });
            if back {
                self.packages = None;
            }
            return action;
        }
        if let Some((book, chapters)) = &self.book {
            let mut back = false;
            ui.horizontal(|ui| {
                back = ui.button("‹  Hasil").clicked();
                short(ui, &book.title, 18., ui.visuals().text_color());
            });
            note(
                ui,
                format!(
                    "{} bab  ·  Unduhan masuk ke pustaka secara otomatis.",
                    chapters.len()
                ),
            );
            ScrollArea::vertical()
                .id_salt(("chapters", book.id))
                .show_rows(ui, 36., chapters.len(), |ui, range| {
                    for index in range {
                        let chapter = &chapters[index];
                        if row(ui, &chapter.name, "Unduh & baca").clicked() {
                            action = Some(Action::Read(book.clone(), chapter.clone()));
                        }
                    }
                });
            if back {
                self.book = None;
            }
            return action;
        }
        ui.horizontal_wrapped(|ui| {
            if ui.add(primary("Pasang APK…")).clicked()
                && let Some(path) = rfd::FileDialog::new()
                    .add_filter("Ekstensi Android", &["apk"])
                    .pick_file()
            {
                self.select_apk(path);
            }
            if ui.button("Repositori").clicked() {
                action = Some(Action::Repositories);
            }
            if ui.button("Terpasang").clicked() {
                action = Some(Action::Packages);
            }
            if ui.button("Muat ulang").clicked() {
                action = Some(Action::Refresh);
            }
        });
        if self.sources.iter().all(|s| s.id == "0") {
            note(
                ui,
                "Belum ada sumber dari ekstensi. Tambahkan repositori atau pasang APK.",
            );
        }
        if self.sources.is_empty() {
            return action;
        }
        let before = self.selected;
        ui.horizontal_wrapped(|ui| {
            ComboBox::from_id_salt("extension-source")
                .width(198.)
                .truncate()
                .selected_text(source_label(&self.sources[before]))
                .show_ui(ui, |ui| {
                    for (i, source) in self.sources.iter().enumerate() {
                        ui.selectable_value(&mut self.selected, i, source_label(source));
                    }
                });
            if self.selected != before {
                self.results = None;
            }
            let field = ui.add(
                TextEdit::singleline(&mut self.query)
                    .desired_width((ui.available_width() - 125.).max(130.))
                    .hint_text("Cari judul…"),
            );
            if ui
                .button(if self.query.trim().is_empty() {
                    "Populer"
                } else {
                    "Cari"
                })
                .clicked()
                || (field.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)))
            {
                action = Some(Action::Search(self.query.clone(), 1));
            }
        });
        if let Some((q, page, results)) = &self.results {
            ui.horizontal_wrapped(|ui| {
                if ui.add_enabled(*page > 1, Button::new("‹")).clicked() {
                    action = Some(Action::Search(q.clone(), page - 1));
                }
                note(ui, format!("Halaman {page}"));
                if ui
                    .add_enabled(results.has_next_page, Button::new("›"))
                    .clicked()
                {
                    action = Some(Action::Search(q.clone(), page + 1));
                }
                if results.manga_list.is_empty() {
                    note(ui, "Tidak ada hasil.");
                }
            });
            ScrollArea::vertical()
                .id_salt(("source-results", self.selected, q, page))
                .show_rows(ui, 36., results.manga_list.len(), |ui, range| {
                    for i in range {
                        let book = &results.manga_list[i];
                        if row(ui, &book.title, "Daftar bab").clicked() {
                            action = Some(Action::Chapters(book.clone()));
                        }
                    }
                });
        } else {
            note(ui, "Pilih sumber dan ketik judul, atau buka Populer.");
        }
        action
    }
}
fn source_label(s: &Source) -> String {
    if s.id == "0" {
        "Folder lokal server".into()
    } else {
        format!("{} ({})", s.name, s.lang.to_uppercase())
    }
}
fn row(ui: &mut Ui, title: &str, label: &str) -> eframe::egui::Response {
    ui.allocate_ui_with_layout(
        vec2(ui.available_width(), 36.),
        Layout::right_to_left(Align::Center),
        |ui| {
            let button = ui.button(label);
            ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                short(ui, title, 15., ui.visuals().text_color());
            });
            button
        },
    )
    .inner
}
