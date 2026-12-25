use eframe::egui::{
    ColorImage, Context, Image, Rect, TextureHandle, TextureOptions, Ui, Vec2, vec2,
};
use mihon_desktop::{Chapter, Series};
use std::{
    collections::{HashMap, HashSet},
    sync::{
        Arc,
        mpsc::{self, Receiver, SyncSender},
    },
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

const PAGE_PIXELS: usize = 32 * 1024 * 1024;
const CACHED_PAGE_PIXELS: usize = 64 * 1024 * 1024;

struct Pixels {
    original: Vec2,
    tiles: Vec<ColorImage>,
}

fn scaled_size(w: u32, h: u32, cover: bool, side: usize) -> (u32, u32) {
    let scale = if cover {
        side.min(480) as f64 / w.max(h) as f64
    } else {
        let area_scale = (PAGE_PIXELS as f64 / (w as f64 * h as f64)).sqrt();
        area_scale.min(side as f64 / w as f64)
    };
    let scaled = |n| ((n as f64 * scale.min(1.)) as u32).max(1);
    (scaled(w), scaled(h))
}

fn prepare(image: image::DynamicImage, cover: bool, side: usize) -> Pixels {
    let (w, h) = (image.width(), image.height());
    let original = vec2(w as f32, h as f32);
    let (width, height) = scaled_size(w, h, cover, side);
    let image = if (width, height) != (w, h) {
        image.thumbnail_exact(width, height)
    } else {
        image
    };
    let width = image.width() as usize;
    let rgba = image.into_rgba8();
    let row_bytes = width * 4;
    let tiles = rgba
        .as_raw()
        .chunks(side * row_bytes)
        .map(|chunk| ColorImage::from_rgba_unmultiplied([width, chunk.len() / row_bytes], chunk))
        .collect();
    Pixels { original, tiles }
}

pub struct PageTexture {
    original: Vec2,
    size: [usize; 2],
    tiles: Vec<TextureHandle>,
}

impl PageTexture {
    fn pixels(&self) -> usize {
        self.size[0] * self.size[1]
    }
    pub fn size_vec2(&self) -> Vec2 {
        self.original
    }
    pub fn aspect_ratio(&self) -> f32 {
        self.original.x / self.original.y
    }

    pub fn paint_at(&self, ui: &Ui, rect: Rect) {
        let mut top = rect.top();
        let mut rows = 0;
        for tile in &self.tiles {
            rows += tile.size()[1];
            let bottom = rect.top() + rect.height() * (rows as f32 / self.size[1] as f32);
            let bounds = Rect::from_x_y_ranges(rect.x_range(), top..=bottom);
            if ui.is_rect_visible(bounds) {
                Image::new(tile).paint_at(ui, bounds);
            }
            top = bottom;
        }
    }
}

type PixelResult = Result<Pixels, String>;
type Texture = Result<Arc<PageTexture>, String>;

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
        let (results, rx) = mpsc::sync_channel(1);
        let ctx = ctx.clone();
        thread::spawn(move || {
            while let Ok((key, job)) = jobs.recv() {
                let side = ctx.input(|i| i.max_texture_side).min(4096);
                let image = match job {
                    Job::Cover(series) => series.cover(),
                    Job::Page(chapter, page) => chapter.image(page),
                };
                let pixels = image
                    .map(|im| prepare(im, matches!(key, Key::Cover(_)), side))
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
            let texture = result.map(|pix| {
                let size = [
                    pix.tiles[0].width(),
                    pix.tiles.iter().map(ColorImage::height).sum(),
                ];
                let tiles = pix
                    .tiles
                    .into_iter()
                    .enumerate()
                    .map(|(index, tile)| {
                        ctx.load_texture(format!("{key:?}-{index}"), tile, TextureOptions::LINEAR)
                    })
                    .collect();
                Arc::new(PageTexture {
                    original: pix.original,
                    size,
                    tiles,
                })
            });
            let cover = matches!(key, Key::Cover(_));
            let incoming = texture.as_ref().map_or(0, |t| t.pixels());
            let max_items = if cover { 90 } else { 6 };
            loop {
                let group = self
                    .items
                    .iter()
                    .filter(|(k, _)| matches!(k, Key::Cover(_)) == cover);
                let used: usize = group
                    .clone()
                    .filter_map(|(_, (tex, _))| tex.as_ref().ok())
                    .map(|t| t.pixels())
                    .sum();
                if group.clone().count() < max_items
                    && (cover || used + incoming <= CACHED_PAGE_PIXELS)
                {
                    break;
                }
                let Some(old) = group.min_by_key(|(_, (_, age))| age).map(|(k, _)| *k) else {
                    break;
                };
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
    pub fn cover(&mut self, s: &Series) -> Option<Result<TextureHandle, String>> {
        self.get(Key::Cover(s.id), || Job::Cover(s.clone()))
            .map(|result| result.map(|page| page.tiles[0].clone()))
    }
    pub fn page(&mut self, c: &Chapter, n: usize) -> Option<Texture> {
        self.get(Key::Page(c.id, n), || Job::Page(c.clone(), n))
    }
    pub fn retry(&mut self, key: Key) {
        self.items.remove(&key);
    }
}

#[test]
fn webtoon_width_depends_on_device_and_pixel_budget() {
    assert_eq!(scaled_size(800, 32768, false, 4096), (800, 32768));
    assert_eq!(scaled_size(4096, 8192, false, 2048), (2048, 4096));
    assert_eq!(scaled_size(2048, 65536, false, 4096), (1024, 32768));
    assert_eq!(scaled_size(800, 1600, true, 4096), (240, 480));
}
