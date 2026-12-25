/*!
 * Obsidian Checkout Widget v1.0.0
 * --------------------------------
 * Виджет приёма оплаты за заказ в OBSD (CryptoNote-монета, 1 OBSD = 1 000 000 atoms).
 *
 * Подключение (один script-тег, без сборки и зависимостей):
 *
 *   <script>
 *     window.ObsidianCheckout = {
 *       gateway: "https://ceet.fun:9443/obsidian/api",
 *       confirmations: 1,
 *       ttlSec: 3600,
 *       lang: "ru",              // "ru" | "en" | undefined = авто
 *       successUrl: "/thanks",   // необязательно: редирект после оплаты
 *       onPaid: function (inv) {}, onError: function (err) {}
 *     };
 *   </script>
 *   <script src="https://ceet.fun:9443/obsidian/widgets/obsidian-checkout.js" defer></script>
 *
 * Программный запуск (возвращает Promise, резолвится при paid):
 *
 *   ObsidianCheckout.open({
 *     amountAtoms: 2500000,          // или amountObs: 2.5
 *     orderId: "order-42",           // попадёт в label инвойса
 *     title: "Заказ #42"             // необязательный заголовок в окне
 *   }).then(function (inv) { ... }).catch(function (err) { ... });
 *
 * Авто-привязка к кнопкам: <button data-obsidian-checkout data-amount="2.5"
 * data-order-id="42"> — сумма в OBSD или atoms (data-amount-atoms),
 * атрибуты data-amount-atoms / data-order-id / data-title.
 *
 * Безопасность: динамические значения только через textContent; gateway валидируется;
 * виджет не требует API-ключа и не содержит секретов. Для продакшена рекомендуется
 * создавать инвойсы на сервере (POST /invoice с X-API-Key) и передавать в виджет
 * только готовый invoiceId + gateway (режим invoiceId).
 */
(function () {
  "use strict";

  var ATOMS_PER_OBS = 1000000;
  var VERSION = "1.0.0";

  /* ------------------------------------------------------------------ */
  /* Локализация                                                        */
  /* ------------------------------------------------------------------ */

  var I18N = {
    ru: {
      payButton: "Оплатить OBSD",
      title: "Оплата заказа",
      order: "Заказ",
      amount: "К оплате",
      address: "Адрес депозита",
      copy: "Копировать адрес",
      copied: "Скопировано ✓",
      waiting: "Ожидаем платёж…",
      waitingHint: "Заказ будет оплачен после {n} подтв.",
      paid: "Оплата получена!",
      paidHint: "Подтверждений: {n}",
      redirect: "Переходим…",
      expired: "Время оплаты истекло",
      expiredHint: "Создайте новый инвойс или свяжитесь с продавцом.",
      error: "Не удалось подключиться к сети",
      errorHint: "Проверьте соединение и повторите.",
      retry: "Повторить",
      newInvoice: "Новый инвойс",
      close: "Закрыть",
      qrFallback: "QR-код недоступен — используйте адрес ниже.",
      loading: "Создаём инвойс…"
    },
    en: {
      payButton: "Pay with OBSD",
      title: "Checkout",
      order: "Order",
      amount: "Amount due",
      address: "Deposit address",
      copy: "Copy address",
      copied: "Copied ✓",
      waiting: "Waiting for payment…",
      waitingHint: "Order is credited after {n} confirmation(s).",
      paid: "Payment received!",
      paidHint: "Confirmations: {n}",
      redirect: "Redirecting…",
      expired: "Payment window expired",
      expiredHint: "Create a new invoice or contact the seller.",
      error: "Network error",
      errorHint: "Check your connection and retry.",
      retry: "Retry",
      newInvoice: "New invoice",
      close: "Close",
      qrFallback: "QR code unavailable — use the address below.",
      loading: "Creating invoice…"
    }
  };

  function detectLang(cfg) {
    if (cfg && (cfg.lang === "ru" || cfg.lang === "en")) return cfg.lang;
    var htmlLang = (document.documentElement.lang || "").toLowerCase();
    if (htmlLang.indexOf("ru") === 0) return "ru";
    var nav = (navigator.language || "en").toLowerCase();
    return nav.indexOf("ru") === 0 ? "ru" : "en";
  }

  function t(lang, key, vars) {
    var s = (I18N[lang] || I18N.en)[key];
    if (vars) {
      for (var k in vars) {
        if (Object.prototype.hasOwnProperty.call(vars, k)) {
          s = s.replace("{" + k + "}", vars[k]);
        }
      }
    }
    return s;
  }

  /* ------------------------------------------------------------------ */
  /* Утилиты                                                             */
  /* ------------------------------------------------------------------ */

  function validGateway(u) {
    if (typeof u !== "string") return false;
    u = u.replace(/\/+$/, "");
    if (!/^https?:\/\//i.test(u)) return false;
    if (u.indexOf("://") > -1 && u.indexOf("@") > u.indexOf("://")) return false;
    return true;
  }

  function deriveQrScriptUrl(gateway) {
    var base = gateway.replace(/\/(api|rpc)\/?$/i, "");
    return base + "/wallet/qrcode.js";
  }

  function formatAtoms(atoms) {
    if (atoms === null || atoms === undefined) return "";
    var whole = Math.floor(atoms / ATOMS_PER_OBS);
    var frac = atoms % ATOMS_PER_OBS;
    if (frac === 0) return String(whole);
    var fs = String(frac);
    while (fs.length < 6) fs = "0" + fs;
    fs = fs.replace(/0+$/, "");
    return whole + "." + fs;
  }

  function fetchJson(url, opts, timeoutMs) {
    var ctrl = (typeof AbortController !== "undefined") ? new AbortController() : null;
    var timer = ctrl ? setTimeout(function () { ctrl.abort(); }, timeoutMs || 12000) : null;
    var o = opts || {};
    o.signal = ctrl ? ctrl.signal : undefined;
    return fetch(url, o).then(function (resp) {
      if (timer) clearTimeout(timer);
      if (!resp.ok) {
        return resp.json().catch(function () { return null; }).then(function (b) {
          var msg = (b && b.error && b.error.message) || ("HTTP " + resp.status);
          var err = new Error(msg);
          err.code = (b && b.error && b.error.code) || resp.status;
          throw err;
        });
      }
      return resp.json();
    }, function (e) {
      if (timer) clearTimeout(timer);
      throw e;
    });
  }

  function copyText(text) {
    if (navigator.clipboard && navigator.clipboard.writeText) {
      return navigator.clipboard.writeText(text);
    }
    return new Promise(function (resolve, reject) {
      try {
        var ta = document.createElement("textarea");
        ta.value = text;
        ta.setAttribute("readonly", "");
        ta.style.position = "fixed";
        ta.style.opacity = "0";
        document.body.appendChild(ta);
        ta.select();
        document.execCommand("copy");
        document.body.removeChild(ta);
        resolve();
      } catch (e) { reject(e); }
    });
  }

  /* ------------------------------------------------------------------ */
  /* QR (canvas, стабильное ядро qrcode-generator)                      */
  /* ------------------------------------------------------------------ */

  var qrLoader = { promise: null };

  function ensureQrLibrary(qrScriptUrl) {
    if (window.qrcode) return Promise.resolve(window.qrcode);
    if (qrLoader.promise) return qrLoader.promise;
    qrLoader.promise = new Promise(function (resolve, reject) {
      var s = document.createElement("script");
      s.src = qrScriptUrl;
      s.async = true;
      s.onload = function () { window.qrcode ? resolve(window.qrcode) : reject(new Error("qrcode")); };
      s.onerror = function () { reject(new Error("qr-load-failed")); };
      document.head.appendChild(s);
    });
    return qrLoader.promise;
  }

  function renderQr(qrlib, text, sizePx) {
    try {
      var qr = qrlib(0, "M");
      qr.addData(text);
      qr.make();
      var n = qr.getModuleCount();
      var scale = Math.max(2, Math.floor(sizePx / n));
      var dim = n * scale;
      var canvas = document.createElement("canvas");
      canvas.width = dim;
      canvas.height = dim;
      canvas.style.width = sizePx + "px";
      canvas.style.height = sizePx + "px";
      var ctx = canvas.getContext("2d");
      ctx.fillStyle = "#ffffff";
      ctx.fillRect(0, 0, dim, dim);
      ctx.fillStyle = "#0A0B0F";
      for (var r = 0; r < n; r++) {
        for (var c = 0; c < n; c++) {
          if (qr.isDark(r, c)) ctx.fillRect(c * scale, r * scale, scale, scale);
        }
      }
      return canvas;
    } catch (e) {
      return null;
    }
  }

  /* ------------------------------------------------------------------ */
  /* Стили                                                               */
  /* ------------------------------------------------------------------ */

  var CSS = [
    ".obsd-co-backdrop{position:fixed;inset:0;background:rgba(4,5,8,.72);z-index:2147483000;display:flex;align-items:center;justify-content:center;padding:16px;}",
    ".obsd-co-modal{background:#12141B;border:1px solid #232634;border-radius:14px;max-width:380px;width:100%;padding:22px;color:#E8E9EE;font:14px/1.5 -apple-system,BlinkMacSystemFont,'Segoe UI',Roboto,Arial,sans-serif;box-shadow:0 18px 60px rgba(0,0,0,.55);position:relative;}",
    ".obsd-co-title{font-size:17px;font-weight:700;margin:0;color:#fff;}",
    ".obsd-co-order{font-size:12px;color:#8A90A2;margin:2px 0 8px;}",
    ".obsd-co-amount{font-size:24px;font-weight:700;color:#E8613C;margin:4px 0 12px;}",
    ".obsd-co-qr{display:flex;justify-content:center;margin:10px 0;}",
    ".obsd-co-qr canvas{border-radius:8px;border:6px solid #fff;}",
    ".obsd-co-addr{word-break:break-all;font:12px/1.45 ui-monospace,Consolas,monospace;background:#0A0B0F;border:1px solid #232634;border-radius:8px;padding:10px;color:#9AA0B0;max-height:88px;overflow:auto;}",
    ".obsd-co-row{display:flex;gap:8px;margin-top:12px;flex-wrap:wrap;}",
    ".obsd-co-btn{flex:1;min-width:110px;padding:10px 14px;border-radius:9px;border:1px solid #2A2E3E;background:#1A1D27;color:#E8E9EE;font-size:14px;font-weight:600;cursor:pointer;}",
    ".obsd-co-btn:hover{background:#222636;}",
    ".obsd-co-status{display:flex;align-items:center;gap:9px;margin-top:14px;padding:10px 12px;border-radius:9px;background:#0A0B0F;border:1px solid #232634;font-size:13px;}",
    ".obsd-co-status .dot{width:9px;height:9px;border-radius:50%;flex:0 0 auto;}",
    ".obsd-co-dot-wait{background:#E8B33C;animation:obsdCoPulse 1.2s ease-in-out infinite;}",
    ".obsd-co-dot-ok{background:#3CC46B;}",
    ".obsd-co-dot-err{background:#E85454;}",
    ".obsd-co-hint{color:#8A90A2;font-size:12px;margin-top:4px;}",
    "@keyframes obsdCoPulse{0%,100%{opacity:1}50%{opacity:.35}}",
    ".obsd-co-close{position:absolute;top:10px;right:12px;background:none;border:none;color:#8A90A2;font-size:20px;cursor:pointer;line-height:1;padding:4px;}",
    ".obsd-co-close:hover{color:#fff;}",
    ".obsd-co-trigger{display:inline-block;padding:11px 22px;border-radius:10px;border:1px solid #E8613C;background:#E8613C;color:#fff;font:600 15px -apple-system,BlinkMacSystemFont,'Segoe UI',Roboto,Arial,sans-serif;cursor:pointer;}"
  ];
  var styleInjected = false;
  function injectCss() {
    if (styleInjected) return;
    var st = document.createElement("style");
    st.textContent = CSS.join("\n");
    document.head.appendChild(st);
    styleInjected = true;
  }

  function clampInt(v, def, min, max) {
    var n = (typeof v === "number" && isFinite(v)) ? Math.floor(v) : def;
    return Math.max(min, Math.min(max, n));
  }

  /* ------------------------------------------------------------------ */
  /* Checkout                                                           */
  /* ------------------------------------------------------------------ */

  function CheckoutWidget(globalCfg) {
    this.cfg = globalCfg || {};
    this.lang = detectLang(this.cfg);
    this.gateway = validGateway(this.cfg.gateway)
      ? this.cfg.gateway.replace(/\/+$/, "")
      : "https://ceet.fun:9443/obsidian/api";
    this.qrScriptUrl = this.cfg.qrScriptUrl || deriveQrScriptUrl(this.gateway);
    this.modalEl = null;
    this.pollTimer = null;
    this.errorStreak = 0;
    this.current = null; // {invoice, opts, resolve, reject, settled}
    this.bindDataButtons();
  }

  /** Открыть окно оплаты. Возвращает Promise<invoice>, резолвится при paid. */
  CheckoutWidget.prototype.open = function (opts) {
    var self = this;
    opts = opts || {};
    var amountAtoms = null;
    if (typeof opts.amountAtoms === "number" && isFinite(opts.amountAtoms) && opts.amountAtoms > 0) {
      amountAtoms = Math.min(Math.floor(opts.amountAtoms), Number.MAX_SAFE_INTEGER);
    } else if (typeof opts.amountObs === "number" && isFinite(opts.amountObs) && opts.amountObs > 0) {
      amountAtoms = Math.round(opts.amountObs * ATOMS_PER_OBS);
    }
    if (!amountAtoms) {
      var err = new Error("amountAtoms or amountObs required");
      err.code = "bad-amount";
      if (typeof self.cfg.onError === "function") { try { self.cfg.onError(err); } catch (e) {} }
      return Promise.reject(err);
    }

    return new Promise(function (resolve, reject) {
      self.current = { invoice: null, opts: opts, resolve: resolve, reject: reject, settled: false };
      self.buildModal(opts, amountAtoms);
      self.createInvoice(opts, amountAtoms);
    });
  };

  CheckoutWidget.prototype.buildModal = function (opts, amountAtoms) {
    if (this.modalEl) return;
    var self = this;
    var lang = this.lang;

    var backdrop = document.createElement("div");
    backdrop.className = "obsd-co-backdrop";

    var modal = document.createElement("div");
    modal.className = "obsd-co-modal";
    modal.setAttribute("role", "dialog");
    modal.setAttribute("aria-modal", "true");

    var close = document.createElement("button");
    close.type = "button";
    close.className = "obsd-co-close";
    close.setAttribute("aria-label", t(lang, "close"));
    close.textContent = "×";
    close.addEventListener("click", function () { self.close(); });

    var title = document.createElement("h3");
    title.className = "obsd-co-title";
    title.textContent = opts.title || t(lang, "title");

    var order = document.createElement("div");
    order.className = "obsd-co-order";
    if (opts.orderId) order.textContent = t(lang, "order") + ": " + String(opts.orderId);

    var amount = document.createElement("div");
    amount.className = "obsd-co-amount";
    amount.textContent = formatAtoms(amountAtoms) + " OBSD";

    var qrWrap = document.createElement("div");
    qrWrap.className = "obsd-co-qr";

    var addrLabel = document.createElement("div");
    addrLabel.className = "obsd-co-hint";
    addrLabel.textContent = t(lang, "address");

    var addr = document.createElement("div");
    addr.className = "obsd-co-addr";
    addr.textContent = "…";

    var row = document.createElement("div");
    row.className = "obsd-co-row";
    var copyBtn = document.createElement("button");
    copyBtn.type = "button";
    copyBtn.className = "obsd-co-btn";
    copyBtn.textContent = t(lang, "copy");
    var actionBtn = document.createElement("button");
    actionBtn.type = "button";
    actionBtn.className = "obsd-co-btn";
    actionBtn.style.display = "none";
    row.appendChild(copyBtn);
    row.appendChild(actionBtn);

    var status = document.createElement("div");
    status.className = "obsd-co-status";
    var dot = document.createElement("span");
    dot.className = "dot obsd-co-dot-wait";
    var statusText = document.createElement("span");
    statusText.textContent = t(lang, "loading");
    status.appendChild(dot);
    status.appendChild(statusText);

    var hint = document.createElement("div");
    hint.className = "obsd-co-hint";

    modal.appendChild(close);
    modal.appendChild(title);
    modal.appendChild(order);
    modal.appendChild(amount);
    modal.appendChild(qrWrap);
    modal.appendChild(addrLabel);
    modal.appendChild(addr);
    modal.appendChild(row);
    modal.appendChild(status);
    modal.appendChild(hint);
    backdrop.appendChild(modal);
    document.body.appendChild(backdrop);

    backdrop.addEventListener("click", function (e) {
      if (e.target === backdrop) self.close();
    });
    var keyHandler = function (e) {
      if (e.key === "Escape") { self.close(); document.removeEventListener("keydown", keyHandler); }
    };
    document.addEventListener("keydown", keyHandler);
    this._keyHandler = keyHandler;

    copyBtn.addEventListener("click", function () {
      if (!self.current || !self.current.invoice) return;
      copyText(self.current.invoice.address).then(function () {
        copyBtn.textContent = t(lang, "copied");
        setTimeout(function () { copyBtn.textContent = t(lang, "copy"); }, 1600);
      }).catch(function () { /* noop */ });
    });

    actionBtn.addEventListener("click", function () {
      if (!self.current) return;
      // Повтор/новый инвойс: сбрасываем старую сессию, создаём новую (тот же opts)
      var prevOpts = self.current.opts;
      var prevResolve = self.current.resolve;
      var prevReject = self.current.reject;
      self.stopPolling();
      self.removeModal();
      var p = self.open(prevOpts);
      // Промис прежнего вызова тоже резолвится при успехе новой сессии
      p.then(prevResolve, prevReject);
    });

    this.modalEl = backdrop;
    this._els = {
      qrWrap: qrWrap, addr: addr, copyBtn: copyBtn, actionBtn: actionBtn,
      dot: dot, statusText: statusText, hint: hint, amount: amount, order: order
    };

    var selfQr = this;
    ensureQrLibrary(this.qrScriptUrl).then(function (qrlib) {
      if (!selfQr.current || !selfQr.current.invoice || !selfQr.modalEl) return;
      var canvas = renderQr(qrlib, selfQr.current.invoice.address, 200);
      if (canvas) {
        selfQr._els.qrWrap.textContent = "";
        selfQr._els.qrWrap.appendChild(canvas);
      } else {
        selfQr._els.hint.textContent = t(selfQr.lang, "qrFallback");
      }
    }).catch(function () {
      if (selfQr._els) selfQr._els.hint.textContent = t(selfQr.lang, "qrFallback");
    });
  };

  CheckoutWidget.prototype.createInvoice = function (opts, amountAtoms) {
    var self = this;
    var lang = this.lang;
    this.renderState("creating");

    var label = opts.orderId
      ? ("order-" + String(opts.orderId).replace(/[^A-Za-z0-9-_.:]/g, "-").slice(0, 48))
      : ("checkout-" + Date.now().toString(36) + "-" + Math.random().toString(36).slice(2, 8));

    var body = {
      label: label,
      amount_atoms: amountAtoms,
      confirmations: clampInt(this.cfg.confirmations, 1, 1, 100000),
      ttl_sec: clampInt(this.cfg.ttlSec, 3600, 60, 604800)
    };

    fetchJson(this.gateway + "/invoice", {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify(body)
    }, 15000).then(function (inv) {
      if (!self.current) return;
      self.current.invoice = inv;
      self.errorStreak = 0;
      self._els.addr.textContent = inv.address;
      if (self._els.qrWrap.firstChild === null && window.qrcode) {
        var canvas = renderQr(window.qrcode, inv.address, 200);
        if (canvas) { self._els.qrWrap.textContent = ""; self._els.qrWrap.appendChild(canvas); }
      }
      self.renderState("pending");
      self.startPolling();
    }).catch(function (err) {
      self.renderState("error", err);
      if (typeof self.cfg.onError === "function") {
        try { self.cfg.onError(err); } catch (e) { /* noop */ }
      }
    });
  };

  CheckoutWidget.prototype.renderState = function (state, err) {
    if (!this._els) return;
    var lang = this.lang;
    var els = this._els;
    var conf = clampInt(this.cfg.confirmations, 1, 1, 100000);

    els.actionBtn.style.display = "none";
    els.dot.className = "dot";

    if (state === "creating") {
      els.dot.className = "dot obsd-co-dot-wait";
      els.statusText.textContent = t(lang, "loading");
      els.hint.textContent = "";
      return;
    }
    if (state === "pending") {
      els.dot.className = "dot obsd-co-dot-wait";
      els.statusText.textContent = t(lang, "waiting");
      els.hint.textContent = t(lang, "waitingHint", { n: conf });
      return;
    }
    if (state === "paid") {
      els.dot.className = "dot obsd-co-dot-ok";
      els.statusText.textContent = t(lang, "paid");
      els.hint.textContent = t(lang, "paidHint", { n: conf });
      if (this.cfg.successUrl) {
        els.hint.textContent = t(lang, "redirect");
      } else {
        els.actionBtn.style.display = "";
        els.actionBtn.textContent = t(lang, "close");
      }
      return;
    }
    if (state === "expired") {
      els.dot.className = "dot obsd-co-dot-err";
      els.statusText.textContent = t(lang, "expired");
      els.hint.textContent = t(lang, "expiredHint");
      els.actionBtn.style.display = "";
      els.actionBtn.textContent = t(lang, "newInvoice");
      return;
    }
    if (state === "error") {
      els.dot.className = "dot obsd-co-dot-err";
      els.statusText.textContent = t(lang, "error");
      els.hint.textContent = (err && err.message ? err.message + ". " : "") + t(lang, "errorHint");
      els.actionBtn.style.display = "";
      els.actionBtn.textContent = t(lang, "retry");
      return;
    }
  };

  CheckoutWidget.prototype.startPolling = function () {
    var self = this;
    this.stopPolling();
    var tick = function () {
      if (!self.current || !self.modalEl || self.current.settled) return;
      var inv = self.current.invoice;
      if (!inv) return;
      var url = self.gateway + (inv.check_url || ("/invoice/" + inv.id));
      fetchJson(url, { method: "GET" }, 12000).then(function (fresh) {
        self.errorStreak = 0;
        if (fresh.state === "paid") {
          self.current.invoice = fresh;
          self.stopPolling();
          self.renderState("paid");
          self.current.settled = true;
          var resolve = self.current.resolve;
          if (typeof self.cfg.onPaid === "function") {
            try { self.cfg.onPaid(fresh); } catch (e) { /* noop */ }
          }
          if (self.cfg.successUrl) {
            setTimeout(function () {
              try { window.location.href = self.cfg.successUrl; } catch (e) { resolve(fresh); }
            }, 1500);
          } else {
            resolve(fresh);
          }
          return;
        }
        if (fresh.state === "expired") {
          self.current.invoice = fresh;
          self.stopPolling();
          self.renderState("expired");
          self.current.settled = true;
          var reject = self.current.reject;
          var err = new Error("invoice expired");
          err.code = "expired";
          reject(err);
          return;
        }
        self.pollTimer = setTimeout(tick, 3000);
      }).catch(function () {
        self.errorStreak++;
        if (self.errorStreak >= 3) {
          self.stopPolling();
          self.renderState("error");
        } else {
          self.pollTimer = setTimeout(tick, 3000 * self.errorStreak);
        }
      });
    };
    this.pollTimer = setTimeout(tick, 2500);
  };

  CheckoutWidget.prototype.stopPolling = function () {
    if (this.pollTimer) { clearTimeout(this.pollTimer); this.pollTimer = null; }
  };

  CheckoutWidget.prototype.removeModal = function () {
    if (this._keyHandler) document.removeEventListener("keydown", this._keyHandler);
    if (this.modalEl && this.modalEl.parentNode) this.modalEl.parentNode.removeChild(this.modalEl);
    this.modalEl = null;
    this._els = null;
  };

  CheckoutWidget.prototype.close = function () {
    this.stopPolling();
    this.removeModal();
    if (this.current && !this.current.settled) {
      this.current.settled = true;
      var reject = this.current.reject;
      var err = new Error("closed by user");
      err.code = "closed";
      reject(err);
      this.current = null;
    }
  };

  /* ------------------------------------------------------------------ */
  /* Авто-привязка к кнопкам с data-атрибутами                          */
  /* ------------------------------------------------------------------ */

  CheckoutWidget.prototype.bindDataButtons = function () {
    var self = this;
    var buttons = document.querySelectorAll("[data-obsidian-checkout]");
    for (var i = 0; i < buttons.length; i++) {
      (function (btn) {
        if (btn.__obsidianCheckoutBound) return;
        btn.__obsidianCheckoutBound = true;
        btn.addEventListener("click", function () {
          var opts = {};
          var amt = btn.getAttribute("data-amount");
          var amtAtoms = btn.getAttribute("data-amount-atoms");
          if (amtAtoms) opts.amountAtoms = parseFloat(amtAtoms);
          else if (amt) opts.amountObs = parseFloat(amt);
          if (btn.getAttribute("data-order-id")) opts.orderId = btn.getAttribute("data-order-id");
          if (btn.getAttribute("data-title")) opts.title = btn.getAttribute("data-title");
          self.open(opts).catch(function () { /* ошибка показана в модалке */ });
        });
      })(buttons[i]);
    }
  };

  /* ------------------------------------------------------------------ */
  /* Публичный API                                                       */
  /* ------------------------------------------------------------------ */

  var instance = null;

  var api = {
    version: VERSION,
    /** Открыть окно оплаты. Promise<invoice>, резолвится при paid. */
    open: function (opts) {
      if (!instance) instance = new CheckoutWidget(window.ObsidianCheckout || {});
      instance.bindDataButtons();
      return instance.open(opts || {});
    },
    /** Создать инвойс без UI. */
    createInvoice: function (opts) {
      opts = opts || {};
      var gateway = validGateway(opts.gateway) ? opts.gateway.replace(/\/+$/, "")
        : (instance ? instance.gateway : "https://ceet.fun:9443/obsidian/api");
      var amountAtoms = null;
      if (typeof opts.amountAtoms === "number" && opts.amountAtoms > 0) amountAtoms = Math.floor(opts.amountAtoms);
      else if (typeof opts.amountObs === "number" && opts.amountObs > 0) amountAtoms = Math.round(opts.amountObs * ATOMS_PER_OBS);
      if (!amountAtoms) return Promise.reject(new Error("amountAtoms or amountObs required"));
      return fetchJson(gateway + "/invoice", {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({
          label: opts.orderId ? ("order-" + String(opts.orderId).replace(/[^A-Za-z0-9-_.:]/g, "-").slice(0, 48))
            : ("checkout-" + Date.now().toString(36)),
          amount_atoms: amountAtoms,
          confirmations: clampInt(opts.confirmations, 1, 1, 100000),
          ttl_sec: clampInt(opts.ttlSec, 3600, 60, 604800)
        })
      }, 15000);
    }
  };

  window.ObsidianCheckoutWidget = api;

  function boot() {
    if (window.ObsidianCheckout || document.querySelector("[data-obsidian-checkout]")) {
      instance = new CheckoutWidget(window.ObsidianCheckout || {});
    }
  }
  if (document.readyState === "loading") {
    document.addEventListener("DOMContentLoaded", boot);
  } else {
    boot();
  }
})();
