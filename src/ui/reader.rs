use super::*;

const SAVE_RETRY: Duration = Duration::from_secs(2);

pub(super) struct Reader {
    series: u64,
    chapter: u64,
    page: usize,
    saved: usize,
    retry_at: f64,
    zoom: f32,
    // Distance in points from the top of the current webtoon page.
    offset: f32,
    wheel: f32,
    fullscreen: bool,
    hidden: bool,
}

impl Reader {
    fn seek(&mut self, n: usize) {
        self.page = n;
        self.offset = 0.;
        self.wheel = 0.;
    }
    fn load(&mut self, c: &Chapter) {
        self.chapter = c.id;
        self.seek(c.page.clamp(1, (c.pages as usize).max(1)));
        self.saved = 0;
        self.retry_at = 0.;
    }
}

pub(super) fn neighbor(s: &Series, index: usize, forward: bool) -> Option<usize> {
    if forward {
        (index + 1..s.chapters.len()).find(|&i| s.chapters[i].path.is_some())
    } else {
        (0..index).rev().find(|&i| s.chapters[i].path.is_some())
    }
}

impl AppState {
    pub(super) fn open_chapter(&mut self, s: &Series, c: &Chapter) {
        if self.is_importing() {
            self.notify("Impor sedang berjalan. Baca setelah selesai.");
            return;
        }
        if c.path.is_none() {
            self.notify("Bab ini belum memiliki berkas lokal.");
            return;
        }
        self.details(s);
        self.reader = Some(Reader {
            series: s.id,
            chapter: c.id,
            page: c.page.clamp(1, (c.pages as usize).max(1)),
            saved: 0,
            retry_at: 0.,
            zoom: 1.,
            offset: 0.,
            wheel: 0.,
            fullscreen: false,
            hidden: false,
        });
    }

    pub(super) fn show_reader(&mut self, ctx: &Context) {
        let mut r = self.reader.take().unwrap();
        let data = self.data.clone();
        let Some(s) = data.series.iter().find(|s| s.id == r.series) else {
            return;
        };
        let Some(index) = s.chapters.iter().position(|c| c.id == r.chapter) else {
            return;
        };
        let c = &s.chapters[index];
        let pages = (c.pages as usize).max(1);
        let prev = neighbor(s, index, false);
        let next = neighbor(s, index, true);
        r.page = r.page.clamp(1, pages);
        let mut exit = ctx.input(|i| i.key_pressed(Key::Escape));
        let mut fullscreen = ctx.input(|i| i.key_pressed(Key::F11));
        if ctx.input(|i| i.key_pressed(Key::Tab)) {
            r.hidden = !r.hidden;
        }
        let mut jump = None;
        let mut flip = None;
        let mut bookmark = ctx.input(|i| i.key_pressed(Key::B));
        if !r.hidden {
            TopBottomPanel::top("reader-title")
                .frame(
                    Frame::new()
                        .fill(ctx.style().visuals.window_fill)
                        .inner_margin(12),
                )
                .show(ctx, |ui| {
                    ui.horizontal(|ui| {
                        exit |= ui.button("‹  Kembali").clicked();
                        ui.allocate_ui(vec2((ui.available_width() - 440.).max(140.), 36.), |ui| {
                            short(
                                ui,
                                &format!("{}   /   {}", s.title, c.name),
                                16.,
                                ui.visuals().text_color(),
                            );
                        });
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            fullscreen |= ui.button("Layar penuh").on_hover_text("F11").clicked();
                            bookmark |= ui
                                .selectable_label(c.bookmark, "Penanda")
                                .on_hover_text("B")
                                .clicked();
                            let old = self.prefs.mode;
                            ComboBox::from_id_salt("reading-direction")
                                .width(145.)
                                .selected_text(mode_name(old))
                                .show_ui(ui, |ui| {
                                    modes(ui, &mut self.prefs.mode);
                                });
                            if self.prefs.mode != old {
                                r.seek(r.page);
                                r.zoom = 1.;
                                self.save();
                            }
                        });
                    });
                });
            TopBottomPanel::bottom("reader-controls")
                .frame(
                    Frame::new()
                        .fill(ctx.style().visuals.window_fill)
                        .inner_margin(12),
                )
                .show(ctx, |ui| {
                    ui.horizontal(|ui| {
                        if ui
                            .add_enabled(prev.is_some(), Button::new("Bab lalu"))
                            .clicked()
                        {
                            jump = prev;
                        }
                        if ui.button("‹").on_hover_text("Panah kiri").clicked() {
                            flip = Some(false);
                        }
                        let mut n = r.page;
                        ui.spacing_mut().slider_width =
                            (ui.available_width() - 490.).clamp(85., 440.);
                        if ui
                            .add(Slider::new(&mut n, 1..=pages).show_value(false))
                            .changed()
                        {
                            r.seek(n);
                        }
                        ui.label(format!("{} / {}", r.page, pages));
                        if ui.button("›").on_hover_text("Panah kanan").clicked() {
                            flip = Some(true);
                        }
                        if ui
                            .add_enabled(next.is_some(), Button::new("Bab berikut"))
                            .clicked()
                        {
                            jump = next;
                        }
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if ui.button("+").clicked() {
                                r.zoom = (r.zoom + 0.1).min(4.);
                            }
                            if ui
                                .button(format!("{:.0}%", r.zoom * 100.))
                                .on_hover_text("Atur ulang zoom")
                                .clicked()
                            {
                                r.zoom = 1.;
                            }
                            if ui.button("−").clicked() {
                                r.zoom = (r.zoom - 0.1).max(0.3);
                            }
                            if self.prefs.mode != Mode::Strip
                                && ui.selectable_label(self.prefs.fit_width, "Lebar").clicked()
                            {
                                self.prefs.fit_width = !self.prefs.fit_width;
                                self.save();
                            }
                        });
                    });
                });
        }
        if fullscreen || (exit && r.fullscreen) {
            r.fullscreen = !r.fullscreen;
            ctx.send_viewport_cmd(ViewportCommand::Fullscreen(r.fullscreen));
        }
        if exit {
            return;
        }
        if bookmark {
            self.change(self.store.set_bookmark(c.id, !c.bookmark));
        }
        if let Some(i) = jump {
            r.load(&s.chapters[i]);
            self.reader = Some(r);
            ctx.request_repaint();
            return;
        }
        let mode = self.prefs.mode;
        let key = |k| ctx.input(|i| i.key_pressed(k));
        if key(Key::ArrowLeft) {
            flip = Some(false);
        }
        if key(Key::ArrowRight) {
            flip = Some(true);
        }
        if key(Key::Space) || key(Key::PageDown) {
            flip = Some(mode != Mode::Rtl);
        }
        if key(Key::PageUp) {
            flip = Some(mode == Mode::Rtl);
        }
        if key(Key::Home) {
            r.seek(1);
        }
        if key(Key::End) {
            r.seek(pages);
        }
        if let Some(right) = flip {
            r.seek(turn(r.page, pages, right, mode));
        }
        let mut shown = false;
        let mut click = None;
        CentralPanel::default()
            .frame(Frame::new().fill(Color32::from_rgb(13, 14, 18)))
            .show(ctx, |ui| {
                let area = ui.max_rect();
                let response = ui.interact(area, ui.id().with("canvas"), Sense::click());
                if response.clicked()
                    && let Some(at) = response.interact_pointer_pos()
                {
                    let x = (at.x - area.left()) / area.width();
                    if (0.32..=0.68).contains(&x) {
                        r.hidden = !r.hidden;
                    } else {
                        click = Some(x > 0.5);
                    }
                }
                if mode == Mode::Strip {
                    shown = self.strip(ui, c, pages, &mut r);
                    return;
                }
                match self.images.page(c, r.page) {
                    None => {
                        ui.centered_and_justified(|ui| ui.spinner());
                    }
                    Some(Err(err)) => self.page_error(ui, c, r.page, err),
                    Some(Ok(tex)) => {
                        let size = tex.size_vec2();
                        let ratio = area.size() / size;
                        let scale = if self.prefs.fit_width {
                            ratio.x
                        } else {
                            ratio.min_elem()
                        };
                        let image_size = size * scale * r.zoom;
                        if image_size.y <= area.height() + 0.5 {
                            r.wheel += ui.input(|i| i.raw_scroll_delta.y);
                            if r.wheel.abs() > 65. {
                                click = Some((r.wheel < 0.) != (mode == Mode::Rtl));
                                r.wheel = 0.;
                            }
                        }
                        ScrollArea::both()
                            .id_salt(("reader", c.id, r.page))
                            .auto_shrink([false, false])
                            .show(ui, |ui| {
                                let (space, _) = ui.allocate_exact_size(
                                    image_size.max(area.size()),
                                    Sense::hover(),
                                );
                                tex.paint_at(
                                    ui,
                                    Rect::from_center_size(space.center(), image_size),
                                );
                            });
                        shown = true;
                    }
                }
            });
        let now = ctx.input(|i| i.time);
        if shown && r.page != r.saved && now >= r.retry_at {
            match self.store.update_progress(c.id, r.page) {
                Ok(()) => {
                    self.refresh();
                    r.saved = r.page;
                }
                Err(e) => {
                    self.notify(format!("Progres gagal disimpan. {e}"));
                    r.retry_at = now + SAVE_RETRY.as_secs_f64();
                    ctx.request_repaint_after(SAVE_RETRY);
                }
            }
        }
        if let Some(right) = click {
            r.seek(turn(r.page, pages, right, mode));
            ctx.request_repaint();
        }
        self.reader = Some(r);
    }

    fn page_error(&mut self, ui: &mut Ui, c: &Chapter, n: usize, err: String) {
        ui.vertical_centered(|ui| {
            ui.add_space(60.);
            ui.colored_label(CORAL, format!("Halaman {n} gagal dibuka"));
            ui.colored_label(PAPER, err);
            if ui.button("Coba lagi").clicked() {
                self.images.retry(ImageKey::Page(c.id, n));
            }
        });
    }

    fn strip(&mut self, ui: &mut Ui, c: &Chapter, pages: usize, r: &mut Reader) -> bool {
        let area = ui.max_rect();
        let width = (area.width().min(830.) * r.zoom).min(area.width());
        let mut dy = ui.input(|i| i.smooth_scroll_delta.y);
        if ui.input(|i| i.key_down(Key::ArrowDown)) {
            dy -= 13.;
        }
        if ui.input(|i| i.key_down(Key::ArrowUp)) {
            dy += 13.;
        }
        r.offset -= dy;
        if r.offset < 0. {
            if r.page > 1 {
                match self.images.page(c, r.page - 1) {
                    Some(Ok(tex)) => {
                        r.page -= 1;
                        r.offset = (width / tex.aspect_ratio() + r.offset).max(0.);
                    }
                    Some(Err(_)) => {
                        r.page -= 1;
                        r.offset = 0.;
                    }
                    None => {
                        ui.spinner();
                        return false;
                    }
                }
            } else {
                r.offset = 0.;
            }
        }
        let Some(image) = self.images.page(c, r.page) else {
            ui.centered_and_justified(|ui| ui.spinner());
            return false;
        };
        let tex = match image {
            Ok(tex) => tex,
            Err(e) => {
                self.page_error(ui, c, r.page, e);
                return false;
            }
        };
        let height = width / tex.aspect_ratio();
        if r.page == pages {
            r.offset = r.offset.min((height - area.height()).max(0.));
        } else if r.offset >= height {
            r.offset -= height;
            r.page += 1;
            ui.ctx().request_repaint();
            return false;
        }
        let mut y = area.top() - r.offset;
        for n in r.page..=pages.min(r.page + 5) {
            if y >= area.bottom() {
                break;
            }
            let Some(Ok(tex)) = self.images.page(c, n) else {
                break;
            };
            let size = vec2(width, width / tex.aspect_ratio());
            tex.paint_at(
                ui,
                Rect::from_min_size(pos2(area.center().x - width * 0.5, y), size),
            );
            y += size.y;
        }
        true
    }
}

fn mode_name(mode: Mode) -> &'static str {
    match mode {
        Mode::Rtl => "Kanan ke kiri",
        Mode::Ltr => "Kiri ke kanan",
        Mode::Strip => "Webtoon",
    }
}
pub(super) fn modes(ui: &mut Ui, mode: &mut Mode) {
    for value in [Mode::Ltr, Mode::Rtl, Mode::Strip] {
        ui.selectable_value(mode, value, mode_name(value));
    }
}
