use super::*;
use horust::{EntityCounts, ExtensionStatus, SourceReport};

const IMPORT_NOTE: &str = "Select a .tachibk or .proto.gz file exported from Mihon.";

impl AppState {
    pub(super) fn backup_panel(&mut self, ui: &mut Ui) {
        let mut picked = None;
        let mut dismiss = false;
        card(ui).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(RichText::new("Import Mihon backup").size(18.).strong());
            note(ui, IMPORT_NOTE);
            if ui
                .add_enabled(self.import_ready(), primary("Import Mihon backup"))
                .clicked()
            {
                picked = rfd::FileDialog::new()
                    .add_filter("Mihon backup", &["tachibk", "gz", "proto"])
                    .pick_file();
            }
        });
        if let Some(path) = picked {
            self.import_backup(ui.ctx(), path);
        }

        let Some(report) = self.report.as_ref() else {
            return;
        };
        ui.add_space(8.);
        card(ui).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(RichText::new("Import report").size(18.).strong());
            for (label, counts) in [
                ("Series", report.series),
                ("Chapters", report.chapters),
                ("Categories", report.categories),
                ("Tracking links", report.tracks),
                ("History", report.history),
            ] {
                counts_row(ui, label, counts);
            }
            if !report.failures.is_empty() {
                ui.add_space(6.);
                ui.label(RichText::new("Skipped records").strong());
                for group in &report.failures {
                    let mut line = format!(
                        "{}× {}: {}",
                        group.count,
                        group.entity.label(),
                        group.reason
                    );
                    if !group.examples.is_empty() {
                        line += &format!(" — {}", group.examples.join(", "));
                    }
                    ui.label(line);
                }
            }
            ui.add_space(6.);
            source_sections(ui, &report.sources);
            if ui.button("Close report").clicked() {
                dismiss = true;
            }
        });
        if dismiss {
            self.report = None;
        }
    }
}

fn counts_row(ui: &mut Ui, label: &str, counts: EntityCounts) {
    ui.label(format!(
        "{label}: New: {}  Merged: {}  Skipped: {}",
        counts.imported, counts.merged, counts.failed
    ));
}

fn source_sections(ui: &mut Ui, sources: &[SourceReport]) {
    if sources.is_empty() {
        note(ui, "No remote sources in the library.");
        return;
    }
    let display = |source: &SourceReport| {
        if source.name.trim().is_empty() {
            format!("Source {}", source.id)
        } else {
            source.name.clone()
        }
    };
    let missing: Vec<_> = sources
        .iter()
        .filter(|source| matches!(source.extension, ExtensionStatus::Missing { .. }))
        .collect();
    if !missing.is_empty() {
        ui.label(RichText::new("Sources without an installed extension").strong());
        for source in missing {
            let mut line = format!(
                "{} ({}) — {} series — no installed extension found",
                display(source),
                source.id,
                source.series
            );
            if let ExtensionStatus::Missing {
                package: Some(package),
                ..
            } = &source.extension
                && !package.is_empty()
            {
                line += &format!(" — package {package}");
            }
            ui.label(line);
        }
    }
    let unchecked: Vec<_> = sources
        .iter()
        .filter(|source| matches!(source.extension, ExtensionStatus::Unchecked(_)))
        .collect();
    if !unchecked.is_empty() {
        ui.label(RichText::new("Not checked").strong());
        for source in unchecked {
            let ExtensionStatus::Unchecked(reason) = &source.extension else {
                continue;
            };
            ui.label(format!(
                "{} ({}) — {} series — not checked: {}",
                display(source),
                source.id,
                source.series,
                reason
            ));
        }
    }
    let installed: Vec<_> = sources
        .iter()
        .filter(|source| matches!(source.extension, ExtensionStatus::Installed))
        .collect();
    if !installed.is_empty() {
        ui.label(RichText::new("Installed extensions").strong());
        for source in &installed {
            ui.label(format!(
                "{} ({}) — {} series",
                display(source),
                source.id,
                source.series
            ));
        }
        if installed.len() == sources.len() {
            note(ui, "All sources use an installed extension.");
        }
    }
}
