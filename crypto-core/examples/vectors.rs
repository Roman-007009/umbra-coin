//! Тестовые векторы для браузерной (JS) криптографии кошелька.
//!
//! Запуск из корня workspace:
//!   cargo run -p crypto-core --example vectors
//! Вывод — JSON в stdout (перенаправить в vectors.json).

use crypto_core::hash::{blake2b, hash32};
use crypto_core::stealth::PrivateAddress;
use curve25519_dalek::constants::ED25519_BASEPOINT_POINT;
use rand::RngCore;

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{:02x}", x)).collect()
}

/// Детерминированный RNG: просто отдаёт заданные байты по порядку.
struct FixedRng {
    bytes: Vec<u8>,
    pos: usize,
}

impl RngCore for FixedRng {
    fn next_u32(&mut self) -> u32 {
        let mut b = [0u8; 4];
        self.fill_bytes(&mut b);
        u32::from_le_bytes(b)
    }
    fn next_u64(&mut self) -> u64 {
        let mut b = [0u8; 8];
        self.fill_bytes(&mut b);
        u64::from_le_bytes(b)
    }
    fn fill_bytes(&mut self, dest: &mut [u8]) {
        for b in dest.iter_mut() {
            *b = self.bytes[self.pos];
            self.pos += 1;
        }
    }
    fn try_fill_bytes(&mut self, dest: &mut [u8]) -> Result<(), rand::Error> {
        self.fill_bytes(dest);
        Ok(())
    }
}

fn main() {
    // 1) BLAKE2b-512: несколько входов, включая пустой и длинный.
    let inputs: Vec<Vec<u8>> = vec![
        vec![],
        b"abc".to_vec(),
        (0u8..200).collect(),
        b"OBSD/stealth/Hs/v1:abc".to_vec(),
    ];

    // 2) Базовая точка кривой (сжатая) — якорь для проверки ed25519.
    let basepoint = hex(&ED25519_BASEPOINT_POINT.compress().to_bytes());

    // 3) Аккаунты: фиксированный 64-байтный seed -> PrivateAddress::generate.
    let mut accounts = Vec::new();
    for i in 0u32..3 {
        let seed = blake2b(format!("obsidian wallet test vector seed {}", i).as_bytes());
        let mut rng = FixedRng { bytes: seed.to_vec(), pos: 0 };
        let addr = PrivateAddress::generate(&mut rng);
        let secret = addr.to_secret_bytes();
        let public = addr.public();
        accounts.push(format!(
            "    {{\"seed\": \"{}\", \"secret\": \"{}\", \"address\": \"{}{}\"}}",
            hex(&seed),
            hex(&secret),
            hex(&public.view),
            hex(&public.spend),
        ));
    }

    println!("{{");
    println!("  \"blake2b\": [");
    for (i, inp) in inputs.iter().enumerate() {
        let comma = if i + 1 < inputs.len() { "," } else { "" };
        println!(
            "    {{\"len\": {}, \"input\": \"{}\", \"hex\": \"{}\"}}{}",
            inp.len(),
            hex(inp),
            hex(&blake2b(inp)),
            comma
        );
    }
    println!("  ],");
    println!("  \"hash32\": [");
    for (i, inp) in inputs.iter().enumerate() {
        let comma = if i + 1 < inputs.len() { "," } else { "" };
        println!(
            "    {{\"len\": {}, \"input\": \"{}\", \"hex\": \"{}\"}}{}",
            inp.len(),
            hex(inp),
            hex(&hash32(inp)),
            comma
        );
    }
    println!("  ],");
    println!("  \"basepoint\": \"{}\",", basepoint);
    println!("  \"accounts\": [");
    println!("{}", accounts.join(",\n"));
    println!("  ]");
    println!("}}");
}