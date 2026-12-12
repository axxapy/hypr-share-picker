use crate::{
    Picker, events,
    gesture::Point,
    model::{self, Rect},
    paint::{Highlight, Renderer},
};
use anyhow::{Context, Result, ensure};
use memmap2::MmapMut;
use rustix::fs::{MemfdFlags, memfd_create};
use std::{fs::File, os::fd::AsFd};
use wayland_client::{
    Connection, Dispatch, QueueHandle, WEnum, delegate_noop,
    globals::{GlobalListContents, registry_queue_init},
    protocol::*,
};
use wayland_protocols::wp::{
    cursor_shape::v1::client::{
        wp_cursor_shape_device_v1 as cursor, wp_cursor_shape_manager_v1 as cursors,
    },
    fractional_scale::v1::client::{
        wp_fractional_scale_manager_v1 as scales, wp_fractional_scale_v1 as fractional,
    },
    viewporter::client::{wp_viewport, wp_viewporter},
};
use wayland_protocols_wlr::layer_shell::v1::client::{
    zwlr_layer_shell_v1 as shell, zwlr_layer_surface_v1 as layer,
};

type Q = QueueHandle<App>;
struct Buffer {
    proxy: wl_buffer::WlBuffer,
    data: MmapMut,
    busy: bool,
}
impl Buffer {
    fn new(shm: &wl_shm::WlShm, q: &Q, i: usize, w: u32, h: u32) -> Result<Self> {
        let size = i32::try_from(u64::from(w) * u64::from(h) * 4).context("overlay too large")?;
        let file = File::from(memfd_create("hypr-share-picker", MemfdFlags::CLOEXEC)?);
        file.set_len(size as u64)?;
        // SAFETY: private, fixed-size memfd. No client writes while the compositor
        // owns the attached buffer; only wl_buffer.release clears busy.
        let data = unsafe { MmapMut::map_mut(&file)? };
        let pool = shm.create_pool(file.as_fd(), size, q, ());
        let proxy = pool.create_buffer(
            0,
            w as i32,
            h as i32,
            w as i32 * 4,
            wl_shm::Format::Argb8888,
            q,
            i,
        );
        pool.destroy();
        Ok(Self {
            proxy,
            data,
            busy: false,
        })
    }
}
impl Drop for Buffer {
    fn drop(&mut self) {
        self.proxy.destroy();
    }
}
struct Surface {
    root: wl_surface::WlSurface,
    layer: layer::ZwlrLayerSurfaceV1,
    rect: Rect,
    scale: u32,
    configured: bool,
    frame_pending: bool,
    buffers: Vec<Buffer>,
    shown: Option<Highlight>,
}
impl Surface {
    fn draw(
        &mut self,
        i: usize,
        picker: &Picker,
        renderer: &mut Renderer,
        shm: &wl_shm::WlShm,
        q: &Q,
    ) -> Result<()> {
        if !self.configured || self.frame_pending {
            return Ok(());
        }
        let next = picker.highlight(i);
        if self.shown.as_ref() == Some(&next) {
            return Ok(());
        }
        let scale = self.scale as f32 / 120.;
        let w = (self.rect.w as f32 * scale).round() as u32;
        let h = (self.rect.h as f32 * scale).round() as u32;
        if self.buffers.iter().all(|b| b.busy) && self.buffers.len() < 2 {
            self.buffers.push(Buffer::new(shm, q, i, w, h)?);
        }
        let Some(buf) = self.buffers.iter_mut().find(|b| !b.busy) else {
            return Ok(());
        };
        let mut canvas = tiny_skia::PixmapMut::from_bytes(&mut buf.data, w, h)
            .context("invalid overlay dimensions")?;
        renderer.draw(&mut canvas, self.rect, scale, &next, &picker.config);
        self.root.attach(Some(&buf.proxy), 0, 0);
        self.root.damage(0, 0, self.rect.w, self.rect.h);
        self.root.frame(q, i);
        self.frame_pending = true;
        buf.busy = true;
        self.root.commit();
        self.shown = Some(next);
        Ok(())
    }
}
struct Monitor {
    id: u32,
    name: String,
    output: wl_output::WlOutput,
}
enum Input {
    Motion(usize, Point),
    Leave,
    Button(bool),
    Cancel,
}
#[derive(Default)]
struct App {
    monitors: Vec<Monitor>,
    surfaces: Vec<Surface>,
    cursor: Option<cursor::WpCursorShapeDeviceV1>,
    focus: Option<usize>,
    input: Vec<Input>,
    layout_changed: bool,
}
impl App {
    fn motion(&mut self, x: f64, y: f64) {
        if let Some(i) = self.focus {
            self.input
                .push(Input::Motion(i, (x.floor() as i32, y.floor() as i32)));
        }
    }
    fn dispatch(&mut self, picker: &mut Picker) -> Result<()> {
        ensure!(
            !self.layout_changed,
            "monitor layout changed; reopen the picker"
        );
        for event in self.input.drain(..) {
            if picker.done {
                break;
            }
            match event {
                Input::Cancel => picker.done = true,
                Input::Motion(i, pos) => picker.motion(i, pos),
                Input::Button(down) => picker.button(down)?,
                Input::Leave => {
                    picker.pointer = None;
                    picker.press = None;
                }
            }
        }
        Ok(())
    }
}

macro_rules! dispatch {
    ($obj:ty,$ev:ty,$data:ty,|$a:ident,$p:ident,$e:ident,$d:ident| $body:block)=>{
        impl Dispatch<$obj,$data> for App {
            fn event($a:&mut Self,$p:&$obj,$e:$ev,$d:&$data,_:&Connection,_:&Q) $body
        }
    }
}
dispatch!(
    wl_registry::WlRegistry,
    wl_registry::Event,
    GlobalListContents,
    |a, _p, e, _d| {
        a.layout_changed |= match e {
            wl_registry::Event::Global { interface, .. } => interface == "wl_output",
            wl_registry::Event::GlobalRemove { name } => a.monitors.iter().any(|o| o.id == name),
            _ => false,
        };
    }
);
dispatch!(
    wl_output::WlOutput,
    wl_output::Event,
    usize,
    |a, _p, e, i| {
        if let wl_output::Event::Name { name } = e {
            a.monitors[*i].name = name;
        }
    }
);
dispatch!(
    layer::ZwlrLayerSurfaceV1,
    layer::Event,
    usize,
    |a, p, e, i| {
        match e {
            layer::Event::Configure {
                serial,
                width,
                height,
            } => {
                p.ack_configure(serial);
                let s = &mut a.surfaces[*i];
                a.layout_changed |= (width as i32, height as i32) != (s.rect.w, s.rect.h);
                s.configured = true;
            }
            layer::Event::Closed => a.input.push(Input::Cancel),
            _ => {}
        }
    }
);
dispatch!(
    fractional::WpFractionalScaleV1,
    fractional::Event,
    usize,
    |a, _p, e, i| {
        if let fractional::Event::PreferredScale { scale } = e {
            let s = &mut a.surfaces[*i];
            if s.scale != scale {
                s.scale = scale;
                s.buffers.clear();
                s.shown = None;
            }
        }
    }
);
dispatch!(
    wl_buffer::WlBuffer,
    wl_buffer::Event,
    usize,
    |a, p, _e, i| {
        if let Some(b) = a.surfaces[*i].buffers.iter_mut().find(|b| b.proxy == *p) {
            b.busy = false;
        }
    }
);
dispatch!(
    wl_callback::WlCallback,
    wl_callback::Event,
    usize,
    |a, _p, _e, i| {
        a.surfaces[*i].frame_pending = false;
    }
);
dispatch!(
    wl_keyboard::WlKeyboard,
    wl_keyboard::Event,
    (),
    |a, _p, e, _d| {
        if let wl_keyboard::Event::Key {
            key: 1,
            state: WEnum::Value(wl_keyboard::KeyState::Pressed),
            ..
        } = e
        {
            a.input.push(Input::Cancel);
        }
    }
);
dispatch!(
    wl_pointer::WlPointer,
    wl_pointer::Event,
    (),
    |a, _p, e, _d| {
        use wl_pointer::{ButtonState::*, Event::*};
        match e {
            Enter {
                serial,
                surface,
                surface_x,
                surface_y,
            } => {
                if let Some(cursor) = &a.cursor {
                    cursor.set_shape(serial, cursor::Shape::Crosshair);
                }
                a.focus = a.surfaces.iter().position(|s| s.root == surface);
                a.motion(surface_x, surface_y);
            }
            Motion {
                surface_x,
                surface_y,
                ..
            } => a.motion(surface_x, surface_y),
            Leave { .. } => {
                a.focus = None;
                a.input.push(Input::Leave);
            }
            Button {
                button: 0x110,
                state: WEnum::Value(state),
                ..
            } => a.input.push(Input::Button(state == Pressed)),
            Button {
                button: 0x111,
                state: WEnum::Value(Pressed),
                ..
            } => a.input.push(Input::Cancel),
            _ => {}
        }
    }
);
macro_rules! noop {($($t:ty),*)=>{$(delegate_noop!(App:ignore $t);)*}}
noop!(
    wl_compositor::WlCompositor,
    wl_surface::WlSurface,
    wl_shm::WlShm,
    wl_shm_pool::WlShmPool,
    wl_seat::WlSeat,
    shell::ZwlrLayerShellV1,
    wp_viewporter::WpViewporter,
    wp_viewport::WpViewport,
    scales::WpFractionalScaleManagerV1,
    cursors::WpCursorShapeManagerV1,
    cursor::WpCursorShapeDeviceV1
);

pub fn run(picker: &mut Picker, smoke: bool) -> Result<()> {
    let mut ipc = model::events()?;
    ipc.set_nonblocking(true)?;
    picker.desktop.refresh_targets()?;
    let conn = Connection::connect_to_env()?;
    let (globals, mut queue) = registry_queue_init::<App>(&conn)?;
    let q = &queue.handle();
    let compositor: wl_compositor::WlCompositor = globals.bind(q, 1..=4, ())?;
    let shell: shell::ZwlrLayerShellV1 = globals.bind(q, 1..=3, ())?;
    let vp: wp_viewporter::WpViewporter = globals.bind(q, 1..=1, ())?;
    let scales: Option<scales::WpFractionalScaleManagerV1> = globals.bind(q, 1..=1, ()).ok();
    let shm: wl_shm::WlShm = globals.bind(q, 1..=1, ())?;
    let seat: wl_seat::WlSeat = globals.bind(q, 1..=5, ())?;
    let pointer = seat.get_pointer(q, ());
    let _keyboard = seat.get_keyboard(q, ());
    let cursor: Option<cursors::WpCursorShapeManagerV1> = globals.bind(q, 1..=1, ()).ok();
    let mut app = App {
        cursor: cursor.map(|m| m.get_pointer(&pointer, q, ())),
        ..App::default()
    };
    for g in globals
        .contents()
        .clone_list()
        .iter()
        .filter(|g| g.interface == "wl_output")
    {
        ensure!(g.version >= 4, "wl_output v4 required for monitor names");
        let output = globals.registry().bind(g.name, 4, q, app.monitors.len());
        app.monitors.push(Monitor {
            id: g.name,
            name: String::new(),
            output,
        });
    }
    queue.roundtrip(&mut app)?;
    let outputs = &picker.desktop.outputs;
    let active = outputs.iter().position(|o| o.focused).unwrap_or(0);
    for (i, out) in outputs.iter().enumerate() {
        let monitor = app
            .monitors
            .iter()
            .find(|m| m.name == out.name)
            .with_context(|| format!("missing Wayland output {}", out.name))?;
        let root = compositor.create_surface(q, ());
        let layer = shell.get_layer_surface(
            &root,
            Some(&monitor.output),
            shell::Layer::Overlay,
            "hypr-share-picker".into(),
            q,
            i,
        );
        layer.set_anchor(layer::Anchor::all());
        layer.set_exclusive_zone(-1);
        if i == active {
            layer.set_keyboard_interactivity(layer::KeyboardInteractivity::Exclusive);
        }
        let rect = out.rect;
        vp.get_viewport(&root, q, ())
            .set_destination(rect.w, rect.h);
        if let Some(manager) = &scales {
            manager.get_fractional_scale(&root, q, i);
        }
        root.commit();
        app.surfaces.push(Surface {
            root,
            layer,
            rect,
            scale: 120,
            configured: false,
            frame_pending: false,
            buffers: vec![],
            shown: None,
        });
    }
    queue.flush()?;
    let mut renderer = Renderer::new();
    while !picker.done {
        queue.dispatch_pending(&mut app)?;
        app.dispatch(picker)?;
        if picker.done {
            break;
        }
        for (i, surface) in app.surfaces.iter_mut().enumerate() {
            surface.draw(i, picker, &mut renderer, &shm, q)?;
        }
        if smoke
            && app
                .surfaces
                .iter()
                .all(|s| s.shown.is_some() && !s.frame_pending)
        {
            break;
        }
        if events::wait(&queue, &mut ipc)? {
            picker.desktop.refresh_targets()?;
        }
    }
    // Remove all layers before the portal sees the selection on stdout.
    for surface in &app.surfaces {
        surface.layer.destroy();
        surface.root.destroy();
    }
    queue.roundtrip(&mut app)?;
    Ok(())
}
