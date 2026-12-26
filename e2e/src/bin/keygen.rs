//!   {"mnemonic": "...", "secret": "<128 hex>", "address": "<128 hex>"}
//!
//!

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