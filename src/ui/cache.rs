use eframe::egui::{ColorImage, Context, TextureHandle, TextureOptions};
use mihon_desktop::{Chapter, Series};
use std::{
    collections::{HashMap, HashSet},
    sync::mpsc::{self, Receiver, SyncSender},
    thread,
};

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
pub enum Key {
    Cover(u64),
    Page(u64, usize),
}
enum Job {
    Cover(Series),
    Page(Chapter, usize),
}

type PixelResult = Result<ColorImage, String>;
type Texture = Result<TextureHandle, String>;

pub struct Cache {
    tx: SyncSender<(Key, Job)>,
    rx: Receiver<(Key, PixelResult)>,
    pending: HashSet<Key>,
    items: HashMap<Key, (Texture, u64)>,
    tick: u64,
}

impl Cache {
    pub fn new(ctx: &Context) -> Self {
        let (tx, jobs) = mpsc::sync_channel(4);
        let (results, rx) = mpsc::sync_channel(2);
        let ctx = ctx.clone();
        thread::spawn(move || {
            while let Ok((key, job)) = jobs.recv() {
                let (image, limit) = match job {
                    Job::Cover(series) => (series.cover(), 480),
                    Job::Page(chapter, page) => (chapter.image(page), 4096),
                };
                let pixels = image
                    .map(|im| {
                        let im = if im.width().max(im.height()) > limit {
                            im.thumbnail(limit, limit)
                        } else {
                            im
                        };
                        let size = [im.width() as usize, im.height() as usize];
                        ColorImage::from_rgba_unmultiplied(size, &im.into_rgba8())
                    })
                    .map_err(|err| format!("{err:#}"));
                if results.send((key, pixels)).is_err() {
                    break;
                }
                ctx.request_repaint();
            }
        });
        Self {
            tx,
            rx,
            pending: HashSet::new(),
            items: HashMap::new(),
            tick: 0,
        }
    }

    pub fn poll(&mut self, ctx: &Context) {
        self.tick += 1;
        while let Ok((key, result)) = self.rx.try_recv() {
            self.pending.remove(&key);
            let texture =
                result.map(|pix| ctx.load_texture(format!("{key:?}"), pix, TextureOptions::LINEAR));
            let cover = matches!(key, Key::Cover(_));
            let group = self
                .items
                .iter()
                .filter(|(k, _)| matches!(k, Key::Cover(_)) == cover);
            if group.clone().count() >= if cover { 90 } else { 6 }
                && let Some(old) = group.min_by_key(|(_, (_, age))| age).map(|(k, _)| *k)
            {
                self.items.remove(&old);
            }
            self.items.insert(key, (texture, self.tick));
        }
    }

    fn get(&mut self, key: Key, job: impl FnOnce() -> Job) -> Option<Texture> {
        if let Some((tex, age)) = self.items.get_mut(&key) {
            *age = self.tick;
            return Some(tex.clone());
        }
        if !self.pending.contains(&key) && self.tx.try_send((key, job())).is_ok() {
            self.pending.insert(key);
        }
        None
    }
    pub fn cover(&mut self, s: &Series) -> Option<Texture> {
        self.get(Key::Cover(s.id), || Job::Cover(s.clone()))
    }
    pub fn page(&mut self, c: &Chapter, n: usize) -> Option<Texture> {
        self.get(Key::Page(c.id, n), || Job::Page(c.clone(), n))
    }
    pub fn retry(&mut self, key: Key) {
        self.items.remove(&key);
    }
}
