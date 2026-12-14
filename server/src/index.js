// Serwer Burg Client – kto gra na Burg Client, żeby mod Burg Badge mógł
// pokazać burgera przy nicku innych graczy.
//
//   GET  /                → informacja o serwerze
//   GET  /v1/challenge    → {"serverId": "..."}           (losowy identyfikator)
//   POST /v1/hello        {"name", "serverId"}           → zapisuje gracza,
//        jeśli Mojang potwierdzi (hasJoined), że to naprawdę on
//   POST /v1/lookup       {"ids": [uuid, ...]}           → {"burg": [uuid, ...]}
//
// Gracz liczy się jako użytkownik Burg Client przez ACTIVE_DAYS od ostatniego zgłoszenia.

const ACTIVE_DAYS = 30;
const MAX_IDS = 250;
const SQL_CHUNK = 90; // D1 pozwala na maks. 100 parametrów w zapytaniu
const NAME_RE = /^[A-Za-z0-9_]{1,16}$/;
const SERVER_ID_RE = /^[0-9a-f]{8,40}$/;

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
  const body = await readJson(request);
  const name = typeof body.name === "string" ? body.name : "";
  const serverId = typeof body.serverId === "string" ? body.serverId.toLowerCase() : "";
  if (!NAME_RE.test(name) || !SERVER_ID_RE.test(serverId)) {
    return json({ error: "Zły nick albo serverId" }, 400);
  }
  // Mojang potwierdza, że klient tego gracza naprawdę zalogował się z tym serverId.
  const session = (env.SESSION_SERVER || "https://sessionserver.mojang.com").replace(/\/+$/, "");
  const check = await fetch(
    `${session}/session/minecraft/hasJoined?username=${encodeURIComponent(name)}&serverId=${encodeURIComponent(serverId)}`,
    { headers: { "User-Agent": "BurgBadgeServer/1" } },
  );
  if (check.status !== 200) {
    // 204 = Mojang nie zna takiego logowania; inny kod = problem po stronie Mojang (np. limit).
    return json({ error: "Mojang nie potwierdził logowania", mojang: check.status }, check.status === 204 ? 403 : 502);
  }
  const profile = await check.json();
  const uuid = normalizeUuid(profile.id);
  if (!uuid) {
    return json({ error: "Zła odpowiedź Mojang" }, 502);
  }
  const now = Math.floor(Date.now() / 1000);
  await env.DB.prepare(
    "INSERT INTO users (uuid, name, last_seen) VALUES (?1, ?2, ?3) " +
      "ON CONFLICT(uuid) DO UPDATE SET name = excluded.name, last_seen = excluded.last_seen",
  )
    .bind(uuid, String(profile.name || name), now)
    .run();
  return json({ ok: true, uuid: dashed(uuid) });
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
