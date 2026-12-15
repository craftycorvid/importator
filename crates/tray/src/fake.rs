// SPDX-License-Identifier: GPL-3.0-or-later
//! A stand-in for the server with the published files. Only for tests.

use crate::check::tests::Site;
use flate2::{Compression, write::GzEncoder};
use std::collections::HashMap;
use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::{Arc, Mutex};
use std::time::Duration;

#[derive(Clone)]
pub enum Reply {
    File(Vec<u8>),
    Compressed(Vec<u8>),
    Status(u16),
    Redirect(String),
    /// Promises more bytes than it sends.
    CutOff(Vec<u8>),
    /// Never answers.
    Silent,
}

#[derive(Default)]
struct State {
    files: HashMap<String, Reply>,
    requests: Vec<String>,
}

pub struct Fake {
    pub address: String,
    state: Arc<Mutex<State>>,
}

impl Fake {
    pub fn new(site: &Site) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = format!("http://{}/v1/", listener.local_addr().unwrap());
        let fake = Fake { address, state: Default::default() };
        fake.publish(site);
        let state = fake.state.clone();
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let state = state.clone();
                std::thread::spawn(move || answer(stream.unwrap(), &state));
            }
        });
        fake
    }

    /// Replaces every file.
    pub fn publish(&self, site: &Site) {
        let files = site.0.iter().map(|(path, contents)| (path.clone(), Reply::File(contents.clone())));
        self.state.lock().unwrap().files = files.collect();
    }

    pub fn set(&self, path: &str, reply: Reply) {
        self.state.lock().unwrap().files.insert(path.into(), reply);
    }

    /// The paths asked for since the last call.
    pub fn take_requests(&self) -> Vec<String> {
        std::mem::take(&mut self.state.lock().unwrap().requests)
    }
}

fn answer(mut stream: TcpStream, state: &Mutex<State>) -> Option<()> {
    let mut lines = BufReader::new(stream.try_clone().ok()?).lines().map_while(Result::ok);
    let path = lines.next()?.split(' ').nth(1)?.strip_prefix("/v1/")?.to_string();
    for _ in lines.take_while(|line| !line.is_empty()) {}
    let reply = {
        let mut state = state.lock().unwrap();
        state.requests.push(path.clone());
        state.files.get(&path).cloned().unwrap_or(Reply::Status(404))
    };
    let mut send = |status: u16, extra: &str, body: &[u8], length: usize| {
        let head = format!("HTTP/1.1 {status} X\r\nContent-Length: {length}\r\nConnection: close\r\n{extra}\r\n");
        stream.write_all(head.as_bytes()).ok()?;
        stream.write_all(body).ok()
    };
    match reply {
        Reply::File(body) => send(200, "", &body, body.len()),
        Reply::Compressed(body) => {
            let mut encoder = GzEncoder::new(Vec::new(), Compression::fast());
            encoder.write_all(&body).unwrap();
            let body = encoder.finish().unwrap();
            send(200, "Content-Encoding: gzip\r\n", &body, body.len())
        }
        Reply::Status(status) => send(status, "", b"", 0),
        Reply::Redirect(to) => send(302, &format!("Location: {to}\r\n"), b"", 0),
        Reply::CutOff(body) => send(200, "", &body[..body.len() / 2], body.len()),
        Reply::Silent => {
            std::thread::sleep(Duration::from_secs(20));
            None
        }
    }
}
