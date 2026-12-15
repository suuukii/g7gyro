#![no_main]
use libfuzzer_sys::fuzz_target;
use std::{net::SocketAddr, time::Instant};

fuzz_target!(|data: &[u8]| {
    let now = Instant::now();
    let from = SocketAddr::from(([127, 0, 0, 1], 1));
    let mut core = dsu::protocol::Core::new(1);
    let mut replies = 0;
    core.handle(data, from, now, |_| replies += 1);
    // One small request never causes more than one reply per slot.
    assert!(replies <= 4);
    core.publish(&dsu::PadData::default(), now, |packet, _| {
        assert!(dsu::protocol::Reply::parse(packet).is_some());
    });
    let _ = dsu::protocol::Reply::parse(data);
});
