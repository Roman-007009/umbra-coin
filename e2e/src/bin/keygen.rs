//! obsidian-keygen — генерирует кошелёк OBSD и печатает JSON:
//!   {"mnemonic": "...", "secret": "<128 hex>", "address": "<128 hex>"}
//!
//! Usage: obsidian-keygen            — новый кошелёк (12 слов)
//! Exit code: 0 — успех, 1 — ошибка.
//!
//! ВНИМАНИЕ: mnemonic и secret — секреты. Не коммитить, не логировать
//! на общих машинах; передавать в защищённом хранилище.

use wallet::seed;

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn main() {
    let (mnemonic, _entropy) = match seed::generate_mnemonic(12) {
        Ok(v) => v,
        Err(e) => {
            eprintln!("ошибка генерации мнемоники: {e}");
            std::process::exit(1);
        }
    };
    let acc = match seed::account_from_mnemonic(&mnemonic, "") {
        Ok(a) => a,
        Err(e) => {
            eprintln!("ошибка восстановления аккаунта: {e}");
            std::process::exit(1);
        }
    };
    let p = acc.address();
    // Проверка детерминизма: повторный вывод из той же мнемоники должен дать тот же адрес.
    let acc2 = seed::account_from_mnemonic(&mnemonic, "").expect("детерминизм");
    let p2 = acc2.address();
    debug_assert_eq!(p.view, p2.view);

    println!(
        r#"{{"mnemonic": "{}", "secret": "{}", "address": "{}"}}"#,
        mnemonic,
        hex(&acc.private().to_secret_bytes()),
        hex(&p.view) + &hex(&p.spend)
    );
}