import { readFileSync } from "node:fs";
const t = readFileSync("D:/newcoin/site/wallet/index.html", "utf8");
// Extract the two dict bodies between `const I18N = {` markers: ru = {...}, en = {...}
const ru = t.slice(t.indexOf("ru: {"), t.indexOf("en: {"));
const en = t.slice(t.indexOf("en: {"), t.indexOf("};", t.indexOf("en: {")));
const keys = (s) => [...s.matchAll(/^\s{4}([a-z_]+):/gm)].map((m) => m[1]).sort();
const rk = keys(ru), ek = keys(en);
const onlyRu = rk.filter((k) => !ek.includes(k));
const onlyEn = ek.filter((k) => !rk.includes(k));
console.log("ru keys:", rk.length, "en keys:", ek.length);
console.log("onlyRu:", onlyRu.length ? onlyRu : "none");
console.log("onlyEn:", onlyEn.length ? onlyEn : "none");
process.exit(onlyRu.length || onlyEn.length ? 1 : 0);