//! Депозитные адреса для кастодиантов (Fase 6.2): детерминированный вывод
//! ключей из master-секрета и метки (label).
//!
//! Модель: биржа/обменник запрашивает `get_deposits_address { label }` — узел
//! (владелец master-файла) возвращает публичный адрес. Один label = один
//! постоянный stealth-адрес; разные labels дают несвязанные ключи.
//!
//! Деривация НЕ является consensus-частью: метка используется только для
//! вывода ключей, в блок ничего не пишется. Domain-тег `OBSD/deposit/v1:`
//! отделяет этот хэш от всех других ролей (Hs/Hp/VT, BIP39).

use std::path::{Path, PathBuf};

use crypto_core::hash::hash32;
use crypto_core::stealth::PrivateAddress;

/// Domain-тег деривации депозитных ключей (менять нельзя — адреса перестанут совпадать).
const TAG: &[u8] = b"OBSD/deposit/v1:";

/// Путь master-файла рядом с базой: `chain.redb` → `chain.deposit_master`.
pub fn master_path(db_path: &Path) -> PathBuf {
    let mut p = db_path.to_path_buf();
    p.set_extension("deposit_master");
    p
}

/// Загрузить master-секрет (64 байта) из файла; если файла нет — создать
/// случайный. Файл хранится в секрете (на unix — 0600): из него выводимы ключи.
pub fn load_or_create_master(path: &Path) -> std::io::Result<[u8; 64]> {
    match std::fs::read(path) {
        Ok(bytes) if bytes.len() == 64 => {
            let mut master = [0u8; 64];
            master.copy_from_slice(&bytes);
            Ok(master)
        }
        Ok(bytes) => Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            format!("deposit_master: ожидалось 64 байта, получено {}", bytes.len()),
        )),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            use rand::RngCore;
            let mut master = [0u8; 64];
            rand::rngs::OsRng.fill_bytes(&mut master);
            write_master(path, &master)?;
            Ok(master)
        }
        Err(e) => Err(e),
    }
}

fn write_master(path: &Path, master: &[u8; 64]) -> std::io::Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::write(path, master)?;
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600))?;
    }
    #[cfg(not(unix))]
    std::fs::write(path, master)?;
    Ok(())
}

/// Детерминированный депозитный адрес: `PrivateAddress` из
/// `seed = Hs(TAG|"view"|master|label) || Hs(TAG|"spend"|master|label)`.
/// Та же внутренняя деривация, что у `PrivateAddress::from_seed`.
pub fn derive_deposit(master: &[u8; 64], label: &str) -> PrivateAddress {
    fn part(role: &[u8], master: &[u8; 64], label: &str) -> [u8; 32] {
        let mut data = Vec::with_capacity(TAG.len() + role.len() + 64 + label.len());
        data.extend_from_slice(TAG);
        data.extend_from_slice(role);
        data.extend_from_slice(master);
        data.extend_from_slice(label.as_bytes());
        hash32(&data)
    }
    let mut seed = [0u8; 64];
    seed[..32].copy_from_slice(&part(b"view", master, label));
    seed[32..].copy_from_slice(&part(b"spend", master, label));
    PrivateAddress::from_seed(&seed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn derivation_deterministic_and_label_separated() {
        let m = [7u8; 64];
        let a1 = derive_deposit(&m, "binance-hot").public();
        let a2 = derive_deposit(&m, "binance-hot").public();
        let a3 = derive_deposit(&m, "binance-cold").public();
        assert_eq!(a1, a2, "тот же label → тот же адрес");
        assert_ne!(a1.view, a3.view, "разные labels → разные view");
        assert_ne!(a1.spend, a3.spend, "разные labels → разные spend");
    }

    #[test]
    fn derivation_master_separated() {
        let a1 = derive_deposit(&[1u8; 64], "ex").public();
        let a2 = derive_deposit(&[2u8; 64], "ex").public();
        assert_ne!(a1.view, a2.view, "разные master → разные адреса");
        assert_ne!(a1.spend, a2.spend);
    }

    #[test]
    fn deposit_not_collide_with_wallet_seed_derivation() {
        // Тег отделён от HS_TAG: депозитный вывод не пересекается с from_seed.
        let m = [9u8; 64];
        let dep = derive_deposit(&m, "x").public();
        let wallet = PrivateAddress::from_seed(&m).public();
        assert_ne!(dep.view, wallet.view);
        assert_ne!(dep.spend, wallet.spend);
    }

    #[test]
    fn load_or_create_master_roundtrip() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("chain.deposit_master");
        let m1 = load_or_create_master(&path).unwrap();
        let m2 = load_or_create_master(&path).unwrap();
        assert_eq!(m1, m2, "повторный вызов читает тот же секрет");
        assert_eq!(master_path(&dir.path().join("chain.redb")), path);
    }

    #[test]
    fn load_master_rejects_wrong_size() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("chain.deposit_master");
        std::fs::write(&path, [0u8; 32]).unwrap();
        assert!(load_or_create_master(&path).is_err());
    }
}