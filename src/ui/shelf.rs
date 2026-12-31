use super::*;
use std::collections::BTreeSet;

const IMPORTS: [(&str, &str, Icon); 3] = [
    ("Open archive", "CBZ or ZIP file", Icon::File),
    ("Add series", "Image or chapter folder", Icon::Folder),
    (
        "Import collection",
        "Folder with multiple series",
        Icon::Stack,
    ),
];

fn timestamp(ms: i64) -> String {
    chrono::DateTime::from_timestamp_millis(ms)
        .map(|time| {
            time.with_timezone(&chrono::Local)
                .format("%d/%m/%Y  %H:%M")
                .to_string()
        })
        .unwrap_or_default()
}
pub(super) fn next(s: &Series) -> Option<&Chapter> {
    let local = s
        .chapters
        .iter()
        .filter(|c| c.path.is_some())
        .collect::<Vec<_>>();
    let states = local
        .iter()
        .map(|c| (c.last_read, c.read))
        .collect::<Vec<_>>();
    resume(&states).map(|idx| local[idx])
}
pub(super) fn last_local(s: &Series) -> i64 {
    s.chapters
        .iter()
        .filter(|c| c.path.is_some())
        .map(|c| c.last_read)
        .max()
        .unwrap_or(0)
}
fn last(s: &Series) -> i64 {
    s.chapters.iter().map(|c| c.last_read).max().unwrap_or(0)
}

pub(super) fn continuation<'a>(list: &[&'a Series]) -> Option<(&'a Series, &'a Chapter)> {
    let series = list
        .iter()
        .copied()
        .filter(|s| s.chapters.iter().any(|c| c.path.is_some() && !c.read))
        .max_by_key(|s| last_local(s))
        .filter(|s| last_local(s) > 0)?;
    Some((series, next(series)?))
}

impl AppState {
    fn empty(&mut self, ui: &mut Ui) {
        let width = ui.available_width();
        let (r, _) = ui.allocate_exact_size(vec2(width, 240.), Sense::hover());
        dusk(ui.painter(), r);
        let mut box_ui = ui.new_child(UiBuilder::new().max_rect(Rect::from_min_size(
            r.min + vec2(30., 39.),
            vec2((width * 0.48).min(370.), 177.),
        )));
        box_ui.label(RichText::new("HORUST").size(12.).color(CORAL).strong());
        box_ui.label(
            RichText::new("Start your collection")
                .size(31.)
                .color(PAPER)
                .strong(),
        );
        box_ui.label(
            RichText::new("Drag comics into this window or choose a reading source below.")
                .size(15.)
                .color(PAPER),
        );
        box_ui.add_space(3.);
        if box_ui.add(primary("Browse catalog")).clicked() {
            self.go(Tab::Catalog);
        }
        ui.add_space(16.);
        ui.label(RichText::new("Import from this device").size(19.).strong());
        ui.columns(3, |cols| {
            for (i, (name, desc, symbol)) in IMPORTS.iter().enumerate() {
                let ui = &mut cols[i];
                let (r, res) =
                    ui.allocate_exact_size(vec2(ui.available_width(), 128.), Sense::click());
                let p = ui.painter();
                p.rect(
                    r,
                    13,
                    surface(ui),
                    if res.hovered() {
                        Stroke::new(1_f32, CORAL)
                    } else {
                        line(ui)
                    },
                    StrokeKind::Inside,
                );
                icon(p, r.min + vec2(28., 28.), *symbol, accent(ui));
                p.text(
                    r.min + vec2(18., 56.),
                    Align2::LEFT_TOP,
                    *name,
                    FontId::proportional(17.),
                    ui.visuals().text_color(),
                );
                p.text(
                    r.min + vec2(18., 85.),
                    Align2::LEFT_TOP,
                    *desc,
                    FontId::proportional(if r.width() < 210. { 12. } else { 14. }),
                    dim(ui),
                );
                if !self.is_importing() && res.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                    self.pick(ui.ctx(), i);
                }
            }
        });
    }

    pub(super) fn shelf(&mut self, ui: &mut Ui, data: &Library) {
        ui.horizontal(|ui| {
            ui.label(
                RichText::new(TABS.iter().find(|t| t.0 == self.tab).unwrap().1)
                    .size(27.)
                    .strong(),
            );
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.add_enabled_ui(!self.is_importing(), |ui| {
                    ui.menu_button(RichText::new("+  Add").strong().color(accent(ui)), |ui| {
                        for (i, (name, _, _)) in IMPORTS.iter().enumerate() {
                            if ui.button(*name).clicked() {
                                ui.close_menu();
                                self.pick(ui.ctx(), i);
                            }
                        }
                    });
                });
                if !self.search.is_empty() && ui.small_button("×").clicked() {
                    self.search.clear();
                }
                let res = ui.add(
                    TextEdit::singleline(&mut self.search)
                        .desired_width(196.)
                        .margin(Margin::symmetric(12, 9))
                        .hint_text("Search title or author"),
                );
                if ui.input(|i| i.modifiers.command && i.key_pressed(Key::F)) {
                    res.request_focus();
                }
            });
        });
        ui.add_space(12.);
        if data.series.is_empty() && self.tab == Tab::Shelf {
            self.empty(ui);
            return;
        }
        let query = self.search.to_lowercase();
        let mut list = data
            .series
            .iter()
            .filter(|s| {
                (self.tab != Tab::Favorite || s.favorite)
                    && (s.title.to_lowercase().contains(&query)
                        || s.author.to_lowercase().contains(&query))
            })
            .collect::<Vec<_>>();
        if matches!(self.tab, Tab::History | Tab::Updates) {
            let history = self.tab == Tab::History;
            let mut rows = list
                .into_iter()
                .flat_map(|s| s.chapters.iter().map(move |c| (s, c)))
                .filter(|(_, c)| !history || c.last_read > 0)
                .collect::<Vec<_>>();
            rows.sort_by_key(|(_, c)| {
                std::cmp::Reverse(if history { c.last_read } else { c.added })
            });
            if rows.is_empty() {
                note(
                    ui,
                    if history {
                        "No chapters read yet."
                    } else {
                        "No matching chapters."
                    },
                );
            }
            ScrollArea::vertical()
                .id_salt(self.tab)
                .show_rows(ui, 60., rows.len(), |ui, range| {
                    for i in range {
                        let (s, c) = rows[i];
                        let (rect, res) =
                            ui.allocate_exact_size(vec2(ui.available_width(), 60.), Sense::click());
                        let p = ui.painter();
                        p.rect_filled(
                            rect,
                            8,
                            if res.hovered() {
                                ui.visuals().widgets.inactive.weak_bg_fill
                            } else {
                                surface(ui)
                            },
                        );
                        let left = rect.left_top() + vec2(16., 8.);
                        let p = p.with_clip_rect(
                            Rect::from_min_max(rect.min, rect.max - vec2(174., 0.))
                                .intersect(ui.clip_rect()),
                        );
                        p.text(
                            left,
                            Align2::LEFT_TOP,
                            &s.title,
                            FontId::proportional(16.),
                            ui.visuals().text_color(),
                        );
                        let meta = if c.path.is_some() {
                            format!("{}    •    {} / {} pages", c.name, c.page, c.pages)
                        } else {
                            format!("{}    •    Not downloaded", c.name)
                        };
                        p.text(
                            left + vec2(0., 24.),
                            Align2::LEFT_TOP,
                            meta,
                            FontId::proportional(13.),
                            dim(ui),
                        );
                        ui.painter().text(
                            rect.right_center() - vec2(15., 0.),
                            Align2::RIGHT_CENTER,
                            timestamp(if history { c.last_read } else { c.added }),
                            FontId::proportional(13.),
                            dim(ui),
                        );
                        if res.on_hover_cursor(CursorIcon::PointingHand).clicked()
                            && !self.is_importing()
                        {
                            self.open_chapter(s, c);
                        }
                    }
                });
            return;
        }
        let categories = data
            .categories
            .iter()
            .map(|c| c.name.as_str())
            .collect::<BTreeSet<_>>();
        if !categories.contains(self.category.as_str()) {
            self.category.clear();
        }
        ui.horizontal(|ui| {
            for (n, name) in ["All", "Unfinished", "Finished"].iter().enumerate() {
                ui.selectable_value(&mut self.filter, n, *name);
            }
            if !categories.is_empty() {
                ComboBox::from_id_salt("category")
                    .width(140.)
                    .selected_text(if self.category.is_empty() {
                        "Category"
                    } else {
                        &self.category
                    })
                    .show_ui(ui, |ui| {
                        ui.selectable_value(&mut self.category, String::new(), "All categories");
                        for cat in categories {
                            ui.selectable_value(&mut self.category, cat.to_owned(), cat);
                        }
                    });
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui
                    .button(if self.prefs.newest {
                        "Last read"
                    } else {
                        "Title A–Z"
                    })
                    .on_hover_text("Change sorting")
                    .clicked()
                {
                    self.prefs.newest = !self.prefs.newest;
                    self.save();
                }
            });
        });
        list.retain(|s| {
            let done = s.chapters.iter().all(|c| c.read);
            (self.category.is_empty() || data.category_names(s).contains(&self.category.as_str()))
                && (self.filter == 0 || (self.filter == 2) == done)
        });
        list.sort_by_cached_key(|s| s.title.to_lowercase());
        if self.prefs.newest {
            list.sort_by_key(|s| std::cmp::Reverse(last(s)));
        }
        ui.add_space(6.);
        ScrollArea::vertical()
            .id_salt((self.tab, self.filter, &self.search, &self.category))
            .auto_shrink([false, false])
            .show(ui, |ui| {
                if list.is_empty() {
                    note(
                        ui,
                        if self.tab == Tab::Favorite {
                            "No matching favorites. Choose Favorite on the series details."
                        } else {
                            "No matching series."
                        },
                    );
                    return;
                }
                if self.search.is_empty()
                    && self.filter == 0
                    && let Some((s, c)) = continuation(&list)
                {
                    card(ui).show(ui, |ui| {
                        ui.horizontal(|ui| {
                            let (r, _) = ui.allocate_exact_size(vec2(62., 82.), Sense::hover());
                            self.draw_cover(ui, s, r);
                            ui.vertical(|ui| {
                                ui.set_width(ui.available_width() - 145.);
                                ui.label(
                                    RichText::new("CONTINUE READING")
                                        .size(11.)
                                        .color(accent(ui))
                                        .strong(),
                                );
                                short(ui, &s.title, 19., ui.visuals().text_color());
                                short(
                                    ui,
                                    &format!(
                                        "{}   •   Page {} of {}",
                                        c.name,
                                        c.page.max(1),
                                        c.pages
                                    ),
                                    13.,
                                    dim(ui),
                                );
                            });
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if ui
                                    .add_enabled(!self.is_importing(), primary("Continue"))
                                    .clicked()
                                {
                                    self.open_chapter(s, c);
                                }
                            });
                        });
                    });
                    ui.add_space(10.);
                }
                note(ui, format!("{} series", list.len()));
                let cols = ((ui.available_width() + 18.) / 171.).floor().max(2.) as usize;
                let w = (ui.available_width() - 18. * (cols - 1) as f32) / cols as f32;
                let h = w * 1.38;
                for row in list.chunks(cols) {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 18.;
                        for &s in row {
                            let (r, res) = ui.allocate_exact_size(vec2(w, h + 62.), Sense::click());
                            if !ui.is_rect_visible(r) {
                                continue;
                            }
                            let cover = Rect::from_min_size(r.min, vec2(w, h));
                            self.draw_cover(ui, s, cover);
                            if res.hovered() {
                                ui.painter().rect_stroke(
                                    cover,
                                    9,
                                    Stroke::new(2_f32, CORAL),
                                    StrokeKind::Inside,
                                );
                            }
                            let unread = s.chapters.iter().filter(|c| !c.read).count();
                            if unread > 0 {
                                let badge = Rect::from_min_size(
                                    cover.min + vec2(8., 8.),
                                    vec2(32. + (unread.ilog10() as f32 * 4.), 24.),
                                );
                                ui.painter().rect_filled(badge, 7, CORAL);
                                ui.painter().text(
                                    badge.center(),
                                    Align2::CENTER_CENTER,
                                    unread.to_string(),
                                    FontId::proportional(13.),
                                    INK,
                                );
                            }
                            let p = ui.painter().with_clip_rect(r.intersect(ui.clip_rect()));
                            p.text(
                                cover.left_bottom() + vec2(0., 8.),
                                Align2::LEFT_TOP,
                                &s.title,
                                FontId::proportional(16.),
                                ui.visuals().text_color(),
                            );
                            let first = data.category_names(s).into_iter().next();
                            let sub = if let Some(category) = first {
                                format!("{} chapters  •  {category}", s.chapters.len())
                            } else {
                                format!("{} chapters", s.chapters.len())
                            };
                            p.text(
                                cover.left_bottom() + vec2(0., 31.),
                                Align2::LEFT_TOP,
                                sub,
                                FontId::proportional(13.),
                                dim(ui),
                            );
                            if res
                                .on_hover_cursor(CursorIcon::PointingHand)
                                .on_hover_text(format!("{} • {unread} unread chapters", s.title))
                                .clicked()
                            {
                                self.details(s);
                            }
                        }
                    });
                }
            });
    }

    fn draw_cover(&mut self, ui: &mut Ui, s: &Series, rect: Rect) {
        ui.painter().rect_filled(rect, 9, surface(ui));
        match self.images.cover(s) {
            Some(Ok(tex)) => {
                let aspect = tex.aspect_ratio() / rect.aspect_ratio();
                let uv = Rect::from_center_size(
                    pos2(0.5, 0.5),
                    vec2((1. / aspect).min(1.), aspect.min(1.)),
                );
                Image::new(&tex).uv(uv).corner_radius(9).paint_at(ui, rect);
            }
            Some(Err(_)) => icon(ui.painter(), rect.center(), Icon::Books, dim(ui)),
            None => {
                Spinner::new()
                    .paint_at(ui, Rect::from_center_size(rect.center(), Vec2::splat(22.)));
            }
        }
    }

    pub(super) fn show_detail(&mut self, ui: &mut Ui, s: &Series) {
        let ready = !self.is_importing();
        ui.horizontal(|ui| {
            if ui.button("‹  Back").clicked() || ui.input(|i| i.key_pressed(Key::Escape)) {
                self.detail = None;
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if self.confirm {
                    if ui.button("Cancel").clicked() {
                        self.confirm = false;
                    }
                    if ui
                        .add_enabled(ready, Button::new("Remove from library"))
                        .on_hover_text("Original files are kept")
                        .clicked()
                    {
                        self.change(self.store.remove(s.id));
                        self.detail = None;
                    }
                } else if ui.add_enabled(ready, Button::new("Remove…")).clicked() {
                    self.confirm = true;
                }
                if ui
                    .add_enabled(ready, Button::new("Favorite").selected(s.favorite))
                    .clicked()
                {
                    self.change(self.store.set_favorite(s.id, !s.favorite));
                }
            });
        });
        ui.add_space(8.);
        ui.horizontal_top(|ui| {
            let (r, _) = ui.allocate_exact_size(vec2(140., 196.), Sense::hover());
            self.draw_cover(ui, s, r);
            ui.add_space(10.);
            ui.vertical(|ui| {
                short(ui, &s.title, 25., ui.visuals().text_color());
                short(
                    ui,
                    if s.author.is_empty() {
                        "Local collection"
                    } else {
                        &s.author
                    },
                    14.,
                    dim(ui),
                );
                if !s.description.is_empty() {
                    short(ui, &s.description, 14., dim(ui));
                }
                let data = self.data.clone();
                ui.horizontal_wrapped(|ui| {
                    for category in &data.categories {
                        let assigned = s.categories.contains(&category.id);
                        if ui
                            .add_enabled(ready, Button::new(&category.name).selected(assigned))
                            .clicked()
                        {
                            let result = if assigned {
                                self.store.remove_category(s.id, category.id)
                            } else {
                                self.store.add_category(s.id, &category.name).map(|_| ())
                            };
                            self.change(result);
                        }
                    }
                });
                ui.horizontal(|ui| {
                    let response = ui.add_enabled(
                        ready,
                        TextEdit::singleline(&mut self.edit)
                            .hint_text("Add category")
                            .desired_width(180.),
                    );
                    let entered = response.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
                    let clicked = ui.add_enabled(ready, Button::new("Add")).clicked();
                    if ready && (entered || clicked) {
                        let name = self.edit.trim().to_string();
                        if !name.is_empty() {
                            match self.store.add_category(s.id, &name) {
                                Ok(_) => {
                                    self.edit.clear();
                                    self.refresh();
                                }
                                Err(e) => self.notify(format!("{e:#}")),
                            }
                        }
                    }
                });
                if let Some(c) = next(s)
                    && ui
                        .add_enabled(
                            ready,
                            primary(if last_local(s) > 0 {
                                "Continue reading"
                            } else {
                                "Start reading"
                            }),
                        )
                        .clicked()
                {
                    self.open_chapter(s, c);
                }
                if let Some(path) = &s.path {
                    short(ui, &path.to_string_lossy(), 12., dim(ui));
                } else if !s.source_name.is_empty() {
                    short(ui, &s.source_name, 12., dim(ui));
                }
            });
        });
        ui.add_space(12.);
        ui.horizontal(|ui| {
            ui.label(
                RichText::new(format!("{} chapters", s.chapters.len()))
                    .size(20.)
                    .strong(),
            );
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.checkbox(&mut self.marked, "Bookmarked only");
                if ui
                    .add_enabled(
                        ready && s.chapters.iter().any(|c| c.path.is_some()),
                        Button::new("Send to Kindle"),
                    )
                    .clicked()
                {
                    self.go(Tab::Kindle);
                    self.kindle.select(s);
                }
            });
        });
        let chapters = s
            .chapters
            .iter()
            .filter(|c| !self.marked || c.bookmark)
            .collect::<Vec<_>>();
        if chapters.is_empty() {
            note(ui, "No bookmarked chapters yet.");
        }
        ScrollArea::vertical()
            .id_salt(("chapters", s.id, self.marked))
            .show_rows(ui, 42., chapters.len(), |ui, range| {
                for c in &chapters[range] {
                    ui.push_id(c.id, |ui| {
                        ui.horizontal(|ui| {
                            let width = ui.available_width();
                            let open = ui
                                .add_enabled_ui(ready, |ui| {
                                    ui.add_sized(
                                        [width - 316., 42.],
                                        Button::new(&c.name).truncate().frame(false),
                                    )
                                })
                                .inner
                                .on_hover_text(&c.name);
                            if open.clicked() {
                                self.open_chapter(s, c);
                            }
                            ui.allocate_ui(vec2(92., 42.), |ui| {
                                if c.path.is_none() {
                                    note(ui, "Not downloaded");
                                } else {
                                    note(ui, format!("{} / {} pages", c.page, c.pages));
                                }
                            });
                            let toggle = ui
                                .add_enabled_ui(ready, |ui| {
                                    ui.add_sized(
                                        [92., 38.],
                                        Button::new(if c.read { "Finished" } else { "Not yet" })
                                            .selected(c.read),
                                    )
                                })
                                .inner
                                .on_hover_text(if c.read {
                                    "Reset progress"
                                } else {
                                    "Mark as finished"
                                });
                            if toggle.clicked() {
                                self.change(self.store.set_read(c.id, !c.read));
                            }
                            if ui
                                .add_enabled_ui(ready, |ui| {
                                    ui.add_sized(
                                        [94., 38.],
                                        Button::new("Bookmark").selected(c.bookmark),
                                    )
                                })
                                .inner
                                .clicked()
                            {
                                self.change(self.store.set_bookmark(c.id, !c.bookmark));
                            }
                        });
                    });
                }
            });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resume_skips_newer_completed_series() {
        let series = |last_read, read| Series {
            chapters: vec![Chapter {
                last_read,
                read,
                path: Some(PathBuf::from("local")),
                ..Default::default()
            }],
            ..Default::default()
        };
        let older = series(10, false);
        let done = series(20, true);
        let unopened = series(0, false);
        assert_eq!(
            continuation(&[&older, &done, &unopened])
                .unwrap()
                .1
                .last_read,
            10
        );
        assert!(continuation(&[&done, &unopened]).is_none());
    }
}
