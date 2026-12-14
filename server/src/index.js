// Serwer Burg Client – kto gra na Burg Client, żeby mod Burg Badge mógł
// pokazać burgera przy nicku innych graczy.
//
//   GET  /                → informacja o serwerze
//   POST /v1/hello        {uuid, name, ts, signature, publicKey, expiresAt, keySignature}
//        → zapisuje gracza, jeśli jego certyfikat jest podpisany przez Mojang,
//          a podpis „burgbadge:<uuid>:<ts>” zgadza się z kluczem z certyfikatu
//   POST /v1/lookup       {"ids": [uuid, ...]}           → {"burg": [uuid, ...]}
//
// Gracz liczy się jako użytkownik Burg Client przez ACTIVE_DAYS od ostatniego zgłoszenia.

const ACTIVE_DAYS = 30;
const MAX_IDS = 250;
const SQL_CHUNK = 90; // D1 pozwala na maks. 100 parametrów w zapytaniu
const NAME_RE = /^[A-Za-z0-9_]{1,16}$/;
const MAX_SKEW_MS = 5 * 60 * 1000;
// Klucze Mojang do certyfikatów graczy (https://api.minecraftservices.com/publickeys,
// pole playerCertificateKeys). Serwery Mojang odrzucają zapytania z Cloudflare,
// więc nie pytamy ich na żywo – certyfikat sprawdzamy lokalnie.
const MOJANG_KEYS = ["MIICIjANBgkqhkiG9w0BAQEFAAOCAg8AMIICCgKCAgEAylB4B6m5lz7jwrcFz6Fd/fnfUhcvlxsTSn5kIK/2aGG1C3kMy4VjhwlxF6BFUSnfxhNswPjh3ZitkBxEAFY25uzkJFRwHwVA9mdwjashXILtR6OqdLXXFVyUPIURLOSWqGNBtb08EN5fMnG8iFLgEJIBMxs9BvF3s3/FhuHyPKiVTZmXY0WY4ZyYqvoKR+XjaTRPPvBsDa4WI2u1zxXMeHlodT3lnCzVvyOYBLXL6CJgByuOxccJ8hnXfF9yY4F0aeL080Jz/3+EBNG8RO4ByhtBf4Ny8NQ6stWsjfeUIvH7bU/4zCYcYOq4WrInXHqS8qruDmIl7P5XXGcabuzQstPf/h2CRAUpP/PlHXcMlvewjmGU6MfDK+lifScNYwjPxRo4nKTGFZf/0aqHCh/EAsQyLKrOIYRE0lDG3bzBh8ogIMLAugsAfBb6M3mqCqKaTMAf/VAjh5FFJnjS+7bE+bZEV0qwax1CEoPPJL1fIQjOS8zj086gjpGRCtSy9+bTPTfTR/SJ+VUB5G2IeCItkNHpJX2ygojFZ9n5Fnj7R9ZnOM+L8nyIjPu3aePvtcrXlyLhH/hvOfIOjPxOlqW+O5QwSFP4OEcyLAUgDdUgyW36Z5mB285uKW/ighzZsOTevVUG2QwDItObIV6i8RCxFbN2oDHyPaO5j1tTaBNyVt8CAwEAAQ==", "MIICIjANBgkqhkiG9w0BAQEFAAOCAg8AMIICCgKCAgEAt4t9NPuu7cktclnaH7eZj0omkLcJHeLz5MKsyJEntHZ0INtuBjSSul3Pp3pBeJN8k3ADdcdBLUN90bcAi7WsQqTx3Ft363q3W7TbM8j2iTEdp/0uVspoRt/DP1tkaWFs/w2WwUv9jbVoBUzfUc4pSTIxRwdjmqjZQfvjwKNDbOx3IhP2H0WXodbISejPi1wBZqNW4m1rnZAXp/EpUguxA8mobCa4vUCBkyFDyXdl69/wUSJHyCPmgcMJ364OlAhIqtwVPShBZObvrK/f0BYk6ShJD3N7TFDatSYsIIdcTKRknaIm91s+EsMrdB9U4Yw+ZJ/pyCB4S3vk8zfDCnb0DWIxYH3/EMzaxl77djmTmMzi/JDITup5z3jfWtRZmrAhU2/+W5IO5hEpo3/bCS9PXIY5xb41Lmp2ZO8dXKtyD66Chchy0W129n8vPl2GIruOdrxsjZAHnneyAb9jm0uaGaphwnEnuecX/qgHY6ZMtayvLLsPst8PO6R1vufMy8WqjK+j7LnC1krL7CPDg0NEhyQTmw5l+NCNjSlvB1juM9V4PARg0bYCOkGXm7ydRCjSSH8CJXZpwnd5cBB5WKAX3KPzutRgMi/LFwNSMZzFuUyXaYOZPpD259yqph1LmGqegEdDriACVU+dVEONFMm8eIuBofe7ljmsAFKW9BINwK0CAwEAAQ=="];

export default {
  async fetch(request, env) {
    try {
      return await route(request, env);
    } catch (e) {
      return json({ error: "Błąd serwera", detail: String(e && e.message ? e.message : e) }, 500);
    }
  },
};

async function route(request, env) {
  const url = new URL(request.url);
  const path = url.pathname.replace(/\/+$/, "") || "/";

  if (request.method === "GET" && path === "/") {
    return json({ name: "Burg Client – serwer Burg Badge", ok: true });
  }
  if (request.method === "GET" && path === "/v1/challenge") {
    return json({ serverId: randomHex(20) });
  }
  if (request.method === "POST" && path === "/v1/hello") {
    return hello(request, env);
  }
  if (request.method === "POST" && path === "/v1/lookup") {
    return lookup(request, env);
  }
  return json({ error: "Nie ma takiej strony" }, 404);
}

async function hello(request, env) {
  const b = await readJson(request);
  const uuid = normalizeUuid(b.uuid);
  const name = typeof b.name === "string" ? b.name : "";
  const ts = Number(b.ts);
  const expiresAt = Number(b.expiresAt);
  const now = Date.now();
  if (!uuid || !NAME_RE.test(name) || !Number.isSafeInteger(ts) || !Number.isSafeInteger(expiresAt)) {
    return json({ error: "Złe dane" }, 400);
  }
  if (Math.abs(now - ts) > MAX_SKEW_MS) {
    return json({ error: "Zły czas (sprawdź zegar komputera)" }, 400);
  }
  if (expiresAt < now) {
    return json({ error: "Certyfikat gracza wygasł" }, 403);
  }
  let publicKey, keySignature, signature;
  try {
    publicKey = b64(b.publicKey);
    keySignature = b64(b.keySignature);
    signature = b64(b.signature);
  } catch {
    return json({ error: "Złe dane" }, 400);
  }
  // 1) Certyfikat: Mojang podpisał (UUID, czas wygaśnięcia, klucz publiczny gracza).
  const payload = new Uint8Array(24 + publicKey.length);
  const view = new DataView(payload.buffer);
  view.setBigUint64(0, BigInt("0x" + uuid.slice(0, 16)));
  view.setBigUint64(8, BigInt("0x" + uuid.slice(16)));
  view.setBigUint64(16, BigInt(expiresAt));
  payload.set(publicKey, 24);
  let mojangOk = false;
  for (const k of mojangKeys(env)) {
    try {
      const key = await crypto.subtle.importKey("spki", b64(k), { name: "RSASSA-PKCS1-v1_5", hash: "SHA-1" }, false, ["verify"]);
      if (await crypto.subtle.verify("RSASSA-PKCS1-v1_5", key, keySignature, payload)) {
        mojangOk = true;
        break;
      }
    } catch {}
  }
  if (!mojangOk) {
    return json({ error: "Certyfikat nie jest podpisany przez Mojang" }, 403);
  }
  // 2) Gracz ma klucz prywatny z certyfikatu: podpisał wiadomość z bieżącym czasem.
  let playerOk = false;
  try {
    const pk = await crypto.subtle.importKey("spki", publicKey, { name: "RSASSA-PKCS1-v1_5", hash: "SHA-256" }, false, ["verify"]);
    const msg = new TextEncoder().encode(`burgbadge:${dashed(uuid)}:${ts}`);
    playerOk = await crypto.subtle.verify("RSASSA-PKCS1-v1_5", pk, signature, msg);
  } catch {}
  if (!playerOk) {
    return json({ error: "Zły podpis gracza" }, 403);
  }
  await env.DB.prepare(
    "INSERT INTO users (uuid, name, last_seen) VALUES (?1, ?2, ?3) " +
      "ON CONFLICT(uuid) DO UPDATE SET name = excluded.name, last_seen = excluded.last_seen",
  )
    .bind(uuid, name, Math.floor(now / 1000))
    .run();
  return json({ ok: true, uuid: dashed(uuid) });
}

function mojangKeys(env) {
  // Lista kluczy base64 oddzielonych przecinkami (albo tablica JSON).
  let k = env.MOJANG_KEYS;
  if (typeof k === "string") {
    try {
      k = k.trim().startsWith("[") ? JSON.parse(k) : k.split(",").map((x) => x.trim()).filter(Boolean);
    } catch {
      k = [];
    }
  }
  return Array.isArray(k) && k.length ? k.map(String) : MOJANG_KEYS;
}

function b64(s) {
  if (typeof s !== "string" || !s || s.length > 8192) throw new Error("base64");
  const bin = atob(s.replace(/\s+/g, ""));
  const out = new Uint8Array(bin.length);
  for (let i = 0; i < bin.length; i++) out[i] = bin.charCodeAt(i);
  return out;
}

async function lookup(request, env) {
  const body = await readJson(request);
  if (!Array.isArray(body.ids)) {
    return json({ error: "Brak listy ids" }, 400);
  }
  const ids = [...new Set(body.ids.map(normalizeUuid).filter(Boolean))].slice(0, MAX_IDS);
  const since = Math.floor(Date.now() / 1000) - ACTIVE_DAYS * 86400;
  const burg = [];
  for (let i = 0; i < ids.length; i += SQL_CHUNK) {
    const chunk = ids.slice(i, i + SQL_CHUNK);
    const marks = chunk.map((_, k) => `?${k + 2}`).join(",");
    const res = await env.DB.prepare(`SELECT uuid FROM users WHERE last_seen >= ?1 AND uuid IN (${marks})`)
      .bind(since, ...chunk)
      .all();
    for (const row of res.results || []) {
      burg.push(dashed(row.uuid));
    }
  }
  return json({ burg });
}

// ---------------------------------------------------------------- pomocnicze

async function readJson(request) {
  const text = await request.text();
  if (text.length > 64 * 1024) {
    throw new Error("Za duże zapytanie");
  }
  try {
    const v = JSON.parse(text || "{}");
    return v && typeof v === "object" ? v : {};
  } catch {
    return {};
  }
}

export function normalizeUuid(v) {
  if (typeof v !== "string") return null;
  const s = v.toLowerCase().replace(/-/g, "");
  return /^[0-9a-f]{32}$/.test(s) ? s : null;
}

export function dashed(u) {
  return `${u.slice(0, 8)}-${u.slice(8, 12)}-${u.slice(12, 16)}-${u.slice(16, 20)}-${u.slice(20)}`;
}

function randomHex(bytes) {
  const a = new Uint8Array(bytes);
  crypto.getRandomValues(a);
  return [...a].map((b) => b.toString(16).padStart(2, "0")).join("");
}

function json(data, status = 200) {
  return new Response(JSON.stringify(data), {
    status,
    headers: { "Content-Type": "application/json; charset=utf-8", "Cache-Control": "no-store" },
  });
}
