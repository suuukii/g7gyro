//! The COM object Windows aggregates into its own game controller object.
//!
//! `Windows.Gaming.Input` asks a custom factory for an object, hands it the
//! controlling ("outer") controller through `IGipAggregation::SetOuter`, and then
//! queries it for the input sinks that receive raw GIP messages.
//!
//! COM aggregation rules implemented here:
//! * The object's own `IUnknown` (the `identity` vtable) counts references itself.
//! * The sink interfaces forward `QueryInterface`/`AddRef`/`Release` to the outer
//!   object, so they share its identity and lifetime.
//! * The outer object owns this one. Our plain pointer back to it is therefore
//!   valid for as long as any sink method can be called.
//!
//! The design follows G7 InputBridge's `GipAggregation.h` and `VendorGip.cpp` (MIT).

use std::{
    ffi::c_void,
    mem::offset_of,
    ptr::null_mut,
    sync::{
        Arc, Mutex, PoisonError,
        atomic::{AtomicPtr, AtomicU32, Ordering, fence},
    },
};
use windows_core::{GUID, HRESULT};

const S_OK: HRESULT = HRESULT(0);
const E_NOINTERFACE: HRESULT = HRESULT(0x8000_4002_u32 as i32);
const E_POINTER: HRESULT = HRESULT(0x8000_4003_u32 as i32);
const E_ILLEGAL_METHOD_CALL: HRESULT = HRESULT(0x8000_000E_u32 as i32);
const E_INVALIDARG: HRESULT = HRESULT(0x8007_0057_u32 as i32);

const IID_UNKNOWN: GUID = GUID::from_u128(0x00000000_0000_0000_c000_000000000046);
const IID_INSPECTABLE: GUID = GUID::from_u128(0xaf86e2e0_b12d_4c6a_9c5a_d7aa65101e90);
const IID_AGILE: GUID = GUID::from_u128(0x94ea2b94_e9cc_49e0_c0ff_ee64ca8f5b90);
/// Undocumented contract between Windows.Gaming.Input and custom controllers.
const IID_GIP_AGGREGATION: GUID = GUID::from_u128(0x06e58977_7684_4dc5_bad1_cda52a4aa06d);
const IID_INPUT_SINK: GUID = GUID::from_u128(0x1ff6f922_c640_4c78_a820_9a715c558bcb);
const IID_GIP_INPUT_SINK: GUID = GUID::from_u128(0xa2108abf_09f1_43bc_a140_80f899ec36fb);

/// Receives what Windows delivers, on its thread pool.
pub trait Handler: Send + Sync {
    /// Windows supplied the controlling object. Keeping `outer` keeps it alive.
    fn attached(&self, outer: Outer);
    fn suspended(&self, suspended: bool);
    fn message(&self, class: i32, id: u8, payload: &[u8]);
    /// An interface Windows asked for that this object does not have.
    fn missing(&self, iid: GUID);
}

type Raw = *mut c_void;

#[repr(C)]
struct InspectableVtbl {
    query: unsafe extern "system" fn(Raw, *const GUID, *mut Raw) -> HRESULT,
    add_ref: unsafe extern "system" fn(Raw) -> u32,
    release: unsafe extern "system" fn(Raw) -> u32,
    iids: unsafe extern "system" fn(Raw, *mut u32, *mut *mut GUID) -> HRESULT,
    class_name: unsafe extern "system" fn(Raw, *mut Raw) -> HRESULT,
    trust_level: unsafe extern "system" fn(Raw, *mut i32) -> HRESULT,
}

#[repr(C)]
struct IdentityVtbl {
    base: InspectableVtbl,
    set_outer: unsafe extern "system" fn(Raw, Raw) -> HRESULT,
}

#[repr(C)]
struct SinkVtbl {
    base: InspectableVtbl,
    resumed: unsafe extern "system" fn(Raw, u64) -> HRESULT,
    suspended: unsafe extern "system" fn(Raw, u64) -> HRESULT,
}

#[repr(C)]
struct GipSinkVtbl {
    base: InspectableVtbl,
    // The flag is a WinRT boolean; `u8` accepts any byte without undefined behaviour.
    key: unsafe extern "system" fn(Raw, u64, u8, u8) -> HRESULT,
    message: unsafe extern "system" fn(Raw, u64, i32, u8, u8, u32, *const u8) -> HRESULT,
}

/// Each `*_vtbl` field's address is the interface pointer for that interface.
#[repr(C)]
struct Object {
    identity: &'static IdentityVtbl,
    sink: &'static SinkVtbl,
    gip_sink: &'static GipSinkVtbl,
    references: AtomicU32,
    /// Not reference-counted, as aggregation requires. Null until `SetOuter`.
    outer: AtomicPtr<c_void>,
    binding: Mutex<()>,
    handler: Arc<dyn Handler>,
}

static IDENTITY: IdentityVtbl = IdentityVtbl {
    base: InspectableVtbl {
        query: identity_query,
        add_ref: identity_add_ref,
        release: identity_release,
        iids: no_iids,
        class_name: no_class_name,
        trust_level: base_trust,
    },
    set_outer,
};

static SINK: SinkVtbl = SinkVtbl {
    base: delegating::<{ offset_of!(Object, sink) }>(),
    resumed: on_resumed,
    suspended: on_suspended,
};

static GIP_SINK: GipSinkVtbl = GipSinkVtbl {
    base: delegating::<{ offset_of!(Object, gip_sink) }>(),
    key: on_key,
    message: on_message,
};

const fn delegating<const OFFSET: usize>() -> InspectableVtbl {
    InspectableVtbl {
        query: sink_query::<OFFSET>,
        add_ref: sink_add_ref::<OFFSET>,
        release: sink_release::<OFFSET>,
        iids: no_iids,
        class_name: no_class_name,
        trust_level: base_trust,
    }
}

/// Creates the object and returns its `IInspectable` pointer with one reference.
pub fn create(handler: Arc<dyn Handler>) -> Raw {
    Box::into_raw(Box::new(Object {
        identity: &IDENTITY,
        sink: &SINK,
        gip_sink: &GIP_SINK,
        references: AtomicU32::new(1),
        outer: AtomicPtr::new(null_mut()),
        binding: Mutex::new(()),
        handler,
    }))
    .cast()
}

/// An owned reference to the controlling object.
pub struct Outer(Raw);

// SAFETY: Windows documents its game controller objects as agile ("Both"
// threading model), so references may be used and released on any thread.
unsafe impl Send for Outer {}
// SAFETY: As above; only `IUnknown` methods are called, which are thread-safe.
unsafe impl Sync for Outer {}

impl Outer {
    /// # Safety
    /// `raw` must be a valid COM interface pointer.
    unsafe fn retain(raw: Raw) -> Self {
        // SAFETY: Guaranteed by the caller.
        unsafe { (unknown(raw).add_ref)(raw) };
        Self(raw)
    }

    /// Whether `other` is an interface of the same COM object.
    ///
    /// # Safety
    /// `other` must be null or a valid COM interface pointer.
    pub unsafe fn is_same_object(&self, other: Raw) -> bool {
        // SAFETY: `self.0` is owned by us; `other` is guaranteed by the caller.
        let (ours, theirs) = unsafe { (identity_of(self.0), identity_of(other)) };
        ours.is_some() && ours == theirs
    }
}

impl Drop for Outer {
    fn drop(&mut self) {
        // SAFETY: Returns the reference taken in `retain`, exactly once.
        unsafe { (unknown(self.0).release)(self.0) };
    }
}

/// The canonical `IUnknown` address, which is only ever compared.
///
/// # Safety
/// `raw` must be null or a valid COM interface pointer.
unsafe fn identity_of(raw: Raw) -> Option<usize> {
    if raw.is_null() {
        return None;
    }
    let mut result = null_mut();
    // SAFETY: `raw` is valid per the contract; the reference gained is returned.
    unsafe {
        let status = (unknown(raw).query)(raw, &IID_UNKNOWN, &mut result);
        if status.is_err() || result.is_null() {
            return None;
        }
        (unknown(result).release)(result);
    }
    Some(result as usize)
}

/// The `IUnknown` part of any interface's vtable.
///
/// # Safety
/// `raw` must be a valid COM interface pointer, and only the first three entries
/// may be used unless it is an `IInspectable`.
unsafe fn unknown<'a>(raw: Raw) -> &'a InspectableVtbl {
    // SAFETY: Every COM interface pointer points to a vtable pointer, and every
    // vtable starts with the `IUnknown` entries.
    unsafe { &**raw.cast::<*const InspectableVtbl>() }
}

/// Recovers the object from the interface pointer stored `OFFSET` bytes into it.
///
/// # Safety
/// `this` must be one of our interface pointers with that offset, still alive.
unsafe fn object<'a, const OFFSET: usize>(this: Raw) -> &'a Object {
    // SAFETY: `create` allocated the whole object, and all its interface pointers
    // are derived from the allocation's base pointer.
    unsafe { &*this.byte_sub(OFFSET).cast::<Object>() }
}

unsafe extern "system" fn identity_query(this: Raw, iid: *const GUID, out: *mut Raw) -> HRESULT {
    if out.is_null() || iid.is_null() {
        return E_POINTER;
    }
    // SAFETY: COM passes our own pointer plus valid in and out pointers, and the
    // returned pointers stay inside the live object.
    unsafe {
        out.write(null_mut());
        let object = object::<0>(this);
        let iid = *iid;
        let bound = !object.outer.load(Ordering::Acquire).is_null();
        let offset = match iid {
            IID_UNKNOWN | IID_INSPECTABLE | IID_AGILE | IID_GIP_AGGREGATION => 0,
            IID_INPUT_SINK if bound => offset_of!(Object, sink),
            IID_GIP_INPUT_SINK if bound => offset_of!(Object, gip_sink),
            _ => {
                object.handler.missing(iid);
                return E_NOINTERFACE;
            }
        };
        let interface = this.byte_add(offset);
        // Through the returned interface, so sinks count on the outer object.
        (unknown(interface).add_ref)(interface);
        out.write(interface);
    }
    S_OK
}

unsafe extern "system" fn identity_add_ref(this: Raw) -> u32 {
    // SAFETY: The caller holds a reference, so the object is alive.
    unsafe { object::<0>(this) }.references.fetch_add(1, Ordering::Relaxed) + 1
}

unsafe extern "system" fn identity_release(this: Raw) -> u32 {
    // SAFETY: The caller gives up a reference it holds, so the object is alive.
    let remaining = unsafe { object::<0>(this) }.references.fetch_sub(1, Ordering::Release) - 1;
    if remaining == 0 {
        fence(Ordering::Acquire);
        // SAFETY: That was the last reference to an object allocated by `create`.
        drop(unsafe { Box::from_raw(this.cast::<Object>()) });
    }
    remaining
}

unsafe extern "system" fn set_outer(this: Raw, outer: Raw) -> HRESULT {
    if outer.is_null() || outer == this {
        return E_INVALIDARG;
    }
    // SAFETY: Called through the identity interface of a live object.
    let object = unsafe { object::<0>(this) };
    {
        let _binding = object.binding.lock().unwrap_or_else(PoisonError::into_inner);
        if !object.outer.load(Ordering::Acquire).is_null() {
            return E_ILLEGAL_METHOD_CALL;
        }
        object.outer.store(outer, Ordering::Release);
    }
    // SAFETY: Windows passes a valid interface of the controlling object.
    object.handler.attached(unsafe { Outer::retain(outer) });
    S_OK
}

unsafe extern "system" fn sink_query<const OFFSET: usize>(
    this: Raw,
    iid: *const GUID,
    out: *mut Raw,
) -> HRESULT {
    // SAFETY: Sinks only exist once bound, and the outer object owns this one, so
    // its pointer is valid. The arguments are forwarded unchanged.
    unsafe {
        let outer = object::<OFFSET>(this).outer.load(Ordering::Acquire);
        (unknown(outer).query)(outer, iid, out)
    }
}

unsafe extern "system" fn sink_add_ref<const OFFSET: usize>(this: Raw) -> u32 {
    // SAFETY: As in `sink_query`.
    unsafe {
        let outer = object::<OFFSET>(this).outer.load(Ordering::Acquire);
        (unknown(outer).add_ref)(outer)
    }
}

unsafe extern "system" fn sink_release<const OFFSET: usize>(this: Raw) -> u32 {
    // SAFETY: As in `sink_query`. Our object may be freed by this call, and is
    // not touched afterwards.
    unsafe {
        let outer = object::<OFFSET>(this).outer.load(Ordering::Acquire);
        (unknown(outer).release)(outer)
    }
}

unsafe extern "system" fn no_iids(_: Raw, count: *mut u32, iids: *mut *mut GUID) -> HRESULT {
    if count.is_null() || iids.is_null() {
        return E_POINTER;
    }
    // SAFETY: Checked non-null; COM guarantees they are writable.
    unsafe {
        count.write(0);
        iids.write(null_mut());
    }
    S_OK
}

unsafe extern "system" fn no_class_name(_: Raw, name: *mut Raw) -> HRESULT {
    if name.is_null() {
        return E_POINTER;
    }
    // SAFETY: Checked non-null. A null HSTRING is the empty string.
    unsafe { name.write(null_mut()) };
    S_OK
}

unsafe extern "system" fn base_trust(_: Raw, level: *mut i32) -> HRESULT {
    if level.is_null() {
        return E_POINTER;
    }
    // SAFETY: Checked non-null. Zero is `BaseTrust`.
    unsafe { level.write(0) };
    S_OK
}

unsafe extern "system" fn on_resumed(this: Raw, _: u64) -> HRESULT {
    // SAFETY: Windows calls this on a sink it holds.
    unsafe { object::<{ offset_of!(Object, sink) }>(this) }.handler.suspended(false);
    S_OK
}

unsafe extern "system" fn on_suspended(this: Raw, _: u64) -> HRESULT {
    // SAFETY: Windows calls this on a sink it holds.
    unsafe { object::<{ offset_of!(Object, sink) }>(this) }.handler.suspended(true);
    S_OK
}

unsafe extern "system" fn on_key(_: Raw, _: u64, _: u8, _: u8) -> HRESULT {
    S_OK
}

unsafe extern "system" fn on_message(
    this: Raw,
    _: u64,
    class: i32,
    id: u8,
    _: u8,
    length: u32,
    data: *const u8,
) -> HRESULT {
    let payload = if length == 0 || data.is_null() {
        &[]
    } else {
        // SAFETY: Windows passes an array of `length` bytes, valid for this call.
        unsafe { std::slice::from_raw_parts(data, length as usize) }
    };
    // SAFETY: Windows calls this on a sink it holds.
    unsafe { object::<{ offset_of!(Object, gip_sink) }>(this) }.handler.message(class, id, payload);
    S_OK
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Default)]
    struct Log {
        outer: Mutex<Option<Outer>>,
        events: Mutex<Vec<String>>,
    }

    impl Handler for Log {
        fn attached(&self, outer: Outer) {
            *self.outer.lock().unwrap() = Some(outer);
        }
        fn suspended(&self, suspended: bool) {
            self.events.lock().unwrap().push(format!("suspended {suspended}"));
        }
        fn message(&self, class: i32, id: u8, payload: &[u8]) {
            self.events.lock().unwrap().push(format!("{class} {id:#x} {payload:?}"));
        }
        fn missing(&self, _: GUID) {
            self.events.lock().unwrap().push("missing".into());
        }
    }

    /// Stands in for Windows' controller object: owns the inner one and falls
    /// back to it for interfaces it does not know.
    #[repr(C)]
    struct Host {
        vtbl: &'static InspectableVtbl,
        references: AtomicU32,
        inner: Raw,
    }

    static HOST: InspectableVtbl = InspectableVtbl {
        query: host_query,
        add_ref: host_add_ref,
        release: host_release,
        iids: no_iids,
        class_name: no_class_name,
        trust_level: base_trust,
    };

    unsafe extern "system" fn host_query(this: Raw, iid: *const GUID, out: *mut Raw) -> HRESULT {
        // SAFETY: Test-only host, called with valid pointers.
        unsafe {
            if matches!(*iid, IID_UNKNOWN | IID_INSPECTABLE) {
                host_add_ref(this);
                out.write(this);
                return S_OK;
            }
            let inner = (*this.cast::<Host>()).inner;
            (unknown(inner).query)(inner, iid, out)
        }
    }

    unsafe extern "system" fn host_add_ref(this: Raw) -> u32 {
        // SAFETY: Test-only host, alive while referenced.
        unsafe { &*this.cast::<Host>() }.references.fetch_add(1, Ordering::SeqCst) + 1
    }

    unsafe extern "system" fn host_release(this: Raw) -> u32 {
        // SAFETY: Test-only host; freed with its inner object on the last release.
        unsafe {
            let left = (*this.cast::<Host>()).references.fetch_sub(1, Ordering::SeqCst) - 1;
            if left == 0 {
                let host = Box::from_raw(this.cast::<Host>());
                (unknown(host.inner).release)(host.inner);
            }
            left
        }
    }

    fn query(raw: Raw, iid: GUID) -> Result<Raw, HRESULT> {
        let mut out = null_mut();
        // SAFETY: Tests only pass live interface pointers.
        let status = unsafe { (unknown(raw).query)(raw, &iid, &mut out) };
        if status.is_ok() { Ok(out) } else { Err(status) }
    }

    fn release(raw: Raw) -> u32 {
        // SAFETY: Tests only release references they own.
        unsafe { (unknown(raw).release)(raw) }
    }

    fn host(log: &Arc<Log>) -> Raw {
        let inner = create(log.clone());
        assert_eq!(query(inner, IID_GIP_INPUT_SINK), Err(E_NOINTERFACE), "not bound yet");
        let host =
            Box::into_raw(Box::new(Host { vtbl: &HOST, references: AtomicU32::new(1), inner }))
                .cast();
        let aggregation = query(inner, IID_GIP_AGGREGATION).unwrap();
        // SAFETY: `aggregation` is the identity interface, whose vtable this is.
        unsafe {
            let vtbl = &**aggregation.cast::<*const IdentityVtbl>();
            assert_eq!((vtbl.set_outer)(aggregation, null_mut()), E_INVALIDARG);
            assert_eq!((vtbl.set_outer)(aggregation, host), S_OK);
            assert_eq!((vtbl.set_outer)(aggregation, host), E_ILLEGAL_METHOD_CALL);
        }
        assert_eq!(release(aggregation), 1);
        host
    }

    #[test]
    fn sinks_share_the_outer_identity() {
        let log = Arc::new(Log::default());
        let host = host(&log);
        let gip = query(host, IID_GIP_INPUT_SINK).unwrap();
        let sink = query(gip, IID_INPUT_SINK).unwrap();
        let unknown = query(sink, IID_UNKNOWN).unwrap();
        assert_eq!(unknown, host);
        assert_eq!(query(sink, GUID::from_u128(1)), Err(E_NOINTERFACE));
        {
            let outer = log.outer.lock().unwrap();
            let outer = outer.as_ref().unwrap();
            // SAFETY: Both pointers are live interfaces.
            unsafe {
                assert!(outer.is_same_object(sink));
                assert!(!outer.is_same_object(null_mut()));
            }
        }
        [unknown, sink, gip].into_iter().for_each(|raw| _ = release(raw));
        // Left: the creator's reference and the one kept by the handler.
        // SAFETY: The host is alive.
        let references = unsafe { &(*host.cast::<Host>()).references }.load(Ordering::SeqCst);
        assert_eq!(references, 2);
        drop(log.outer.lock().unwrap().take());
        assert_eq!(release(host), 0);
        assert_eq!(Arc::strong_count(&log), 1, "the object was not freed");
    }

    #[test]
    fn events_reach_the_handler() {
        let log = Arc::new(Log::default());
        let host = host(&log);
        let gip = query(host, IID_GIP_INPUT_SINK).unwrap();
        let sink = query(host, IID_INPUT_SINK).unwrap();
        log.events.lock().unwrap().clear();
        // SAFETY: The vtable types match the interfaces queried above.
        unsafe {
            let gip_vtbl = &**gip.cast::<*const GipSinkVtbl>();
            let sink_vtbl = &**sink.cast::<*const SinkVtbl>();
            let _ = (gip_vtbl.message)(gip, 0, 0, 0x10, 0, 2, [7, 8].as_ptr());
            let _ = (gip_vtbl.message)(gip, 0, 1, 0x20, 0, 0, std::ptr::null());
            let _ = (sink_vtbl.suspended)(sink, 0);
            let _ = (sink_vtbl.resumed)(sink, 0);
        }
        assert_eq!(
            *log.events.lock().unwrap(),
            ["0 0x10 [7, 8]", "1 0x20 []", "suspended true", "suspended false"]
        );
        [gip, sink].into_iter().for_each(|raw| _ = release(raw));
        drop(log.outer.lock().unwrap().take());
        assert_eq!(release(host), 0);
        assert_eq!(Arc::strong_count(&log), 1);
    }
}
