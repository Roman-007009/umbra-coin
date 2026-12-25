//! Меркл-дерево txid (SPEC §4.3).
//!
//! Листья = txid в порядке вхождения в блок (miner_tx — лист 0).
//! Узел = hash32(left || right). Нечётный уровень — последний дублируется.

use crypto_core::hash::hash32;

/// Меркл-рут из списка листьев. Пустой список → нулевой рут (невозможный блок).
pub fn merkle_root(leaves: &[[u8; 32]]) -> [u8; 32] {
    if leaves.is_empty() {
        return [0u8; 32];
    }
    let mut level: Vec<[u8; 32]> = leaves.to_vec();
    while level.len() > 1 {
        let mut next = Vec::with_capacity(level.len().div_ceil(2));
        let mut i = 0;
        while i < level.len() {
            let left = level[i];
            let right = if i + 1 < level.len() { level[i + 1] } else { level[i] };
            let mut buf = Vec::with_capacity(64);
            buf.extend_from_slice(&left);
            buf.extend_from_slice(&right);
            next.push(hash32(&buf));
            i += 2;
        }
        level = next;
    }
    level[0]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn single_leaf_is_leaf() {
        let leaf = [1u8; 32];
        assert_eq!(merkle_root(&[leaf]), leaf);
    }

    #[test]
    fn two_leaves_hash_concat() {
        let a = [1u8; 32];
        let b = [2u8; 32];
        let mut buf = Vec::new();
        buf.extend_from_slice(&a);
        buf.extend_from_slice(&b);
        assert_eq!(merkle_root(&[a, b]), hash32(&buf));
    }

    #[test]
    fn odd_duplicates_last() {
        let a = [1u8; 32];
        let b = [2u8; 32];
        let c = [3u8; 32];
        // (b||b) на верхнем уровне вместе с hash32(a||b)? Нет: порядок —
        // уровень 1: hash32(a||b), hash32(c||c) → уровень 2: hash32(х||х).
        let mut ab = Vec::new();
        ab.extend_from_slice(&a);
        ab.extend_from_slice(&b);
        let mut cc = Vec::new();
        cc.extend_from_slice(&c);
        cc.extend_from_slice(&c);
        let root = hash32(&[hash32(&ab), hash32(&cc)].concat());
        assert_eq!(merkle_root(&[a, b, c]), root);
    }

    #[test]
    fn deterministic_and_order_matters() {
        let a = [1u8; 32];
        let b = [2u8; 32];
        assert_eq!(merkle_root(&[a, b]), merkle_root(&[a, b]));
        assert_ne!(merkle_root(&[a, b]), merkle_root(&[b, a]));
    }
}