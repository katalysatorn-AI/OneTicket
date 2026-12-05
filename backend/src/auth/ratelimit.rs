//! Rate limiting failed password sign-ins, in memory (it resets when the app
//! restarts). Failures are counted per username and per client address over
//! a fixed window; once either is over its limit, sign-ins for it are refused
//! with 429 until the window ends. A successful sign-in clears the username's
//! count. Limiting per username stops guessing one account's password from
//! many addresses; per address stops one client trying many accounts, and
//! keeps argon2 (deliberately slow) from being used to load the server.

use std::{
    collections::HashMap,
    net::SocketAddr,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use axum::http::HeaderMap;

pub const WINDOW: Duration = Duration::from_secs(15 * 60);
/// Failed sign-ins for one username in a window.
pub const PER_USER: u32 = 5;
/// Failed sign-ins from one address in a window.
pub const PER_ADDRESS: u32 = 20;

#[derive(Clone, Default)]
pub struct LoginLimiter {
    failures: Arc<Mutex<HashMap<String, (u32, Instant)>>>,
}

fn user_key(username: &str) -> String {
    format!("user:{}", username.trim().to_lowercase())
}

fn address_key(address: &str) -> String {
    format!("addr:{address}")
}

impl LoginLimiter {
    /// None if a sign-in may be tried, or else how long until it may.
    pub fn blocked(&self, username: &str, address: &str) -> Option<Duration> {
        self.blocked_at(username, address, Instant::now())
    }

    fn blocked_at(&self, username: &str, address: &str, now: Instant) -> Option<Duration> {
        let mut map = self.failures.lock().unwrap();
        map.retain(|_, (_, since)| now.duration_since(*since) < WINDOW);
        [(user_key(username), PER_USER), (address_key(address), PER_ADDRESS)]
            .iter()
            .filter_map(|(k, limit)| map.get(k).filter(|(n, _)| n >= limit).map(|(_, since)| WINDOW - now.duration_since(*since)))
            .max()
    }

    pub fn failed(&self, username: &str, address: &str) {
        self.failed_at(username, address, Instant::now())
    }

    fn failed_at(&self, username: &str, address: &str, now: Instant) {
        let mut map = self.failures.lock().unwrap();
        for k in [user_key(username), address_key(address)] {
            let e = map.entry(k).or_insert((0, now));
            if now.duration_since(e.1) >= WINDOW {
                *e = (0, now);
            }
            e.0 += 1;
        }
    }

    pub fn succeeded(&self, username: &str) {
        self.failures.lock().unwrap().remove(&user_key(username));
    }
}

/// The client's address: the last X-Forwarded-For entry (the one the reverse
/// proxy in front of OneTicket added), or else the connection's.
pub fn client_address(headers: &HeaderMap, peer: Option<SocketAddr>) -> String {
    headers
        .get("x-forwarded-for")
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.rsplit(',').next())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .or_else(|| peer.map(|p| p.ip().to_string()))
        .unwrap_or_else(|| "unknown".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blocks_a_username_after_its_limit_until_the_window_ends() {
        let l = LoginLimiter::default();
        let t = Instant::now();
        for i in 0..PER_USER {
            assert!(l.blocked_at("Ann", &format!("10.0.0.{i}"), t).is_none());
            l.failed_at("Ann", &format!("10.0.0.{i}"), t);
        }
        // Any address, any case.
        assert!(l.blocked_at("ann", "10.9.9.9", t).is_some());
        assert!(l.blocked_at("bob", "10.9.9.9", t).is_none());
        assert!(l.blocked_at(" ANN ", "10.9.9.9", t + WINDOW).is_none());
    }

    #[test]
    fn blocks_an_address_trying_many_usernames() {
        let l = LoginLimiter::default();
        let t = Instant::now();
        for i in 0..PER_ADDRESS {
            l.failed_at(&format!("user{i}"), "10.0.0.1", t);
        }
        assert!(l.blocked_at("someone", "10.0.0.1", t).is_some());
        assert!(l.blocked_at("someone", "10.0.0.2", t).is_none());
    }

    #[test]
    fn success_clears_the_username() {
        let l = LoginLimiter::default();
        let t = Instant::now();
        for _ in 0..PER_USER {
            l.failed_at("ann", "10.0.0.1", t);
        }
        l.succeeded("ann");
        assert!(l.blocked_at("ann", "10.0.0.2", t).is_none());
    }

    #[test]
    fn address_from_proxy_or_peer() {
        let mut h = HeaderMap::new();
        let peer: SocketAddr = "192.168.1.2:5000".parse().unwrap();
        assert_eq!(client_address(&h, Some(peer)), "192.168.1.2");
        h.insert("x-forwarded-for", "1.2.3.4, 5.6.7.8".parse().unwrap());
        assert_eq!(client_address(&h, Some(peer)), "5.6.7.8");
        assert_eq!(client_address(&HeaderMap::new(), None), "unknown");
    }
}
