use super::*;
use horust::{EntityCounts, ExtensionStatus, SourceReport};

const IMPORT_NOTE: &str = "Pilih berkas .tachibk atau .proto.gz hasil ekspor Mihon.";

impl AppState {
    pub(super) fn backup_panel(&mut self, ui: &mut Ui) {
        let mut picked = None;
        let mut dismiss = false;
        card(ui).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(RichText::new("Impor cadangan Mihon").size(18.).strong());
            note(ui, IMPORT_NOTE);
            if ui
                .add_enabled(self.import_ready(), primary("Impor cadangan Mihon"))
                .clicked()
            {
                picked = rfd::FileDialog::new()
                    .add_filter("Cadangan Mihon", &["tachibk", "gz", "proto"])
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
            ui.label(RichText::new("Laporan impor").size(18.).strong());
            for (label, counts) in [
                ("Seri", report.series),
                ("Bab", report.chapters),
                ("Kategori", report.categories),
                ("Tautan pelacak", report.tracks),
                ("Riwayat", report.history),
            ] {
                counts_row(ui, label, counts);
            }
            if !report.failures.is_empty() {
                ui.add_space(6.);
                ui.label(RichText::new("Catatan dilewati").strong());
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
            if ui.button("Tutup laporan").clicked() {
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
        "{label}: Baru: {}  Digabung: {}  Dilewati: {}",
        counts.imported, counts.merged, counts.failed
    ));
}

fn source_sections(ui: &mut Ui, sources: &[SourceReport]) {
    if sources.is_empty() {
        note(ui, "Tidak ada sumber jauh dalam pustaka.");
        return;
    }
    let display = |source: &SourceReport| {
        if source.name.trim().is_empty() {
            format!("Sumber {}", source.id)
        } else {
            source.name.clone()
        }
    };
    let missing: Vec<_> = sources
        .iter()
        .filter(|source| matches!(source.extension, ExtensionStatus::Missing { .. }))
        .collect();
    if !missing.is_empty() {
        ui.label(RichText::new("Sumber tanpa ekstensi terpasang").strong());
        for source in missing {
            let mut line = format!(
                "{} ({}) — {} seri — tidak ditemukan ekstensi terpasang",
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
                line += &format!(" — paket {package}");
            }
            ui.label(line);
        }
    }
    let unchecked: Vec<_> = sources
        .iter()
        .filter(|source| matches!(source.extension, ExtensionStatus::Unchecked(_)))
        .collect();
    if !unchecked.is_empty() {
        ui.label(RichText::new("Belum diperiksa").strong());
        for source in unchecked {
            let ExtensionStatus::Unchecked(reason) = &source.extension else {
                continue;
            };
            ui.label(format!(
                "{} ({}) — {} seri — belum diperiksa: {}",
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
        ui.label(RichText::new("Ekstensi terpasang").strong());
        for source in &installed {
            ui.label(format!(
                "{} ({}) — {} seri",
                display(source),
                source.id,
                source.series
            ));
        }
        if installed.len() == sources.len() {
            note(ui, "Semua sumber memakai ekstensi terpasang.");
        }
    }
}
