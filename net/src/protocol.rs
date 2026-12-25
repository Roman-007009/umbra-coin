//! Каноничный wire-протокол: encode/decode сообщений + фрейминг длиной.

use crate::{Error, Result};

/// Максимальный размер payload одного сообщения (блок ≤ 1 MB, запас на заголовки).
pub const MAX_MSG_BYTES: usize = 4 * 1024 * 1024;

// Теги сообщений.
const TAG_GET_INFO: u8 = 0x01;
const TAG_INFO: u8 = 0x02;
const TAG_GET_BLOCKS: u8 = 0x03;
const TAG_BLOCKS: u8 = 0x04;
const TAG_NEW_BLOCK: u8 = 0x05;
const TAG_GET_TX: u8 = 0x06;
const TAG_TX: u8 = 0x07;
const TAG_NEW_TX: u8 = 0x08;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Message {
    /// Запрос состояния головы цепи пира.
    GetInfo,
    /// Ответ на GetInfo.
    Info { height: u64, head_id: [u8; 32] },
    /// Запрос блоков с высоты start (включительно), не более count.
    GetBlocks { start: u64, count: u64 },
    /// Ответ: сериализованные блоки подряд.
    Blocks(Vec<Vec<u8>>),
    /// Newly mined/forwarded блок (сериализованный).
    NewBlock(Vec<u8>),
    /// Запрос tx по txid.
    GetTx([u8; 32]),
    /// Ответ: сериализованная tx.
    Tx(Vec<u8>),
    /// Новая tx от пира (сериализованная).
    NewTx(Vec<u8>),
}

impl Message {
    /// Сериализовать сообщение в payload (без префикса длины).
    pub fn encode(&self) -> Vec<u8> {
        let mut out = Vec::new();
        match self {
            Message::GetInfo => out.push(TAG_GET_INFO),
            Message::Info { height, head_id } => {
                out.push(TAG_INFO);
                out.extend_from_slice(&height.to_le_bytes());
                out.extend_from_slice(head_id);
            }
            Message::GetBlocks { start, count } => {
                out.push(TAG_GET_BLOCKS);
                out.extend_from_slice(&start.to_le_bytes());
                out.extend_from_slice(&count.to_le_bytes());
            }
            Message::Blocks(blocks) => {
                out.push(TAG_BLOCKS);
                out.extend_from_slice(&(blocks.len() as u32).to_le_bytes());
                for b in blocks {
                    out.extend_from_slice(&(b.len() as u32).to_le_bytes());
                    out.extend_from_slice(b);
                }
            }
            Message::NewBlock(bytes) => {
                out.push(TAG_NEW_BLOCK);
                out.extend_from_slice(&(bytes.len() as u32).to_le_bytes());
                out.extend_from_slice(bytes);
            }
            Message::GetTx(txid) => {
                out.push(TAG_GET_TX);
                out.extend_from_slice(txid);
            }
            Message::Tx(bytes) => {
                out.push(TAG_TX);
                out.extend_from_slice(&(bytes.len() as u32).to_le_bytes());
                out.extend_from_slice(bytes);
            }
            Message::NewTx(bytes) => {
                out.push(TAG_NEW_TX);
                out.extend_from_slice(&(bytes.len() as u32).to_le_bytes());
                out.extend_from_slice(bytes);
            }
        }
        out
    }

    /// Распарсить payload сообщения.
    pub fn decode(buf: &[u8]) -> Result<Message> {
        let (&tag, rest) = buf.split_first().ok_or(Error::Invalid("пустое сообщение"))?;
        Ok(match tag {
            TAG_GET_INFO => {
                ensure_empty(rest)?;
                Message::GetInfo
            }
            TAG_INFO => {
                let (height, rest) = take_u64(rest)?;
                let (head_id, rest) = take_32(rest)?;
                ensure_empty(rest)?;
                Message::Info { height, head_id }
            }
            TAG_GET_BLOCKS => {
                let (start, rest) = take_u64(rest)?;
                let (count, rest) = take_u64(rest)?;
                ensure_empty(rest)?;
                Message::GetBlocks { start, count }
            }
            TAG_BLOCKS => {
                let (n, mut rest) = take_u32(rest)?;
                let mut blocks = Vec::new();
                for _ in 0..n {
                    let (blob, r) = take_len_prefixed(rest)?;
                    blocks.push(blob);
                    rest = r;
                }
                ensure_empty(rest)?;
                Message::Blocks(blocks)
            }
            TAG_NEW_BLOCK => {
                let (blob, rest) = take_len_prefixed(rest)?;
                ensure_empty(rest)?;
                Message::NewBlock(blob)
            }
            TAG_GET_TX => {
                let (txid, rest) = take_32(rest)?;
                ensure_empty(rest)?;
                Message::GetTx(txid)
            }
            TAG_TX => {
                let (blob, rest) = take_len_prefixed(rest)?;
                ensure_empty(rest)?;
                Message::Tx(blob)
            }
            TAG_NEW_TX => {
                let (blob, rest) = take_len_prefixed(rest)?;
                ensure_empty(rest)?;
                Message::NewTx(blob)
            }
            other => {
                let _ = other; // тег уже в сообщении; статический текст для &'static str
                return Err(Error::Invalid("неизвестный тег сообщения"));
            }
        })
    }

    /// Закодировать сообщение с фреймингом: u32 LE длина + payload.
    pub fn encode_framed(&self) -> Vec<u8> {
        let payload = self.encode();
        assert!(payload.len() <= MAX_MSG_BYTES);
        let mut out = Vec::with_capacity(4 + payload.len());
        out.extend_from_slice(&(payload.len() as u32).to_le_bytes());
        out.extend_from_slice(&payload);
        out
    }
}

fn take_u64(buf: &[u8]) -> Result<(u64, &[u8])> {
    let (a, rest) = buf.split_at_checked(8).ok_or(Error::Invalid("не хватает байт для u64"))?;
    Ok((u64::from_le_bytes(a.try_into().unwrap()), rest))
}

fn take_u32(buf: &[u8]) -> Result<(u32, &[u8])> {
    let (a, rest) = buf.split_at_checked(4).ok_or(Error::Invalid("не хватает байт для u32"))?;
    Ok((u32::from_le_bytes(a.try_into().unwrap()), rest))
}

fn take_32(buf: &[u8]) -> Result<([u8; 32], &[u8])> {
    let (a, rest) = buf.split_at_checked(32).ok_or(Error::Invalid("не хватает байт для [u8;32]"))?;
    Ok((a.try_into().unwrap(), rest))
}

/// Length-prefixed blob; проверяет лимит и остаток буфера.
fn take_len_prefixed(buf: &[u8]) -> Result<(Vec<u8>, &[u8])> {
    let (len, rest) = take_u32(buf)?;
    let len = len as usize;
    if len > MAX_MSG_BYTES {
        return Err(Error::TooLarge(MAX_MSG_BYTES));
    }
    let (blob, rest) = rest.split_at_checked(len).ok_or(Error::Invalid("обрезанный blob"))?;
    Ok((blob.to_vec(), rest))
}

fn ensure_empty(rest: &[u8]) -> Result<()> {
    if rest.is_empty() {
        Ok(())
    } else {
        Err(Error::Invalid("лишние байты в конце сообщения"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_simple_messages() {
        let msgs = vec![
            Message::GetInfo,
            Message::Info { height: 42, head_id: [7; 32] },
            Message::GetBlocks { start: 100, count: 500 },
            Message::GetTx([0xAA; 32]),
        ];
        for m in msgs {
            let enc = m.encode();
            assert_eq!(Message::decode(&enc).unwrap(), m);
        }
    }

    #[test]
    fn roundtrip_blob_messages() {
        let block = vec![1, 2, 3, 4, 5];
        let msgs = vec![
            Message::Blocks(vec![block.clone(), vec![9]]),
            Message::NewBlock(block.clone()),
            Message::Tx(vec![0; 100]),
            Message::NewTx(block.clone()),
        ];
        for m in msgs {
            let enc = m.encode();
            assert_eq!(Message::decode(&enc).unwrap(), m);
        }
    }

    #[test]
    fn framed_roundtrip() {
        let m = Message::GetBlocks { start: 7, count: 16 };
        let framed = m.encode_framed();
        let (len, payload) = framed.split_at(4);
        assert_eq!(u32::from_le_bytes(len.try_into().unwrap()) as usize, payload.len());
        assert_eq!(Message::decode(payload).unwrap(), m);
    }

    #[test]
    fn decode_rejects_garbage() {
        // Пустое сообщение.
        assert!(matches!(Message::decode(&[]), Err(Error::Invalid(_))));
        // Неизвестный тег.
        assert!(matches!(Message::decode(&[0xFF]), Err(Error::Invalid(_))));
        // Обрезанный Info.
        assert!(Message::decode(&[TAG_INFO, 0]).is_err());
        // Лишние байты.
        assert!(matches!(
            Message::decode(&Message::GetInfo.encode()[..]).map(|_| ())
                .and_then(|_| Message::decode(&[TAG_GET_INFO, 0x00]).map(|_| ())),
            Err(Error::Invalid(_))
        ));
        // Blob длиннее остатка.
        let mut bad = vec![TAG_NEW_BLOCK];
        bad.extend_from_slice(&1000u32.to_le_bytes());
        assert!(matches!(Message::decode(&bad), Err(Error::Invalid(_))));
    }

    #[test]
    fn oversized_length_rejected() {
        let mut bad = vec![TAG_NEW_BLOCK];
        bad.extend_from_slice(&((MAX_MSG_BYTES as u32) + 1).to_le_bytes());
        assert!(matches!(Message::decode(&bad), Err(Error::TooLarge(_))));
    }
}