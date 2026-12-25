const http = require("http"), fs = require("fs"), path = require("path");
const root = "D:/newcoin/site";
const types = {".html":"text/html",".js":"text/javascript",".css":"text/css",".json":"application/json",".png":"image/png",".svg":"image/svg+xml",".ico":"image/x-icon",".md":"text/plain"};
const rootAbs = path.resolve(root);
http.createServer((req, res) => {
  let p = decodeURIComponent((req.url || "/").split("?")[0]);
  if (p.endsWith("/")) p += "index.html";
  const f = path.resolve(rootAbs, "." + path.posix.normalize(p));
  if (!f.startsWith(rootAbs) || !fs.existsSync(f) || fs.statSync(f).isDirectory()) {
    res.writeHead(404); res.end("404"); return;
  }
  res.writeHead(200, {"Content-Type": types[path.extname(f)] || "application/octet-stream"});
  fs.createReadStream(f).pipe(res);
}).listen(8791, "127.0.0.1", () => console.log("up on 8791"));
