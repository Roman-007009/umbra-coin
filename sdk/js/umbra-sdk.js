/*!
 *
 *
 *   const ob = UmbraCoinSDK.create({ baseUrl: "https://gateway.example", apiKey: "..." });
 *
 */
(function (root, factory) {
  if (typeof module === "object" && module.exports) { module.exports = factory(); }
  else if (typeof define === "function" && define.amd) { define([], factory); }
  else { root.UmbraCoinSDK = factory(); }
}(typeof self !== "undefined" ? self : this, function () {
  "use strict";

  function SdkError(code, message) {
    const e = new Error(message);
    e.name = "UmbraCoinSdkError";
    e.code = code; // transport | http | rpc | parse
    return e;
  }

  function hex(bytes) {
    return Array.from(bytes, (b) => b.toString(16).padStart(2, "0")).join("");
  }

  class Client {
    /**
     * @param {object} opts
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
        if (e.name === "UmbraCoinSdkError") throw e;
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
        if (e.name === "UmbraCoinSdkError") throw e;
        throw SdkError("transport", String((e && e.message) || e));
      } finally {
        if (timer) clearTimeout(timer);
      }
    }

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


    async getInfo() { return this.call("get_info"); }

    async getHeight() {
      const info = await this.getInfo();
      return (info && info.head && info.head.height) || 0;
    }

    async getRecentBlocks(limit) {
      return this.call("get_recent_blocks", { limit: Math.min(Number(limit) || 10, 50) });
    }

    async getBlock(height) { return this.call("get_block", { height: Number(height) }); }

    async getTx(txid) { return this.call("get_tx", { txid: String(txid) }); }


    /**
     * @param {string} secret 128 hex (view||spend)
     */
    async getBalance(secret, from) {
      const r = await this.call("get_balance", { secret: secret, from: from || 0 });
      return r.balance;
    }

    /**
     * @returns {Promise<{from:number, outputs:Array}>}
     */
    async scan(secret, from) {
      return this.call("scan", { secret: secret, from: from || 0 });
    }

    /**
     * @returns {Promise<{txid:string, amount:number, fee:number}>}
     */
    async send(secret, address, amount, fee) {
      const params = { secret: secret, address: address, amount: Number(amount) };
      if (fee != null) params.fee = Number(fee);
      return this.call("send", params);
    }

    async submitTx(txHex) { return this.call("submit_tx", { tx: txHex }); }


    async getDepositsAddress(label) {
      return this.call("get_deposits_address", { label: label });
    }

    async getDepositsPayments(label, fromHeight) {
      const params = { label: label };
      if (fromHeight != null) params.from_height = Number(fromHeight);
      return this.call("get_deposits_payments", params);
    }


    /**
     * @param {object} p
     * @param {string} [p.callbackUrl] https webhook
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

    async checkPayment(invoiceId) {
      return this._get(this.baseUrl + "/invoice/" + encodeURIComponent(invoiceId));
    }


    /**
     * @param {string} invoiceId
     * @param {object} [o]
     * @param {number} [o.intervalMs=3000]
     * @param {number} [o.timeoutMs=300000]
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
   *
   * @param {object} opts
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
    if (computed.length !== sig.length) return false;
    let diff = 0;
    for (let i = 0; i < computed.length; i++) diff |= computed.charCodeAt(i) ^ sig.charCodeAt(i);
    return diff === 0;
  }

  return { Client: Client, create: function (opts) { return new Client(opts); },
           verifyWebhook: verifyWebhook, SdkError: SdkError };
}));