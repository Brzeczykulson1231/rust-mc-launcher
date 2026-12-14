// Test end-to-end serwera Burg: prawdziwy runtime Workers (wrangler dev --local, D1 w SQLite)
// + atrapa serwera sesji Mojang. Uruchom: npm test
import { spawn, execFileSync } from "node:child_process";
import assert from "node:assert/strict";
import { rmSync } from "node:fs";
import crypto from "node:crypto";
import { startMockSession, makeCertificate, mojangKeyB64 } from "./mock-session.mjs";

const PORT = 8799;
const base = `http://127.0.0.1:${PORT}`;
const mock = await startMockSession(0);
const session = `http://127.0.0.1:${mock.address().port}`;

rmSync(".wrangler/state", { recursive: true, force: true });
execFileSync("npx", ["wrangler", "d1", "migrations", "apply", "DB", "--local"], { stdio: "inherit" });
const dev = spawn("npx", ["wrangler", "dev", "--local", "--port", String(PORT), "--ip", "127.0.0.1",
  "--var", `MOJANG_KEYS:${mojangKeyB64}`], { stdio: ["ignore", "pipe", "pipe"], detached: true });
// Cała grupa procesów (npx → wrangler → workerd), żeby nic nie zostało na porcie.
const stopDev = () => {
  try {
    process.kill(-dev.pid, "SIGTERM");
  } catch {}
};
process.on("exit", stopDev);
let devLog = "";
dev.stdout.on("data", (d) => (devLog += d));
dev.stderr.on("data", (d) => (devLog += d));

async function waitReady() {
  for (let i = 0; i < 120; i++) {
    try {
      const r = await fetch(base + "/");
      if (r.ok) return;
    } catch {}
    await new Promise((r) => setTimeout(r, 500));
  }
  throw new Error("wrangler dev nie wystartował:\n" + devLog);
}

const post = (path, body) =>
  fetch(base + path, { method: "POST", headers: { "Content-Type": "application/json" }, body: JSON.stringify(body) });
// Tak jak mod: certyfikat z usług Mojang + podpis „burgbadge:<uuid>:<ts>” kluczem gracza.
function helloBody(uuid, name, { cert = makeCertificate(uuid), ts = Date.now(), signUuid = uuid } = {}) {
  const d = signUuid.replace(/-/g, "");
  const dashedId = `${d.slice(0, 8)}-${d.slice(8, 12)}-${d.slice(12, 16)}-${d.slice(16, 20)}-${d.slice(20)}`;
  const signature = crypto.sign("sha256", Buffer.from(`burgbadge:${dashedId}:${ts}`), cert.player.privateKey);
  return {
    uuid, name, ts,
    signature: signature.toString("base64"),
    publicKey: cert.pub.toString("base64"),
    expiresAt: cert.expiresAt,
    keySignature: cert.keySignature.toString("base64"),
  };
}

const A = "0123456789abcdef0123456789abcdef";
const B = "fedcba9876543210fedcba9876543210";
const dashedA = "01234567-89ab-cdef-0123-456789abcdef";
let failed = 0;
async function t(name, fn) {
  try {
    await fn();
    console.log(`ok   ${name}`);
  } catch (e) {
    failed++;
    console.log(`FAIL ${name}\n     ${e.stack || e}`);
  }
}

try {
  await waitReady();
  await t("strona główna", async () => {
    const j = await (await fetch(base + "/")).json();
    assert.equal(j.ok, true);
  });
  await t("challenge nadal odpowiada (starsze wersje moda)", async () => {
    const a = await (await fetch(base + "/v1/challenge")).json();
    assert.match(a.serverId, /^[0-9a-f]{40}$/);
  });
  await t("zły nick / brak pól → 400", async () => {
    assert.equal((await post("/v1/hello", { ...helloBody(A, "Alicja"), name: "zły nick!" })).status, 400);
    assert.equal((await post("/v1/hello", { name: "Alicja" })).status, 400);
  });
  await t("lookup przed zgłoszeniem jest pusty", async () => {
    const j = await (await post("/v1/lookup", { ids: [dashedA, B] })).json();
    assert.deepEqual(j.burg, [], JSON.stringify(j));
  });
  await t("certyfikat podpisany nie przez Mojang → 403", async () => {
    const fake = crypto.generateKeyPairSync("rsa", { modulusLength: 2048 }).privateKey;
    const r = await post("/v1/hello", helloBody(A, "Alicja", { cert: makeCertificate(A, fake) }));
    assert.equal(r.status, 403);
  });
  await t("cudzy certyfikat (inny UUID) → 403", async () => {
    const r = await post("/v1/hello", helloBody(A, "Alicja", { cert: makeCertificate(B) }));
    assert.equal(r.status, 403);
  });
  await t("podpis innej wiadomości → 403", async () => {
    const r = await post("/v1/hello", helloBody(A, "Alicja", { signUuid: B }));
    assert.equal(r.status, 403);
  });
  await t("stary znacznik czasu → 400", async () => {
    const r = await post("/v1/hello", helloBody(A, "Alicja", { ts: Date.now() - 10 * 60 * 1000 }));
    assert.equal(r.status, 400);
  });
  await t("prawdziwy certyfikat → zapisany", async () => {
    const r = await post("/v1/hello", helloBody(dashedA, "Alicja"));
    assert.equal(r.status, 200, await r.clone().text());
    assert.equal((await r.json()).uuid, dashedA);
  });
  await t("lookup znajduje gracza (z myślnikami i bez)", async () => {
    const j = await (await post("/v1/lookup", { ids: [A, B, "śmieci", 5] })).json();
    assert.deepEqual(j.burg, [dashedA]);
    const k = await (await post("/v1/lookup", { ids: [dashedA.toUpperCase()] })).json();
    assert.deepEqual(k.burg, [dashedA]);
  });
  await t("ponowne hello aktualizuje, bez duplikatów", async () => {
    assert.equal((await post("/v1/hello", helloBody(A, "Alicja2"))).status, 200);
    const j = await (await post("/v1/lookup", { ids: [A, A, dashedA] })).json();
    assert.deepEqual(j.burg, [dashedA]);
  });
  await t("lookup dla 250 graczy (kilka zapytań SQL)", async () => {
    const many = Array.from({ length: 300 }, (_, i) => i.toString(16).padStart(32, "0"));
    many[200] = A; // w trzeciej paczce
    const j = await (await post("/v1/lookup", { ids: many })).json();
    assert.deepEqual(j.burg, [dashedA]);
  });
  await t("brak listy → 400, nieznana ścieżka → 404", async () => {
    assert.equal((await post("/v1/lookup", {})).status, 400);
    assert.equal((await fetch(base + "/nie-ma")).status, 404);
  });
} finally {
  stopDev();
  mock.close();
}
if (failed) {
  console.log(`\n${failed} test(ów) nie przeszło. Log wranglera:\n${devLog.slice(-3000)}`);
  process.exit(1);
}
console.log("\nWszystkie testy serwera przeszły.");
process.exit(0);
