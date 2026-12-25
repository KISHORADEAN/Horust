// Pixel coordinates are expressed on a 64-unit square for every platform.
pub fn render(size: u32) -> image::RgbaImage {
    image::RgbaImage::from_fn(size, size, |x, y| {
        let scale = 64. / size as f32;
        let dx = ((x as f32 + 0.5) * scale - 32.).abs();
        let y = (y as f32 + 0.5) * scale;
        let ink = (2.5..=22.).contains(&dx) && ((22. - dx / 3.)..(52. - dx / 3.)).contains(&y);
        let page = (3.0..=17.).contains(&dx) && ((15. - dx / 3.)..(18. - dx / 3.)).contains(&y);
        let outside =
            (dx - 19.).max(0.).powi(2) + ((y - 32.).abs() - 19.).max(0.).powi(2) > 12.5 * 12.5;
        image::Rgba(if outside {
            [0, 0, 0, 0]
        } else if ink || page {
            [37, 21, 24, 255]
        } else {
            [255, 126, 96, 255]
        })
    })
}
