use rustix::event::{PollFd, PollFlags, poll};
use std::{
    io::{self, Read},
    os::unix::net::UnixStream,
};
use wayland_client::{EventQueue, backend::WaylandError};

// Socket2 events invalidate geometry; only the command socket supplies the
// authoritative hit boxes. Drain a burst (including paired v1/v2 events) once.
// No parsing of untrusted window titles or dependency on specific event names.
fn drain(socket: &mut UnixStream) -> io::Result<bool> {
    let mut buf = [0; 8192];
    let mut dirty = false;
    loop {
        match socket.read(&mut buf) {
            Ok(0) => return Err(io::ErrorKind::UnexpectedEof.into()),
            Ok(_) => dirty = true,
            Err(e) if e.kind() == io::ErrorKind::WouldBlock => return Ok(dirty),
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(e),
        }
    }
}

// Sleep until the compositor or Hyprland has work. A prepared Wayland read
// must be cancelled (guard dropped) before dispatching any other work.
pub fn wait<S: 'static>(queue: &EventQueue<S>, socket: &mut UnixStream) -> anyhow::Result<bool> {
    let Some(guard) = queue.prepare_read() else {
        return Ok(false);
    };
    let flags = match queue.flush() {
        Ok(()) => PollFlags::IN,
        Err(WaylandError::Io(e)) if e.kind() == io::ErrorKind::WouldBlock => {
            PollFlags::IN | PollFlags::OUT
        }
        Err(e) => return Err(e.into()),
    };
    let mut fds = [
        PollFd::new(queue, flags),
        PollFd::new(socket, PollFlags::IN),
    ];
    while let Err(err) = poll(&mut fds, None) {
        if err != rustix::io::Errno::INTR {
            return Err(err.into());
        }
    }
    let [wl, ipc] = fds.map(|fd| fd.revents());
    if wl.intersects(PollFlags::ERR | PollFlags::HUP | PollFlags::NVAL) {
        anyhow::bail!("Wayland disconnected");
    }
    if wl.contains(PollFlags::IN) {
        guard.read()?;
    } else {
        drop(guard);
    }
    Ok(!ipc.is_empty() && drain(socket)?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn idle_burst_and_disconnect() -> io::Result<()> {
        let (mut tx, mut rx) = UnixStream::pair()?;
        rx.set_nonblocking(true)?;
        assert!(!drain(&mut rx)?);
        tx.write_all(b"activespecial>>,eDP-1\nworkspace>>2\nworkspacev2>>2,2\n")?;
        assert!(drain(&mut rx)?);
        assert!(!drain(&mut rx)?);
        drop(tx);
        assert_eq!(
            drain(&mut rx).unwrap_err().kind(),
            io::ErrorKind::UnexpectedEof
        );
        Ok(())
    }
}
