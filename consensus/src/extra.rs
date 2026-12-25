//! Extra field (SPEC §3.4) — TLV-раскладка, фиксируется в Fase 2.
//!
//! Формат: последовательность записей `[tag: u8][len: u16 LE][payload: len байт]`.
//! Обязательно для любой tx с выходами: `TAG_EPHEMERAL_PUBKEY` (R = r·G, 32 байта).
//! Опционально: `TAG_SENDER_PUBKEY` (32 байта, recovery/верификация).

pub const TAG_EPHEMERAL_PUBKEY: u8 = 0x01;
pub const TAG_SENDER_PUBKEY: u8 = 0x02;

/// Собрать TLV-запись.
pub fn tlv(tag: u8, payload: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(3 + payload.len());
    out.push(tag);
    out.extend_from_slice(&(payload.len() as u16).to_le_bytes());
    out.extend_from_slice(payload);
    out
}

/// Разобрать extra на (tag, payload). Неизвестные теги пропускаются (версионируемость).
pub fn parse(bytes: &[u8]) -> crate::error::Result<Vec<(u8, Vec<u8>)>> {
    let mut out = Vec::new();
    let mut i = 0usize;
    while i < bytes.len() {
        if i + 3 > bytes.len() {
            return Err(crate::error::Error::Parse("tlv: обрезан заголовок"));
        }
        let tag = bytes[i];
        let len = u16::from_le_bytes([bytes[i + 1], bytes[i + 2]]) as usize;
        i += 3;
        if i + len > bytes.len() {
            return Err(crate::error::Error::Parse("tlv: обрезанный payload"));
        }
        out.push((tag, bytes[i..i + len].to_vec()));
        i += len;
    }
    Ok(out)
}

/// Есть ли в extra эфемерный публичный ключ R длиной 32 байта.
pub fn has_ephemeral_pubkey(bytes: &[u8]) -> crate::error::Result<bool> {
    Ok(parse(bytes)?
        .into_iter()
        .any(|(tag, p)| tag == TAG_EPHEMERAL_PUBKEY && p.len() == 32))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip() {
        let r = [7u8; 32];
        let bytes = tlv(TAG_EPHEMERAL_PUBKEY, &r);
        let parsed = parse(&bytes).unwrap();
        assert_eq!(parsed.len(), 1);
        assert_eq!(parsed[0].0, TAG_EPHEMERAL_PUBKEY);
        assert_eq!(parsed[0].1, r.to_vec());
        assert!(has_ephemeral_pubkey(&bytes).unwrap());
    }

    #[test]
    fn unknown_tag_skipped() {
        let mut bytes = tlv(0xFF, &[1, 2, 3]);
        bytes.extend(tlv(TAG_EPHEMERAL_PUBKEY, &[9u8; 32]));
        let parsed = parse(&bytes).unwrap();
        assert_eq!(parsed.len(), 2);
        assert!(has_ephemeral_pubkey(&bytes).unwrap());
    }

    #[test]
    fn truncated_rejected() {
        let bytes = tlv(TAG_EPHEMERAL_PUBKEY, &[1, 2, 3]);
        assert!(parse(&bytes[..bytes.len() - 1]).is_err());
    }
}