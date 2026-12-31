use super::{Options, volume::Volume};
use crate::{Series, library::scan};
use ab_glyph::{Font, FontRef, PxScale, ScaleFont, point};
use anyhow::{Context, Result, ensure};
use image::{DynamicImage, Rgb, RgbImage};
use std::{
    fs::File,
    io::Read,
    path::{Path, PathBuf},
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Cover {
    None,
    SourceOrText,
    Text,
    Local(PathBuf),
    Provided(Vec<u8>),
}

pub fn load(path: &Path) -> Result<DynamicImage> {
    let file = File::open(path).context("Cannot open cover image.")?;
    let mut bytes = Vec::new();
    file.take(scan::MAX_IMAGE + 1).read_to_end(&mut bytes)?;
    decode(&bytes)
}
fn decode(bytes: &[u8]) -> Result<DynamicImage> {
    ensure!(
        bytes.len() as u64 <= scan::MAX_IMAGE,
        "Cover exceeds 64 MiB."
    );
    scan::decode(bytes).context("Invalid or unsupported cover image.")
}

pub fn render(
    series: &Series,
    volume: &Volume,
    options: &Options,
) -> Result<Option<(DynamicImage, &'static str)>> {
    let (w, h) = options.dimensions()?;
    let result = match &volume.cover {
        Cover::None => return Ok(None),
        Cover::SourceOrText => match scan::source_cover(series)? {
            Some(image) => (image, "Series cover"),
            None => (
                text_cover(&series.title, &volume.label(), w, h)?,
                "Generated text cover",
            ),
        },
        Cover::Text => (
            text_cover(&series.title, &volume.label(), w, h)?,
            "Generated text cover",
        ),
        Cover::Local(path) => (load(path)?, "Local image"),
        Cover::Provided(data) => (decode(data)?, "Provided image"),
    };
    Ok(Some((
        result.0.resize(w, h, image::imageops::FilterType::Lanczos3),
        result.1,
    )))
}

fn text_cover(title: &str, subtitle: &str, w: u32, h: u32) -> Result<DynamicImage> {
    let mut canvas = RgbImage::from_pixel(w, h, Rgb([248, 245, 238]));
    let font = FontRef::try_from_slice(epaint_default_fonts::UBUNTU_LIGHT)?;
    let title = title.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut size = w as f32 * 0.082;
    let mut lines;
    loop {
        let scaled = font.as_scaled(size);
        lines = vec![String::new()];
        let mut width = 0.;
        for ch in title.chars() {
            let advance = scaled.h_advance(font.glyph_id(ch));
            if width + advance > w as f32 * 0.82 && width > 0. {
                lines.push(String::new());
                width = 0.;
            }
            lines.last_mut().unwrap().push(ch);
            width += advance;
        }
        if lines.len() as f32 * size * 1.3 < h as f32 * 0.48 {
            break;
        }
        size *= 0.85;
        ensure!(
            size >= 12.,
            "Title is too long for a text cover. Choose a shorter title or an image."
        );
    }
    let mut baseline = h as f32 * 0.45 - lines.len() as f32 * size * 0.65 + size;
    for line in lines {
        draw(&mut canvas, &font, &line, size, baseline);
        baseline += size * 1.3;
    }
    let sub = subtitle.split(" — ").next().unwrap_or_default();
    draw(&mut canvas, &font, sub, w as f32 * 0.048, h as f32 * 0.76);
    Ok(canvas.into())
}

fn draw(canvas: &mut RgbImage, font: &FontRef<'_>, line: &str, size: f32, baseline: f32) {
    let scaled = font.as_scaled(size);
    let width: f32 = line
        .chars()
        .map(|c| scaled.h_advance(font.glyph_id(c)))
        .sum();
    let mut offset = (canvas.width() as f32 - width) / 2.;
    for ch in line.chars() {
        let id = font.glyph_id(ch);
        let glyph = id.with_scale_and_position(PxScale::from(size), point(offset, baseline));
        offset += scaled.h_advance(id);
        if let Some(glyph) = font.outline_glyph(glyph) {
            let bounds = glyph.px_bounds();
            glyph.draw(|x, y, alpha| {
                let x = x as i32 + bounds.min.x as i32;
                let y = y as i32 + bounds.min.y as i32;
                if let Some(pixel) = canvas.get_pixel_mut_checked(x as u32, y as u32) {
                    for channel in &mut pixel.0 {
                        *channel = (*channel as f32 * (1. - alpha) + 28. * alpha) as u8;
                    }
                }
            })
        }
    }
}
