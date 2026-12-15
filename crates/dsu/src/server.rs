use crate::protocol::{Core, PadData};
use std::{
    io,
    net::{Ipv4Addr, SocketAddr, UdpSocket},
    sync::{
        Arc, Mutex, MutexGuard, PoisonError,
        atomic::{AtomicBool, Ordering},
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

struct Shared {
    socket: UdpSocket,
    core: Mutex<Core>,
    stop: AtomicBool,
}

impl Shared {
    fn core(&self) -> MutexGuard<'_, Core> {
        self.core.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// DSU server on the loopback interface.
///
/// One thread sleeps in `recv` for requests. Samples go out directly from the
/// caller's thread, which saves a hand-over on the latency path.
pub struct Server {
    shared: Arc<Shared>,
    address: SocketAddr,
    thread: Option<JoinHandle<()>>,
}

impl Server {
    /// Port 0 picks a free one; see [`Server::address`].
    pub fn start(port: u16) -> io::Result<Self> {
        let socket = UdpSocket::bind((Ipv4Addr::LOCALHOST, port))?;
        let address = socket.local_addr()?;
        let shared = Arc::new(Shared {
            socket,
            core: Mutex::new(Core::new(server_id())),
            stop: AtomicBool::new(false),
        });
        let worker = Arc::clone(&shared);
        let thread = thread::Builder::new()
            .name("dsu".into())
            .stack_size(128 * 1024)
            .spawn(move || serve(&worker))?;
        Ok(Self { shared, address, thread: Some(thread) })
    }

    pub fn address(&self) -> SocketAddr {
        self.address
    }

    pub fn publish(&self, pad: &PadData) {
        // A failed send only concerns that client, whose subscription will expire.
        self.shared.core().publish(pad, Instant::now(), |packet, to| {
            let _ = self.shared.socket.send_to(packet, to);
        });
    }

    /// Tells clients that the controller is gone.
    pub fn disconnect(&self) {
        self.shared.core().disconnect();
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        self.shared.stop.store(true, Ordering::Release);
        // Wakes the thread; if that fails it stays parked until the process ends.
        if self.shared.socket.send_to(&[], self.address).is_ok()
            && let Some(thread) = self.thread.take()
        {
            let _ = thread.join();
        }
    }
}

fn serve(shared: &Shared) {
    let mut buffer = [0; 128];
    while !shared.stop.load(Ordering::Acquire) {
        match shared.socket.recv_from(&mut buffer) {
            Ok((length, from)) => {
                let datagram = buffer.get(..length).unwrap_or_default();
                shared.core().handle(datagram, from, Instant::now(), |reply| {
                    let _ = shared.socket.send_to(reply, from);
                });
            }
            // Windows reports an earlier send to a closed port this way.
            Err(e) if e.kind() == io::ErrorKind::ConnectionReset => {}
            // Never spin on an unexpected, persistent error.
            Err(_) => thread::sleep(Duration::from_millis(100)),
        }
    }
}

/// Only has to differ between runs, so clients notice a restart.
fn server_id() -> u32 {
    use std::hash::{BuildHasher, RandomState};
    RandomState::new().hash_one(0) as u32
}
