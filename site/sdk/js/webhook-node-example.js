// Пример приёма webhook-уведомлений Obsidian на Node.js (Express).
//
// 1. При создании инвойса сохраните callback_secret (он возвращается ОДИН раз).
// 2. Примите POST на ваш callback_url, проверьте подпись и обработайте событие.
//
// Запуск: npm i express raw-body && node webhook-node-example.js

const express = require("express");
const crypto = require("crypto");

const app = express();
// ВАЖНО: raw-тело нужно для проверки подписи — парсите JSON ПОСЛЕ проверки.
app.use("/hook", express.raw({ type: "application/json" }));

// Секреты: по одному на каждый подписанный вебхук.
const SECRET = process.env.OBSIDIAN_WEBHOOK_SECRET || "change-me";

function timingSafeEqual(a, b) {
  const ba = Buffer.from(a, "utf8");
  const bb = Buffer.from(b, "utf8");
  if (ba.length !== bb.length) return false;
  return crypto.timingSafeEqual(ba, bb);
}

function verify(req) {
  const header = req.get("X-Obsidian-Signature") || "";
  const sig = header.startsWith("sha256=") ? header.slice(7) : header;
  if (!/^[0-9a-f]{64}$/i.test(sig)) return false;
  const expected = crypto.createHmac("sha256", SECRET).update(req.body).digest("hex");
  return timingSafeEqual(sig.toLowerCase(), expected);
}

app.post("/hook", (req, res) => {
  if (!verify(req)) {
    console.warn("[hook] невалидная подпись, отклонено");
    return res.status(401).send("bad signature");
  }
  // Защита от replay: заголовок X-Obsidian-Timestamp (unix), допуск 5 минут.
  const ts = Number(req.get("X-Obsidian-Timestamp") || "0");
  if (!ts || Math.abs(Date.now() / 1000 - ts) > 300) {
    return res.status(400).send("stale timestamp");
  }
  const event = req.get("X-Obsidian-Event") || "";
  let payload;
  try { payload = JSON.parse(req.body.toString("utf8")); }
  catch { return res.status(400).send("bad json"); }

  switch (event) {
    case "invoice_paid":
      // TODO: отметить заказ оплаченным (payload.invoice, payload.state === "paid").
      console.log("[hook] инвойс оплачен:", payload);
      break;
    case "tx_confirmed":
      console.log("[hook] транзакция подтверждена:", payload);
      break;
    case "new_block":
      console.log("[hook] новый блок:", payload);
      break;
    default:
      console.log("[hook] неизвестное событие:", event);
  }
  res.status(200).send("ok"); // 2xx = доставлено; иначе шлюз повторит (3 попытки, 2с/10с)
});

app.listen(8081, () => console.log("webhook-приёмник на :8081/hook"));