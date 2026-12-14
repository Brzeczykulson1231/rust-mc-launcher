package pl.burgclient.badge;

import java.net.URI;
import java.net.http.HttpClient;
import java.net.http.HttpRequest;
import java.net.http.HttpResponse;
import java.time.Duration;
import java.util.ArrayList;
import java.util.HashSet;
import java.util.List;
import java.util.Objects;
import java.util.Set;
import java.util.UUID;
import java.util.concurrent.CompletableFuture;
import java.util.concurrent.atomic.AtomicBoolean;

import com.google.gson.JsonArray;
import com.google.gson.JsonElement;
import com.google.gson.JsonObject;
import com.google.gson.JsonParser;
import com.mojang.authlib.exceptions.AuthenticationException;
import net.minecraft.client.Minecraft;
import net.minecraft.client.User;
import net.minecraft.client.multiplayer.ClientPacketListener;
import net.minecraft.client.multiplayer.PlayerInfo;

/**
 * Rozmowa z serwerem Burg Client.
 *
 * <ul>
 *   <li>{@code GET  /v1/challenge} → {@code {"serverId": "..."}}</li>
 *   <li>{@code POST /v1/hello {"name", "serverId"}} – serwer sprawdza w Mojang (hasJoined),
 *       że to naprawdę ten gracz, i zapisuje go jako użytkownika Burg Client.</li>
 *   <li>{@code POST /v1/lookup {"ids": [...]}} → {@code {"burg": [...]}}</li>
 * </ul>
 *
 * <p>Wszystko dzieje się w tle; błędy sieci tylko wyłączają burgery innych graczy.
 */
final class BadgeApi {
    /** Co ile ticków sprawdzamy listę graczy (5 s). */
    private static final int CHECK_EVERY_TICKS = 20 * 5;
    /** Pytamy serwer od razu, gdy pojawi się ktoś nowy, a poza tym co minutę. */
    private static final long LOOKUP_EVERY_MS = 60 * 1000L;
    private static final long HELLO_EVERY_MS = 10 * 60 * 1000L;
    private static final int MAX_IDS = 250;

    private final String base;
    private final HttpClient http =
            HttpClient.newBuilder().connectTimeout(Duration.ofSeconds(5)).build();
    private final AtomicBoolean busy = new AtomicBoolean();
    private int ticks = CHECK_EVERY_TICKS - 20;
    private volatile long nextHello;
    /** Dla którego konta było ostatnie zgłoszenie (np. po zalogowaniu w grze przez IAS konto się zmienia). */
    private volatile UUID helloUser;
    private Set<UUID> asked = Set.of();
    private long lastLookup;
    private boolean warned;

    private BadgeApi(String base) {
        this.base = base;
    }

    static BadgeApi fromSystemProperty() {
        String b = System.getProperty("burgbadge.api", "").trim();
        while (b.endsWith("/")) {
            b = b.substring(0, b.length() - 1);
        }
        if (!b.startsWith("http://") && !b.startsWith("https://")) {
            return null;
        }
        return new BadgeApi(b);
    }

    String base() {
        return base;
    }

    void refreshSoon() {
        ticks = CHECK_EVERY_TICKS - 20;
        asked = Set.of();
    }

    /** Wołane co tick na głównym wątku gry. */
    void tick(Minecraft mc) {
        if (++ticks < CHECK_EVERY_TICKS) {
            return;
        }
        ticks = 0;
        ClientPacketListener conn = mc.getConnection();
        if (conn == null || busy.get()) {
            return;
        }
        List<UUID> ids = new ArrayList<>();
        for (PlayerInfo info : conn.getOnlinePlayers()) {
            if (ids.size() >= MAX_IDS) {
                break;
            }
            UUID id = Compat.profileId(info);
            if (id != null) {
                ids.add(id);
            }
        }
        long now = System.currentTimeMillis();
        User user = mc.getUser();
        UUID userId = user == null ? null : user.getProfileId();
        // Nowe konto (np. zalogowanie w grze przez In-Game Account Switcher) – zgłaszamy od razu.
        boolean helloDue = userId != null && (now >= nextHello || !userId.equals(helloUser));
        boolean newcomers = !asked.containsAll(ids);
        if (!helloDue && !newcomers && now - lastLookup < LOOKUP_EVERY_MS) {
            return;
        }
        if (!busy.compareAndSet(false, true)) {
            return;
        }
        asked = new HashSet<>(ids);
        lastLookup = now;
        if (helloDue) {
            helloUser = userId;
        }
        CompletableFuture.runAsync(() -> {
            try {
                if (helloDue) {
                    hello(mc, user);
                }
                lookup(ids);
            } catch (Exception e) {
                if (!warned) {
                    warned = true;
                    BurgBadge.LOG.warn("[BurgBadge] Serwer Burg niedostępny: {}", e.toString());
                }
            } finally {
                busy.set(false);
            }
        });
    }

    /** Potwierdza w Mojang, że gramy na Burg Client (tylko prawdziwe konta Microsoft). */
    private void hello(Minecraft mc, User user) throws Exception {
        nextHello = System.currentTimeMillis() + HELLO_EVERY_MS;
        JsonObject ch = getJson("/v1/challenge");
        String serverId = ch.get("serverId").getAsString();
        try {
            Compat.joinServer(mc, user, serverId);
        } catch (AuthenticationException e) {
            // Konto bez logowania (np. offline) – inni nie zobaczą naszego burgera.
            BurgBadge.LOG.info(
                    "[BurgBadge] Konto {} bez logowania Mojang – inni gracze nie zobaczą burgera, dopóki się nie zalogujesz ({})",
                    user.getName(), e.getMessage());
            nextHello = System.currentTimeMillis() + 3 * HELLO_EVERY_MS;
            return;
        }
        JsonObject body = new JsonObject();
        body.addProperty("name", user.getName());
        body.addProperty("serverId", serverId);
        postJson("/v1/hello", body);
        BurgBadge.LOG.info("[BurgBadge] Zgłoszono gracza {} jako użytkownika Burg Client", user.getName());
    }

    private void lookup(List<UUID> ids) throws Exception {
        if (ids.isEmpty()) {
            return;
        }
        JsonObject body = new JsonObject();
        JsonArray arr = new JsonArray();
        ids.forEach(id -> arr.add(id.toString()));
        body.add("ids", arr);
        JsonObject res = postJson("/v1/lookup", body);
        List<UUID> burg = new ArrayList<>();
        if (res.has("burg")) {
            for (JsonElement e : res.getAsJsonArray("burg")) {
                UUID id = BurgBadge.parseUuid(e.getAsString());
                if (id != null) {
                    burg.add(id);
                }
            }
        }
        BurgBadge.update(ids, burg);
    }

    private JsonObject getJson(String path) throws Exception {
        HttpRequest req = HttpRequest.newBuilder(URI.create(base + path))
                .timeout(Duration.ofSeconds(10))
                .header("User-Agent", "BurgBadge/1")
                .GET()
                .build();
        return send(req);
    }

    private JsonObject postJson(String path, JsonObject body) throws Exception {
        HttpRequest req = HttpRequest.newBuilder(URI.create(base + path))
                .timeout(Duration.ofSeconds(10))
                .header("User-Agent", "BurgBadge/1")
                .header("Content-Type", "application/json")
                .POST(HttpRequest.BodyPublishers.ofString(body.toString()))
                .build();
        return send(req);
    }

    private JsonObject send(HttpRequest req) throws Exception {
        HttpResponse<String> res = http.send(req, HttpResponse.BodyHandlers.ofString());
        if (res.statusCode() / 100 != 2) {
            throw new IllegalStateException("HTTP " + res.statusCode() + " " + req.uri().getPath());
        }
        String text = Objects.requireNonNullElse(res.body(), "").trim();
        return text.isEmpty() ? new JsonObject() : JsonParser.parseString(text).getAsJsonObject();
    }
}
