use anyhow::{Context, Result, bail, ensure};
use serde_json::Value;
use std::{
    cell::RefCell,
    env,
    io::{Read, Write},
    os::unix::net::UnixStream,
    path::PathBuf,
    time::Duration,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}
impl Rect {
    pub fn contains(self, x: i32, y: i32) -> bool {
        (self.x..self.x + self.w).contains(&x) && (self.y..self.y + self.h).contains(&y)
    }
    // The portal takes logical coordinates relative to one output, not global pixels.
    pub fn drag(self, (ax, ay): (i32, i32), (x, y): (i32, i32)) -> Self {
        let x = x.clamp(0, self.w);
        let y = y.clamp(0, self.h);
        Self {
            x: ax.min(x),
            y: ay.min(y),
            w: (ax - x).abs(),
            h: (ay - y).abs(),
        }
    }
}
#[derive(Clone, Debug)]
pub struct Output {
    pub name: String,
    pub rect: Rect,
    pub focused: bool,
}
#[derive(Clone, Debug)]
pub struct Window {
    pub id: u32,
    pub address: u64,
    pub class: String,
    pub title: String,
}
#[derive(Debug, PartialEq, Eq)]
pub struct Target {
    pub bounds: Rect,
    pub id: Option<u32>,
}
#[derive(Debug)]
pub struct Desktop {
    pub outputs: Vec<Output>,
    pub windows: Vec<Window>,
    targets: RefCell<Vec<Target>>,
}

fn take<'a>(s: &mut &'a str, sep: &str) -> Result<&'a str> {
    let (a, b) = s.split_once(sep).context("malformed XDPH list")?;
    *s = b;
    Ok(a)
}
fn windows(mut s: &str) -> Result<Vec<Window>> {
    let mut entries = vec![];
    while !s.is_empty() {
        let id = take(&mut s, "[HC>]")?.parse()?;
        let class = take(&mut s, "[HT>]")?.to_owned();
        let title = take(&mut s, "[HE>]")?.to_owned();
        let address = take(&mut s, "[HA>]")?.parse()?;
        ensure!(
            !entries.iter().any(|w: &Window| w.id == id),
            "duplicate portal handle"
        );
        entries.push(Window {
            id,
            address,
            class,
            title,
        });
    }
    Ok(entries)
}
fn outputs(mut s: &str) -> Result<Vec<Output>> {
    let mut entries = vec![];
    while !s.is_empty() {
        let n = take(&mut s, ":")?.parse()?;
        let (name, tail) = s.split_at_checked(n).context("bad output name length")?;
        ensure!(
            !name.is_empty() && !name.contains(['@', '\r', '\n']),
            "invalid output name"
        );
        s = tail.strip_prefix(':').context("invalid output separator")?;
        let rect = Rect {
            x: take(&mut s, ":")?.parse()?,
            y: take(&mut s, ":")?.parse()?,
            w: take(&mut s, ":")?.parse()?,
            h: take(&mut s, ";")?.parse()?,
        };
        ensure!(rect.w > 0 && rect.h > 0, "empty output");
        entries.push(Output {
            name: name.to_owned(),
            rect,
            focused: false,
        });
    }
    Ok(entries)
}
fn connect(socket: &str) -> Result<UnixStream> {
    let path = PathBuf::from(env::var("XDG_RUNTIME_DIR")?)
        .join("hypr")
        .join(env::var("HYPRLAND_INSTANCE_SIGNATURE")?)
        .join(socket);
    UnixStream::connect(&path).with_context(|| format!("connect {}", path.display()))
}

pub fn events() -> Result<UnixStream> {
    connect(".socket2.sock")
}

// One compositor dispatch for both lists: do not mix workspace and client
// state from opposite sides of a workspace switch.
fn query() -> Result<(Vec<Value>, Vec<Value>)> {
    let mut stream = connect(".socket.sock")?;
    let timeout = Some(Duration::from_millis(150));
    stream.set_read_timeout(timeout)?;
    stream.set_write_timeout(timeout)?;
    stream.write_all(b"[[BATCH]]j/monitors;j/clients")?;
    let mut data = Vec::new();
    stream.read_to_end(&mut data)?;
    let mut lists = serde_json::Deserializer::from_slice(&data).into_iter::<Vec<Value>>();
    Ok((
        lists.next().context("missing monitors")??,
        lists.next().context("missing clients")??,
    ))
}
fn number(v: &Value) -> Result<i32> {
    Ok(v.as_i64()
        .context("missing logical coordinate")?
        .try_into()?)
}
fn address(c: &Value) -> Option<u64> {
    u64::from_str_radix(c["address"].as_str()?.strip_prefix("0x")?, 16).ok()
}
fn workspace(w: &Value) -> &Value {
    if w["address"].is_null() {
        &w["name"]
    } else {
        &w["address"]
    }
}
fn monitor_rect(m: &Value) -> Result<Rect> {
    let scale = m["scale"].as_f64().context("missing output scale")?;
    ensure!(scale > 0., "invalid scale");
    let mut w = number(&m["width"])?;
    let mut h = number(&m["height"])?;
    if number(&m["transform"])? % 2 != 0 {
        std::mem::swap(&mut w, &mut h)
    }
    Ok(Rect {
        x: number(&m["x"])?,
        y: number(&m["y"])?,
        w: (w as f64 / scale).round() as i32,
        h: (h as f64 / scale).round() as i32,
    })
}
impl Desktop {
    pub fn load(demo: bool) -> Result<Self> {
        let (monitors, clients) = query()?;
        if demo {
            return Self::snapshot(monitors, clients, None, None);
        }
        let handles = windows(
            &env::var("XDPH_WINDOW_SHARING_LIST").context("launch via XDPH or use --demo")?,
        )?;
        // XDPH 1.4.1 supplies window handles but no output list. Never
        // substitute a broader list for an explicitly empty 1.5 request.
        let offered = match env::var("XDPH_OUTPUT_SHARING_LIST") {
            Ok(list) => Some(outputs(&list)?),
            Err(env::VarError::NotPresent) => None,
            Err(e) => return Err(e.into()),
        };
        Self::snapshot(monitors, clients, offered, Some(handles))
    }
    fn snapshot(
        monitors: Vec<Value>,
        mut clients: Vec<Value>,
        offered: Option<Vec<Output>>,
        handles: Option<Vec<Window>>,
    ) -> Result<Self> {
        clients.sort_by_key(|c| {
            (
                c["floating"] != true,
                c["focusHistoryID"].as_u64().unwrap_or(u64::MAX),
            )
        });
        let discover = offered.is_none();
        let demo = handles.is_none();
        let mut outputs = offered.unwrap_or_default();
        let mut windows = handles.unwrap_or_default();
        let mut visible = vec![];
        for m in &monitors {
            let name = m["name"].as_str().context("missing output name")?;
            let rect = monitor_rect(m)?;
            if discover {
                ensure!(
                    !name.is_empty() && !name.contains(['@', '\r', '\n']),
                    "invalid output name"
                );
                outputs.push(Output {
                    name: name.into(),
                    rect,
                    focused: false,
                });
            }
            if let Some(o) = outputs.iter_mut().find(|o| o.name == name) {
                ensure!(
                    o.rect == rect,
                    "layout changed for {name}: portal {:?}, Hyprland {rect:?}",
                    o.rect
                );
                o.focused = m["focused"] == true;
                // Match freeze-shot: a special workspace covers the regular one beneath it.
                let special = &m["specialWorkspace"];
                visible.push(workspace(
                    if special["name"].as_str().is_some_and(|s| !s.is_empty()) {
                        special
                    } else {
                        &m["activeWorkspace"]
                    },
                ));
            }
        }
        outputs.retain(|o| monitors.iter().any(|m| m["name"] == o.name));
        ensure!(!outputs.is_empty(), "no available output");
        let mut targets = vec![];
        for (i, c) in clients.iter().enumerate() {
            let Some(addr) = address(c) else { continue };
            if demo && c["mapped"] == true {
                windows.push(Window {
                    id: i as u32 + 1,
                    address: addr,
                    class: c["class"].as_str().unwrap_or_default().into(),
                    title: c["title"].as_str().unwrap_or_default().into(),
                });
            }
            let id = windows
                .iter()
                .find(|w| w.address != 0 && w.address == addr)
                .map(|w| w.id);
            if c["mapped"] != true
                || c["hidden"] == true
                || !(visible.contains(&workspace(&c["workspace"])) || c["pinned"] == true)
            {
                continue;
            }
            let bounds = Rect {
                x: number(&c["at"][0])?,
                y: number(&c["at"][1])?,
                w: number(&c["size"][0])?,
                h: number(&c["size"][1])?,
            };
            // Even a non-shareable window must block clicks on the window beneath it.
            targets.push(Target { bounds, id });
        }
        Ok(Self {
            outputs,
            windows,
            targets: RefCell::new(targets),
        })
    }
    // Only refresh hit boxes. XDPH handles belong to the original request;
    // a newly opened window must block clicks, not inherit an existing handle.
    pub fn refresh_targets(&self) -> Result<bool> {
        let (monitors, clients) = query()?;
        self.update_targets(monitors, clients)
    }
    fn update_targets(&self, monitors: Vec<Value>, clients: Vec<Value>) -> Result<bool> {
        let snapshot = Self::snapshot(
            monitors,
            clients,
            Some(self.outputs.clone()),
            Some(self.windows.clone()),
        )?;
        ensure!(
            snapshot.outputs.len() == self.outputs.len(),
            "output disconnected"
        );
        let next = snapshot.targets.into_inner();
        let mut current = self.targets.borrow_mut();
        if *current == next {
            return Ok(false);
        }
        *current = next;
        Ok(true)
    }
    pub fn hit(&self, x: i32, y: i32) -> Option<(&Window, Rect)> {
        let targets = self.targets.borrow();
        let t = targets.iter().find(|t| t.bounds.contains(x, y))?;
        let id = t.id?;
        Some((self.windows.iter().find(|w| w.id == id)?, t.bounds))
    }
    pub fn selection(&self, choice: &Choice, remember: bool) -> Result<String> {
        let body = match *choice {
            Choice::Window(id) if self.windows.iter().any(|w| w.id == id) => format!("window:{id}"),
            Choice::Output(i) => format!(
                "screen:{}",
                self.outputs.get(i).context("unknown output")?.name
            ),
            Choice::Region(i, r) => {
                let o = self.outputs.get(i).context("unknown output")?;
                ensure!(
                    r.x >= 0
                        && r.y >= 0
                        && r.w > 0
                        && r.h > 0
                        && r.x <= o.rect.w - r.w
                        && r.y <= o.rect.h - r.h,
                    "invalid region"
                );
                format!("region:{}@{},{},{},{}", o.name, r.x, r.y, r.w, r.h)
            }
            _ => bail!("unknown window"),
        };
        Ok(format!(
            "[SELECTION]{}/{body}",
            if remember { "r" } else { "" }
        ))
    }
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Choice {
    Window(u32),
    Output(usize),
    Region(usize, Rect),
}

#[cfg(test)]
mod tests {
    use super::*;
    fn desktop() -> Desktop {
        Desktop {
            outputs: outputs("4:DP-2:-1440:80:1440:2560;5:eDP-1:0:0:1728:1080;").unwrap(),
            windows: windows("314[HC>]term[HT>]dup[HE>]123[HA>]42[HC>]term[HT>]dup[HE>]124[HA>]")
                .unwrap(),
            targets: RefCell::default(),
        }
    }
    #[test]
    fn protocol() {
        let d = desktop();
        assert_eq!(
            d.selection(&Choice::Output(1), false).unwrap(),
            "[SELECTION]/screen:eDP-1"
        );
        assert_eq!(
            d.selection(&Choice::Window(42), true).unwrap(),
            "[SELECTION]r/window:42"
        );
        assert!(d.selection(&Choice::Window(124), false).is_err());
    }
    #[test]
    fn clipping() {
        let d = desktop();
        let r = d.outputs[0].rect.drag((200, 400), (-50, 3000));
        assert_eq!(
            d.selection(&Choice::Region(0, r), false).unwrap(),
            "[SELECTION]/region:DP-2@0,400,200,2160"
        );
        assert!(d.selection(&Choice::Region(1, r), false).is_err());
    }
    #[test]
    fn blocking() {
        let mut d = desktop();
        let bounds = d.outputs[1].rect;
        *d.targets.get_mut() = vec![
            Target { bounds, id: None },
            Target {
                bounds,
                id: Some(42),
            },
        ];
        assert!(d.hit(50, 50).is_none());
        d.targets.get_mut().remove(0);
        assert_eq!(d.hit(50, 50).unwrap().0.address, 124);
    }
    #[test]
    fn switch_under_stationary_pointer() -> Result<()> {
        use serde_json::json;
        let mut d = desktop();
        d.outputs.remove(0);
        let monitor = |active: &str, special: &str| {
            vec![
                json!({"name":"eDP-1","width":1728,"height":1080,"scale":1,"transform":0,"x":0,"y":0,"activeWorkspace":{"address":active},"specialWorkspace":{"name":special,"address":special}}),
            ]
        };
        let client = |addr: &str, ws: &str| json!({"address":addr,"mapped":true,"workspace":{"address":ws},"at":[0,0],"size":[600,500]});
        let clients = vec![client("0x7b", "special:alacritty"), client("0x7c", "1")];
        let hit = || d.hit(10, 10).map(|(w, _)| w.id);
        d.update_targets(monitor("1", "special:alacritty"), clients.clone())?;
        assert_eq!(hit(), Some(314));
        d.update_targets(monitor("1", ""), clients.clone())?;
        assert_eq!(hit(), Some(42));
        d.update_targets(monitor("2", ""), clients.clone())?;
        assert_eq!(hit(), None);
        let mut moved = clients;
        moved[1]["at"] = json!([100, 100]);
        d.update_targets(monitor("1", ""), moved)?;
        assert_eq!(hit(), None);
        assert_eq!(d.hit(150, 150).unwrap().0.id, 42);
        Ok(())
    }
    #[test]
    fn legacy_outputs_keep_portal_handles() -> Result<()> {
        use serde_json::json;
        let monitors = vec![
            json!({"name":"DP-2","width":2560,"height":1440,"scale":1,"transform":1,"x":-1440,"y":0,"activeWorkspace":{"address":"1"}}),
        ];
        let clients = vec![
            json!({"address":"0x7b","mapped":true,"workspace":{"address":"1"},"at":[-1440,0],"size":[600,500]}),
        ];
        let d = Desktop::snapshot(
            monitors.clone(),
            clients.clone(),
            None,
            Some(desktop().windows),
        )?;
        assert_eq!(
            d.outputs[0].rect,
            Rect {
                x: -1440,
                y: 0,
                w: 1440,
                h: 2560
            }
        );
        assert_eq!(d.hit(-1400, 20).unwrap().0.id, 314);
        assert!(Desktop::snapshot(monitors, clients, Some(vec![]), Some(vec![])).is_err());
        Ok(())
    }
    #[test]
    fn bad_input() {
        assert!(outputs("1:💻:0:0:1:1;").is_err());
        assert!(windows("42[HC>]missing").is_err());
    }
}
