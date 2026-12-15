#![no_main]
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let _ = g7_proto::Telemetry::parse_wire(data);
    let _ = g7_proto::gip::pad_buttons(data);
    if let Ok(reader) = g7_proto::capture::Reader::new(data) {
        reader.take(1000).for_each(drop);
    }
    let mut engine = engine::Engine::new(&config::Config::default());
    for (i, chunk) in data.chunks(60).enumerate() {
        let _ = engine.process(i as u64 * 16_000, chunk);
    }
});
