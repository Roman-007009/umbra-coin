//
//

const express = require("express");
const crypto = require("crypto");

const app = express();
app.use("/hook", express.raw({ type: "application/json" }));

const SECRET = process.env.UMBRA_WEBHOOK_SECRET || "change-me";

function timingSafeEqual(a, b) {
  const ba = Buffer.from(a, "utf8");
  const bb = Buffer.from(b, "utf8");
  if (ba.length !== bb.length) return false;
  return crypto.timingSafeEqual(ba, bb);
}

function verify(req) {
  const header = req.get("X-UmbraCoin-Signature") || "";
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
  const ts = Number(req.get("X-UmbraCoin-Timestamp") || "0");
  if (!ts || Math.abs(Date.now() / 1000 - ts) > 300) {
    return res.status(400).send("stale timestamp");
  }
  const event = req.get("X-UmbraCoin-Event") || "";
  let payload;
  try { payload = JSON.parse(req.body.toString("utf8")); }
  catch { return res.status(400).send("bad json"); }

  switch (event) {
    case "invoice_paid":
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
  res.status(200).send("ok");
});

app.listen(8081, () => console.log("webhook-приёмник на :8081/hook"));