use super::{Mode, cover::Cover};
use crate::{Chapter, Series, library::scan};
use anyhow::{Context, Result, ensure};
use std::{
    collections::{HashMap, HashSet},
    path::PathBuf,
};

#[derive(Clone, Debug)]
pub struct Volume {
    pub number: u32,
    pub name: String,
    pub chapters: Vec<u64>,
    pub cover: Cover,
    pub back: Option<PathBuf>,
}
impl Volume {
    pub fn new(number: u32) -> Self {
        Self {
            number,
            name: String::new(),
            chapters: vec![],
            cover: Cover::SourceOrText,
            back: None,
        }
    }
    pub fn label(&self) -> String {
        if self.number == 0 {
            return self.name.clone();
        }
        let mut label = format!("Volume {:02}", self.number);
        if !self.name.trim().is_empty() {
            label.push_str(" — ");
            label.push_str(self.name.trim());
        }
        label
    }
}
#[derive(Clone, Default)]
pub struct Plan {
    pub volumes: Vec<Volume>,
    pub unassigned: Vec<u64>,
}
/// Accept only explicit volume markers. A chapter number alone says nothing about a volume.
pub fn marker(title: &str) -> Option<u32> {
    let words = title.to_lowercase();
    let mut tokens = words
        .split(|c: char| !c.is_alphanumeric())
        .filter(|s| !s.is_empty());
    while let Some(word) = tokens.next() {
        if matches!(word, "volume" | "vol") {
            let n = tokens.next()?.parse::<u32>().ok()?;
            return (n > 0).then_some(n);
        }
        for prefix in ["volume", "vol"] {
            if let Some(n) = word
                .strip_prefix(prefix)
                .and_then(|s| s.parse::<u32>().ok())
                && n > 0
            {
                return Some(n);
            }
        }
    }
    None
}

pub fn detect(series: &Series, chapter: &Chapter) -> Result<Option<u32>> {
    if let Some(path) = &chapter.path
        && let Some(number) = scan::volume(path)?
    {
        return Ok(Some(number));
    }
    Ok(marker(&chapter.name)
        .or_else(|| {
            chapter
                .path
                .as_ref()
                .and_then(|p| marker(&p.file_stem()?.to_string_lossy()))
        })
        .or_else(|| marker(&series.title)))
}

impl Plan {
    pub fn group(series: &Series, selected: &[u64], mode: Mode) -> Result<Self> {
        let ids: HashSet<_> = selected.iter().copied().collect();
        ensure!(!ids.is_empty(), "Select at least one chapter.");
        ensure!(ids.len() == selected.len(), "Duplicate chapter selection.");
        let mut plan = Self::default();
        let mut seen = 0;
        for chapter in &series.chapters {
            if !ids.contains(&chapter.id) {
                continue;
            }
            seen += 1;
            ensure!(
                chapter.path.is_some() && chapter.pages > 0,
                "Download {} before exporting.",
                chapter.name
            );
            let number = match mode {
                Mode::Volumes => detect(series, chapter)?,
                Mode::Selection => Some(0),
                Mode::Chapter => Some(seen as u32),
            };
            if let Some(n) = number {
                let i = plan
                    .volumes
                    .iter()
                    .position(|v| v.number == n)
                    .unwrap_or_else(|| {
                        let mut v = Volume::new(n);
                        if mode == Mode::Chapter {
                            v.name = chapter.name.clone();
                        }
                        plan.volumes.push(v);
                        plan.volumes.len() - 1
                    });
                plan.volumes[i].chapters.push(chapter.id);
            } else {
                plan.unassigned.push(chapter.id);
            }
        }
        ensure!(
            seen == ids.len(),
            "Chapter selection changed. Select the chapters again."
        );
        Ok(plan)
    }

    pub fn add(&mut self) -> Result<usize> {
        let number = self
            .volumes
            .iter()
            .map(|v| v.number)
            .max()
            .unwrap_or(0)
            .checked_add(1)
            .context("Volume number is too large.")?;
        self.volumes.push(Volume::new(number));
        Ok(self.volumes.len() - 1)
    }
    pub fn assign(&mut self, id: u64, target: Option<usize>) -> Result<()> {
        ensure!(
            target.is_none_or(|i| i < self.volumes.len()),
            "Invalid volume."
        );
        let old = self.volumes.iter().position(|v| v.chapters.contains(&id));
        ensure!(
            old.is_some() || self.unassigned.contains(&id),
            "Unknown chapter."
        );
        if old == target {
            return Ok(());
        }
        if let Some(i) = old {
            self.volumes[i].chapters.retain(|c| *c != id);
        } else {
            self.unassigned.retain(|c| *c != id);
        }
        if let Some(i) = target {
            self.volumes[i].chapters.push(id);
        } else {
            self.unassigned.push(id);
        }
        Ok(())
    }
    pub fn apply_rule(&mut self, count: usize) -> Result<()> {
        ensure!(count > 0, "Choose a positive chapter count.");
        let mut staged = self.clone();
        for batch in self.unassigned.chunks(count) {
            let i = staged.add()?;
            staged.volumes[i].chapters.extend_from_slice(batch);
        }
        staged.unassigned.clear();
        *self = staged;
        Ok(())
    }
    pub fn check(&self, series: &Series, selected: &[u64], mode: Mode) -> Result<()> {
        ensure!(
            !self.volumes.is_empty() && self.unassigned.is_empty(),
            "Assign all selected chapters before publishing."
        );
        let mut ids: HashSet<_> = selected.iter().copied().collect();
        ensure!(ids.len() == selected.len(), "Duplicate chapter selection.");
        let mut numbers = HashSet::new();
        let available: HashMap<_, _> = series.chapters.iter().map(|c| (c.id, c)).collect();
        for v in &self.volumes {
            ensure!(
                !v.chapters.is_empty(),
                "Remove empty volumes or assign chapters."
            );
            ensure!(
                numbers.insert(v.number) && (mode != Mode::Volumes || v.number > 0),
                "Use a unique positive number for each volume."
            );
            for id in &v.chapters {
                ensure!(ids.remove(id), "Duplicate or unexpected chapter.");
                ensure!(
                    available
                        .get(id)
                        .is_some_and(|c| c.path.is_some() && c.pages > 0),
                    "Chapter is not available locally."
                );
            }
        }
        ensure!(ids.is_empty(), "A selected chapter is missing.");
        Ok(())
    }
}
