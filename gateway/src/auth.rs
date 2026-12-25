use crate::config::ApiKey;

/// Сравнение с постоянным временем: защита от timing-атак на подбор API-ключа.
pub fn ct_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut acc = 0u8;
    for (x, y) in a.iter().zip(b.iter()) {
        acc |= x ^ y;
    }
    acc == 0
}

/// Найти ключ среди зарегистрированных (constant-time сравнение).
pub fn find_key<'a>(keys: &'a [ApiKey], presented: &str) -> Option<&'a ApiKey> {
    let p = presented.as_bytes();
    keys.iter().find(|k| ct_eq(k.key.as_bytes(), p))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ct_eq_basics() {
        assert!(ct_eq(b"abc", b"abc"));
        assert!(!ct_eq(b"abc", b"abd"));
        assert!(!ct_eq(b"abc", b"abcd"));
        assert!(ct_eq(b"", b""));
    }

    #[test]
    fn find_key_hits_and_misses() {
        let keys = vec![
            ApiKey { key: "aaaaaaaaaaaaaaaa".into(), name: "a".into(), rate_limit_per_minute: None },
            ApiKey { key: "bbbbbbbbbbbbbbbb".into(), name: "b".into(), rate_limit_per_minute: Some(5) },
        ];
        assert_eq!(find_key(&keys, "bbbbbbbbbbbbbbbb").unwrap().name, "b");
        assert!(find_key(&keys, "cccccccccccccccc").is_none());
        assert!(find_key(&keys, "bbbbbbbbbbbbbbb").is_none()); // короче на символ
        assert!(find_key(&keys, "").is_none());
    }
}