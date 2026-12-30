use super::*;
use horust::suwayomi::repository::{Catalog, Package, Repository, repository_index};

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
                ui.strong("Add repository?");
                ui.label(url);
                note(
                    ui,
                    format!(
                        "{server} will store this address and fetch the extension list. Only choose repositories you trust."
                    ),
                );
                "Add"
            }
            Self::Forget(store) => {
                ui.strong(format!("Remove repository {}?", store.name));
                ui.label(&store.index_url);
                note(
                    ui,
                    format!(
                        "This list will disappear from {server} for all users. Installed extensions and local chapters are kept."
                    ),
                );
                "Remove repository"
            }
            Self::Apply(package) => {
                let update = package.is_installed;
                let verb = if update { "Update" } else { "Install" };
                ui.strong(format!("{verb} {} on {server}?", package.name));
                ui.label(&package.pkg_name);
                note(
                    ui,
                    if update {
                        format!("Installed version {}", package.version_name)
                    } else {
                        format!("Version {}", package.version_name)
                    },
                );
                ui.label("Repository");
                note(ui, package.store_index_url.as_deref().unwrap_or_default());
                ui.label("File from repository");
                note(ui, package.artifact().unwrap_or_default());
                note(
                    ui,
                    "Extension code runs with the server's permissions. Continue only if you trust the publisher and this file address.",
                );
                if update {
                    "Trust and update"
                } else {
                    "Trust and install"
                }
            }
        }
    }

    pub fn execute(self, client: &Client) -> Result<Response> {
        let message = match self {
            Self::Add(address) => {
                client.add_repository(&address)?;
                "Repository added."
            }
            Self::Forget(store) => {
                client.remove_repository(&store.index_url)?;
                "Repository removed. Installed extensions are kept."
            }
            Self::Apply(package) => {
                client.apply_package(&package)?;
                let message = if package.is_installed {
                    "Extension updated."
                } else {
                    "Extension installed. Choose a source to start reading."
                };
                return Ok(Response::Sources(
                    client
                        .sources()
                        .context("Package installed. Reload sources")?,
                    message,
                ));
            }
        };
        Ok(Response::Repositories(
            client
                .repositories()
                .context("Changes saved. Reload repositories")?,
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
            back = ui.button("‹  Back").clicked();
            ui.strong(count_label(
                catalog.extension_stores.len(),
                "repository",
                "repositories",
            ));
            if !catalog.extension_stores.is_empty()
                && ui
                    .button(if self.manage {
                        "Extension list"
                    } else {
                        "Manage"
                    })
                    .clicked()
            {
                self.manage = !self.manage;
            }
            refresh = ui.button("Reload").clicked();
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
                ui.strong("Add repository");
                ui.visuals_mut().extreme_bg_color = ui.visuals().panel_fill;
                let mut hint = "Use an extension index URL from a publisher you trust.".to_owned();
                ui.horizontal(|ui| {
                    ui.add(
                        TextEdit::singleline(&mut self.address)
                            .desired_width((ui.available_width() - 126.).max(140.))
                            .hint_text("https://example.org/index.pb"),
                    );
                    let url = self.address.trim();
                    let target = match repository_index(url) {
                        Ok(index)
                            if catalog
                                .extension_stores
                                .iter()
                                .any(|s| s.index_url == index) =>
                        {
                            hint = "This address is already listed.".into();
                            None
                        }
                        Ok(index) => {
                            if index != url {
                                hint = format!("Keiyoushi index — {index}");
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
                    if ui.add_enabled(target.is_some(), primary("Add")).clicked()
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
                            "Remove",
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
                        .hint_text("Search extensions or packages…"),
                );
                let label = if self.language.is_empty() {
                    "All languages".into()
                } else {
                    self.language.to_uppercase()
                };
                ComboBox::from_id_salt("extension-language")
                    .width(140.)
                    .selected_text(label)
                    .show_ui(ui, |ui| {
                        ui.selectable_value(&mut self.language, String::new(), "All languages");
                        for lang in langs {
                            ui.selectable_value(
                                &mut self.language,
                                lang.into(),
                                lang.to_uppercase(),
                            );
                        }
                    });
                ui.checkbox(&mut self.updates, "Updates");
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
                    "No packages. Check the URL and server connection, then reload.",
                );
            } else {
                let updates = catalog.extensions.iter().filter(|p| p.has_update).count();
                note(
                    ui,
                    format!(
                        "{}  ·  {} available",
                        count_label(results.len(), "extension", "extensions"),
                        count_label(updates, "update", "updates")
                    ),
                );
            }
            ScrollArea::vertical()
                .id_salt(("repo-packages", &self.search, &self.language, self.updates))
                .show_rows(ui, 36., results.len(), |ui, range| {
                    for index in range {
                        let p = results[index];
                        let action = if p.is_obsolete {
                            "Obsolete"
                        } else if p.has_update {
                            "Update"
                        } else if p.is_installed {
                            "Installed"
                        } else {
                            "Install"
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
                                "Already installed"
                            } else {
                                "Obsolete package or unsupported download address"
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
        assert!(draw(&mut view).contains("already listed"));
    }

    #[test]
    fn package_filters_combine_language_text_and_update_status() {
        let sample = Package {
            name: "Test".into(),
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
        assert_eq!(filter(&items, "test", "", false).len(), 3);
        assert!(filter(&items, "Other", "id", false).is_empty());
    }
}
