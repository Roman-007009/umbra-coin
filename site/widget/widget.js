/*!
 * ObsidianPay Widget v1.0
 * Виджет приёма платежей в OBSD для любых сайтов.
 *
 * HTML-использование:
 *   <script src="https://ceet.fun:9443/obsidian/widget/widget.js"></script>
 *   <button data-obsidian-pay data-address="PUBKEY" data-amount="12.50"
 *           data-merchant="Магазин">Оплатить в Obsidian</button>
 *
 * JS-использование:
 *   ObsidianPay.pay({ address, amount, merchant, txid });
 *   ObsidianPay.check(txid).then(r => r.status); // confirmed | pending | not_found
 */
(function () {
  "use strict";

  var CFG = {
    gateway: (window.OBSIDIAN_GATEWAY || "https://ceet.fun:9443/obsidian/api"),
    explorer: (window.OBSIDIAN_EXPLORER || "https://ceet.fun:9443/obsidian/explorer/"),
    ticker: "OBSD"
  };

  var I18N = {
    ru: {
      title: "Оплата в Obsidian",
      merchant: "Магазин",
      amount: "Сумма",
      address: "Адрес получателя",
      copy: "Копировать",
      copied: "Скопировано",
      txidLabel: "Транзакция (txid)",
      txidPh: "Вставьте txid платежа",
      check: "Проверить",
      checking: "Проверяю…",
      confirmed: "Платёж найден в блокчейне ✓",
      pending: "Транзакция в мемпуле, ожидает включения в блок",
      notFound: "Транзакция не найдена",
      notFoundHint: "Проверьте txid: платёж должен быть отправлен в сеть Obsidian.",
      errNet: "Ошибка связи со шлюзом. Попробуйте ещё раз.",
      errRpc: "Шлюз ответил ошибкой",
      close: "Закрыть",
      inExplorer: "Открыть в обозревателе",
      btn: "Оплатить в Obsidian"
    },
    en: {
      title: "Pay with Obsidian",
      merchant: "Merchant",
      amount: "Amount",
      address: "Recipient address",
      copy: "Copy",
      copied: "Copied",
      txidLabel: "Transaction (txid)",
      txidPh: "Paste payment txid",
      check: "Check",
      checking: "Checking…",
      confirmed: "Payment found on chain ✓",
      pending: "Transaction is in the mempool, waiting for a block",
      notFound: "Transaction not found",
      notFoundHint: "Double-check the txid: the payment must be sent to the Obsidian network.",
      errNet: "Gateway unreachable. Please try again.",
      errRpc: "Gateway returned an error",
      close: "Close",
      inExplorer: "Open in explorer",
      btn: "Pay with Obsidian"
    }
  };

  function lang() {
    try {
      var l = localStorage.getItem("obsidian-lang");
      if (l === "ru" || l === "en") return l;
    } catch (e) {}
    var n = (navigator.language || "en").toLowerCase();
    return n.indexOf("ru") === 0 ? "ru" : "en";
  }
  function t(key) { return (I18N[lang()] || I18N.en)[key] || key; }

  var rpcId = 0;
  function rpc(method, params) {
    var ctrl = (typeof AbortController !== "undefined") ? new AbortController() : null;
    var timer = ctrl ? setTimeout(function () { ctrl.abort(); }, 12000) : null;
    return fetch(CFG.gateway + "/rpc", {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ jsonrpc: "2.0", id: ++rpcId, method: method, params: params || {} }),
      signal: ctrl ? ctrl.signal : undefined
    }).then(function (r) {
      if (timer) clearTimeout(timer);
      if (!r.ok) throw new Error("HTTP " + r.status);
      return r.json();
    }).then(function (j) {
      if (j.error) { var e = new Error(j.error.message || "rpc"); e.rpcCode = j.error.code; throw e; }
      return j.result;
    });
  }

  function isNotFound(e) {
    return e && (e.rpcCode === -32000 || /не найден|not found/i.test(String(e.message)));
  }

  /** Проверка платежа: confirmed | pending | not_found */
  function check(txid) {
    txid = String(txid || "").trim();
    if (!/^[0-9a-fA-F]{16,128}$/.test(txid)) {
      return Promise.resolve({ status: "invalid" });
    }
    return rpc("get_tx", { txid: txid }).then(function (tx) {
      return { status: "confirmed", tx: tx };
    }).catch(function (e) {
      if (isNotFound(e)) {
        return rpc("get_txpool").then(function (pool) {
          var txs = (pool && (pool.txs || pool.txids)) || [];
          var found = txs.some(function (x) {
            return (typeof x === "string" ? x : (x && x.txid)) === txid;
          });
          return { status: found ? "pending" : "not_found" };
        }).catch(function () { return { status: "not_found" }; });
      }
      throw e;
    });
  }

  /* ── UI ─────────────────────────────────────────────── */

  var CSS = [
    ".opay-overlay{position:fixed;inset:0;background:rgba(4,5,8,.72);backdrop-filter:blur(3px);z-index:2147483000;display:flex;align-items:center;justify-content:center;padding:16px;font-family:inherit}",
    ".opay-modal{background:#12141B;border:1px solid rgba(255,255,255,.08);border-radius:14px;max-width:420px;width:100%;padding:24px;color:#ECEEF4;position:relative;box-shadow:0 24px 64px rgba(0,0,0,.5)}",
    ".opay-modal h3{margin:0 0 4px;font-size:19px;letter-spacing:-.01em}",
    ".opay-modal .opay-sub{color:#98A0B3;font-size:13px;margin-bottom:18px}",
    ".opay-row{margin-bottom:14px}",
    ".opay-row label{display:block;font-size:12px;color:#98A0B3;margin-bottom:5px;text-transform:uppercase;letter-spacing:.04em}",
    ".opay-amount{font-size:28px;font-weight:700;color:#E8613C;letter-spacing:-.01em}",
    ".opay-addr-box{display:flex;gap:8px;align-items:stretch}",
    ".opay-addr{flex:1;min-width:0;background:#0A0B0F;border:1px solid rgba(255,255,255,.08);border-radius:8px;padding:9px 11px;font-family:ui-monospace,Consolas,monospace;font-size:12px;color:#ECEEF4;overflow:hidden;text-overflow:ellipsis;white-space:nowrap}",
    ".opay-btn{background:#E8613C;color:#140803;border:0;border-radius:8px;padding:9px 16px;font-weight:600;font-size:13.5px;cursor:pointer;white-space:nowrap}",
    ".opay-btn:hover{background:#f4744f}",
    ".opay-btn:disabled{opacity:.55;cursor:default}",
    ".opay-btn-ghost{background:none;border:1px solid rgba(255,255,255,.14);color:#ECEEF4}",
    ".opay-btn-ghost:hover{border-color:rgba(255,255,255,.3);background:none}",
    ".opay-input{width:100%;box-sizing:border-box;background:#0A0B0F;border:1px solid rgba(255,255,255,.08);border-radius:8px;padding:9px 11px;color:#ECEEF4;font-family:ui-monospace,Consolas,monospace;font-size:12.5px}",
    ".opay-input:focus{outline:none;border-color:#E8613C}",
    ".opay-status{margin-top:14px;font-size:13.5px;line-height:1.45}",
    ".opay-status.ok{color:#4ade80}",
    ".opay-status.warn{color:#facc15}",
    ".opay-status.err{color:#f87171}",
    ".opay-status a{color:#E8613C}",
    ".opay-close{position:absolute;top:10px;right:12px;background:none;border:0;color:#98A0B3;font-size:22px;cursor:pointer;line-height:1;padding:4px}",
    ".opay-close:hover{color:#ECEEF4}",
    ".opay-foot{margin-top:18px;display:flex;gap:10px;flex-wrap:wrap}"
  ];
  var styleInjected = false;
  function injectStyle() {
    if (styleInjected) return;
    var s = document.createElement("style");
    s.textContent = CSS.join("\n");
    document.head.appendChild(s);
    styleInjected = true;
  }

  function el(tag, cls, text) {
    var n = document.createElement(tag);
    if (cls) n.className = cls;
    if (text != null) n.textContent = text;
    return n;
  }

  function copyText(txt, btn) {
    function done() {
      var old = btn.textContent;
      btn.textContent = t("copied");
      setTimeout(function () { btn.textContent = old; }, 1400);
    }
    if (navigator.clipboard && navigator.clipboard.writeText) {
      navigator.clipboard.writeText(txt).then(done, function () { fallback(); });
    } else { fallback(); }
    function fallback() {
      var ta = document.createElement("textarea");
      ta.value = txt; ta.style.position = "fixed"; ta.style.opacity = "0";
      document.body.appendChild(ta); ta.select();
      try { document.execCommand("copy"); done(); } catch (e) {}
      document.body.removeChild(ta);
    }
  }

  function setStatus(box, cls, text, href, hrefText) {
    box.className = "opay-status " + (cls || "");
    box.textContent = "";
    box.appendChild(document.createTextNode(text));
    if (href) {
      box.appendChild(document.createTextNode(" · "));
      var a = el("a", null, hrefText);
      a.href = href; a.target = "_blank"; a.rel = "noopener";
      box.appendChild(a);
    }
  }

  function open(opts) {
    opts = opts || {};
    injectStyle();

    var overlay = el("div", "opay-overlay");
    var modal = el("div", "opay-modal");
    modal.setAttribute("role", "dialog");
    modal.setAttribute("aria-modal", "true");

    var close = el("button", "opay-close", "×");
    close.setAttribute("aria-label", t("close"));
    modal.appendChild(close);

    modal.appendChild(el("h3", null, t("title")));
    modal.appendChild(el("div", "opay-sub", "Obsidian Network · " + CFG.ticker));

    if (opts.merchant) {
      var mrow = el("div", "opay-row");
      mrow.appendChild(el("label", null, t("merchant")));
      mrow.appendChild(el("div", null, String(opts.merchant)));
      modal.appendChild(mrow);
    }

    var arow = el("div", "opay-row");
    arow.appendChild(el("label", null, t("amount")));
    var amt = opts.amount;
    var amtStr;
    if (typeof amt === "number" && isFinite(amt)) {
      amtStr = amt.toFixed(2) + " " + CFG.ticker;
    } else if (amt != null && String(amt).length) {
      amtStr = String(amt) + " " + CFG.ticker;
    } else {
      amtStr = "—";
    }
    arow.appendChild(el("div", "opay-amount", amtStr));
    modal.appendChild(arow);

    if (opts.address) {
      var brow = el("div", "opay-row");
      brow.appendChild(el("label", null, t("address")));
      var box = el("div", "opay-addr-box");
      var addr = el("div", "opay-addr", String(opts.address));
      addr.title = String(opts.address);
      var copyBtn = el("button", "opay-btn opay-btn-ghost", t("copy"));
      copyBtn.type = "button";
      copyBtn.addEventListener("click", function () { copyText(String(opts.address), copyBtn); });
      box.appendChild(addr); box.appendChild(copyBtn);
      brow.appendChild(box);
      modal.appendChild(brow);
    }

    var trow = el("div", "opay-row");
    trow.appendChild(el("label", null, t("txidLabel")));
    var inputRow = el("div", "opay-addr-box");
    var input = el("input", "opay-input");
    input.type = "text";
    input.placeholder = t("txidPh");
    input.spellcheck = false;
    input.autocomplete = "off";
    var checkBtn = el("button", "opay-btn", t("check"));
    checkBtn.type = "button";
    inputRow.appendChild(input); inputRow.appendChild(checkBtn);
    trow.appendChild(inputRow);
    modal.appendChild(trow);

    var status = el("div", "opay-status");
    modal.appendChild(status);

    var foot = el("div", "opay-foot");
    var expLink = el("a", "opay-btn opay-btn-ghost", t("inExplorer"));
    expLink.href = CFG.explorer; expLink.target = "_blank"; expLink.rel = "noopener";
    foot.appendChild(expLink);
    var closeBtn = el("button", "opay-btn opay-btn-ghost", t("close"));
    closeBtn.type = "button";
    foot.appendChild(closeBtn);
    modal.appendChild(foot);

    overlay.appendChild(modal);
    document.body.appendChild(overlay);
    input.focus();

    function doClose() {
      document.removeEventListener("keydown", onKey);
      if (overlay.parentNode) overlay.parentNode.removeChild(overlay);
    }
    function onKey(e) { if (e.key === "Escape") doClose(); }
    document.addEventListener("keydown", onKey);
    close.addEventListener("click", doClose);
    closeBtn.addEventListener("click", doClose);
    overlay.addEventListener("click", function (e) { if (e.target === overlay) doClose(); });

    function runCheck() {
      var txid = input.value.trim();
      if (!txid) { input.focus(); return; }
      checkBtn.disabled = true;
      setStatus(status, "", t("checking"));
      check(txid).then(function (r) {
        if (r.status === "confirmed") {
          setStatus(status, "ok", t("confirmed"), CFG.explorer + "#/tx/" + txid, t("inExplorer"));
        } else if (r.status === "pending") {
          setStatus(status, "warn", t("pending"));
        } else if (r.status === "invalid") {
          setStatus(status, "err", t("notFoundHint"));
        } else {
          setStatus(status, "err", t("notFound") + ". " + t("notFoundHint"));
        }
      }).catch(function () {
        setStatus(status, "err", t("errNet"));
      }).then(function () { checkBtn.disabled = false; });
    }

    checkBtn.addEventListener("click", runCheck);
    input.addEventListener("keydown", function (e) { if (e.key === "Enter") runCheck(); });

    if (opts.txid) {
      input.value = String(opts.txid);
      runCheck();
    }
  }

  /* ── авто-инициализация [data-obsidian-pay] ─────────── */

  function bindEl(node) {
    if (node.__obsidianPayBound) return;
    node.__obsidianPayBound = true;
    if (!node.textContent || !node.textContent.trim()) {
      node.textContent = t("btn");
    }
    node.addEventListener("click", function (e) {
      e.preventDefault();
      open({
        address: node.getAttribute("data-address") || "",
        amount: node.getAttribute("data-amount") || "",
        merchant: node.getAttribute("data-merchant") || "",
        txid: node.getAttribute("data-txid") || ""
      });
    });
  }

  function initAll(root) {
    var nodes = (root || document).querySelectorAll("[data-obsidian-pay]");
    for (var i = 0; i < nodes.length; i++) bindEl(nodes[i]);
  }

  if (document.readyState === "loading") {
    document.addEventListener("DOMContentLoaded", function () { initAll(); });
  } else {
    initAll();
  }

  window.ObsidianPay = {
    version: "1.0.0",
    config: function (c) { for (var k in c) { if (CFG.hasOwnProperty(k)) CFG[k] = c[k]; } },
    pay: open,
    check: check,
    init: initAll,
    t: t
  };
})();