//! Draws the README hero banner: the mcpgrader lockup, a tagline and three report cards fanned on a
//! rounded panel.
//!
//! `cargo run -p mcpgrader-report --example readme_cards -- <out.png> <lockup.svg> <front.png> <middle.png> <back.png>`
//!
//! `cargo run -p mcpgrader-report --example readme_cards -- --compare <a.png> <b.png>` checks that two
//! images match: the same size and no channel more than `TOLERANCE` apart, which absorbs rounding
//! differences between CPU architectures.
//!
//! `scripts/readme-cards.sh` makes the three card PNGs and runs this. The cards are drawn onto the
//! panel with tiny-skia and the panel and shadows with resvg, so the output does not depend on the
//! machine.

use std::fs::File;
use std::io::BufWriter;

use anyhow::{Context, Result, bail};
use resvg::tiny_skia::{
    FillRule, FilterQuality, Paint, Path, PathBuilder, Pattern, Pixmap, PixmapPaint, SpreadMode,
    Transform,
};
use resvg::usvg;

const WIDTH: u32 = 1600;
const HEIGHT: u32 = 640;
/// The fan of cards is laid out at full size and then scaled into the right part of the banner.
const FAN_SCALE: f32 = 0.66;
const FAN_X: f32 = 560.0;
const FAN_Y: f32 = 50.0;
const GEIST_400: &[u8] = include_bytes!("../site/fonts/geist-400.ttf");
const GEIST_600: &[u8] = include_bytes!("../site/fonts/geist-600.ttf");
const TAGLINE: [&str; 2] = ["Report cards for", "MCP servers and CLIs"];
const SUBLINE: [&str; 2] = [
    "Grade any MCP server or CLI A\u{2013}F, offline,",
    "with a fix for every finding.",
];
const CARD_W: f32 = 1200.0;
const CARD_H: f32 = 630.0;
const CARD_RADIUS: f32 = 28.0;
const TOLERANCE: u8 = 8;

/// Where one card goes: the centre of the card, its rotation in degrees and its scale.
struct Placement {
    x: f32,
    y: f32,
    degrees: f32,
    scale: f32,
}

/// Back to front: the CLI card on the left, the degraded server in the middle, the main card in front on
/// the right. Each card's grade letter stays visible.
const PLACEMENTS: [Placement; 3] = [
    Placement {
        x: 520.0,
        y: 350.0,
        degrees: -6.0,
        scale: 0.6,
    },
    Placement {
        x: 790.0,
        y: 405.0,
        degrees: -2.0,
        scale: 0.6,
    },
    Placement {
        x: 1060.0,
        y: 440.0,
        degrees: 3.0,
        scale: 0.66,
    },
];

fn fan() -> Transform {
    Transform::from_translate(FAN_X, FAN_Y).pre_scale(FAN_SCALE, FAN_SCALE)
}

fn card_transform(p: &Placement) -> Transform {
    fan()
        .pre_translate(p.x, p.y)
        .pre_rotate(p.degrees)
        .pre_scale(p.scale, p.scale)
        .pre_translate(-CARD_W / 2.0, -CARD_H / 2.0)
}

fn svg_transform(p: &Placement, dy: f32) -> String {
    format!(
        "translate({FAN_X} {FAN_Y}) scale({FAN_SCALE}) translate({} {}) rotate({}) scale({}) translate({} {})",
        p.x,
        p.y + dy,
        p.degrees,
        p.scale,
        -CARD_W / 2.0,
        -CARD_H / 2.0
    )
}

fn render_svg(svg: &str, pixmap: &mut Pixmap) -> Result<()> {
    let mut db = usvg::fontdb::Database::new();
    for data in [GEIST_400, GEIST_600] {
        db.load_font_data(data.to_vec());
    }
    db.set_sans_serif_family("Geist");
    let options = usvg::Options {
        font_family: "Geist".to_string(),
        ..usvg::Options::default()
    };
    let fonts = usvg::FontdbResolver::new(move || db);
    let resolvers = usvg::Resolvers {
        font: &fonts,
        ..usvg::Resolvers::default()
    };
    let tree = usvg::Tree::from_str(svg, &options, &resolvers).context("reading the SVG")?;
    resvg::render(&tree, Transform::identity(), &mut pixmap.as_mut());
    Ok(())
}

fn panel() -> String {
    format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="{WIDTH}" height="{HEIGHT}" viewBox="0 0 {WIDTH} {HEIGHT}">
<defs><linearGradient id="bg" x1="0" y1="0" x2="1" y2="1"><stop offset="0" stop-color="#dfe3ea"/><stop offset="1" stop-color="#c3cad6"/></linearGradient></defs>
<rect width="{WIDTH}" height="{HEIGHT}" rx="44" fill="url(#bg)"/>
</svg>"##
    )
}

/// The left column: the lockup (outlined paths, no font) scaled to 470 px wide, the tagline and the
/// subline in the card renderer's embedded Geist.
fn title(lockup: &str) -> Result<String> {
    let start = lockup.find('>').context("the lockup is not an SVG")? + 1;
    let end = lockup.rfind("</svg>").context("the lockup is not an SVG")?;
    let inner = lockup[start..end].replace("<title>mcpgrader</title>", "");
    let line = |text: &str, y: u32, size: u32, weight: u32, fill: &str| {
        format!(
            r##"<text x="88" y="{y}" font-family="Geist" font-size="{size}" font-weight="{weight}" fill="{fill}">{text}</text>"##
        )
    };
    Ok(format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="{WIDTH}" height="{HEIGHT}" viewBox="0 0 {WIDTH} {HEIGHT}">
<g transform="translate(84 168) scale(1.6)">{inner}</g>
{}{}{}{}
</svg>"##,
        line(TAGLINE[0], 352, 46, 600, "#0b1220"),
        line(TAGLINE[1], 408, 46, 600, "#0b1220"),
        line(SUBLINE[0], 462, 22, 400, "#334155"),
        line(SUBLINE[1], 494, 22, 400, "#334155"),
    ))
}

fn shadow(p: &Placement) -> String {
    format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="{WIDTH}" height="{HEIGHT}" viewBox="0 0 {WIDTH} {HEIGHT}">
<rect width="{CARD_W}" height="{CARD_H}" rx="{CARD_RADIUS}" fill="#0b1220" fill-opacity="0.55" transform="{}"/>
</svg>"##,
        svg_transform(p, 22.0)
    )
}

/// Blur the pixmap with three box passes (close to a Gaussian), in integer arithmetic so the result
/// is the same on every machine.
fn blur(pixmap: &mut Pixmap, radius: usize) {
    let (w, h) = (WIDTH as usize, HEIGHT as usize);
    let window = (2 * radius + 1) as u32;
    let data = pixmap.data_mut();
    let mut line = vec![0u8; w.max(h) * 4];
    for _ in 0..3 {
        for horizontal in [true, false] {
            let (lines, len, step, stride) = if horizontal {
                (h, w, 4, w * 4)
            } else {
                (w, h, w * 4, 4)
            };
            for l in 0..lines {
                let base = l * stride;
                for channel in 0..4 {
                    let at = |i: isize| -> u32 {
                        if i < 0 || i >= len as isize {
                            0
                        } else {
                            u32::from(data[base + i as usize * step + channel])
                        }
                    };
                    let mut sum: u32 = (-(radius as isize)..=radius as isize).map(at).sum();
                    for i in 0..len {
                        line[i * 4 + channel] = ((sum + window / 2) / window) as u8;
                        sum += at((i + radius + 1) as isize);
                        sum -= at(i as isize - radius as isize);
                    }
                }
                for i in 0..len {
                    let at = base + i * step;
                    data[at..at + 4].copy_from_slice(&line[i * 4..i * 4 + 4]);
                }
            }
        }
    }
}

fn rounded_rect() -> Result<Path> {
    let (w, h, r) = (CARD_W, CARD_H, CARD_RADIUS);
    let k = 0.552_284_8 * r;
    let mut b = PathBuilder::new();
    b.move_to(r, 0.0);
    b.line_to(w - r, 0.0);
    b.cubic_to(w - r + k, 0.0, w, r - k, w, r);
    b.line_to(w, h - r);
    b.cubic_to(w, h - r + k, w - r + k, h, w - r, h);
    b.line_to(r, h);
    b.cubic_to(r - k, h, 0.0, h - r + k, 0.0, h - r);
    b.line_to(0.0, r);
    b.cubic_to(0.0, r - k, r - k, 0.0, r, 0.0);
    b.close();
    b.finish().context("building the card outline")
}

fn read_card(path: &str) -> Result<Pixmap> {
    let file = File::open(path).with_context(|| format!("opening {path}"))?;
    let mut decoder = png::Decoder::new(std::io::BufReader::new(file));
    decoder.set_transformations(png::Transformations::EXPAND);
    let mut reader = decoder
        .read_info()
        .with_context(|| format!("reading {path}"))?;
    let mut buf = vec![0; reader.output_buffer_size().context("image too large")?];
    let info = reader
        .next_frame(&mut buf)
        .with_context(|| format!("decoding {path}"))?;
    let channels = match info.color_type {
        png::ColorType::Rgb => 3,
        png::ColorType::Rgba => 4,
        _ => 0,
    };
    if (info.width, info.height) != (1200, 630)
        || channels == 0
        || info.bit_depth != png::BitDepth::Eight
    {
        bail!("{path} is not a 1200x630 RGB report card");
    }
    let mut pixmap = Pixmap::new(info.width, info.height).context("allocating a card")?;
    for (dst, src) in pixmap
        .data_mut()
        .as_chunks_mut::<4>()
        .0
        .iter_mut()
        .zip(buf.chunks_exact(channels))
    {
        dst.copy_from_slice(&[src[0], src[1], src[2], 255]);
    }
    Ok(pixmap)
}

fn write_png(path: &str, pixmap: &Pixmap) -> Result<()> {
    let mut data = Vec::with_capacity(pixmap.data().len());
    for pixel in pixmap.pixels() {
        let c = pixel.demultiply();
        data.extend_from_slice(&[c.red(), c.green(), c.blue(), c.alpha()]);
    }
    let file = File::create(path).with_context(|| format!("creating {path}"))?;
    let mut encoder = png::Encoder::new(BufWriter::new(file), WIDTH, HEIGHT);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.set_compression(png::Compression::High);
    let mut writer = encoder.write_header()?;
    writer.write_image_data(&data)?;
    writer.finish()?;
    Ok(())
}

fn read_rgba(path: &str) -> Result<(u32, u32, Vec<u8>)> {
    let file = File::open(path).with_context(|| format!("opening {path}"))?;
    let mut decoder = png::Decoder::new(std::io::BufReader::new(file));
    decoder.set_transformations(png::Transformations::EXPAND);
    let mut reader = decoder
        .read_info()
        .with_context(|| format!("reading {path}"))?;
    let mut buf = vec![0; reader.output_buffer_size().context("image too large")?];
    let info = reader
        .next_frame(&mut buf)
        .with_context(|| format!("decoding {path}"))?;
    if info.color_type != png::ColorType::Rgba || info.bit_depth != png::BitDepth::Eight {
        bail!("{path} is not an 8-bit RGBA PNG");
    }
    buf.truncate(info.buffer_size());
    Ok((info.width, info.height, buf))
}

fn compare(a: &str, b: &str) -> Result<()> {
    let (a, b) = (read_rgba(a)?, read_rgba(b)?);
    if (a.0, a.1) != (b.0, b.1) {
        bail!(
            "the images differ in size: {}x{} and {}x{}",
            a.0,
            a.1,
            b.0,
            b.1
        );
    }
    let worst =
        a.2.iter()
            .zip(&b.2)
            .map(|(x, y)| x.abs_diff(*y))
            .max()
            .unwrap_or(0);
    if worst > TOLERANCE {
        bail!("the images differ: a channel is off by {worst} (at most {TOLERANCE} is allowed)");
    }
    Ok(())
}

fn main() -> Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if let [flag, a, b] = args.as_slice()
        && flag == "--compare"
    {
        return compare(a, b);
    }
    let [out, lockup, front, middle, back] = args.as_slice() else {
        bail!("usage: readme_cards <out.png> <lockup.svg> <front.png> <middle.png> <back.png>");
    };
    let lockup = std::fs::read_to_string(lockup).with_context(|| format!("reading {lockup}"))?;
    let mut canvas = Pixmap::new(WIDTH, HEIGHT).context("allocating the image")?;
    render_svg(&panel(), &mut canvas)?;
    render_svg(&title(&lockup)?, &mut canvas)?;

    let outline = rounded_rect()?;
    for (card, placement) in [back, middle, front].into_iter().zip(&PLACEMENTS) {
        let mut layer = Pixmap::new(WIDTH, HEIGHT).context("allocating a layer")?;
        render_svg(&shadow(placement), &mut layer)?;
        blur(&mut layer, 10);
        canvas.draw_pixmap(
            0,
            0,
            layer.as_ref(),
            &PixmapPaint::default(),
            Transform::identity(),
            None,
        );
        let pixmap = read_card(card)?;
        let paint = Paint {
            shader: Pattern::new(
                pixmap.as_ref(),
                SpreadMode::Pad,
                FilterQuality::Bicubic,
                1.0,
                Transform::identity(),
            ),
            anti_alias: true,
            ..Paint::default()
        };
        canvas.fill_path(
            &outline,
            &paint,
            FillRule::Winding,
            card_transform(placement),
            None,
        );
    }
    write_png(out, &canvas)
}
