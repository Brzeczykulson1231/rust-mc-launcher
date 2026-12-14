// Atrapa usług Mojang do testów (bez internetu i prawdziwych kont):
//   POST /player/certificates   → para kluczy gracza z certyfikatem podpisanym „kluczem Mojang” atrapy
//   GET  /test/mojang-key       → klucz publiczny atrapy (base64 SPKI) – dla serwera Burg w testach
//   POST /session/minecraft/join, GET /session/minecraft/hasJoined – jak sessionserver
// Uruchom: node mock-session.mjs <port>
import http from "node:http";
import crypto from "node:crypto";

export const mojang = crypto.generateKeyPairSync("rsa", { modulusLength: 2048 });
export const mojangKeyB64 = mojang.publicKey.export({ type: "spki", format: "der" }).toString("base64");

/** Certyfikat jak z api.minecraftservices.com/player/certificates dla gracza o danym UUID. */
export function makeCertificate(uuid, signer = mojang.privateKey) {
  const player = crypto.generateKeyPairSync("rsa", { modulusLength: 2048 });
  const pub = player.publicKey.export({ type: "spki", format: "der" });
  const expiresAt = Date.now() + 48 * 3600e3;
  const u = uuid.replace(/-/g, "");
  const payload = Buffer.alloc(24 + pub.length);
  payload.writeBigUInt64BE(BigInt("0x" + u.slice(0, 16)), 0);
  payload.writeBigUInt64BE(BigInt("0x" + u.slice(16)), 8);
  payload.writeBigUInt64BE(BigInt(expiresAt), 16);
  pub.copy(payload, 24);
  const keySignature = crypto.sign("sha1", payload, signer);
  return { player, pub, expiresAt, keySignature };
}

const pem = (label, der) =>
  `-----BEGIN ${label}-----\n${der.toString("base64").match(/.{1,64}/g).join("\n")}\n-----END ${label}-----\n`;

export function startMockSession(port = 0) {
  const joins = new Map(); // serverId -> profile uuid
  const server = http.createServer(async (req, res) => {
    const url = new URL(req.url, "http://x");
    let body = "";
    for await (const c of req) body += c;
    if (req.method === "GET" && url.pathname === "/publickeys") {
      // Serwer Minecrafta w teście sprawdza certyfikaty graczy tym kluczem.
      res.writeHead(200, { "Content-Type": "application/json" }).end(
        JSON.stringify({ profilePropertyKeys: [], playerCertificateKeys: [{ publicKey: mojangKeyB64 }] }),
      );
      return;
    }
    if (req.method === "GET" && url.pathname === "/test/mojang-key") {
      res.writeHead(200, { "Content-Type": "text/plain" }).end(mojangKeyB64);
      return;
    }
    if (req.method === "POST" && url.pathname === "/player/certificates") {
      // Prawdziwe usługi znają UUID z tokena; atrapa bierze go z nagłówka testu albo z tokena „uuid:<uuid>”.
      const auth = String(req.headers.authorization || "");
      const uuid = (auth.match(/[0-9a-f]{32}|[0-9a-f-]{36}/i) || [""])[0];
      if (!uuid) {
        res.writeHead(401).end();
        return;
      }
      const c = makeCertificate(uuid);
      const priv = c.player.privateKey.export({ type: "pkcs8", format: "der" });
      const now = Date.now();
      console.log(`[mock-mojang] certyfikat dla ${uuid}`);
      res.writeHead(200, { "Content-Type": "application/json" }).end(
        JSON.stringify({
          keyPair: { privateKey: pem("RSA PRIVATE KEY", priv), publicKey: pem("RSA PUBLIC KEY", c.pub) },
          publicKeySignature: c.keySignature.toString("base64"),
          publicKeySignatureV2: c.keySignature.toString("base64"),
          expiresAt: new Date(c.expiresAt).toISOString(),
          refreshedAfter: new Date(now + 24 * 3600e3).toISOString(),
        }),
      );
      return;
    }
    if (req.method === "POST" && url.pathname === "/session/minecraft/join") {
      const j = JSON.parse(body || "{}");
      joins.set(String(j.serverId), String(j.selectedProfile).replace(/-/g, ""));
      res.writeHead(204).end();
      return;
    }
    if (req.method === "GET" && url.pathname === "/session/minecraft/hasJoined") {
      const id = joins.get(url.searchParams.get("serverId") || "");
      if (!id) {
        res.writeHead(204).end();
        return;
      }
      res.writeHead(200, { "Content-Type": "application/json" })
        .end(JSON.stringify({ id, name: url.searchParams.get("username"), properties: [] }));
      return;
    }
    console.log(`[mock-mojang] ${req.method} ${url.pathname} → 404`);
    res.writeHead(404).end();
  });
  return new Promise((resolve) => server.listen(port, "127.0.0.1", () => resolve(server)));
}

if (import.meta.url === `file://${process.argv[1]}`) {
  const s = await startMockSession(Number(process.argv[2] || 0));
  console.log(`[mock-mojang] nasłuchuje na ${s.address().port}`);
}
