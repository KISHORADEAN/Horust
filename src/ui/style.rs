use eframe::egui::*;
use std::sync::Arc;

pub const CORAL: Color32 = Color32::from_rgb(255, 126, 96);
pub const INK: Color32 = Color32::from_rgb(37, 21, 24);
pub const PAPER: Color32 = Color32::from_rgb(255, 241, 219);
pub const SKY: Color32 = Color32::from_rgb(43, 44, 62);

pub fn theme(ctx: &Context, dark: bool) {
    let mut v = if dark {
        Visuals::dark()
    } else {
        Visuals::light()
    };
    let rgb = Color32::from_rgb;
    let (bg, surface, raised, border, fg, muted) = if dark {
        (
            rgb(22, 23, 29),
            rgb(30, 32, 40),
            rgb(43, 46, 56),
            rgb(53, 56, 68),
            rgb(245, 243, 241),
            rgb(168, 173, 189),
        )
    } else {
        (
            rgb(248, 247, 244),
            rgb(255, 255, 255),
            rgb(235, 233, 231),
            rgb(222, 220, 217),
            rgb(38, 36, 44),
            rgb(94, 94, 109),
        )
    };
    v.panel_fill = bg;
    v.window_fill = surface;
    v.faint_bg_color = surface;
    v.extreme_bg_color = surface;
    v.widgets.noninteractive.bg_stroke = Stroke::new(1_f32, border);
    v.widgets.noninteractive.fg_stroke.color = fg;
    v.widgets.inactive.fg_stroke.color = fg;
    v.widgets.inactive.weak_bg_fill = raised;
    v.widgets.inactive.bg_stroke = Stroke::NONE;
    v.widgets.hovered.bg_stroke = Stroke::new(1_f32, CORAL);
    v.widgets.active.bg_stroke = Stroke::new(1_f32, CORAL);
    v.widgets.hovered.weak_bg_fill = border;
    v.override_text_color = Some(fg);
    v.selection.bg_fill = CORAL.gamma_multiply(0.42);
    v.selection.stroke = Stroke::new(1_f32, fg);
    v.hyperlink_color = if dark { CORAL } else { rgb(175, 56, 31) };
    v.widgets.noninteractive.weak_bg_fill = muted;
    v.window_corner_radius = 12.into();
    v.button_frame = true;
    ctx.set_visuals(v);
    ctx.style_mut(|s| {
        s.spacing.item_spacing = vec2(10., 10.);
        s.spacing.button_padding = vec2(14., 8.);
        s.spacing.interact_size.y = 34.;
        s.spacing.combo_height = 340.;
        s.text_styles
            .insert(TextStyle::Body, FontId::proportional(15.));
        s.text_styles
            .insert(TextStyle::Button, FontId::proportional(14.));
        s.text_styles
            .insert(TextStyle::Heading, FontId::proportional(25.));
        for w in [
            &mut s.visuals.widgets.inactive,
            &mut s.visuals.widgets.hovered,
            &mut s.visuals.widgets.active,
        ] {
            w.corner_radius = 8.into();
        }
    });
}

pub fn fonts(ctx: &Context) {
    // Use an installed CJK font for untranslated titles and filenames.
    for path in [
        "/Library/Fonts/Arial Unicode.ttf",
        "/System/Library/Fonts/ヒラギノ角ゴシック W3.ttc",
        "C:/Windows/Fonts/YuGothM.ttc",
        "C:/Windows/Fonts/msyh.ttc",
        "C:/Windows/Fonts/msgothic.ttc",
        "/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc",
        "/usr/share/fonts/noto-cjk/NotoSansCJK-Regular.ttc",
    ] {
        if let Ok(bytes) = std::fs::read(path) {
            let mut fonts = FontDefinitions::default();
            fonts
                .font_data
                .insert("cjk".into(), Arc::new(FontData::from_owned(bytes)));
            fonts
                .families
                .get_mut(&FontFamily::Proportional)
                .unwrap()
                .push("cjk".into());
            ctx.set_fonts(fonts);
            break;
        }
    }
}

pub fn dim(ui: &Ui) -> Color32 {
    ui.visuals().widgets.noninteractive.weak_bg_fill
}
pub fn accent(ui: &Ui) -> Color32 {
    ui.visuals().hyperlink_color
}
pub fn surface(ui: &Ui) -> Color32 {
    ui.visuals().faint_bg_color
}
pub fn line(ui: &Ui) -> Stroke {
    ui.visuals().widgets.noninteractive.bg_stroke
}
pub fn card(ui: &Ui) -> Frame {
    Frame::new()
        .inner_margin(16)
        .corner_radius(14)
        .fill(surface(ui))
        .stroke(line(ui))
}
pub fn primary(label: &str) -> Button<'_> {
    Button::new(RichText::new(label).color(INK).strong())
        .fill(CORAL)
        .corner_radius(9)
}
pub fn note(ui: &mut Ui, text: impl Into<String>) {
    ui.label(RichText::new(text).color(dim(ui)).size(13.));
}
pub fn short(ui: &mut Ui, text: &str, size: f32, color: Color32) -> Response {
    ui.add(Label::new(RichText::new(text).size(size).color(color)).truncate())
        .on_hover_text(text)
}

pub fn logo(p: &Painter, rect: Rect) {
    p.rect_filled(rect, 9, CORAL);
    let q = |x, y| rect.lerp_inside(vec2(x, y));
    for s in [0.0, 1.] {
        let a = |x: f32, y| q((x - s).abs(), y);
        p.add(Shape::convex_polygon(
            vec![a(0.16, 0.24), a(0.46, 0.34), a(0.46, 0.81), a(0.16, 0.70)],
            INK,
            Stroke::NONE,
        ));
        p.line_segment([a(0.23, 0.18), a(0.46, 0.25)], Stroke::new(1.5_f32, INK));
    }
}

#[derive(Clone, Copy)]
pub enum Icon {
    Books,
    Heart,
    Clock,
    New,
    Globe,
    Settings,
    Folder,
    File,
    Stack,
    Bolt,
}
pub fn icon(p: &Painter, center: Pos2, kind: Icon, color: Color32) {
    let at = |x, y| center + vec2(x, y);
    let stroke = Stroke::new(1.65_f32, color);
    let path = |pts: &[(f32, f32)]| {
        p.add(Shape::line(
            pts.iter().map(|&(x, y)| at(x, y)).collect(),
            stroke,
        ));
    };
    let circle = |r| {
        p.circle_stroke(center, r, stroke);
    };
    match kind {
        Icon::Books => {
            for x in [-8., -4., 0.] {
                path(&[(x, -8.), (x, 8.)]);
            }
            path(&[(4., -7.), (8., 8.)]);
        }
        Icon::Heart => path(&[
            (0., 8.),
            (-8., 0.),
            (-9., -4.),
            (-7., -7.),
            (-3., -8.),
            (0., -5.),
            (3., -8.),
            (7., -7.),
            (9., -4.),
            (8., 0.),
            (0., 8.),
        ]),
        Icon::Clock => {
            circle(8.5);
            path(&[(0., -5.), (0., 0.), (4., 2.)]);
        }
        Icon::New => {
            path(&[(-7., -1.), (-7., -6.), (-2., -6.)]);
            path(&[
                (-7., -6.),
                (0., -8.),
                (5., -6.),
                (8., -2.),
                (8., 3.),
                (4., 7.),
                (-1., 8.),
                (-6., 6.),
                (-8., 3.),
            ]);
        }
        Icon::Globe => {
            circle(8.5);
            path(&[(-8., 0.), (8., 0.)]);
            for s in [-1., 1.] {
                path(&[(0., -8.), (s * 3., -4.), (s * 3., 4.), (0., 8.)]);
            }
        }
        Icon::Settings => {
            for (y, x) in [(-6., 3.), (0., -3.), (6., 4.)] {
                path(&[(-9., y), (x - 2., y)]);
                path(&[(x + 2., y), (9., y)]);
                p.circle_stroke(at(x, y), 2., stroke);
            }
        }
        Icon::Folder => path(&[
            (-9., -7.),
            (-3., -7.),
            (0., -4.),
            (9., -4.),
            (9., 7.),
            (-9., 7.),
            (-9., -7.),
        ]),
        Icon::File => {
            path(&[
                (-6., -9.),
                (2., -9.),
                (7., -4.),
                (7., 9.),
                (-6., 9.),
                (-6., -9.),
            ]);
            path(&[(2., -9.), (2., -4.), (7., -4.)]);
            path(&[(-3., 2.), (3., 2.)]);
            path(&[(-3., 5.), (1., 5.)]);
        }
        Icon::Stack => {
            path(&[(-10., -4.), (0., -9.), (10., -4.), (0., 1.), (-10., -4.)]);
            for y in [0., 4.] {
                path(&[(-10., y), (0., y + 5.), (10., y)]);
            }
        }
        Icon::Bolt => {
            path(&[
                (2., -9.),
                (-5., 1.),
                (0., 1.),
                (-2., 9.),
                (5., -1.),
                (0., -1.),
                (2., -9.),
            ]);
        }
    }
}

// Original vector landscape for the empty shelf.
pub fn dusk(p: &Painter, r: Rect) {
    let p = p.with_clip_rect(r.intersect(p.clip_rect()));
    p.rect_filled(r, 18, SKY);
    let w = r.width().min(610.);
    let pt = |x: f32, y: f32| pos2(r.right() - w * (1. - x), r.top() + r.height() * y);
    let sun = pt(0.72, 0.44);
    let radius = r.height() * 0.29;
    p.circle_filled(sun, radius, CORAL);
    for i in 0..14 {
        let f = i as f32;
        let y = sun.y + f * 4.;
        p.line_segment(
            [pos2(sun.x - radius, y), pos2(sun.x + radius, y)],
            Stroke::new(0.3 + f * 0.15, SKY),
        );
    }
    let rgb = Color32::from_rgb;
    for (a, b, y) in [
        (0.25, 0.59, 0.34),
        (0.38, 0.63, 0.36),
        (0.81, 0.98, 0.22),
        (0.86, 1., 0.24),
        (0.2, 0.44, 0.6),
    ] {
        p.line_segment([pt(a, y), pt(b, y)], Stroke::new(1_f32, rgb(128, 111, 119)));
    }
    for (h, f, c) in [
        (0.68, 2.1, rgb(81, 76, 95)),
        (0.8, 3.4, rgb(57, 55, 77)),
        (0.98, 1.4, rgb(28, 30, 47)),
    ] {
        let mut prev = pt(0., 1.);
        for i in 1..=110 {
            let x = i as f32 / 110.;
            let noise = (x * 112. + f).sin() * 0.008 + (x * 53.).cos() * 0.012;
            let y = h + (x * 9. + f).cos() * 0.08 + noise + (0.27 - x).max(0.) * 1.9;
            let next = pt(x, y.min(1.));
            p.add(Shape::convex_polygon(
                vec![prev, next, pt(x, 1.), pos2(prev.x, r.bottom())],
                c,
                Stroke::NONE,
            ));
            prev = next;
        }
    }
    let ink = rgb(23, 25, 40);
    // Silhouette of a torii gate on a ridge.
    let o = pt(0.74, 0.55);
    let s = r.height() / 260.;
    let a = |x, y| o + vec2(x, y) * s;
    for sign in [-1., 1.] {
        p.line_segment(
            [a(sign * 29., -2.), a(sign * 33., 102.)],
            Stroke::new(9. * s, ink),
        );
        p.line_segment(
            [a(sign * 24., 30.), a(sign * 32., 22.)],
            Stroke::new(4. * s, ink),
        );
    }
    p.line_segment([a(-46., 19.), a(46., 19.)], Stroke::new(5. * s, ink));
    p.line_segment([a(0., 0.), a(0., 20.)], Stroke::new(7. * s, ink));
    for i in -5..5 {
        let x = i as f32;
        p.line_segment(
            [
                a(x * 11., -0.32 * x * x),
                a((x + 1.) * 11., -0.32 * (x + 1.).powi(2)),
            ],
            Stroke::new(8. * s, ink),
        );
    }
    for (x, y, k) in [(0.52, 0.26, 1.), (0.46, 0.23, 0.65), (0.55, 0.19, 0.6)] {
        let b = pt(x, y);
        p.add(Shape::line(
            vec![
                b + vec2(-10., -4.) * k,
                b,
                b + vec2(4., -5.) * k,
                b + vec2(9., -6.) * k,
            ],
            Stroke::new(1.7_f32, PAPER),
        ));
    }
    for i in 0..18 {
        let x = 0.4 + i as f32 * 0.038;
        let h = (i as f32 * 3.86).sin() * 0.03 + 0.1 + (x - 0.65).abs() * 0.35;
        for j in 0..3 {
            let y = 0.99 - j as f32 * h * 0.27;
            let d = (3 - j) as f32 * 0.011;
            p.add(Shape::convex_polygon(
                vec![pt(x - d, y), pt(x, y - h * 0.6), pt(x + d, y)],
                ink,
                Stroke::NONE,
            ));
        }
    }
    p.rect_filled(Rect::from_min_max(pt(0.44, 0.975), r.max), 0, ink);
}
