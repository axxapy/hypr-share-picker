use crate::{config::Config, gesture::display_button, model::Rect};
use cosmic_text::{
    Attrs, Buffer, Color as Ink, Family, FontSystem, Metrics, Shaping, SwashCache, Weight, Wrap,
};
use tiny_skia::{BlendMode, Color, FillRule, Paint, PathBuilder, PixmapMut, Stroke, Transform};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Highlight {
    None,
    Display,
    Window(Rect, String),
    Drag(Option<Rect>),
}

pub struct Renderer {
    fonts: FontSystem,
    cache: SwashCache,
}

// wl_shm ARGB8888 is premultiplied BGRA in little-endian memory. Swap the
// paint channels, not every pixel in a full-screen buffer on every frame.
fn color([r, g, b, a]: [f64; 4]) -> Color {
    Color::from_rgba(b as f32, g as f32, r as f32, a as f32).unwrap()
}

fn box_fill(canvas: &mut PixmapMut<'_>, rect: Rect, fill: Color, scale: f32) {
    if let Some(r) =
        tiny_skia::Rect::from_xywh(rect.x as f32, rect.y as f32, rect.w as f32, rect.h as f32)
    {
        let mut paint = Paint {
            blend_mode: BlendMode::Source,
            anti_alias: false,
            ..Default::default()
        };
        paint.set_color(fill);
        canvas.fill_rect(r, &paint, Transform::from_scale(scale, scale), None);
    }
}

fn mask(canvas: &mut PixmapMut<'_>, r: Rect, cfg: &Config, scale: f32) {
    let width = cfg.width as i32;
    if width > 0 {
        box_fill(canvas, r, color(cfg.border), scale);
    }
    box_fill(
        canvas,
        Rect {
            x: r.x + width,
            y: r.y + width,
            w: r.w - 2 * width,
            h: r.h - 2 * width,
        },
        Color::TRANSPARENT,
        scale,
    );
}

fn capsule(canvas: &mut PixmapMut<'_>, r: Rect, fill: Color, scale: f32) {
    let radius = r.h.min(r.w) as f32 * 0.5;
    let left = r.x as f32 + radius;
    let right = (r.x + r.w) as f32 - radius;
    let mid = r.y as f32 + r.h as f32 / 2.;
    let top = mid - radius;
    let bottom = mid + radius;
    let k = 0.5522848 * radius;
    let mut path = PathBuilder::new();
    path.move_to(left, top);
    path.line_to(right, top);
    path.cubic_to(right + k, top, right + radius, mid - k, right + radius, mid);
    path.cubic_to(right + radius, mid + k, right + k, bottom, right, bottom);
    path.line_to(left, bottom);
    path.cubic_to(left - k, bottom, left - radius, mid + k, left - radius, mid);
    path.cubic_to(left - radius, mid - k, left - k, top, left, top);
    path.close();
    let Some(path) = path.finish() else { return };
    let transform = Transform::from_scale(scale, scale);
    let mut paint = Paint::default();
    paint.set_color(fill);
    canvas.fill_path(&path, &paint, FillRule::Winding, transform, None);
    paint.set_color_rgba8(255, 204, 181, 128);
    canvas.stroke_path(&path, &paint, &Stroke::default(), transform, None);
}

impl Renderer {
    pub fn new() -> Self {
        Self {
            fonts: FontSystem::new(),
            cache: SwashCache::new(),
        }
    }

    fn text(&mut self, text: &str, cfg: &Config, scale: f32, max_width: f32) -> (Buffer, f32) {
        let size = cfg.size * scale;
        let mut buffer = Buffer::new(&mut self.fonts, Metrics::new(size, size * 1.3));
        buffer.set_wrap(&mut self.fonts, Wrap::None);
        let family = match cfg.family.to_ascii_lowercase().as_str() {
            "sans" | "sans-serif" => Family::SansSerif,
            "monospace" => Family::Monospace,
            "serif" => Family::Serif,
            _ => Family::Name(&cfg.family),
        };
        let attrs = Attrs::new().family(family).weight(Weight(cfg.weight));
        let mut shape = |s: &str| {
            buffer.set_text(&mut self.fonts, s, &attrs, Shaping::Advanced);
            buffer.layout_runs().next().map_or(0., |run| run.line_w)
        };
        let line: String = text
            .chars()
            .take(512)
            .map(|c| if c.is_control() { ' ' } else { c })
            .collect();
        let mut width = shape(&line);
        if width > max_width {
            let breaks: Vec<_> = line.char_indices().map(|(i, _)| i).collect();
            let count =
                breaks.partition_point(|&i| shape(&format!("{}…", &line[..i])) <= max_width);
            let end = breaks[count.saturating_sub(1)];
            width = shape(&format!("{}…", &line[..end]));
        }
        (buffer, width)
    }

    fn pill(
        &mut self,
        canvas: &mut PixmapMut<'_>,
        cfg: &Config,
        scale: f32,
        mut bounds: Rect,
        text: &str,
        button: Option<bool>,
    ) {
        let (buffer, tw) = self.text(text, cfg, scale, (bounds.w - 36).max(1) as f32 * scale);
        let cx = (bounds.x as f32 + bounds.w as f32 * 0.5) * scale;
        let cy = (bounds.y as f32 + bounds.h as f32 * 0.5) * scale;
        if button.is_none() {
            let width = ((tw / scale).ceil() as i32 + 36).min(bounds.w);
            bounds.x += (bounds.w - width) / 2;
            bounds.w = width;
        }
        let (fill, ink) = if button == Some(true) {
            let [r, g, b, _] = cfg.border;
            (color([r, g, b, 1.]), Ink::rgb(17, 17, 27))
        } else {
            (Color::from_rgba8(46, 30, 30, 247), Ink::rgb(219, 227, 255))
        };
        capsule(canvas, bounds, fill, scale);
        let x0 = (cx - tw * 0.5).round() as i32;
        let y0 = (cy - buffer.metrics().line_height * 0.5).round() as i32;
        let (width, height) = (canvas.width() as i32, canvas.height() as i32);
        let bytes = canvas.data_mut();
        buffer.draw(
            &mut self.fonts,
            &mut self.cache,
            ink,
            |x, y, _, _, pixel| {
                let (x, y) = (x0 + x, y0 + y);
                if x < 0 || x >= width || y < 0 || y >= height {
                    return;
                }
                let offset = (y as usize * width as usize + x as usize) * 4;
                let [r, g, b, a] = pixel.as_rgba();
                let alpha = u32::from(a);
                for (dst, src) in bytes[offset..offset + 4].iter_mut().zip([b, g, r, 255]) {
                    *dst = ((u32::from(src) * alpha + u32::from(*dst) * (255 - alpha) + 127) / 255)
                        as u8;
                }
            },
        );
    }

    pub fn draw(
        &mut self,
        canvas: &mut PixmapMut<'_>,
        screen: Rect,
        scale: f32,
        highlight: &Highlight,
        cfg: &Config,
    ) {
        canvas.fill(color(cfg.background));
        let hole = match highlight {
            Highlight::None => None,
            Highlight::Display => Some(Rect {
                x: 0,
                y: 0,
                ..screen
            }),
            Highlight::Window(r, _) => Some(*r),
            Highlight::Drag(r) => *r,
        };
        if let Some(r) = hole {
            mask(canvas, r, cfg, scale);
        }
        let mut pill = |r, text: &str, button| self.pill(canvas, cfg, scale, r, text, button);
        if let Highlight::Drag(region) = highlight {
            if cfg.dimensions
                && let Some(r) = region
            {
                let w = 210.min(screen.w);
                let x = (r.x + r.w / 2 - w / 2).clamp(0, screen.w - w);
                let y = if r.y >= 52 {
                    r.y - 48
                } else {
                    (r.y + r.h + 10).min(screen.h - 38)
                };
                pill(Rect { x, y, w, h: 38 }, &format!("{} × {}", r.w, r.h), None);
            }
            return;
        }
        if cfg.title
            && let Highlight::Window(r, title) = highlight
        {
            let left = r.x.max(0);
            let right = (r.x + r.w).min(screen.w);
            let top = r.y.max(0);
            let bottom = (r.y + r.h).min(screen.h);
            let w = (right - left - 16).clamp(160, 600).min(screen.w);
            let x = ((left + right - w) / 2).clamp(0, screen.w - w);
            let y = ((top + bottom) / 2 - 22).clamp(78, (screen.h - 106).max(78));
            pill(Rect { x, y, w, h: 44 }, &format!("Share “{title}”"), None);
        }
        pill(
            display_button(screen),
            "Share entire display",
            Some(matches!(highlight, Highlight::Display)),
        );
        if cfg.instructions {
            pill(
                Rect {
                    x: 0,
                    y: screen.h - 62,
                    w: screen.w,
                    h: 38,
                },
                "Click a window   ·   Drag an area   ·   Esc to cancel",
                None,
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn fractional_mask_and_unicode_text() {
        let cfg = Config::load().unwrap();
        let mut pix = tiny_skia::Pixmap::new(1200, 900).unwrap();
        let mut renderer = Renderer::new();
        let screen = Rect {
            x: -800,
            y: 0,
            w: 800,
            h: 600,
        };
        let window = Rect {
            x: 100,
            y: 100,
            w: 500,
            h: 400,
        };
        renderer.draw(
            &mut pix.as_mut(),
            screen,
            1.5,
            &Highlight::Window(window, "Терминал 🐧 ".repeat(100)),
            &cfg,
        );
        assert_eq!(pix.pixel(180, 180).unwrap().alpha(), 0);
        assert_eq!(
            pix.pixel(0, 0).unwrap(),
            color(cfg.background).premultiply().to_color_u8()
        );
        if cfg.width >= 1. {
            assert_eq!(
                pix.pixel(150, 150).unwrap(),
                color(cfg.border).premultiply().to_color_u8()
            );
        }
        let (_, w) = renderer.text("Share entire display", &cfg, 1., 176.);
        assert!(w > 0. && w <= 176.);
    }
}
