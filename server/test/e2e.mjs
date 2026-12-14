// Test end-to-end serwera Burg: prawdziwy runtime Workers (wrangler dev --local, D1 w SQLite)
// + atrapa serwera sesji Mojang. Uruchom: npm test
import { spawn, execFileSync } from "node:child_process";
import assert from "node:assert/strict";
import { rmSync } from "node:fs";
import { startMockSession } from "./mock-session.mjs";

const PORT = 8799;
const base = `http://127.0.0.1:${PORT}`;
const mock = await startMockSession(0);
const session = `http://127.0.0.1:${mock.address().port}`;

rmSync(".wrangler/state", { recursive: true, force: true });
execFileSync("npx", ["wrangler", "d1", "migrations", "apply", "DB", "--local"], { stdio: "inherit" });
const dev = spawn("npx", ["wrangler", "dev", "--local", "--port", String(PORT), "--ip", "127.0.0.1",
  "--var", `SESSION_SERVER:${session}`], { stdio: ["ignore", "pipe", "pipe"] });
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
// Tak jak klient gry: authlib woła /session/minecraft/join.
const join = (profile, serverId) =>
  fetch(session + "/session/minecraft/join", {
    method: "POST",
    body: JSON.stringify({ accessToken: "x", selectedProfile: profile, serverId }),
  });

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
  let sid;
  await t("challenge daje losowy serverId", async () => {
    const a = await (await fetch(base + "/v1/challenge")).json();
    const b = await (await fetch(base + "/v1/challenge")).json();
    assert.match(a.serverId, /^[0-9a-f]{40}$/);
    assert.notEqual(a.serverId, b.serverId);
    sid = a.serverId;
  });
  await t("hello bez logowania w Mojang → 403", async () => {
    const r = await post("/v1/hello", { name: "Alicja", serverId: sid });
    assert.equal(r.status, 403);
  });
  await t("zły nick → 400", async () => {
    assert.equal((await post("/v1/hello", { name: "zły nick!", serverId: sid })).status, 400);
    assert.equal((await post("/v1/hello", { name: "Alicja", serverId: "../x" })).status, 400);
  });
  await t("lookup przed zgłoszeniem jest pusty", async () => {
    const j = await (await post("/v1/lookup", { ids: [dashedA, B] })).json();
    assert.deepEqual(j.burg, []);
  });
  await t("hello po logowaniu → zapisany", async () => {
    await join(dashedA, sid);
    const r = await post("/v1/hello", { name: "Alicja", serverId: sid });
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
    const s2 = (await (await fetch(base + "/v1/challenge")).json()).serverId;
    await join(A, s2);
    assert.equal((await post("/v1/hello", { name: "Alicja2", serverId: s2 })).status, 200);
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
  dev.kill("SIGTERM");
  mock.close();
}
if (failed) {
  console.log(`\n${failed} test(ów) nie przeszło. Log wranglera:\n${devLog.slice(-3000)}`);
  process.exit(1);
}
console.log("\nWszystkie testy serwera przeszły.");
process.exit(0);
