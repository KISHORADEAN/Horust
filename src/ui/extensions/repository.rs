use super::*;
use mihon_desktop::suwayomi::repository::{Catalog, Package, Repository, repository_index};

#[derive(Default)]
pub(super) struct View {
    pub catalog: Option<Catalog>,
    manage: bool,
    address: String,
    search: String,
    language: String,
    updates: bool,
}

pub(super) enum Edit {
    Add(String),
    Forget(Repository),
    Apply(Package),
}

impl Edit {
    pub fn confirm(&self, ui: &mut Ui, server: &str) -> &'static str {
        match self {
            Self::Add(url) => {
                ui.strong("Tambahkan repositori?");
                ui.label(url);
                note(
                    ui,
                    format!(
                        "{server} akan menyimpan alamat ini dan mengambil daftar ekstensi. Pilih hanya repositori yang kamu percaya."
                    ),
                );
                "Tambahkan"
            }
            Self::Forget(store) => {
                ui.strong(format!("Hapus repositori {}?", store.name));
                ui.label(&store.index_url);
                note(
                    ui,
                    format!(
                        "Daftar ini akan hilang dari {server} untuk semua pengguna. Ekstensi terpasang dan bab lokal tetap ada."
                    ),
                );
                "Hapus repositori"
            }
            Self::Apply(package) => {
                let update = package.is_installed;
                let verb = if update { "Perbarui" } else { "Pasang" };
                ui.strong(format!("{verb} {} di {server}?", package.name));
                ui.label(&package.pkg_name);
                note(
                    ui,
                    if update {
                        format!("Versi terpasang {}", package.version_name)
                    } else {
                        format!("Versi {}", package.version_name)
                    },
                );
                ui.label("Repositori");
                note(ui, package.store_index_url.as_deref().unwrap_or_default());
                ui.label("Berkas dari repositori");
                note(ui, package.artifact().unwrap_or_default());
                note(
                    ui,
                    "Kode ekstensi berjalan dengan izin server. Lanjutkan hanya jika kamu percaya penerbit dan alamat berkas ini.",
                );
                if update {
                    "Percaya dan perbarui"
                } else {
                    "Percaya dan pasang"
                }
            }
        }
    }

    pub fn execute(self, client: &Client) -> Result<Response> {
        let message = match self {
            Self::Add(address) => {
                client.add_repository(&address)?;
                "Repositori ditambahkan."
            }
            Self::Forget(store) => {
                client.remove_repository(&store.index_url)?;
                "Repositori dihapus. Ekstensi terpasang tetap ada."
            }
            Self::Apply(package) => {
                client.apply_package(&package)?;
                let message = if package.is_installed {
                    "Ekstensi diperbarui."
                } else {
                    "Ekstensi terpasang. Pilih sumber untuk mulai membaca."
                };
                return Ok(Response::Sources(
                    client
                        .sources()
                        .context("Paket terpasang. Muat ulang sumber")?,
                    message,
                ));
            }
        };
        Ok(Response::Repositories(
            client
                .repositories()
                .context("Perubahan tersimpan. Muat ulang repositori")?,
            Some(message),
        ))
    }
}

impl View {
    pub fn receive(&mut self, catalog: Catalog, changed: bool) {
        if changed {
            *self = Self::default();
        }
        if !catalog.extensions.iter().any(|p| p.lang == self.language) {
            self.language.clear();
        }
        self.catalog = Some(catalog);
    }

    pub fn show(&mut self, ui: &mut Ui, prompt: &mut Option<Change>) -> Option<Action> {
        let catalog = self.catalog.as_ref()?;
        let mut back = false;
        let mut refresh = false;
        ui.horizontal_wrapped(|ui| {
            back = ui.button("‹  Kembali").clicked();
            ui.strong(format!("{} repositori", catalog.extension_stores.len()));
            if !catalog.extension_stores.is_empty()
                && ui
                    .button(if self.manage {
                        "Daftar ekstensi"
                    } else {
                        "Kelola"
                    })
                    .clicked()
            {
                self.manage = !self.manage;
            }
            refresh = ui.button("Muat ulang").clicked();
        });
        if back {
            *self = Self::default();
            return None;
        }
        if refresh {
            return Some(Action::Repositories);
        }
        let mut edit = None;
        if self.manage || catalog.extension_stores.is_empty() {
            card(ui).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.strong("Tambah repositori");
                ui.visuals_mut().extreme_bg_color = ui.visuals().panel_fill;
                let mut hint =
                    "Gunakan URL indeks ekstensi dari penerbit yang kamu percaya.".to_owned();
                ui.horizontal(|ui| {
                    ui.add(
                        TextEdit::singleline(&mut self.address)
                            .desired_width((ui.available_width() - 126.).max(140.))
                            .hint_text("https://contoh.org/index.pb"),
                    );
                    let url = self.address.trim();
                    let target = match repository_index(url) {
                        Ok(index)
                            if catalog
                                .extension_stores
                                .iter()
                                .any(|s| s.index_url == index) =>
                        {
                            hint = "Alamat ini sudah terdaftar.".into();
                            None
                        }
                        Ok(index) => {
                            if index != url {
                                hint = format!("Indeks Keiyoushi yang akan dipakai — {index}");
                            }
                            Some(index)
                        }
                        Err(error) => {
                            if !url.is_empty() {
                                hint = error.to_string();
                            }
                            None
                        }
                    };
                    if ui
                        .add_enabled(target.is_some(), primary("Tambah"))
                        .clicked()
                        && let Some(index) = target
                    {
                        edit = Some(Edit::Add(index.into()));
                    }
                });
                note(ui, hint);
            });
            ScrollArea::vertical()
                .id_salt("repository-list")
                .show(ui, |ui| {
                    for repo in &catalog.extension_stores {
                        if row(
                            ui,
                            &format!("{}  ·  {}", repo.name, repo.index_url),
                            "Hapus",
                        )
                        .clicked()
                        {
                            edit = Some(Edit::Forget(repo.clone()));
                        }
                    }
                });
        } else {
            let langs: std::collections::BTreeSet<_> =
                catalog.extensions.iter().map(|p| p.lang.as_str()).collect();
            ui.horizontal_wrapped(|ui| {
                ui.add(
                    TextEdit::singleline(&mut self.search)
                        .desired_width((ui.available_width() - 340.).max(140.))
                        .hint_text("Cari ekstensi atau paket…"),
                );
                let label = if self.language.is_empty() {
                    "Semua bahasa".into()
                } else {
                    self.language.to_uppercase()
                };
                ComboBox::from_id_salt("extension-language")
                    .width(140.)
                    .selected_text(label)
                    .show_ui(ui, |ui| {
                        ui.selectable_value(&mut self.language, String::new(), "Semua bahasa");
                        for lang in langs {
                            ui.selectable_value(
                                &mut self.language,
                                lang.into(),
                                lang.to_uppercase(),
                            );
                        }
                    });
                ui.checkbox(&mut self.updates, "Pembaruan");
            });
            let results = filter(
                &catalog.extensions,
                &self.search,
                &self.language,
                self.updates,
            );
            if catalog.extensions.is_empty() {
                note(
                    ui,
                    "Tidak ada paket. Periksa URL dan koneksi server, lalu muat ulang.",
                );
            } else {
                note(
                    ui,
                    format!(
                        "{} ekstensi  ·  {} pembaruan tersedia",
                        results.len(),
                        catalog.extensions.iter().filter(|p| p.has_update).count()
                    ),
                );
            }
            ScrollArea::vertical()
                .id_salt(("repo-packages", &self.search, &self.language, self.updates))
                .show_rows(ui, 36., results.len(), |ui, range| {
                    for index in range {
                        let p = results[index];
                        let action = if p.is_obsolete {
                            "Usang"
                        } else if p.has_update {
                            "Perbarui"
                        } else if p.is_installed {
                            "Terpasang"
                        } else {
                            "Pasang"
                        };
                        let title = format!(
                            "{}  ·  {}  ·  {}",
                            p.name,
                            p.lang.to_uppercase(),
                            p.version_name
                        );
                        let allowed = p.can_apply();
                        let response = ui
                            .add_enabled_ui(allowed, |ui| row(ui, &title, action))
                            .inner;
                        if response.clicked() {
                            edit = Some(Edit::Apply(p.clone()));
                        }
                        response.on_hover_text(&p.pkg_name).on_disabled_hover_text(
                            if p.is_installed && !p.has_update {
                                "Sudah terpasang"
                            } else {
                                "Paket usang atau alamat unduhan tidak didukung"
                            },
                        );
                    }
                });
        }
        if let Some(edit) = edit {
            *prompt = Some(Change::Repository(Box::new(edit)));
        }
        None
    }
}

fn filter<'a>(items: &'a [Package], term: &str, lang: &str, updates: bool) -> Vec<&'a Package> {
    let term = term.trim().to_lowercase();
    items
        .iter()
        .filter(|p| {
            (!updates || p.has_update)
                && (lang.is_empty() || p.lang == lang)
                && (term.is_empty()
                    || p.name.to_lowercase().contains(&term)
                    || p.pkg_name.to_lowercase().contains(&term))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn github_page_shows_resolved_index_and_detects_duplicate() {
        let ctx = Context::default();
        let index = "https://github.com/keiyoushi/extensions/raw/repo/index.pb";
        let mut view = View {
            catalog: Some(Catalog {
                extension_stores: vec![],
                extensions: vec![],
            }),
            address: "https://github.com/keiyoushi/extensions/".into(),
            manage: true,
            ..Default::default()
        };
        let draw = |view: &mut View| {
            let output = ctx.run(RawInput::default(), |ctx| {
                CentralPanel::default().show(ctx, |ui| {
                    view.show(ui, &mut None);
                });
            });
            output
                .shapes
                .into_iter()
                .filter_map(|s| match s.shape {
                    Shape::Text(t) => Some(t.galley.text().to_owned()),
                    _ => None,
                })
                .collect::<Vec<_>>()
                .join(" ")
        };
        assert!(draw(&mut view).contains(index));
        view.catalog
            .as_mut()
            .unwrap()
            .extension_stores
            .push(Repository {
                name: "Keiyoushi".into(),
                index_url: index.into(),
            });
        assert!(draw(&mut view).contains("sudah terdaftar"));
    }

    #[test]
    fn package_filters_combine_language_text_and_update_status() {
        let sample = Package {
            name: "Uji".into(),
            pkg_name: "dev.example.indo".into(),
            lang: "id".into(),
            version_name: "1.4.1".into(),
            store_index_url: None,
            apk_url: None,
            jar_url: None,
            is_installed: true,
            has_update: true,
            is_obsolete: false,
        };
        let items = [
            Package {
                lang: "en".into(),
                ..sample.clone()
            },
            Package {
                has_update: false,
                ..sample.clone()
            },
            sample,
        ];
        assert_eq!(filter(&items, " INDO ", "id", true), vec![&items[2]]);
        assert_eq!(filter(&items, "uji", "", false).len(), 3);
        assert!(filter(&items, "Lain", "id", false).is_empty());
    }
}
