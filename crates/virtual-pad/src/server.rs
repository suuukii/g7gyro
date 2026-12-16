//! Serves one virtual controller to the USB/IP driver on this computer.

use crate::{
    Feedback, Kind, PadState,
    dualsense::DualSense,
    steam::SteamController,
    usb::{self, Model},
    usbip::{self, BUS_ID_LEN, Command, HEADER_LEN, Submit},
};
use std::{
    collections::VecDeque,
    io::{self, Read, Write},
    net::{Ipv4Addr, Shutdown, SocketAddr, TcpListener, TcpStream},
    sync::{
        Arc, Mutex, MutexGuard, PoisonError,
        atomic::{AtomicBool, Ordering},
        mpsc::Sender,
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

/// The name the driver asks for.
pub const BUS_ID: &str = "1-1";

/// Both controllers report every 4 ms, whether or not anything changed.
const PERIOD: Duration = Duration::from_millis(4);
const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(5);
/// Windows keeps a couple of reads waiting; a flood means something is wrong.
const MAX_WAITING: usize = 64;

struct Shared {
    kind: Kind,
    state: Mutex<PadState>,
    feedback: Sender<Feedback>,
    stop: AtomicBool,
    /// The connection that holds the device, to close it on shutdown.
    attached: Mutex<Option<TcpStream>>,
}

pub struct Server {
    shared: Arc<Shared>,
    address: SocketAddr,
    thread: Option<JoinHandle<()>>,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Server {
    /// Port 0 picks a free one. What games send back arrives on `feedback`.
    pub fn start(kind: Kind, port: u16, feedback: Sender<Feedback>) -> io::Result<Self> {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, port))?;
        let address = listener.local_addr()?;
        let shared = Arc::new(Shared {
            kind,
            state: Mutex::default(),
            feedback,
            stop: AtomicBool::new(false),
            attached: Mutex::default(),
        });
        let thread = thread::Builder::new().name("usbip".into()).spawn({
            let shared = shared.clone();
            move || accept(&listener, &shared)
        })?;
        Ok(Self { shared, address, thread: Some(thread) })
    }

    pub fn address(&self) -> SocketAddr {
        self.address
    }

    pub fn publish(&self, state: PadState) {
        *lock(&self.shared.state) = state;
    }

    /// Whether the driver holds the device.
    pub fn is_attached(&self) -> bool {
        lock(&self.shared.attached).is_some()
    }
}

impl Drop for Server {
    /// Unplugs the controller.
    fn drop(&mut self) {
        self.shared.stop.store(true, Ordering::Release);
        if let Some(stream) = lock(&self.shared.attached).take() {
            let _ = stream.shutdown(Shutdown::Both);
        }
        // Wakes `accept`, which then sees the flag.
        let _ = TcpStream::connect_timeout(&self.address, Duration::from_secs(1));
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// Handshakes run here one at a time; a running device gets its own threads.
fn accept(listener: &TcpListener, shared: &Arc<Shared>) {
    for stream in listener.incoming() {
        if shared.stop.load(Ordering::Acquire) {
            return;
        }
        match stream {
            // A failed connection is the peer's problem; keep serving.
            Ok(stream) => drop(handshake(stream, shared)),
            Err(_) => thread::sleep(Duration::from_millis(100)),
        }
    }
}

fn handshake(mut stream: TcpStream, shared: &Arc<Shared>) -> io::Result<()> {
    stream.set_read_timeout(Some(HANDSHAKE_TIMEOUT))?;
    stream.set_write_timeout(Some(HANDSHAKE_TIMEOUT))?;
    stream.set_nodelay(true)?;
    let model: Box<dyn Model> = match shared.kind {
        Kind::SteamController { firmware } => Box::new(SteamController::new(firmware)),
        Kind::DualSense => Box::new(DualSense::new()),
        Kind::DualShock4 => return Err(io::ErrorKind::Unsupported.into()),
    };
    let descriptors = model.descriptors();
    let record = usbip::device_record(BUS_ID, &descriptors.device, &descriptors.configuration);
    let mut request = [0; 8];
    stream.read_exact(&mut request)?;
    match u16::from_be_bytes([request[2], request[3]]) {
        usbip::OP_DEVLIST => {
            let mut reply = usbip::operation_reply(usbip::OP_DEVLIST, true);
            reply.extend_from_slice(&1u32.to_be_bytes());
            reply.extend_from_slice(&record);
            // Class, subclass, protocol and padding of the only interface.
            reply.extend_from_slice(&[3, 0, 0, 0]);
            stream.write_all(&reply)
        }
        usbip::OP_IMPORT => {
            let mut bus_id = [0; BUS_ID_LEN];
            stream.read_exact(&mut bus_id)?;
            let wanted = bus_id.split(|b| *b == 0).next() == Some(BUS_ID.as_bytes());
            let mut attached = lock(&shared.attached);
            if !wanted || attached.is_some() || shared.stop.load(Ordering::Acquire) {
                return stream.write_all(&usbip::operation_reply(usbip::OP_IMPORT, false));
            }
            let mut reply = usbip::operation_reply(usbip::OP_IMPORT, true);
            reply.extend_from_slice(&record);
            stream.write_all(&reply)?;
            stream.set_read_timeout(None)?;
            *attached = Some(stream.try_clone()?);
            drop(attached);
            let for_thread = shared.clone();
            let started = thread::Builder::new().name("usb-device".into()).spawn(move || {
                let _ = run(stream, model, &for_thread);
                *lock(&for_thread.attached) = None;
            });
            if started.is_err() {
                *lock(&shared.attached) = None;
            }
            started.map(drop)
        }
        _ => Err(io::ErrorKind::InvalidData.into()),
    }
}

/// The sending half. One lock covers the waiting reads and the socket, so a
/// read is either answered or cancelled, never both.
struct Port {
    stream: TcpStream,
    waiting: VecDeque<Submit>,
    model: Box<dyn Model>,
    open: bool,
}

fn run(mut stream: TcpStream, model: Box<dyn Model>, shared: &Arc<Shared>) -> io::Result<()> {
    let port = Arc::new(Mutex::new(Port {
        stream: stream.try_clone()?,
        waiting: VecDeque::new(),
        model,
        open: true,
    }));
    let reports = thread::Builder::new().name("usb-reports".into()).spawn({
        let (port, shared) = (port.clone(), shared.clone());
        move || send_reports(&port, &shared)
    })?;
    let result = receive(&mut stream, &port, shared);
    lock(&port).open = false;
    let _ = stream.shutdown(Shutdown::Both);
    let _ = reports.join();
    result
}

/// Answers one waiting read per period with the latest state.
fn send_reports(port: &Mutex<Port>, shared: &Shared) {
    let start = Instant::now();
    let mut next = start;
    loop {
        next += PERIOD;
        let now = Instant::now();
        match next.checked_duration_since(now) {
            Some(wait) => thread::sleep(wait),
            None => next = now, // fell behind, as after a sleep: do not catch up
        }
        let state = *lock(&shared.state);
        let mut guard = lock(port);
        let port = &mut *guard;
        if !port.open {
            return;
        }
        let Some(request) = port.waiting.pop_front() else { continue };
        let report = port.model.input(&state, start.elapsed());
        if port.stream.write_all(&usbip::submit_reply(&request, Ok(&report))).is_err() {
            return;
        }
    }
}

fn receive(stream: &mut TcpStream, port: &Mutex<Port>, shared: &Shared) -> io::Result<()> {
    let mut header = [0; HEADER_LEN];
    loop {
        stream.read_exact(&mut header)?;
        match Command::parse(&header).ok_or(io::ErrorKind::InvalidData)? {
            Command::Unlink { seqnum, victim } => {
                let mut port = lock(port);
                let place = port.waiting.iter().position(|s| s.seqnum == victim);
                let cancelled = place.and_then(|at| port.waiting.remove(at)).is_some();
                let status = if cancelled { usbip::UNLINKED } else { 0 };
                port.stream.write_all(&usbip::unlink_reply(seqnum, status))?;
            }
            Command::Submit(submit) => {
                let mut data = vec![0; if submit.input { 0 } else { submit.length }];
                stream.read_exact(&mut data)?;
                let mut port = lock(port);
                if submit.input && submit.endpoint == 1 {
                    if port.waiting.len() >= MAX_WAITING {
                        return Err(io::ErrorKind::InvalidData.into());
                    }
                    port.waiting.push_back(submit);
                    continue;
                }
                let mut feedback = Vec::new();
                let answer = match submit.endpoint {
                    0 => usb::control(&mut *port.model, submit.setup, &data, &mut feedback),
                    1 => {
                        feedback = port.model.output(&data);
                        Some(Vec::new())
                    }
                    _ => None,
                };
                let reply = usbip::submit_reply(&submit, answer.as_deref().ok_or(usbip::STALL));
                port.stream.write_all(&reply)?;
                drop(port);
                for item in feedback {
                    let _ = shared.feedback.send(item);
                }
            }
        }
    }
}
