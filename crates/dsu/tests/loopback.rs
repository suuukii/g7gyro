use dsu::{PadData, Server, client::Client, protocol::Reply};
use std::{thread, time::Duration};

const TIMEOUT: Duration = Duration::from_secs(2);

#[test]
fn serves_a_real_client_over_loopback() {
    let server = Server::start(0).unwrap();
    assert!(server.address().ip().is_loopback());
    let pad = PadData { gyro_dps: [1.0, 2.0, 3.0], ..Default::default() };
    server.publish(&pad);

    let mut client = Client::connect(server.address()).unwrap();
    assert_eq!(client.info(TIMEOUT).unwrap(), (Some(1001), [true, false, false, false]));

    // Subscribe, then publish until the subscription has been processed.
    assert_eq!(client.sample(Duration::from_millis(20)).unwrap(), None);
    server.publish(&pad);
    let Some(Reply::Data { pad: received, .. }) = client.sample(TIMEOUT).unwrap() else {
        panic!("no data");
    };
    assert_eq!(received, pad);

    server.disconnect();
    assert_eq!(client.info(TIMEOUT).unwrap().1, [false; 4]);
}

#[test]
fn dropping_the_server_frees_the_port() {
    let server = Server::start(0).unwrap();
    let port = server.address().port();
    thread::spawn(move || drop(server)).join().unwrap();
    Server::start(port).unwrap();
}
