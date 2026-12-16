//! The vendor channel, over `Windows.Gaming.Input.Custom`.
//!
//! Windows keeps its Xbox driver and authentication. We register a controller
//! factory, and Windows then delivers copies of the raw GIP messages and accepts
//! vendor commands for the controller.

use super::aggregate::{self, Handler, Outer};
use g7_proto::{
    Identity, PAYLOAD_LEN, Rumble, SessionMessage, TELEMETRY_ID, VENDOR_ID, rumble, session,
};
use std::{
    fmt,
    sync::{
        Arc, Condvar, Mutex, MutexGuard, OnceLock, PoisonError,
        atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering},
        mpsc::{Receiver, SyncSender, sync_channel},
    },
    time::{Duration, Instant},
};
use windows::{
    Gaming::Input::{
        Custom::{
            GameControllerFactoryManager, GipGameControllerProvider, GipMessageClass,
            ICustomGameControllerFactory, ICustomGameControllerFactory_Impl,
            IGameControllerProvider,
        },
        IGameController,
    },
    Win32::System::Com::{CO_MTA_USAGE_COOKIE, CoIncrementMTAUsage},
};
use windows_core::{Error, GUID, HRESULT, IInspectable, Interface, Ref, Result, implement};

/// `Microsoft.Xbox.Input.IGamepad`, which every Xbox-licensed pad announces.
const GIP_GAMEPAD: GUID = GUID::from_u128(0x082e402c_07df_45e1_a5ab_a3127af197b5);
const E_NOT_FOUND: HRESULT = HRESULT(0x8007_0490_u32 as i32);

/// How long Windows gets to offer the controller before trying by product id.
const FALLBACK_AFTER: Duration = Duration::from_secs(3);

const RECHECK: Duration = Duration::from_millis(500);

/// Room for two seconds of telemetry; newer samples are dropped beyond that.
const QUEUE: usize = 128;

#[derive(Clone, Copy, Debug)]
pub enum Event {
    /// Payload of a telemetry message (GIP id 0x10).
    Telemetry([u8; PAYLOAD_LEN]),
    /// Payload of the ordinary pad message, zero-padded, with its length.
    Pad([u8; 32], usize),
    /// Windows stopped or resumed delivering input to this process.
    Suspended(bool),
}

#[derive(Clone, Copy, Debug)]
pub struct Received {
    pub at: Instant,
    pub event: Event,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Where one controller's messages go. Detached unless a [`Channel`] is open.
#[derive(Default)]
struct Inbox {
    sender: Mutex<Option<SyncSender<Received>>>,
    suspended: AtomicBool,
    resumes: AtomicU32,
    suspends: AtomicU32,
    dropped: AtomicU64,
    telemetry: AtomicU64,
    pad: AtomicU64,
    other: AtomicU64,
    last_other: Mutex<Option<(i32, u8, usize)>>,
    /// Times this controller failed to prove that it has motion data.
    rejections: AtomicU32,
}

impl Inbox {
    fn push(&self, event: Event) {
        let received = Received { at: Instant::now(), event };
        if let Some(sender) = lock(&self.sender).as_ref()
            && sender.try_send(received).is_err()
        {
            self.dropped.fetch_add(1, Ordering::Relaxed);
        }
    }
}

/// One controller Windows offered us.
#[derive(Clone)]
struct Link {
    product: u16,
    identity: Identity,
    provider: GipGameControllerProvider,
    inbox: Arc<Inbox>,
}

impl Link {
    fn is_connected(&self) -> bool {
        self.provider.IsConnected() == Ok(true)
    }

    /// Lower is better. Unknown ids come last and take turns.
    fn rank(&self) -> (u8, u32) {
        let kind = match self.identity {
            Identity::ZzzWired => 0,
            Identity::ZzzDongle => 1,
            _ => 2,
        };
        (kind, self.inbox.rejections.load(Ordering::Relaxed))
    }
}

struct Controller {
    link: Link,
    /// Windows may drop the object right after creating it, so we keep it alive.
    outer: Outer,
}

#[derive(Default)]
struct Registry {
    controllers: Mutex<Vec<Controller>>,
    arrived: Condvar,
    calls: AtomicU32,
    ignored: AtomicU32,
    last_error: Mutex<Option<HRESULT>>,
    last_product: AtomicU32,
    missing: Mutex<Vec<GUID>>,
    by_product: AtomicBool,
}

impl Registry {
    fn links(&self) -> Vec<Link> {
        lock(&self.controllers).iter().map(|c| c.link.clone()).collect()
    }

    /// Second way in, only for when Windows never called the factory: perhaps the
    /// ZZZ edition does not announce the usual gamepad interface.
    fn register_by_product(&'static self) -> Result<()> {
        if self.calls.load(Ordering::Relaxed) > 0 || self.by_product.swap(true, Ordering::Relaxed) {
            return Ok(());
        }
        let factory: ICustomGameControllerFactory = Factory(self).into();
        for product in [0x105D, 0x105E] {
            GameControllerFactoryManager::RegisterCustomFactoryForHardwareId(
                &factory, VENDOR_ID, product,
            )?;
        }
        Ok(())
    }
}

struct Sink {
    registry: &'static Registry,
    link: Link,
}

impl Handler for Sink {
    fn attached(&self, outer: Outer) {
        let link = self.link.clone();
        lock(&self.registry.controllers).push(Controller { link, outer });
        self.registry.arrived.notify_all();
    }

    fn suspended(&self, suspended: bool) {
        let inbox = &self.link.inbox;
        inbox.suspended.store(suspended, Ordering::Relaxed);
        let count = if suspended { &inbox.suspends } else { &inbox.resumes };
        count.fetch_add(1, Ordering::Relaxed);
        self.link.inbox.push(Event::Suspended(suspended));
    }

    fn message(&self, class: i32, id: u8, payload: &[u8]) {
        // Telemetry arrives as Command/0x10, and the pad as LowLatency/0.
        if class == GipMessageClass::Command.0
            && id == TELEMETRY_ID
            && let Ok(payload) = payload.try_into()
        {
            self.link.inbox.telemetry.fetch_add(1, Ordering::Relaxed);
            self.link.inbox.push(Event::Telemetry(payload));
        } else if class == GipMessageClass::LowLatency.0
            && id == 0
            && let Some(mut copy) = (payload.len() <= 32).then_some([0; 32])
        {
            copy[..payload.len()].copy_from_slice(payload);
            self.link.inbox.pad.fetch_add(1, Ordering::Relaxed);
            self.link.inbox.push(Event::Pad(copy, payload.len()));
        } else {
            self.link.inbox.other.fetch_add(1, Ordering::Relaxed);
            *lock(&self.link.inbox.last_other) = Some((class, id, payload.len()));
        }
    }

    fn missing(&self, iid: GUID) {
        let mut missing = lock(&self.registry.missing);
        if missing.len() < 8 && !missing.contains(&iid) {
            missing.push(iid);
        }
    }
}

#[implement(ICustomGameControllerFactory)]
struct Factory(&'static Registry);

impl Factory_Impl {
    fn create(&self, provider: Ref<IGameControllerProvider>) -> Result<IInspectable> {
        let provider = provider.ok()?;
        let (vendor, product) = (provider.HardwareVendorId()?, provider.HardwareProductId()?);
        self.0.last_product.store(u32::from(product), Ordering::Relaxed);
        let identity = Identity::from_product(product);
        if vendor != VENDOR_ID || !identity.may_have_session() {
            self.0.ignored.fetch_add(1, Ordering::Relaxed);
            // Success with a null object: "not interested in this controller".
            return Err(Error::empty());
        }
        let link = Link { product, identity, provider: provider.cast()?, inbox: Arc::default() };
        let raw = aggregate::create(Arc::new(Sink { registry: self.0, link }));
        // SAFETY: `create` returns an `IInspectable` pointer whose single
        // reference is handed over here.
        Ok(unsafe { IInspectable::from_raw(raw) })
    }
}

impl ICustomGameControllerFactory_Impl for Factory_Impl {
    fn CreateGameController(&self, provider: Ref<IGameControllerProvider>) -> Result<IInspectable> {
        self.0.calls.fetch_add(1, Ordering::Relaxed);
        self.create(provider).inspect_err(|e| {
            if e.code().is_err() {
                *lock(&self.0.last_error) = Some(e.code());
            }
        })
    }

    fn OnGameControllerAdded(&self, _: Ref<IGameController>) -> Result<()> {
        Ok(())
    }

    fn OnGameControllerRemoved(&self, controller: Ref<IGameController>) -> Result<()> {
        let raw = controller.ok()?.as_raw();
        let mut controllers = lock(&self.0.controllers);
        // SAFETY: `raw` is borrowed from a live interface for this call.
        let found = controllers.iter().position(|c| unsafe { c.outer.is_same_object(raw) });
        let removed = found.map(|index| controllers.swap_remove(index));
        // Released only after unlocking, because that can call back into us.
        drop(controllers);
        if let Some(removed) = removed {
            *lock(&removed.link.inbox.sender) = None;
        }
        Ok(())
    }
}

/// Keeps COM's multithreaded apartment alive until the process ends.
struct Mta(#[allow(dead_code)] CO_MTA_USAGE_COOKIE);
// SAFETY: The cookie is an opaque token that is never dereferenced.
unsafe impl Send for Mta {}
// SAFETY: As above.
unsafe impl Sync for Mta {}

/// Registers the factory once. Windows has no way to unregister it, so it lives
/// until the process ends and ignores everything while no channel is open.
fn registry() -> Result<&'static Registry> {
    static REGISTRY: OnceLock<Result<(&'static Registry, Mta)>> = OnceLock::new();
    REGISTRY
        .get_or_init(|| {
            // SAFETY: No preconditions; the cookie is deliberately never returned.
            let mta = Mta(unsafe { CoIncrementMTAUsage() }?);
            let registry: &'static Registry = Box::leak(Box::default());
            let factory: ICustomGameControllerFactory = Factory(registry).into();
            GameControllerFactoryManager::RegisterCustomFactoryForGipInterface(
                &factory,
                GIP_GAMEPAD,
            )?;
            Ok((registry, mta))
        })
        .as_ref()
        .map(|(registry, _)| *registry)
        .map_err(Clone::clone)
}

/// A channel to one controller. Only one should be open at a time.
pub struct Channel(Link);

impl Channel {
    /// Waits up to `timeout` for a controller. The cable wins over the dongle,
    /// and both win over product ids this app does not know.
    pub fn open(timeout: Duration) -> Result<(Self, Receiver<Received>)> {
        let registry = registry()?;
        let start = Instant::now();
        loop {
            // Asked outside the lock: these are calls into Windows.
            let mut links = registry.links();
            links.retain(Link::is_connected);
            if let Some(link) = links.into_iter().min_by_key(Link::rank) {
                let (sender, receiver) = sync_channel(QUEUE);
                *lock(&link.inbox.sender) = Some(sender);
                return Ok((Self(link), receiver));
            }
            if start.elapsed() >= FALLBACK_AFTER {
                registry.register_by_product()?;
            }
            if start.elapsed() >= timeout {
                return Err(Error::from_hresult(E_NOT_FOUND));
            }
            // Wakes at once for a new controller; the timeout covers a known one
            // whose connection state changed.
            let controllers = lock(&registry.controllers);
            let _ = registry.arrived.wait_timeout(controllers, RECHECK);
        }
    }

    pub fn identity(&self) -> Identity {
        self.0.identity
    }

    pub fn product(&self) -> u16 {
        self.0.product
    }

    /// Lets other unknown controllers go first next time.
    pub fn reject(&self) {
        self.0.inbox.rejections.fetch_add(1, Ordering::Relaxed);
    }

    pub fn is_connected(&self) -> bool {
        self.0.is_connected()
    }

    /// The type only allows read-only session messages, never configuration.
    pub fn send(&self, message: SessionMessage) -> Result<()> {
        self.0.provider.SendMessage(
            GipMessageClass::Command,
            session::COMMAND_ID,
            message.payload(),
        )
    }

    pub fn rumble(&self, rumble: Rumble) -> Result<()> {
        self.0.provider.SendMessage(GipMessageClass::Command, rumble::COMMAND_ID, &rumble.payload())
    }

    /// Samples lost because this process did not read them in time.
    pub fn dropped(&self) -> u64 {
        self.0.inbox.dropped.load(Ordering::Relaxed)
    }

    pub fn status(&self) -> ChannelStatus {
        let inbox = &self.0.inbox;
        ChannelStatus {
            inbox: format!(
                "suspended={} ({} suspends, {} resumes); telemetry={}; pad={}; other={} (last class/id/length {:?}); dropped={}",
                inbox.suspended.load(Ordering::Relaxed),
                inbox.suspends.load(Ordering::Relaxed),
                inbox.resumes.load(Ordering::Relaxed),
                inbox.telemetry.load(Ordering::Relaxed),
                inbox.pad.load(Ordering::Relaxed),
                inbox.other.load(Ordering::Relaxed),
                *lock(&inbox.last_other),
                self.dropped(),
            ),
            ..ChannelStatus::current()
        }
    }
}

impl Drop for Channel {
    fn drop(&mut self) {
        // Without heartbeats the controller ends the session by itself.
        *lock(&self.0.inbox.sender) = None;
    }
}

/// Troubleshooting details. Contains no serial numbers.
#[derive(Clone, Debug, Default)]
pub struct ChannelStatus {
    pub factory: String,
    pub inbox: String,
}

impl ChannelStatus {
    /// What is known even when no channel could be opened.
    pub fn current() -> Self {
        let factory = match registry() {
            Err(e) => format!("registration failed: {:#010x}", e.code().0),
            Ok(r) => format!(
                "calls={}; by product id={}; ignored={}; controllers={}; last product={:04X}; last error={}; missing interfaces={:?}",
                r.calls.load(Ordering::Relaxed),
                r.by_product.load(Ordering::Relaxed),
                r.ignored.load(Ordering::Relaxed),
                lock(&r.controllers).len(),
                r.last_product.load(Ordering::Relaxed),
                lock(&r.last_error).map_or("none".into(), |e| format!("{:#010x}", e.0)),
                *lock(&r.missing),
            ),
        };
        Self { factory, inbox: String::new() }
    }
}

impl fmt::Display for ChannelStatus {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "factory: {}", self.factory)?;
        if !self.inbox.is_empty() {
            write!(f, "; input: {}", self.inbox)?;
        }
        Ok(())
    }
}
