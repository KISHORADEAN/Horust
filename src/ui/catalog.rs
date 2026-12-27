use super::*;

impl AppState {
    fn request_feed(&mut self, ctx: &Context, url: String) {
        let user = self.catalog.user.clone();
        let pw = self.catalog.password.clone();
        self.launch(ctx, move |_| {
            let auth = (!user.is_empty()).then_some((user.as_str(), pw.as_str()));
            let entries = opds::fetch(&url, auth)?;
            Ok(Completed::Catalog(url, entries))
        });
    }

    pub(super) fn show_catalog(&mut self, ui: &mut Ui) {
        ui.heading("Katalog");
        note(
            ui,
            "Hubungkan server OPDS 1.2 untuk mengunduh komik CBZ dan ZIP ke pustaka.",
        );
        ui.add_space(6.);
        let enabled = self.work.is_none();
        if self.catalog.stack.is_empty() {
            card(ui).show(ui,|ui|{
                ui.set_width(ui.available_width());
                ui.add_enabled_ui(enabled,|ui|{
                    ui.label("Alamat katalog OPDS");
                    if ui.add(TextEdit::singleline(&mut self.catalog.url).hint_text("https://server.example/opds/v1.2/catalog").desired_width(f32::INFINITY)).changed(){
                        self.catalog.user.clear();self.catalog.password.clear();
                    }
                    ui.horizontal(|ui|{
                        ui.add(TextEdit::singleline(&mut self.catalog.user).desired_width(170.).hint_text("Pengguna (opsional)"));
                        ui.add(TextEdit::singleline(&mut self.catalog.password).desired_width(170.).password(true).hint_text("Kata sandi"));
                        if ui.add(primary("Hubungkan")).clicked(){self.request_feed(ui.ctx(),self.catalog.url.trim().to_string());}
                    });
                });
                note(ui,"Login memerlukan HTTPS atau localhost. Kredensial hanya disimpan selama sesi ini.");
            });
            return;
        }
        let mut selected = None;
        ui.add_enabled_ui(enabled, |ui| {
            ui.horizontal(|ui| {
                if ui
                    .add_enabled(self.catalog.stack.len() > 1, Button::new("‹  Kembali"))
                    .clicked()
                {
                    let len = self.catalog.stack.len();
                    let url = self.catalog.stack[len - 2].clone();
                    self.catalog.stack.truncate(len - 2);
                    self.catalog.entries.clear();
                    self.request_feed(ui.ctx(), url);
                }
                if ui.button("Putuskan").clicked() {
                    self.catalog = Catalog::default();
                }
                ui.add(
                    TextEdit::singleline(&mut self.catalog.filter).hint_text("Cari di halaman ini"),
                );
            });
            let filter = self.catalog.filter.to_lowercase();
            if self.catalog.entries.is_empty() {
                note(ui, "Tidak ada tautan subkatalog atau arsip yang didukung.");
            }
            ScrollArea::vertical()
                .id_salt(("feed", self.catalog.stack.last()))
                .show(ui, |ui| {
                    for entry in &self.catalog.entries {
                        if !entry.title.to_lowercase().contains(&filter) {
                            continue;
                        }
                        ui.horizontal(|ui| {
                            ui.allocate_ui(vec2(ui.available_width() - 134., 40.), |ui| {
                                short(ui, &entry.title, 15., ui.visuals().text_color());
                            });
                            if ui
                                .add_sized(
                                    [110., 34.],
                                    Button::new(if entry.download { "Unduh" } else { "Buka" }),
                                )
                                .clicked()
                            {
                                selected = Some(entry.clone());
                            }
                        });
                    }
                });
        });
        if let Some(entry) = selected {
            if entry.download {
                let dir = self.home.join("downloads");
                let user = self.catalog.user.clone();
                let pw = self.catalog.password.clone();
                self.launch(ui.ctx(), move |store| {
                    let auth = (!user.is_empty()).then_some((user.as_str(), pw.as_str()));
                    let path = opds::download(&entry, auth, &dir)?;
                    Ok(Completed::Library(
                        store.import(&path).context("Gagal mengimpor unduhan")?,
                    ))
                });
            } else {
                self.request_feed(ui.ctx(), entry.url);
            }
        }
    }

    pub(super) fn settings(&mut self, ui: &mut Ui) {
        ui.heading("Pengaturan");
        ui.add_space(8.);
        ScrollArea::vertical().show(ui,|ui|{
            self.backup_panel(ui);
            ui.add_space(8.);
            card(ui).show(ui,|ui|{
                ui.set_width(ui.available_width());
                ui.label(RichText::new("Tampilan dan pembaca").size(18.).strong());
                if ui.checkbox(&mut self.prefs.light,"Tema terang").changed(){theme(ui.ctx(),!self.prefs.light);self.save();}
                let old=self.prefs.mode;
                ui.horizontal(|ui|{reader::modes(ui,&mut self.prefs.mode);});
                if old!=self.prefs.mode{self.save();}
                if ui.checkbox(&mut self.prefs.fit_width,"Sesuaikan halaman dengan lebar jendela").changed(){self.save();}
                note(ui,"Panah untuk berpindah halaman. Spasi untuk maju. Tab atau klik tengah halaman untuk menyembunyikan kontrol.");
                note(ui,"B untuk penanda. F11 untuk layar penuh. Esc untuk kembali.");
            });
            ui.add_space(6.);
            card(ui).show(ui,|ui|{
                ui.set_width(ui.available_width());
                ui.label(RichText::new("Server MCP").size(18.).strong());
                note(ui,"Klien MCP menjalankan server lokal lewat stdio. Salin konfigurasi baca saja untuk klien yang memakai mcpServers.");
                if let Ok(exe)=std::env::current_exe(){
                    let path=exe.with_file_name(format!("horust-mcp{}",std::env::consts::EXE_SUFFIX));
                    let config = serde_json::json!({
                        "mcpServers": {"horust": {
                            "command": path,
                            "args": ["--read-only"],
                            "env": {"HORUST_HOME": self.home}
                        }}
                    });
                    if ui.button("Salin konfigurasi MCP").clicked(){
                        ui.ctx().copy_text(serde_json::to_string_pretty(&config).unwrap());
                        self.notify("Konfigurasi disalin.");
                    }
                    if !path.exists(){ui.colored_label(accent(ui),"Executable horust-mcp belum tersedia di samping aplikasi.");}
                }
                note(ui,"Hapus --read-only dari argumen untuk mengizinkan perubahan progres, penanda, favorit, dan kategori.");
            });
            ui.add_space(8.);
            ui.label("Lokasi data");
            ui.label(self.home.display().to_string());
            note(ui,"Horust adalah edisi komunitas independen. Gunakan menu Ekstensi untuk memasang APK melalui Suwayomi.");
        });
    }
}
