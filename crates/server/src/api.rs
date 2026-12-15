// SPDX-License-Identifier: GPL-3.0-or-later
//! Blizzard's login and auction API.

use crate::{Config, Kind, Market};
use base64::Engine;
use base64::prelude::BASE64_STANDARD;
use importator_format::Region;
use serde::Deserialize;
use std::io::Read;
use std::time::{Duration, Instant, UNIX_EPOCH};
use ureq::http::{Response, StatusCode, header};
use ureq::{Agent, Body};

/// Every ruleset serves all houses with the same data, so any valid ruleset works. 2 is Normal.
const RULESET: u32 = 2;

/// The largest list seen was 20 MB.
const MAX_BODY: u64 = 200_000_000;

pub enum Failure {
    /// Only this request failed.
    One(String),
    /// This region has used up its share of the run.
    OutOfTime,
    /// Blizzard refused the login or asked for fewer requests: stop asking.
    Refused(String),
    /// Not a problem with the API at all: the run cannot go on.
    Database(crate::Error),
}

pub enum List {
    Unchanged,
    New { modified: u64, body: Box<dyn Read> },
}

pub struct Api<'a> {
    config: &'a Config,
    agent: Agent,
    deadline: Instant,
    token: String,
    /// The requests made so far.
    pub requests: u32,
}

impl<'a> Api<'a> {
    pub fn new(config: &'a Config) -> Self {
        // Without redirects, the key and token can only reach the configured addresses.
        let agent = Agent::config_builder().max_redirects(0).http_status_as_error(false).build().into();
        let deadline = Instant::now() + config.timeout;
        Api { config, agent, deadline, token: String::new(), requests: 0 }
    }

    /// Gives each region an equal share of the time, so one that never answers cannot hold up the other.
    pub fn start_region(&mut self) {
        self.deadline = Instant::now() + self.config.download_time / 2;
    }

    /// The time one request may take.
    fn timeout(&self) -> Result<Duration, Failure> {
        match self.deadline.checked_duration_since(Instant::now()) {
            Some(left) if !left.is_zero() => Ok(left.min(self.config.timeout)),
            _ => Err(Failure::OutOfTime),
        }
    }

    pub fn login(&mut self) -> Result<(), String> {
        #[derive(Deserialize)]
        struct Grant {
            access_token: String,
        }
        let timeout = self.timeout().map_err(|_| "out of time")?;
        let key = &self.config.key;
        let basic = BASE64_STANDARD.encode(format!("{}:{}", key.id, key.secret));
        self.requests += 1;
        let request = self.agent.post(&self.config.endpoints.login).config().timeout_global(Some(timeout)).build();
        let response = request
            .header(header::AUTHORIZATION, format!("Basic {basic}"))
            .send_form([("grant_type", "client_credentials")])
            .map_err(|e| e.to_string())?;
        if response.status() != StatusCode::OK {
            return Err(format!("HTTP {}", response.status().as_u16()));
        }
        // The error is not passed on, because it could quote the token.
        let grant: Grant = response.into_body().read_json().map_err(|_| "the reply has no token")?;
        self.token = grant.access_token;
        Ok(())
    }

    fn get(&mut self, region: Region, path: &str, since: Option<u64>) -> Result<Response<Body>, Failure> {
        let timeout = self.timeout()?;
        let (base, namespace) = match region {
            Region::Eu => (&self.config.endpoints.eu, "dynamic-forever-eu"),
            Region::Us => (&self.config.endpoints.us, "dynamic-forever-us"),
        };
        let url = format!("{base}/data/wow/ruleset/{RULESET}/auctions/{path}");
        let mut request = self.agent.get(url).config().timeout_global(Some(timeout)).build();
        request = request
            .header(header::AUTHORIZATION, format!("Bearer {}", self.token))
            .header("Battlenet-Namespace", namespace);
        if let Some(since) = since {
            let time = httpdate::fmt_http_date(UNIX_EPOCH + Duration::from_secs(since));
            request = request.header(header::IF_MODIFIED_SINCE, time);
        }
        self.requests += 1;
        let response = request.call().map_err(|e| Failure::One(e.to_string()))?;
        match response.status() {
            StatusCode::OK | StatusCode::NOT_MODIFIED => Ok(response),
            status @ (StatusCode::UNAUTHORIZED | StatusCode::TOO_MANY_REQUESTS) => {
                Err(Failure::Refused(format!("HTTP {}", status.as_u16())))
            }
            status => Err(Failure::One(format!("HTTP {}", status.as_u16()))),
        }
    }

    /// The IDs of a region's auction houses.
    pub fn houses(&mut self, region: Region) -> Result<Vec<u32>, Failure> {
        #[derive(Deserialize)]
        struct Index {
            auctions: Vec<House>,
        }
        #[derive(Deserialize)]
        struct House {
            id: u32,
        }
        let index: Index =
            self.get(region, "", None)?.into_body().read_json().map_err(|e| Failure::One(e.to_string()))?;
        Ok(index.auctions.into_iter().map(|house| house.id).collect())
    }

    /// One list of a house, unless it is still the one from `since`.
    pub fn list(&mut self, market: Market, kind: Kind, since: Option<u64>) -> Result<List, Failure> {
        let path = match kind {
            Kind::Auctions => market.house.id.to_string(),
            Kind::Commodities => format!("{}/commodities", market.house.id),
        };
        let response = self.get(market.region, &path, since)?;
        if response.status() == StatusCode::NOT_MODIFIED {
            return Ok(List::Unchanged);
        }
        let modified = response.headers().get(header::LAST_MODIFIED);
        let modified = modified
            .and_then(|time| httpdate::parse_http_date(time.to_str().ok()?).ok()?.duration_since(UNIX_EPOCH).ok())
            .ok_or_else(|| Failure::One("no usable Last-Modified time".into()))?
            .as_secs();
        let body = response.into_body().into_with_config().limit(MAX_BODY).reader();
        Ok(List::New { modified, body: Box::new(body) })
    }
}
