// SPDX-License-Identifier: GPL-3.0-or-later
//! A stand-in for Blizzard's login and API servers, with made-up data.

use std::collections::HashMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::{Arc, Mutex};
use std::time::{Duration, UNIX_EPOCH};

pub const SECRET: &str = "made-up-secret-4711";
pub const TOKEN: &str = "made-up-token-0815";

#[derive(Clone)]
pub enum Reply {
    /// A list with its `Last-Modified` time. Answers 304 if the client already has it.
    List(u64, String),
    /// The same, but always sent in full.
    Always(u64, String),
    NoTime(String),
    Json(String),
    Status(u16),
    Redirect(String),
    /// Promises more bytes than it sends.
    CutOff(u64, String),
    /// Accepts the request and never answers.
    Silent,
}

#[derive(Default)]
struct State {
    replies: HashMap<String, Reply>,
    requests: Vec<(String, HashMap<String, String>)>,
}

pub struct Fake {
    pub address: String,
    state: Arc<Mutex<State>>,
}

pub const HOUSES: [u32; 15] = [110, 111, 112, 113, 114, 115, 116, 117, 118, 119, 120, 121, 123, 124, 125];

pub fn list_path(region: &str, house: u32, kind: &str) -> String {
    let end = if kind == "commodities" { "/commodities" } else { "" };
    format!("/{region}/data/wow/ruleset/2/auctions/{house}{end}")
}

/// A list of commodities: item, quantity, unit price.
pub fn commodities(rows: &[(u32, u64, u64)]) -> String {
    let rows = rows.iter().map(|(item, quantity, price)| {
        format!(r#"{{"id":1,"item":{{"id":{item}}},"quantity":{quantity},"unit_price":{price},"time_left":"LONG"}}"#)
    });
    format!(r#"{{"auctions":[{}]}}"#, rows.collect::<Vec<_>>().join(","))
}

impl Fake {
    /// Every house has one commodity, except the Hardcore ones, which are empty.
    pub fn new(modified: u64) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let fake = Fake { address: format!("http://{}", listener.local_addr().unwrap()), state: Default::default() };
        let token = format!(r#"{{"access_token":"{TOKEN}","token_type":"bearer","expires_in":86399}}"#);
        fake.set("/token", Reply::Json(token));
        for region in ["eu", "us"] {
            let index = HOUSES.map(|id| format!(r#"{{"id":{id},"name":"House"}}"#)).join(",");
            let path = format!("/{region}/data/wow/ruleset/2/auctions/");
            fake.set(&path, Reply::Json(format!(r#"{{"auctions":[{index}]}}"#)));
            for house in HOUSES {
                let empty = Reply::List(modified, r#"{"id":1}"#.into());
                let full = Reply::List(modified, commodities(&[(house, 10, 100)]));
                let hardcore = [112, 115, 118].contains(&house);
                fake.set(&list_path(region, house, "auctions"), empty.clone());
                fake.set(&list_path(region, house, "commodities"), if hardcore { empty } else { full });
            }
        }
        let state = fake.state.clone();
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let state = state.clone();
                std::thread::spawn(move || answer(stream.unwrap(), &state));
            }
        });
        fake
    }

    pub fn set(&self, path: &str, reply: Reply) {
        self.state.lock().unwrap().replies.insert(path.into(), reply);
    }

    pub fn set_every_list(&self, reply: &Reply) {
        for region in ["eu", "us"] {
            for house in HOUSES {
                self.set(&list_path(region, house, "auctions"), reply.clone());
                self.set(&list_path(region, house, "commodities"), reply.clone());
            }
        }
    }

    /// The requests since the last call: path and headers.
    pub fn take_requests(&self) -> Vec<(String, HashMap<String, String>)> {
        std::mem::take(&mut self.state.lock().unwrap().requests)
    }
}

fn http_date(unix: u64) -> String {
    httpdate::fmt_http_date(UNIX_EPOCH + Duration::from_secs(unix))
}

fn answer(stream: TcpStream, state: &Mutex<State>) -> Option<()> {
    let mut reader = BufReader::new(stream.try_clone().ok()?);
    let mut line = String::new();
    reader.read_line(&mut line).ok()?;
    let path = line.split(' ').nth(1)?.to_string();
    let mut headers = HashMap::new();
    loop {
        line.clear();
        reader.read_line(&mut line).ok()?;
        let Some((name, value)) = line.trim().split_once(": ") else { break };
        headers.insert(name.to_lowercase(), value.to_string());
    }
    let length = headers.get("content-length").map_or(0, |n| n.parse().unwrap());
    let mut body = vec![0; length];
    reader.read_exact(&mut body).ok()?;
    headers.insert("body".into(), String::from_utf8(body).unwrap());

    let since = headers.get("if-modified-since").cloned();
    let reply = {
        let mut state = state.lock().unwrap();
        state.requests.push((path.clone(), headers));
        state.replies.get(&path).cloned().unwrap_or(Reply::Status(404))
    };
    let send = |status: u16, extra: String, body: &str, missing: usize| {
        let length = body.len() + missing;
        let head = format!("HTTP/1.1 {status} X\r\nContent-Length: {length}\r\nConnection: close\r\n{extra}\r\n");
        stream.try_clone().unwrap().write_all((head + body).as_bytes()).ok()
    };
    let modified = |time| format!("Last-Modified: {}\r\n", http_date(time));
    match reply {
        Reply::List(time, _) if since == Some(http_date(time)) => send(304, modified(time), "", 0),
        Reply::List(time, body) | Reply::Always(time, body) => send(200, modified(time), &body, 0),
        Reply::NoTime(body) | Reply::Json(body) => send(200, String::new(), &body, 0),
        Reply::Status(status) => send(status, String::new(), "", 0),
        Reply::Redirect(to) => send(302, format!("Location: {to}\r\n"), "", 0),
        Reply::CutOff(time, body) => send(200, modified(time), &body[..body.len() / 2], body.len()),
        Reply::Silent => {
            std::thread::sleep(Duration::from_secs(20));
            None
        }
    }
}
