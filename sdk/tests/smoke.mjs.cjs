// Smoke-тест JS SDK в Node: mock fetch, проверка RPC-потока и webhook-подписи.
const crypto = require("crypto");
const path = require("path");
const { create } = require(path.join("D:", "newcoin", "site", "sdk", "js", "obsidian-sdk.js"));

let rpcId = 0;
async function mockFetch(url, opts) {
  const body = JSON.parse(opts.body || "{}");
  rpcId++;
  // JSON-RPC
  if (url.endsWith("/")) {
    if (body.method === "get_balance") return { ok: true, text: async () => JSON.stringify({ jsonrpc: "2.0", id: body.id, result: { balance: 4200 } }) };
    if (body.method === "send") return { ok: true, text: async () => JSON.stringify({ jsonrpc: "2.0", id: body.id, result: { txid: "ab".repeat(32), amount: body.params.amount, fee: body.params.fee || 0 } }) };
    if (body.method === "get_info") return { ok: true, text: async () => JSON.stringify({ jsonrpc: "2.0", id: body.id, result: { head: { height: 123 }, utxo_count: 7 } }) };
    if (body.method === "boom") return { ok: true, text: async () => JSON.stringify({ jsonrpc: "2.0", id: body.id, error: { code: -32000, message: "внутренняя" } }) };
    return { ok: true, text: async () => JSON.stringify({ jsonrpc: "2.0", id: body.id, result: null }) };
  }
  // REST инвойс
  if (url.includes("/invoice")) {
    return { ok: true, text: async () => JSON.stringify({ id: "inv_" + "cd".repeat(12), state: "pending", address: "ef".repeat(64), amount_atoms: 1000, view_key: "11".repeat(32), spend_key: "22".repeat(32), check_url: "/invoice/x" }) };
  }
  return { ok: false, text: async () => "not found" };
}

(async () => {
  const client = create({ baseUrl: "https://gw.example/", apiKey: "k", fetchImpl: mockFetch });
  const info = await client.getInfo();
  if (info.head.height !== 123) throw new Error("getInfo");
  const bal = await client.getBalance("00".repeat(64));
  if (bal !== 4200) throw new Error("getBalance");
  const tx = await client.send("00".repeat(64), "11".repeat(64), 500, 10);
  if (tx.txid.length !== 64) throw new Error("send");
  const inv = await client.createInvoice({ amountAtoms: 1000, label: "shop-1" });
  if (!inv.id.startsWith("inv_")) throw new Error("createInvoice");
  // RPC error должен стать исключением
  let threw = false;
  try { await client.call("boom"); } catch (e) { threw = true; if (e.code !== "rpc") throw new Error("code=" + e.code); }
  if (!threw) throw new Error("rpc error not thrown");

  // Webhook: подпись по образцу шлюза (sha256=<hex>)
  const secret = "topsecret";
  const body = JSON.stringify({ event: "invoice_paid", invoice: inv.id, state: "paid" });
  const sig = "sha256=" + crypto.createHmac("sha256", secret).update(body).digest("hex");
  const mod = require(path.join("D:", "newcoin", "site", "sdk", "js", "obsidian-sdk.js"));
  const good = await mod.verifyWebhook({ body, signature: sig, secret });
  const bad = await mod.verifyWebhook({ body: body + "x", signature: sig, secret });
  const badPrefix = await mod.verifyWebhook({ body, signature: sig.slice(7), secret });
  if (!good) throw new Error("verifyWebhook good=false");
  if (bad) throw new Error("verifyWebhook bad=true");
  if (!badPrefix) throw new Error("verifyWebhook без префикса должен проходить");
  console.log("SDK SMOKE OK");
})().catch((e) => { console.error("SDK SMOKE FAIL:", e); process.exit(1); });