use super::*;
use horust::kindle::{
    self as publisher, Mode, Options, PROFILES, Preferences, Progress, Route, Scaling, Summary,
    cover::Cover,
    delivery::{self, Addresses, Status},
    volume::Plan,
};
use zeroize::Zeroizing;

#[derive(Default, PartialEq, Clone, Copy)]
enum Step {
    #[default]
    Select,
    Layout,
    Review,
    Results,
}

pub(super) struct State {
    step: Step,
    series: Option<Series>,
    selected: Vec<u64>,
    mode: Mode,
    plan: Plan,
    options: Options,
    language: String,
    per_volume: usize,
    preview: Option<(usize, Option<TextureHandle>, String)>,
    summary: Option<Summary>,
    addresses: Addresses,
    password: Zeroizing<String>,
    confirm_send: Option<bool>,
    pub(super) progress: Option<Progress>,
    error: Option<String>,
}

pub(super) enum Finished {
    Export(Summary),
    Mail(Summary, Option<String>),
    Keychain(&'static str),
    Preview(usize, Option<image::DynamicImage>, String),
}
enum Action {
    Export,
    Preview(usize),
    Save,
    Forget,
    Mail(bool),
}

impl State {
    pub fn new(p: &Preferences) -> Self {
        Self {
            step: Step::Select,
            series: None,
            selected: vec![],
            mode: Mode::Volumes,
            plan: Plan::default(),
            options: Options {
                profile: p.profile.clone(),
                output: p.output.clone(),
                ..Default::default()
            },
            language: "en".into(),
            per_volume: 1,
            preview: None,
            summary: None,
            addresses: Addresses {
                gmail: p.gmail.clone(),
                kindle: p.kindle.clone(),
            },
            password: Zeroizing::default(),
            confirm_send: None,
            progress: None,
            error: None,
        }
    }
    pub fn select(&mut self, s: &Series) {
        self.series = Some(s.clone());
        self.selected.clear();
        self.plan = Plan::default();
        self.preview = None;
        self.step = Step::Select;
        self.error = None;
        self.confirm_send = None;
    }
    pub fn finished(&mut self, ctx: &Context, done: Finished) {
        match done {
            Finished::Export(summary) => {
                self.summary = Some(summary);
                self.step = Step::Results;
            }
            Finished::Mail(summary, error) => {
                self.summary = Some(summary);
                self.error = error;
            }
            Finished::Keychain(message) => self.error = Some(message.into()),
            Finished::Preview(idx, image, label) => {
                let texture = image.map(|image| {
                    let rgba = image.thumbnail(320, 420).to_rgba8();
                    let pixels = ColorImage::from_rgba_unmultiplied(
                        [rgba.width() as usize, rgba.height() as usize],
                        rgba.as_raw(),
                    );
                    ctx.load_texture("kindle-cover", pixels, TextureOptions::LINEAR)
                });
                self.preview = Some((idx, texture, label));
            }
        }
    }
    fn choose(&mut self, ui: &mut Ui, data: &Library) {
        let mut change = None;
        ComboBox::from_id_salt("kindle-series")
            .width(370.)
            .truncate()
            .selected_text(self.series.as_ref().map_or("Choose a series", |s| &s.title))
            .show_ui(ui, |ui| {
                for s in &data.series {
                    if ui
                        .selectable_label(
                            self.series
                                .as_ref()
                                .is_some_and(|current| current.id == s.id),
                            &s.title,
                        )
                        .clicked()
                    {
                        change = Some(s);
                    }
                }
            });
        if let Some(s) = change {
            self.select(s);
        }
        let Some(series) = &self.series else {
            note(ui, "Choose a series with downloaded chapters.");
            return;
        };
        ui.horizontal_wrapped(|ui| {
            ui.selectable_value(&mut self.mode, Mode::Volumes, "Volumes");
            ui.selectable_value(&mut self.mode, Mode::Selection, "One book per selection");
            ui.selectable_value(&mut self.mode, Mode::Chapter, "One book per chapter");
        });
        ui.horizontal_wrapped(|ui| {
            if ui.button("Select all downloaded").clicked() {
                self.selected = series
                    .chapters
                    .iter()
                    .filter(|c| c.path.is_some())
                    .map(|c| c.id)
                    .collect();
            }
            if ui.button("Clear").clicked() {
                self.selected.clear();
            }
            ui.label(format!("{} selected", self.selected.len()));
            if ui
                .add_enabled(!self.selected.is_empty(), primary("Configure export"))
                .clicked()
            {
                match Plan::group(series, &self.selected, self.mode) {
                    Ok(plan) => {
                        self.plan = plan;
                        self.step = Step::Layout;
                        self.preview = None;
                        self.error = None;
                    }
                    Err(error) => self.error = Some(error.to_string()),
                }
            }
        });
        for c in &series.chapters {
            let mut selected = self.selected.contains(&c.id);
            ui.horizontal(|ui| {
                if ui
                    .add_enabled(c.path.is_some(), Checkbox::new(&mut selected, &c.name))
                    .changed()
                {
                    if selected {
                        self.selected.push(c.id);
                    } else {
                        self.selected.retain(|id| *id != c.id);
                    }
                }
                note(
                    ui,
                    if c.path.is_some() {
                        format!("{} pages", c.pages)
                    } else {
                        "Not downloaded".into()
                    },
                );
            });
        }
    }
    fn layout(&mut self, ui: &mut Ui) -> Option<Action> {
        let series = self.series.as_mut()?;
        let mut action = None;
        ui.horizontal_wrapped(|ui| {
            if ui.button("Back to selection").clicked() {
                self.step = Step::Select;
                self.error = None;
            }
            if ui.add(primary("Review export")).clicked() {
                match self
                    .plan
                    .check(series, &self.selected, self.mode)
                    .and_then(|_| self.options.dimensions())
                {
                    Ok(_) => {
                        self.step = Step::Review;
                        self.error = None;
                    }
                    Err(e) => self.error = Some(e.to_string()),
                }
            }
        });
        let prev_title = series.title.clone();
        ui.horizontal_wrapped(|ui| {
            ui.label("Series title");
            ui.add(TextEdit::singleline(&mut series.title).desired_width(250.));
            ui.label("Author");
            ui.add(TextEdit::singleline(&mut series.author).desired_width(160.));
            ui.label("Language");
            ui.add(TextEdit::singleline(&mut self.language).desired_width(60.));
        });
        ui.add(
            TextEdit::multiline(&mut series.description)
                .hint_text("Description (optional)")
                .desired_rows(2)
                .desired_width(f32::INFINITY),
        );
        let options = &mut self.options;
        let before = options.profile.clone();
        ui.horizontal_wrapped(|ui| {
            let device = PROFILES
                .iter()
                .find(|p| p.0 == options.profile)
                .map_or("Choose Kindle model", |p| p.1);
            ComboBox::from_id_salt("kindle-device")
                .width(200.)
                .selected_text(device)
                .show_ui(ui, |ui| {
                    for (id, label, w, h) in PROFILES {
                        ui.selectable_value(
                            &mut options.profile,
                            id.to_string(),
                            format!("{label} · {w} × {h}"),
                        );
                    }
                });
            ui.selectable_value(&mut options.rtl, true, "Right to left");
            ui.selectable_value(&mut options.rtl, false, "Left to right");
        });
        if prev_title != series.title || before != options.profile {
            self.preview = None;
        }
        ui.horizontal_wrapped(|ui| {
            ui.label("Image scaling");
            ui.selectable_value(&mut options.scaling, Scaling::Fit, "Fit screen");
            ui.selectable_value(&mut options.scaling, Scaling::Downscale, "Shrink only");
            ui.selectable_value(&mut options.scaling, Scaling::Original, "Original size");
            ui.add(Slider::new(&mut options.quality, 1..=100).text("JPEG quality"));
        });
        ui.horizontal_wrapped(|ui| {
            ui.checkbox(&mut options.title_page, "Title page");
            ui.checkbox(&mut options.contents_page, "Contents page");
            ui.checkbox(&mut options.chapter_pages, "Chapter title pages");
        });
        ui.horizontal_wrapped(|ui| {
            if ui
                .selectable_label(options.kcc.is_none(), "Built-in converter")
                .clicked()
            {
                options.kcc = None;
            }
            if ui.selectable_label(options.kcc.is_some(), "KCC").clicked() {
                options.kcc = Some(PathBuf::from("kcc-c2e"));
            }
            if options.kcc.is_some()
                && ui.button("Choose kcc-c2e…").clicked()
                && let Some(p) = rfd::FileDialog::new().pick_file()
            {
                options.kcc = Some(p);
            }
        });
        if let Some(cmd) = &options.kcc {
            note(
                ui,
                format!("KCC must be installed. Using {}", cmd.display()),
            );
        }
        ui.horizontal_wrapped(|ui| {
            ui.selectable_value(&mut options.route, Route::Web, "Web upload");
            ui.selectable_value(&mut options.route, Route::Gmail, "Gmail");
            if ui.button("Output folder…").clicked()
                && let Some(dir) = rfd::FileDialog::new().pick_folder()
            {
                options.output = dir;
            }
            short(ui, &options.output.to_string_lossy(), 14., dim(ui));
        });
        if options.route == Route::Gmail {
            action = self.account(ui);
        }
        ui.separator();
        if self.mode == Mode::Volumes {
            ui.horizontal_wrapped(|ui| {
                if ui.button("Create volume").clicked()
                    && let Err(e) = self.plan.add()
                {
                    self.error = Some(e.to_string());
                }
                if !self.plan.unassigned.is_empty() {
                    ui.label("Unassigned chapters per volume");
                    ui.add(DragValue::new(&mut self.per_volume).range(1..=10000));
                    if ui.button("Apply custom rule").clicked()
                        && let Err(e) = self.plan.apply_rule(self.per_volume)
                    {
                        self.error = Some(e.to_string());
                    }
                }
            });
            note(
                ui,
                "Detected from ComicInfo or volume labels. Custom groups are your own assignments.",
            );
        }
        if let Some(preview) = self.editor(ui) {
            action = Some(Action::Preview(preview));
        }
        action
    }

    fn account(&mut self, ui: &mut Ui) -> Option<Action> {
        let mut action = None;
        note(
            ui,
            "Add your Gmail address to Amazon’s Approved Personal Document Email List before sending.",
        );
        ui.horizontal_wrapped(|ui| {
            ui.add(
                TextEdit::singleline(&mut self.addresses.gmail)
                    .hint_text("Gmail address")
                    .desired_width(205.),
            );
            ui.add(
                TextEdit::singleline(&mut self.addresses.kindle)
                    .hint_text("Send to Kindle address")
                    .desired_width(205.),
            );
        });
        ui.horizontal_wrapped(|ui| {
            ui.add(
                TextEdit::singleline(&mut *self.password)
                    .password(true)
                    .hint_text("Google app password")
                    .desired_width(180.),
            );
            if ui
                .add_enabled(!self.password.is_empty(), Button::new("Save to keychain"))
                .clicked()
            {
                action = Some(Action::Save);
            }
            if ui.button("Forget password").clicked() {
                action = Some(Action::Forget);
            }
        });
        action
    }

    fn editor(&mut self, ui: &mut Ui) -> Option<usize> {
        let series = self.series.as_ref()?;
        let mut move_to = None;
        let mut remove = None;
        let mut preview = None;
        let names = self
            .plan
            .volumes
            .iter()
            .map(|v| v.label())
            .collect::<Vec<_>>();
        if !self.plan.unassigned.is_empty() {
            ui.strong("Unassigned · choose a volume");
            for id in &self.plan.unassigned {
                if let Some(target) = assignment(ui, series, *id, None, &names) {
                    move_to = Some((*id, target));
                }
            }
        }
        for (i, volume) in self.plan.volumes.iter_mut().enumerate() {
            card(ui).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal_wrapped(|ui| {
                    if self.mode == Mode::Volumes {
                        ui.label("Volume");
                        if ui
                            .add(DragValue::new(&mut volume.number).range(1..=99999))
                            .changed()
                        {
                            self.preview = None;
                        }
                        if ui
                            .add(
                                TextEdit::singleline(&mut volume.name)
                                    .hint_text("Volume name")
                                    .desired_width(185.),
                            )
                            .changed()
                        {
                            self.preview = None;
                        }
                        if volume.chapters.is_empty() && ui.button("Remove empty volume").clicked()
                        {
                            remove = Some(i);
                        }
                    } else {
                        ui.strong(volume.label());
                    }
                    note(ui, format!("{} chapters", volume.chapters.len()));
                });
                ui.horizontal_wrapped(|ui| {
                    if ui
                        .selectable_label(
                            volume.cover == Cover::SourceOrText,
                            "Series cover or text",
                        )
                        .clicked()
                    {
                        volume.cover = Cover::SourceOrText;
                        self.preview = None;
                    }
                    if ui
                        .selectable_label(volume.cover == Cover::Text, "Text cover")
                        .clicked()
                    {
                        volume.cover = Cover::Text;
                        self.preview = None;
                    }
                    if ui
                        .selectable_label(volume.cover == Cover::None, "No cover")
                        .clicked()
                    {
                        volume.cover = Cover::None;
                        self.preview = None;
                    }
                    if ui.button("Choose cover…").clicked()
                        && let Some(path) = image_file()
                    {
                        volume.cover = Cover::Local(path);
                        self.preview = None;
                    }
                    if ui.button("Preview cover").clicked() {
                        preview = Some(i);
                    }
                });
                if let Cover::Local(path) = &volume.cover {
                    short(ui, &path.to_string_lossy(), 14., dim(ui));
                }
                ui.horizontal_wrapped(|ui| {
                    if ui.button("Back cover…").clicked()
                        && let Some(path) = image_file()
                    {
                        volume.back = Some(path);
                    }
                    if let Some(path) = volume.back.clone() {
                        if ui.button("Remove back cover").clicked() {
                            volume.back = None;
                        }
                        short(ui, &path.to_string_lossy(), 14., dim(ui));
                    }
                });
                if let Some((index, texture, label)) = &self.preview
                    && *index == i
                {
                    ui.label(label);
                    if let Some(tex) = texture {
                        ui.image((tex.id(), tex.size_vec2()));
                    }
                }
                let len = volume.chapters.len();
                let mut reorder = None;
                for (pos, id) in volume.chapters.iter().enumerate() {
                    ui.horizontal(|ui| {
                        if ui.add_enabled(pos > 0, Button::new("↑")).clicked() {
                            reorder = Some((pos, pos - 1));
                        }
                        if ui.add_enabled(pos + 1 < len, Button::new("↓")).clicked() {
                            reorder = Some((pos, pos + 1));
                        }
                        let targets = if self.mode == Mode::Volumes {
                            names.as_slice()
                        } else {
                            &[]
                        };
                        if let Some(target) = assignment(ui, series, *id, Some(i), targets) {
                            move_to = Some((*id, target));
                        }
                    });
                }
                if let Some((a, b)) = reorder {
                    volume.chapters.swap(a, b);
                }
            });
        }
        if let Some(i) = remove {
            self.plan.volumes.remove(i);
            self.preview = None;
        }
        if let Some((id, target)) = move_to
            && let Err(e) = self.plan.assign(id, Some(target))
        {
            self.error = Some(e.to_string());
        }
        preview
    }
    fn review(&mut self, ui: &mut Ui) -> Option<Action> {
        let series = self.series.as_ref()?;
        ui.horizontal_wrapped(|ui| {
            if ui.button("Edit export").clicked() {
                self.step = Step::Layout;
            }
            ui.strong(&series.title);
            note(
                ui,
                format!(
                    "{} · {} · {} chapters",
                    series.author,
                    self.language,
                    self.selected.len()
                ),
            );
        });
        ui.label(format!(
            "{} · {} · {}",
            self.options.profile,
            if self.options.rtl {
                "Right to left"
            } else {
                "Left to right"
            },
            self.options.output.display()
        ));
        if self.options.route == Route::Gmail {
            note(
                ui,
                "Gmail export · One EPUB per email. Review the files before sending.",
            );
        } else {
            note(ui, "Web upload · Up to 200 MB per EPUB.");
        }
        let mut action = None;
        if ui.add(primary("Convert to EPUB")).clicked() {
            action = Some(Action::Export);
        }
        for (i, v) in self.plan.volumes.iter().enumerate() {
            card(ui).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.strong(publisher::epub::title(series, v, None));
                ui.label(publisher::filename(
                    &series.title,
                    self.mode,
                    v.number,
                    None,
                ));
                for id in &v.chapters {
                    if let Some(c) = series.chapters.iter().find(|c| c.id == *id) {
                        note(ui, format!("{} · {} pages", c.name, c.pages));
                    }
                }
                if ui.button("Preview cover").clicked() {
                    action = Some(Action::Preview(i));
                }
                if let Some((idx, texture, label)) = &self.preview
                    && i == *idx
                {
                    ui.label(label);
                    if let Some(tex) = texture {
                        ui.image((tex.id(), tex.size_vec2()));
                    }
                }
            });
        }
        action
    }
    fn results(&mut self, ui: &mut Ui) -> Option<Action> {
        let summary = self.summary.as_ref()?;
        let mut action = None;
        ui.horizontal_wrapped(|ui| {
            if ui.button("New export").clicked() {
                self.step = Step::Select;
                self.confirm_send = None;
            }
            if ui.button("Open output folder").clicked()
                && let Err(e) = open_folder(&self.options.output)
            {
                self.error = Some(e.to_string());
            }
            if ui.button("Open Send to Kindle").clicked()
                && webbrowser::open(delivery::WEB_URL).is_err()
            {
                self.error = Some("Could not open the browser.".into());
            }
        });
        ui.heading(&summary.series);
        ui.label(format!(
            "{} volumes · {} chapters · {} validated EPUBs",
            summary.volumes,
            summary.chapters,
            summary.files.len()
        ));
        if summary.route == Route::Gmail {
            note(
                ui,
                format!("{} → {}", self.addresses.gmail, self.addresses.kindle),
            );
            if let Some(retry) = self.confirm_send {
                let count = summary
                    .files
                    .iter()
                    .filter(|f| {
                        if retry {
                            matches!(f.status, Status::Failed(_))
                        } else {
                            f.status == Status::Ready
                        }
                    })
                    .count();
                ui.label(format!(
                    "Send {count} EPUB files to {} via Gmail?",
                    self.addresses.kindle
                ));
                ui.horizontal(|ui| {
                    if ui.button("Cancel").clicked() {
                        self.confirm_send = None;
                    }
                    if ui.add(primary("Confirm send")).clicked() {
                        action = Some(Action::Mail(retry));
                        self.confirm_send = None;
                    }
                });
            } else {
                ui.horizontal(|ui| {
                    if ui
                        .add_enabled(
                            summary.files.iter().any(|f| f.status == Status::Ready),
                            primary("Send with Gmail"),
                        )
                        .clicked()
                    {
                        self.confirm_send = Some(false);
                    }
                    if ui
                        .add_enabled(
                            summary
                                .files
                                .iter()
                                .any(|f| matches!(f.status, Status::Failed(_))),
                            Button::new("Retry failed files"),
                        )
                        .clicked()
                    {
                        self.confirm_send = Some(true);
                    }
                });
            }
        } else {
            note(
                ui,
                "Upload the EPUBs from the output folder on the Send to Kindle website.",
            );
        }
        for file in &summary.files {
            card(ui).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.strong(file.path.file_name().unwrap_or_default().to_string_lossy());
                let part = file
                    .part
                    .map(|n| format!(" · Split for size, part {n:02}"))
                    .unwrap_or_default();
                note(
                    ui,
                    format!(
                        "{} · {} chapters · {} pages · {} bytes · {} · Validated{part}",
                        file.volume,
                        file.chapters.len(),
                        file.pages,
                        file.size,
                        file.cover
                    ),
                );
                ui.label(file.chapters.join(" · "));
                if summary.route == Route::Gmail {
                    ui.label(file.status.label());
                }
            });
        }
        action
    }
}

fn assignment(
    ui: &mut Ui,
    series: &Series,
    id: u64,
    current: Option<usize>,
    names: &[String],
) -> Option<usize> {
    let mut target = None;
    let chapter = series.chapters.iter().find(|c| c.id == id)?;
    ui.horizontal(|ui| {
        if !names.is_empty() {
            ComboBox::from_id_salt(("assignment", id))
                .width(130.)
                .truncate()
                .selected_text(if current.is_some() {
                    "Move to…"
                } else {
                    "Assign to…"
                })
                .show_ui(ui, |ui| {
                    for (i, name) in names.iter().enumerate() {
                        if ui
                            .add_enabled(current != Some(i), Button::new(name))
                            .clicked()
                        {
                            target = Some(i);
                        }
                    }
                });
        }
        short(ui, &chapter.name, 15., ui.visuals().text_color());
    });
    target
}
fn image_file() -> Option<PathBuf> {
    rfd::FileDialog::new()
        .add_filter("Images", &["jpg", "jpeg", "png", "webp", "gif", "bmp"])
        .pick_file()
}
fn open_folder(path: &std::path::Path) -> Result<()> {
    #[cfg(target_os = "macos")]
    let command = "open";
    #[cfg(target_os = "windows")]
    let command = "explorer.exe";
    #[cfg(target_os = "linux")]
    let command = "xdg-open";
    std::process::Command::new(command)
        .arg(path)
        .spawn()
        .map_err(|_| anyhow::anyhow!("Could not open the output folder."))?;
    Ok(())
}

impl AppState {
    pub(super) fn show_kindle(&mut self, ui: &mut Ui, data: &Library) {
        ui.heading("Send to Kindle");
        if let Some(error) = self.kindle.error.clone() {
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new(error).color(accent(ui)));
                if ui.button("Dismiss").clicked() {
                    self.kindle.error = None;
                }
            });
        }
        let current = self.kindle.step;
        let action = ui
            .add_enabled_ui(self.work.is_none(), |ui| {
                ScrollArea::vertical()
                    .id_salt(("kindle", current as u8))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        match current {
                            Step::Select => {
                                self.kindle.choose(ui, data);
                                None
                            }
                            Step::Layout => self.kindle.layout(ui),
                            Step::Review => self.kindle.review(ui),
                            Step::Results => self.kindle.results(ui),
                        }
                    })
                    .inner
            })
            .inner;
        if self.prefs.kindle.profile != self.kindle.options.profile {
            self.prefs.kindle.profile = self.kindle.options.profile.clone();
            self.save();
        }
        let Some(action) = action else { return };
        let state = &mut self.kindle;
        state.error = None;
        let addresses = state.addresses.clone();
        let options = state.options.clone();
        let progress = Progress::default();
        let job = progress.clone();
        let series = state.series.clone();
        let plan = state.plan.clone();
        let selected = state.selected.clone();
        let mode = state.mode;
        let language = state.language.clone();
        let password = std::mem::take(&mut state.password);
        let summary = state.summary.clone();
        if matches!(action, Action::Export) {
            self.prefs.kindle.output = options.output.clone();
            self.prefs.kindle.gmail = addresses.gmail.clone();
            self.prefs.kindle.kindle = addresses.kindle.clone();
            self.save();
        }
        if matches!(action, Action::Export | Action::Mail(_)) {
            self.kindle.progress = Some(progress);
        }
        self.launch(ui.ctx(), move |_| {
            let finished = match action {
                Action::Export => Finished::Export(publisher::publish(
                    publisher::Request {
                        series: &series.unwrap(),
                        plan: &plan,
                        selected: &selected,
                        mode,
                        options: &options,
                        language: &language,
                        addresses: &addresses,
                    },
                    &job,
                )?),
                Action::Save => {
                    addresses.validate()?;
                    delivery::save_password(&addresses.gmail, password)?;
                    Finished::Keychain("App password saved in the OS keychain.")
                }
                Action::Forget => {
                    delivery::forget_password(&addresses.gmail)?;
                    Finished::Keychain("App password removed from the OS keychain.")
                }
                Action::Mail(retry) => {
                    let mut result = summary.unwrap();
                    let error = delivery::send(&mut result.files, &addresses, retry, &job)
                        .err()
                        .map(|e| e.to_string());
                    Finished::Mail(result, error)
                }
                Action::Preview(i) => {
                    let image =
                        publisher::cover::render(&series.unwrap(), &plan.volumes[i], &options)?;
                    let (image, label) = match image {
                        Some((image, label)) => (Some(image), label),
                        None => (None, "No cover"),
                    };
                    Finished::Preview(i, image, label.into())
                }
            };
            Ok(Completed::Kindle(Box::new(finished)))
        });
    }
}
