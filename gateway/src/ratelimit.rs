use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Debug, Default)]
pub struct RateLimiter {
    state: Mutex<HashMap<String, (u64, u32)>>,
}

impl RateLimiter {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn now_secs() -> u64 {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0)
    }

    pub fn check(&self, identity: &str, limit: u32, now: u64) -> bool {
        if limit == 0 {
            return true;
        }
        let window = now / 60;
        let mut st = self.state.lock().unwrap();
        let entry = st.entry(identity.to_string()).or_insert((window, 0));
        if entry.0 != window {
            entry.0 = window;
            entry.1 = 0;
        }
        if entry.1 >= limit {
            return false;
        }
        entry.1 += 1;
        true
    }

    pub fn retry_after_secs(now: u64) -> u64 {
        60 - (now % 60)
    }

    pub fn cleanup(&self, now: u64) {
        let window = now / 60;
        let mut st = self.state.lock().unwrap();
        st.retain(|_, (w, _)| *w + 5 >= window);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn allows_up_to_limit() {
        let rl = RateLimiter::new();
        let now = 1_000_000;
        assert!(rl.check("ip:1.2.3.4", 3, now));
        assert!(rl.check("ip:1.2.3.4", 3, now + 1));
        assert!(rl.check("ip:1.2.3.4", 3, now + 2));
        assert!(!rl.check("ip:1.2.3.4", 3, now + 3));
        assert!(rl.check("ip:5.6.7.8", 3, now + 3));
    }

    #[test]
    fn window_rolls_over() {
        let rl = RateLimiter::new();
        let w0 = 600;
        assert!(rl.check("k:x", 1, w0));
        assert!(!rl.check("k:x", 1, w0));
        assert!(rl.check("k:x", 1, w0 + 60));
    }

    #[test]
    fn zero_limit_is_unlimited() {
        let rl = RateLimiter::new();
        for i in 0..100 {
            assert!(rl.check("k:y", 0, i));
        }
    }

    #[test]
    fn retry_after() {
        assert_eq!(RateLimiter::retry_after_secs(60), 60);
        assert_eq!(RateLimiter::retry_after_secs(61), 59);
        assert_eq!(RateLimiter::retry_after_secs(119), 1);
    }

    #[test]
    fn cleanup_drops_old() {
        let rl = RateLimiter::new();
        let now = 600;
        rl.check("old", 5, 60);
        rl.check("fresh", 5, now);
        rl.cleanup(now + 300);
        let st = rl.state.lock().unwrap();
        assert!(!st.contains_key("old"));
        assert!(st.contains_key("fresh"));
    }
}