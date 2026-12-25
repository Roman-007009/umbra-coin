//! Аккаунт: приватный адрес (view/spend) и его персистентность в файле.
//!
//! Формат файла: 64 байта, канонический LE — view || spend. Файл с секретами
//! не шифруется (v1); шифрование — отдельная задача future-этапа.

use std::path::Path;

use crypto_core::stealth::{PrivateAddress, PublicAddress};
use rand::rngs::OsRng;

/// Кошелёк-аккаунт: пара секретных скаляров скрытого адреса.
/// Debug маскирует секреты — их нельзя логировать.
#[derive(Clone, Copy)]
pub struct Account {
    priv_addr: PrivateAddress,
}

impl core::fmt::Debug for Account {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str("Account(<секреты скрыты>)")
    }
}

impl Account {
    /// Новый аккаунт со случайным адресом ( криптостойкий ГСЧ).
    pub fn generate() -> Self {
        Self {
            priv_addr: PrivateAddress::generate(&mut OsRng),
        }
    }

    /// Аккаунт из существующего приватного адреса (импорт секрета, seed-фразы).
    pub fn from_private(priv_addr: PrivateAddress) -> Self {
        Self { priv_addr }
    }

    /// Публичный адрес `(A, B)` — можно безопасно отдавать другим.
    pub fn address(&self) -> PublicAddress {
        self.priv_addr.public()
    }

    /// Приватный адрес (view/spend секреты).
    pub fn private(&self) -> &PrivateAddress {
        &self.priv_addr
    }

    /// Сохранить секреты в файл (перезаписывает).
    /// На unix создаёт файл с правами 0600 (только владелец).
    pub fn save(&self, path: impl AsRef<Path>) -> std::io::Result<()> {
        let path = path.as_ref();
        let mut opts = std::fs::OpenOptions::new();
        opts.write(true).create(true).truncate(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            opts.mode(0o600);
        }
        use std::io::Write;
        let mut file = opts.open(path)?;
        file.write_all(&self.priv_addr.to_secret_bytes())?;
        file.sync_all()?;
        drop(file);
        #[cfg(unix)]
        {
            // Двойная страховка: даже если файл уже существовал с другими правами.
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600))?;
        }
        Ok(())
    }

    /// Загрузить аккаунт из файла, созданного `save()`.
    pub fn load(path: impl AsRef<Path>) -> std::io::Result<Self> {
        let bytes = std::fs::read(path)?;
        let arr: [u8; 64] = bytes.try_into().map_err(|_| {
            std::io::Error::new(std::io::ErrorKind::InvalidData, "ожидалось 64 байта")
        })?;
        PrivateAddress::from_secret_bytes(&arr)
            .map(|priv_addr| Self { priv_addr })
            .ok_or_else(|| {
                std::io::Error::new(std::io::ErrorKind::InvalidData, "секреты не каноничны")
            })
    }
}