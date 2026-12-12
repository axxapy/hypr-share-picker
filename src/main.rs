mod config;
mod events;
mod gesture;
mod model;
mod paint;
mod wayland;

use anyhow::{Result, bail};
use config::Config;
use gesture::{Point, Press, display_button};
use model::{Choice, Desktop, Rect};
use paint::Highlight;

struct Picker {
    desktop: Desktop,
    config: Config,
    pointer: Option<(usize, Point)>,
    press: Option<Press>,
    choice: Option<Choice>,
    done: bool,
}
impl Picker {
    fn new(desktop: Desktop, config: Config) -> Self {
        Self {
            desktop,
            config,
            pointer: None,
            press: None,
            choice: None,
            done: false,
        }
    }
    fn target(&self, i: usize, (x, y): Point) -> Option<Choice> {
        let r = self.desktop.outputs[i].rect;
        if display_button(r).contains(x, y) {
            return Some(Choice::Output(i));
        }
        self.desktop
            .hit(r.x + x, r.y + y)
            .map(|(w, _)| Choice::Window(w.id))
    }
    fn highlight(&self, i: usize) -> Highlight {
        let Some((m, (x, y))) = self.pointer else {
            return Highlight::None;
        };
        let r = self.desktop.outputs[i].rect;
        if let Some(press) = self.press.filter(|p| p.dragging) {
            return Highlight::Drag((i == press.output).then(|| press.region(r, (x, y))));
        }
        let origin = self.desktop.outputs[m].rect;
        if display_button(origin).contains(x, y) {
            return if i == m {
                Highlight::Display
            } else {
                Highlight::None
            };
        }
        if let Some((w, b)) = self.desktop.hit(origin.x + x, origin.y + y) {
            let local = Rect {
                x: b.x - r.x,
                y: b.y - r.y,
                ..b
            };
            if local.x < r.w && local.y < r.h && local.x + local.w > 0 && local.y + local.h > 0 {
                let title = if w.title.is_empty() {
                    &w.class
                } else {
                    &w.title
                };
                return Highlight::Window(local, title.clone());
            }
        }
        Highlight::None
    }
    fn motion(&mut self, i: usize, pos: Point) {
        self.pointer = Some((i, pos));
        if let Some(press) = &mut self.press {
            press.update(pos);
        }
    }
    fn button(&mut self, down: bool) -> Result<()> {
        let Some((i, pos)) = self.pointer else {
            return Ok(());
        };
        let target = self.target(i, pos);
        if down {
            self.press = Some(Press::new(i, pos, target, self.config.threshold));
        } else if let Some(press) = self.press.take()
            && i == press.output
        {
            let screen = self.desktop.outputs[i].rect;
            let Some(choice) = press.release(screen, pos, target) else {
                return Ok(());
            };
            // Revalidate before returning a window even if socket2 emitted no event.
            if matches!(choice, Choice::Window(_)) && self.desktop.refresh_targets()? {
                return Ok(());
            }
            self.choice = Some(choice);
            self.done = true;
        }
        Ok(())
    }
}

fn run() -> Result<()> {
    let mut demo = false;
    let mut check = false;
    for arg in std::env::args().skip(1) {
        match arg.as_str() {
            "--demo" => demo = true,
            "--check-config" => check = true,
            // No explicit consent to reuse this selection.
            "--allow-token" => (),
            "--help" | "-h" => {
                println!(
                    "hypr-share-picker [--demo | --check-config]\nClick a window or display button, drag an area, or press Esc to cancel."
                );
                return Ok(());
            }
            _ => bail!("unknown argument {arg}"),
        }
    }
    let config = Config::load()?;
    if check {
        println!("Configuration OK: {config:#?}");
        return Ok(());
    }
    let mut picker = Picker::new(Desktop::load(demo)?, config);
    wayland::run(&mut picker, false)?;
    if let Some(c) = picker.choice {
        let result = picker.desktop.selection(&c, false)?;
        if demo {
            eprintln!("Demo only (synthetic window handles): {result}");
        } else {
            println!("{result}");
        }
    }
    Ok(())
}
fn main() {
    if let Err(e) = run() {
        eprintln!("hypr-share-picker: {e:#}");
        std::process::exit(1);
    }
}

#[test]
#[ignore = "briefly displays the live Wayland overlay"]
fn live_overlay() -> Result<()> {
    let mut picker = Picker::new(Desktop::load(true)?, Config::load()?);
    wayland::run(&mut picker, true)?;
    assert!(picker.choice.is_none());
    let b = display_button(picker.desktop.outputs[0].rect);
    picker.motion(0, (b.x + 20, b.y + 20));
    assert_eq!(picker.highlight(0), Highlight::Display);
    picker.motion(0, (40, 80));
    picker.button(true)?;
    picker.motion(0, (500, 300));
    assert!(matches!(picker.highlight(0), Highlight::Drag(Some(_))));
    picker.button(false)?;
    assert_eq!(
        picker.choice,
        Some(Choice::Region(
            0,
            Rect {
                x: 40,
                y: 80,
                w: 460,
                h: 220
            }
        ))
    );
    Ok(())
}
