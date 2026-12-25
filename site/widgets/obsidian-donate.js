/*!
 * Obsidian Donate Widget v1.0.0
 * ------------------------------
 * Виджет «Donate» для приёма донатов в OBSD (CryptoNote-монета, 1 OBSD = 1 000 000 atoms).
 *
 * Подключение (один script-тег, без сборки и зависимостей):
 *
 *   <script>
 *     window.ObsidianDonate = {
 *       gateway: "https://ceet.fun:9443/obsidian/api", // public gateway (read-only RPC + /invoice)
 *       amountAtoms: 1000000,   // 1 OBSD; либо amountObs: 1; либо null = «любая сумма»
 *       confirmations: 1,       // подтверждений до статуса paid (1..100000)
 *       ttlSec: 3600,           // срок жизни инвойса (60..604800)
 *       lang: "ru",             // "ru" | "en" | undefined = авто
 *       onPaid: function (inv) {}, onOpen: function (inv) {}, onError: function (err) {}
 *     };
 *   </script>
 *   <script src="https://ceet.fun:9443/obsidian/widgets/obsidian-donate.js" defer></script>
 *
 * Как это работает:
 *   1. По клику виджет создаёт инвойс через публичный gateway: POST {gateway}/invoice.
 *   2. Gateway резервирует уникальный депозит-адрес на узле и отслеживает поступления.
 *   3. Виджет показывает адрес + QR (canvas) и опрашивает GET {gateway}/invoice/{id}
 *      до состояния paid / expired.
 *   4. Ключи инвойса (view/spend) браузеру не нужны и не используются; виджет
 *      работает без API-ключа. Для продакшена рекомендуется создавать инвойсы
 *      на сервере мерчанта (с X-API-Key) и встраивать в страницу только id.
 *
 * Безопасность: все динамические значения вставляются через textContent (без innerHTML),
 * gateway-URL валидируется (только http/https), polling останавливается на терминальных
 * состояниях и при закрытии модалки.
 */
(function () {
  "use strict";

  var ATOMS_PER_OBS = 1000000; // 1 OBSD = 1e6 atoms
  var VERSION = "1.0.0";

  /* ------------------------------------------------------------------ */
  /* Локализация                                                        */
  /* ------------------------------------------------------------------ */

  var I18N = {
    ru: {
      button: "Поддержать OBSD",
      title: "Донат в OBSD",
      amount: "Сумма",
      anyAmount: "Любая сумма",
      address: "Адрес депозита",
      copy: "Копировать адрес",
      copied: "Скопировано ✓",
      waiting: "Ожидаем платёж…",
      waitingHint: "Платёж засчитывается после {n} подтв.",
      paid: "Спасибо! Платёж получен",
      paidHint: "Подтверждений: {n}",
      expired: "Время инвойса истекло",
      expiredHint: "Можно создать новый инвойс.",
      error: "Не удалось подключиться к сети",
      errorHint: "Проверьте соединение и повторите.",
      retry: "Повторить",
      newInvoice: "Новый инвойс",
      close: "Закрыть",
      qrFallback: "QR-код недоступен — используйте адрес ниже.",
      loading: "Создаём инвойс…"
    },
    en: {
      button: "Donate OBSD",
      title: "Donate in OBSD",
      amount: "Amount",
      anyAmount: "Any amount",
      address: "Deposit address",
      copy: "Copy address",
      copied: "Copied ✓",
      waiting: "Waiting for payment…",
      waitingHint: "Credited after {n} confirmation(s).",
      paid: "Thank you! Payment received",
      paidHint: "Confirmations: {n}",
      expired: "Invoice expired",
      expiredHint: "You can create a new invoice.",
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
    // запрещаем credentials в URL
    if (u.indexOf("://") > -1 && u.indexOf("@") > u.indexOf("://")) return false;
    return true;
  }

  function deriveQrScriptUrl(gateway) {
    // {gateway} вида https://host/obsidian/api → https://host/obsidian/wallet/qrcode.js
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
  /* QR (canvas, только стабильное ядро qrcode-generator: getModuleCount/isDark) */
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
  /* Стили виджета                                                       */
  /* ------------------------------------------------------------------ */

  var CSS = [
    ".obsd-dn-backdrop{position:fixed;inset:0;background:rgba(4,5,8,.72);z-index:2147483000;display:flex;align-items:center;justify-content:center;padding:16px;}",
    ".obsd-dn-modal{background:#12141B;border:1px solid #232634;border-radius:14px;max-width:380px;width:100%;padding:22px;color:#E8E9EE;font:14px/1.5 -apple-system,BlinkMacSystemFont,'Segoe UI',Roboto,Arial,sans-serif;box-shadow:0 18px 60px rgba(0,0,0,.55);position:relative;}",
    ".obsd-dn-title{font-size:17px;font-weight:700;margin:0 0 4px;color:#fff;}",
    ".obsd-dn-amount{font-size:22px;font-weight:700;color:#E8613C;margin:6px 0 12px;}",
    ".obsd-dn-qr{display:flex;justify-content:center;margin:10px 0;}",
    ".obsd-dn-qr canvas{border-radius:8px;border:6px solid #fff;}",
    ".obsd-dn-addr{word-break:break-all;font:12px/1.45 ui-monospace,Consolas,monospace;background:#0A0B0F;border:1px solid #232634;border-radius:8px;padding:10px;color:#9AA0B0;max-height:88px;overflow:auto;}",
    ".obsd-dn-row{display:flex;gap:8px;margin-top:12px;flex-wrap:wrap;}",
    ".obsd-dn-btn{flex:1;min-width:110px;padding:10px 14px;border-radius:9px;border:1px solid #2A2E3E;background:#1A1D27;color:#E8E9EE;font-size:14px;font-weight:600;cursor:pointer;}",
    ".obsd-dn-btn:hover{background:#222636;}",
    ".obsd-dn-btn-primary{background:#E8613C;border-color:#E8613C;color:#fff;}",
    ".obsd-dn-btn-primary:hover{background:#f0714e;}",
    ".obsd-dn-status{display:flex;align-items:center;gap:9px;margin-top:14px;padding:10px 12px;border-radius:9px;background:#0A0B0F;border:1px solid #232634;font-size:13px;}",
    ".obsd-dn-status .dot{width:9px;height:9px;border-radius:50%;flex:0 0 auto;}",
    ".obsd-dn-dot-wait{background:#E8B33C;animation:obsdPulse 1.2s ease-in-out infinite;}",
    ".obsd-dn-dot-ok{background:#3CC46B;}",
    ".obsd-dn-dot-err{background:#E85454;}",
    ".obsd-dn-hint{color:#8A90A2;font-size:12px;margin-top:4px;}",
    "@keyframes obsdPulse{0%,100%{opacity:1}50%{opacity:.35}}",
    ".obsd-dn-close{position:absolute;top:10px;right:12px;background:none;border:none;color:#8A90A2;font-size:20px;cursor:pointer;line-height:1;padding:4px;}",
    ".obsd-dn-close:hover{color:#fff;}",
    ".obsd-dn-trigger{display:inline-block;padding:11px 22px;border-radius:10px;border:1px solid #E8613C;background:#E8613C;color:#fff;font:600 15px -apple-system,BlinkMacSystemFont,'Segoe UI',Roboto,Arial,sans-serif;cursor:pointer;}",
    ".obsd-dn-trigger:hover{background:#f0714e;}"
  ];
  var styleInjected = false;
  function injectCss() {
    if (styleInjected) return;
    var st = document.createElement("style");
    st.textContent = CSS.join("\n");
    document.head.appendChild(st);
    styleInjected = true;
  }

  /* ------------------------------------------------------------------ */
  /* Виджет                                                              */
  /* ------------------------------------------------------------------ */

  function DonateWidget(cfg) {
    this.cfg = cfg || {};
    this.lang = detectLang(this.cfg);
    this.gateway = validGateway(this.cfg.gateway)
      ? this.cfg.gateway.replace(/\/+$/, "")
      : "https://ceet.fun:9443/obsidian/api";
    this.qrScriptUrl = this.cfg.qrScriptUrl || deriveQrScriptUrl(this.gateway);
    this.amountAtoms = normalizeAmount(this.cfg);
    this.invoice = null;      // кэш текущего инвойса (pending переиспользуется)
    this.pollTimer = null;
    this.modalEl = null;
    this.triggerEl = null;
    this.errorStreak = 0;
    this.bind();
  }

  function normalizeAmount(cfg) {
    if (cfg && typeof cfg.amountAtoms === "number" && isFinite(cfg.amountAtoms) && cfg.amountAtoms > 0) {
      if (cfg.amountAtoms > Number.MAX_SAFE_INTEGER) return null;
      return Math.floor(cfg.amountAtoms);
    }
    if (cfg && typeof cfg.amountObs === "number" && isFinite(cfg.amountObs) && cfg.amountObs > 0) {
      return Math.round(cfg.amountObs * ATOMS_PER_OBS);
    }
    return null; // «любая сумма»
  }

  DonateWidget.prototype.bind = function () {
    var self = this;
    injectCss();
    var btn = document.createElement("button");
    btn.type = "button";
    btn.className = "obsd-dn-trigger";
    btn.textContent = t(this.lang, "button");
    btn.addEventListener("click", function () { self.open(); });
    this.triggerEl = btn;

    // Авто-встраивание: <button data-obsidian-donate> или контейнер .obsidian-donate
    var targets = document.querySelectorAll("[data-obsidian-donate], .obsidian-donate");
    for (var i = 0; i < targets.length; i++) {
      var el = targets[i];
      el.textContent = "";
      el.appendChild(btn.cloneNode(true));
    }
    // Кнопку вешаем и на сам триггер-узел (если он уже в DOM и не контейнер)
    var anchor = this.cfg.mount;
    if (anchor && anchor.appendChild) anchor.appendChild(btn);
    else if (targets.length === 0 && this.cfg.autoMount !== false) {
      // если явного места нет — ничего не вставляем автоматически (чтобы не мешать),
      // мерчант вызывает ObsidianDonate.pay() сам или использует data-атрибут.
    }
    // Перевешиваем слушатели на клонированных кнопках
    var clones = document.querySelectorAll(".obsd-dn-trigger");
    for (var j = 0; j < clones.length; j++) {
      (function (c) { c.addEventListener("click", function () { self.open(); }); })(clones[j]);
    }
  };

  DonateWidget.prototype.open = function () {
    if (this.modalEl) return; // уже открыт
    var self = this;
    this.buildModal();
    if (typeof this.cfg.onOpen === "function") {
      try { this.cfg.onOpen(this.invoice); } catch (e) { /* noop */ }
    }
    // Переиспользуем живой инвойс
    if (this.invoice && this.invoice.state === "pending") {
      this.renderState("pending");
      this.startPolling();
      return;
    }
    this.createInvoice();
  };

  DonateWidget.prototype.buildModal = function () {
    var self = this;
    var lang = this.lang;

    var backdrop = document.createElement("div");
    backdrop.className = "obsd-dn-backdrop";

    var modal = document.createElement("div");
    modal.className = "obsd-dn-modal";
    modal.setAttribute("role", "dialog");
    modal.setAttribute("aria-modal", "true");

    var close = document.createElement("button");
    close.type = "button";
    close.className = "obsd-dn-close";
    close.setAttribute("aria-label", t(lang, "close"));
    close.textContent = "×";
    close.addEventListener("click", function () { self.close(); });

    var title = document.createElement("h3");
    title.className = "obsd-dn-title";
    title.textContent = t(lang, "title");

    var amount = document.createElement("div");
    amount.className = "obsd-dn-amount";
    amount.textContent = this.amountAtoms
      ? formatAtoms(this.amountAtoms) + " OBSD"
      : t(lang, "anyAmount");

    var qrWrap = document.createElement("div");
    qrWrap.className = "obsd-dn-qr";

    var addrLabel = document.createElement("div");
    addrLabel.className = "obsd-dn-hint";
    addrLabel.textContent = t(lang, "address");

    var addr = document.createElement("div");
    addr.className = "obsd-dn-addr";
    addr.textContent = "…";

    var row = document.createElement("div");
    row.className = "obsd-dn-row";
    var copyBtn = document.createElement("button");
    copyBtn.type = "button";
    copyBtn.className = "obsd-dn-btn";
    copyBtn.textContent = t(lang, "copy");
    var actionBtn = document.createElement("button");
    actionBtn.type = "button";
    actionBtn.className = "obsd-dn-btn obsd-dn-btn-primary";
    actionBtn.style.display = "none";
    row.appendChild(copyBtn);
    row.appendChild(actionBtn);

    var status = document.createElement("div");
    status.className = "obsd-dn-status";
    var dot = document.createElement("span");
    dot.className = "dot obsd-dn-dot-wait";
    var statusText = document.createElement("span");
    statusText.textContent = t(lang, "loading");
    status.appendChild(dot);
    status.appendChild(statusText);

    var hint = document.createElement("div");
    hint.className = "obsd-dn-hint";

    modal.appendChild(close);
    modal.appendChild(title);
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
      if (!self.invoice) return;
      copyText(self.invoice.address).then(function () {
        copyBtn.textContent = t(lang, "copied");
        setTimeout(function () { copyBtn.textContent = t(lang, "copy"); }, 1600);
      }).catch(function () { /* noop */ });
    });

    actionBtn.addEventListener("click", function () {
      self.invoice = null;
      self.modalEl && self.clearModalContent();
      self.renderState("creating");
      self.createInvoice();
    });

    this.modalEl = backdrop;
    this._els = {
      amount: amount, qrWrap: qrWrap, addr: addr, copyBtn: copyBtn,
      actionBtn: actionBtn, dot: dot, statusText: statusText, hint: hint
    };

    // QR-библиотека грузится лениво; при неудаче — текстовый фолбэк
    var selfQr = this;
    ensureQrLibrary(this.qrScriptUrl).then(function (qrlib) {
      if (!selfQr.invoice || !selfQr.modalEl) return;
      var canvas = renderQr(qrlib, selfQr.invoice.address, 200);
      if (canvas) {
        selfQr._els.qrWrap.textContent = "";
        selfQr._els.qrWrap.appendChild(canvas);
      } else {
        selfQr._els.qrWrap.textContent = "";
        selfQr._els.hint.textContent = t(selfQr.lang, "qrFallback");
      }
    }).catch(function () {
      if (selfQr._els) selfQr._els.hint.textContent = t(selfQr.lang, "qrFallback");
    });
  };

  DonateWidget.prototype.clearModalContent = function () {
    if (!this._els) return;
    this._els.qrWrap.textContent = "";
    this._els.addr.textContent = "…";
  };

  DonateWidget.prototype.createInvoice = function () {
    var self = this;
    var lang = this.lang;
    this.renderState("creating");

    var body = {
      label: this.cfg.label || ("donate-" + Date.now().toString(36) + "-" + Math.random().toString(36).slice(2, 8)),
      confirmations: clampInt(this.cfg.confirmations, 1, 1, 100000),
      ttl_sec: clampInt(this.cfg.ttlSec, 3600, 60, 604800)
    };
    if (this.amountAtoms) body.amount_atoms = this.amountAtoms;

    fetchJson(this.gateway + "/invoice", {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify(body)
    }, 15000).then(function (inv) {
      self.invoice = inv;
      self.errorStreak = 0;
      self._els.addr.textContent = inv.address;
      self._els.amount.textContent = inv.amount_atoms
        ? formatAtoms(inv.amount_atoms) + " OBSD"
        : t(lang, "anyAmount");
      var canvasHolder = self._els.qrWrap;
      if (canvasHolder.firstChild === null && window.qrcode) {
        var canvas = renderQr(window.qrcode, inv.address, 200);
        if (canvas) { canvasHolder.textContent = ""; canvasHolder.appendChild(canvas); }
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

  DonateWidget.prototype.renderState = function (state, err) {
    if (!this._els) return;
    var lang = this.lang;
    var els = this._els;
    var conf = clampInt(this.cfg.confirmations, 1, 1, 100000);

    els.actionBtn.style.display = "none";
    els.dot.className = "dot";

    if (state === "creating") {
      els.dot.className = "dot obsd-dn-dot-wait";
      els.statusText.textContent = t(lang, "loading");
      els.hint.textContent = "";
      return;
    }
    if (state === "pending") {
      els.dot.className = "dot obsd-dn-dot-wait";
      els.statusText.textContent = t(lang, "waiting");
      els.hint.textContent = t(lang, "waitingHint", { n: conf });
      return;
    }
    if (state === "paid") {
      els.dot.className = "dot obsd-dn-dot-ok";
      els.statusText.textContent = t(lang, "paid");
      var rec = this.invoice && this.invoice.received_atoms
        ? formatAtoms(this.invoice.received_atoms) + " OBSD" : "";
      els.hint.textContent = t(lang, "paidHint", { n: conf }) + (rec ? " · " + rec : "");
      els.actionBtn.style.display = "";
      els.actionBtn.textContent = t(lang, "close");
      return;
    }
    if (state === "expired") {
      els.dot.className = "dot obsd-dn-dot-err";
      els.statusText.textContent = t(lang, "expired");
      els.hint.textContent = t(lang, "expiredHint");
      els.actionBtn.style.display = "";
      els.actionBtn.textContent = t(lang, "newInvoice");
      return;
    }
    if (state === "error") {
      els.dot.className = "dot obsd-dn-dot-err";
      els.statusText.textContent = t(lang, "error");
      els.hint.textContent = (err && err.message ? err.message + ". " : "") + t(lang, "errorHint");
      els.actionBtn.style.display = "";
      els.actionBtn.textContent = t(lang, "retry");
      return;
    }
  };

  DonateWidget.prototype.startPolling = function () {
    var self = this;
    this.stopPolling();
    var tick = function () {
      if (!self.invoice || !self.modalEl) return;
      var url = self.gateway + (self.invoice.check_url || ("/invoice/" + self.invoice.id));
      fetchJson(url, { method: "GET" }, 12000).then(function (inv) {
        self.errorStreak = 0;
        if (inv.state === "paid") {
          self.invoice = inv;
          self.stopPolling();
          self.renderState("paid");
          if (typeof self.cfg.onPaid === "function") {
            try { self.cfg.onPaid(inv); } catch (e) { /* noop */ }
          }
          return;
        }
        if (inv.state === "expired") {
          self.invoice = inv;
          self.stopPolling();
          self.renderState("expired");
          return;
        }
        // pending → продолжаем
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

  DonateWidget.prototype.stopPolling = function () {
    if (this.pollTimer) { clearTimeout(this.pollTimer); this.pollTimer = null; }
  };

  DonateWidget.prototype.close = function () {
    this.stopPolling();
    if (this._keyHandler) document.removeEventListener("keydown", this._keyHandler);
    if (this.modalEl && this.modalEl.parentNode) this.modalEl.parentNode.removeChild(this.modalEl);
    this.modalEl = null;
    this._els = null;
  };

  /* ------------------------------------------------------------------ */
  /* Публичный API                                                       */
  /* ------------------------------------------------------------------ */

  function clampInt(v, def, min, max) {
    var n = (typeof v === "number" && isFinite(v)) ? Math.floor(v) : def;
    return Math.max(min, Math.min(max, n));
  }

  var instance = null;

  var api = {
    version: VERSION,
    /** Открыть окно доната программно. */
    pay: function () {
      if (!instance) instance = new DonateWidget(window.ObsidianDonate || {});
      instance.open();
      return instance;
    },
    /** Создать инвойс без UI (для отладки/серверных сценариев в браузере). */
    createInvoice: function (opts) {
      var w = instance || (instance = new DonateWidget(opts || {}));
      var prev = w.amountAtoms;
      if (opts) w.amountAtoms = normalizeAmount(opts);
      return fetchJson(w.gateway + "/invoice", {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({
          label: (opts && opts.label) || ("donate-" + Date.now().toString(36)),
          amount_atoms: w.amountAtoms || undefined,
          confirmations: clampInt(opts && opts.confirmations, 1, 1, 100000),
          ttl_sec: clampInt(opts && opts.ttlSec, 3600, 60, 604800)
        })
      }, 15000).then(function (r) { if (opts) w.amountAtoms = prev; return r; });
    }
  };

  window.ObsidianDonateWidget = api;

  // Автостарт при наличии конфигурации
  if (document.readyState === "loading") {
    document.addEventListener("DOMContentLoaded", function () {
      if (window.ObsidianDonate || document.querySelector("[data-obsidian-donate], .obsidian-donate")) {
        instance = new DonateWidget(window.ObsidianDonate || {});
      }
    });
  } else {
    if (window.ObsidianDonate || document.querySelector("[data-obsidian-donate], .obsidian-donate")) {
      instance = new DonateWidget(window.ObsidianDonate || {});
    }
  }
})();
