/*!
 * Obsidian SDK для браузера (UMD, без сборки).
 *
 * Работает с узлом напрямую или (рекомендуется) через шлюз с API-ключом.
 * Поддерживает JSON-RPC 2.0 (`/`) и REST инвойсов (`/invoice`).
 *
 *   const ob = ObsidianSDK.create({ baseUrl: "https://gateway.example", apiKey: "..." });
 *
 * Суммы — в атомах (BigInt-friendly: храним как number ≤ Number.MAX_SAFE_INTEGER;
 * для >2^53 используйте строки через атомные helper-ы ниже).
 * Секреты аккаунта — hex-строки (128 симв.: view||spend); SDK не генерирует ключи.
 */
(function (root, factory) {
  if (typeof module === "object" && module.exports) { module.exports = factory(); }
  else if (typeof define === "function" && define.amd) { define([], factory); }
  else { root.ObsidianSDK = factory(); }
}(typeof self !== "undefined" ? self : this, function () {
  "use strict";

  /** Ошибка SDK с кодом и сообщением. */
  function SdkError(code, message) {
    const e = new Error(message);
    e.name = "ObsidianSdkError";
    e.code = code; // transport | http | rpc | parse
    return e;
  }

  function hex(bytes) {
    return Array.from(bytes, (b) => b.toString(16).padStart(2, "0")).join("");
  }

  /** Класс: клиент Obsidian. */
  class Client {
    /**
     * @param {object} opts
     * @param {string} opts.baseUrl  базовый URL (https://…, без завершающего /)
     * @param {string} [opts.apiKey] ключ для заголовка X-API-Key (шлюз)
     * @param {number} [opts.timeoutMs=20000] таймаут запроса
     * @param {function} [opts.fetchImpl] свой fetch (тесты)
     */
    constructor(opts) {
      if (!opts || !opts.baseUrl) throw new Error("нужен baseUrl");
      this.baseUrl = String(opts.baseUrl).replace(/\/+$/, "");
      this.apiKey = opts.apiKey || null;
      this.timeoutMs = opts.timeoutMs || 20000;
      this._fetch = opts.fetchImpl || (typeof fetch === "function" ? fetch.bind(globalThis) : null);
      if (!this._fetch) throw new Error("нет fetch: используйте полифилл или fetchImpl");
      this._rpcId = 1;
    }

    // ---------------------------------------------------------------- helpers

    async _post(url, body, headers) {
      const ctrl = typeof AbortController !== "undefined" ? new AbortController() : null;
      const timer = ctrl ? setTimeout(() => ctrl.abort(), this.timeoutMs) : null;
      const h = Object.assign({ "Content-Type": "application/json" }, headers || {});
      if (this.apiKey) h["X-API-Key"] = this.apiKey;
      try {
        const resp = await this._fetch(url, {
          method: "POST",
          headers: h,
          body: JSON.stringify(body),
          signal: ctrl ? ctrl.signal : undefined,
        });
        const text = await resp.text();
        if (!resp.ok) {
          throw SdkError("http", "HTTP " + resp.status + ": " + text.slice(0, 300));
        }
        try { return JSON.parse(text); }
        catch (e) { throw SdkError("parse", "не JSON: " + e.message); }
      } catch (e) {
        if (e.name === "AbortError") throw SdkError("transport", "таймаут запроса");
        if (e.name === "ObsidianSdkError") throw e;
        throw SdkError("transport", String((e && e.message) || e));
      } finally {
        if (timer) clearTimeout(timer);
      }
    }

    async _get(url) {
      const ctrl = typeof AbortController !== "undefined" ? new AbortController() : null;
      const timer = ctrl ? setTimeout(() => ctrl.abort(), this.timeoutMs) : null;
      const h = {};
      if (this.apiKey) h["X-API-Key"] = this.apiKey;
      try {
        const resp = await this._fetch(url, {
          method: "GET",
          headers: h,
          signal: ctrl ? ctrl.signal : undefined,
        });
        const text = await resp.text();
        if (!resp.ok) throw SdkError("http", "HTTP " + resp.status + ": " + text.slice(0, 300));
        try { return JSON.parse(text); }
        catch (e) { throw SdkError("parse", "не JSON: " + e.message); }
      } catch (e) {
        if (e.name === "AbortError") throw SdkError("transport", "таймаут запроса");
        if (e.name === "ObsidianSdkError") throw e;
        throw SdkError("transport", String((e && e.message) || e));
      } finally {
        if (timer) clearTimeout(timer);
      }
    }

    /** Низкоуровневый JSON-RPC вызов. Возвращает result. */
    async call(method, params) {
      const body = {
        jsonrpc: "2.0",
        id: this._rpcId++,
        method: method,
        params: params || {},
      };
      const v = await this._post(this.baseUrl + "/", body);
      if (v.error) {
        const code = (v.error && v.error.code != null) ? v.error.code : -1;
        const msg = (v.error && v.error.message) || "без сообщения";
        throw SdkError("rpc", "RPC-ошибка " + code + ": " + msg);
      }
      if (v.result === undefined) throw SdkError("parse", "в ответе нет result");
      return v.result;
    }

    // ------------------------------------------------------- состояние сети

    /** Информация об узле: head (высота), utxo_count и т.д. */
    async getInfo() { return this.call("get_info"); }

    /** Высота головы цепи (0 если пуста). */
    async getHeight() {
      const info = await this.getInfo();
      return (info && info.head && info.head.height) || 0;
    }

    /** Последние блоки (limit ≤ 50). */
    async getRecentBlocks(limit) {
      return this.call("get_recent_blocks", { limit: Math.min(Number(limit) || 10, 50) });
    }

    /** Блок по высоте. */
    async getBlock(height) { return this.call("get_block", { height: Number(height) }); }

    /** Транзакция по txid (64 hex). */
    async getTx(txid) { return this.call("get_tx", { txid: String(txid) }); }

    // ---------------------------------------------------------- аккаунт

    /**
     * Баланс аккаунта (атомы).
     * @param {string} secret 128 hex (view||spend)
     * @param {number} [from=0] высота скана
     */
    async getBalance(secret, from) {
      const r = await this.call("get_balance", { secret: secret, from: from || 0 });
      return r.balance;
    }

    /**
     * Сканирование выходов аккаунта.
     * @returns {Promise<{from:number, outputs:Array}>}
     */
    async scan(secret, from) {
      return this.call("scan", { secret: secret, from: from || 0 });
    }

    /**
     * Отправка: узел сам собирает транзакцию.
     * @param {string} secret отправителя (128 hex)
     * @param {string} address получателя (128 hex)
     * @param {number} amount атомы
     * @param {number} [fee] комиссия (атомы)
     * @returns {Promise<{txid:string, amount:number, fee:number}>}
     */
    async send(secret, address, amount, fee) {
      const params = { secret: secret, address: address, amount: Number(amount) };
      if (fee != null) params.fee = Number(fee);
      return this.call("send", params);
    }

    /** Отправить готовую tx (hex). */
    async submitTx(txHex) { return this.call("submit_tx", { tx: txHex }); }

    // ------------------------------------------------- депозиты (биржи)

    /** Детерминированный депозитный адрес по метке. */
    async getDepositsAddress(label) {
      return this.call("get_deposits_address", { label: label });
    }

    /** Платежи депозитного адреса. */
    async getDepositsPayments(label, fromHeight) {
      const params = { label: label };
      if (fromHeight != null) params.from_height = Number(fromHeight);
      return this.call("get_deposits_payments", params);
    }

    // ------------------------------------------------------- инвойсы

    /**
     * Создать инвойс (REST /invoice). Возвращает адрес + ключи (один раз!).
     * @param {object} p
     * @param {number} [p.amountAtoms] сумма в атомах (или null — любая)
     * @param {string} [p.label] метка 1..=64 [A-Za-z0-9-_.:]
     * @param {string} [p.callbackUrl] https webhook
     * @param {number} [p.confirmations] подтверждения до Paid
     * @param {number} [p.ttlSec] время жизни (60..604800)
     */
    async createInvoice(p) {
      p = p || {};
      const body = {};
      if (p.amountAtoms != null) body.amount_atoms = Number(p.amountAtoms);
      if (p.label) body.label = String(p.label);
      if (p.callbackUrl) body.callback_url = String(p.callbackUrl);
      if (p.confirmations != null) body.confirmations = Number(p.confirmations);
      if (p.ttlSec != null) body.ttl_sec = Number(p.ttlSec);
      return this._post(this.baseUrl + "/invoice", body);
    }

    /** Публичный статус инвойса: pending | paid | expired. */
    async checkPayment(invoiceId) {
      return this._get(this.baseUrl + "/invoice/" + encodeURIComponent(invoiceId));
    }

    // ------------------------------------------------------- утилиты

    /**
     * Опрос инвойса до paid/expired.
     * @param {string} invoiceId
     * @param {object} [o]
     * @param {number} [o.intervalMs=3000]
     * @param {number} [o.timeoutMs=300000]
     * @param {function} [o.onTick] вызывается на каждом опросе (invoice)
     */
    async waitForPayment(invoiceId, o) {
      o = o || {};
      const interval = o.intervalMs || 3000;
      const deadline = Date.now() + (o.timeoutMs || 300000);
      for (;;) {
        const inv = await this.checkPayment(invoiceId);
        if (o.onTick) o.onTick(inv);
        if (inv.state === "paid") return inv;
        if (inv.state === "expired") throw SdkError("rpc", "инвойс истёк");
        if (Date.now() > deadline) throw SdkError("rpc", "таймаут ожидания оплаты");
        await new Promise((r) => setTimeout(r, interval));
      }
    }
  }

  /**
   * Проверка подписи webhook-уведомления инвойса.
   * Заголовок `X-Obsidian-Signature` имеет вид `sha256=<hex>` (префикс допустим),
   * подпись — HMAC-SHA256 от raw-тела запроса, ключ — callback_secret из createInvoice.
   *
   * ВАЖНО: в браузере используйте WebCrypto (async); для Node — crypto.createHmac.
   * @param {object} opts
   * @param {string} opts.body      raw-тело (строка ТОЧНО как получено)
   * @param {string} opts.signature значение заголовка X-Obsidian-Signature
   * @param {string} opts.secret    callback_secret
   * @param {function} [opts.hmacSync] (key, msg) => hex-hmac (Node: crypto)
   * @returns {Promise<boolean>}
   */
  async function verifyWebhook(opts) {
    if (!opts || !opts.body || !opts.signature || !opts.secret) return false;
    let sig = String(opts.signature).toLowerCase().trim();
    if (sig.startsWith("sha256=")) sig = sig.slice(7);
    if (!/^[0-9a-f]{64}$/.test(sig)) return false;
    if (opts.hmacSync) {
      // Синхронный вариант (Node/тесты): hmacSync(secret, body) -> hex.
      try { return String(opts.hmacSync(opts.secret, opts.body)).toLowerCase() === sig; }
      catch (e) { return false; }
    }
    if (typeof crypto === "undefined" || !crypto.subtle) {
      throw new Error("нет WebCrypto: передайте hmacSync или используйте HTTPS+Node");
    }
    const enc = new TextEncoder();
    const key = await crypto.subtle.importKey(
      "raw", enc.encode(opts.secret),
      { name: "HMAC", hash: "SHA-256" }, false, ["sign"]
    );
    const mac = new Uint8Array(await crypto.subtle.sign("HMAC", key, enc.encode(opts.body)));
    const computed = hex(mac);
    // Постоянное время сравнения (защита от timing-атак).
    if (computed.length !== sig.length) return false;
    let diff = 0;
    for (let i = 0; i < computed.length; i++) diff |= computed.charCodeAt(i) ^ sig.charCodeAt(i);
    return diff === 0;
  }

  // Экспорт: конструктор + хелперы.
  return { Client: Client, create: function (opts) { return new Client(opts); },
           verifyWebhook: verifyWebhook, SdkError: SdkError };
}));