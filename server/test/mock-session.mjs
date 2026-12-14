// Atrapa serwera sesji Mojang do testów (bez internetu i prawdziwych kont).
//   POST /session/minecraft/join      {accessToken, selectedProfile, serverId}
//   GET  /session/minecraft/hasJoined?username=..&serverId=..  → {id, name} albo 204
// Nick do UUID: z pola selectedProfile przy join. Uruchom: node mock-session.mjs <port>
import http from "node:http";

export function startMockSession(port = 0) {
  const joins = new Map(); // serverId -> profile uuid
  const server = http.createServer(async (req, res) => {
    const url = new URL(req.url, "http://x");
    if (req.method === "POST" && url.pathname === "/session/minecraft/join") {
      let body = "";
      for await (const c of req) body += c;
      const j = JSON.parse(body || "{}");
      joins.set(String(j.serverId), String(j.selectedProfile).replace(/-/g, ""));
      console.log(`[mock-session] join ${j.selectedProfile} ${j.serverId}`);
      res.writeHead(204).end();
      return;
    }
    if (req.method === "GET" && url.pathname === "/session/minecraft/hasJoined") {
      const id = joins.get(url.searchParams.get("serverId") || "");
      const name = url.searchParams.get("username");
      console.log(`[mock-session] hasJoined ${name} -> ${id || "nie"}`);
      if (!id) {
        res.writeHead(204).end();
        return;
      }
      res.writeHead(200, { "Content-Type": "application/json" }).end(JSON.stringify({ id, name, properties: [] }));
      return;
    }
    res.writeHead(404).end();
  });
  return new Promise((resolve) => server.listen(port, "127.0.0.1", () => resolve(server)));
}

if (import.meta.url === `file://${process.argv[1]}`) {
  const s = await startMockSession(Number(process.argv[2] || 0));
  console.log(`[mock-session] nasłuchuje na ${s.address().port}`);
}
