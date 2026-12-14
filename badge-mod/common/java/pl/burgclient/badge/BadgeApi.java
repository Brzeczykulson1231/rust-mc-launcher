package pl.burgclient.badge;

import java.net.URI;
import java.net.http.HttpClient;
import java.net.http.HttpRequest;
import java.net.http.HttpResponse;
import java.nio.charset.StandardCharsets;
import java.security.Signature;
import java.time.Duration;
import java.util.Base64;
import java.util.Optional;
import java.util.concurrent.TimeUnit;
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
import net.minecraft.client.Minecraft;
import net.minecraft.client.User;
import net.minecraft.client.multiplayer.ClientPacketListener;
import net.minecraft.client.multiplayer.PlayerInfo;
import net.minecraft.world.entity.player.ProfileKeyPair;
import net.minecraft.world.entity.player.ProfilePublicKey;

/**
 * Rozmowa z serwerem Burg Client.
 *
 * <ul>
 *   <li>{@code POST /v1/hello} – certyfikat klucza gracza od Mojang + podpis; serwer sprawdza
 *       podpis Mojang i zapisuje gracza jako użytkownika Burg Client.</li>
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

    /**
     * Zgłasza gracza na serwerze Burg. Dowód tożsamości: certyfikat klucza gracza wydany
     * przez Mojang (ten sam, którego gra używa do podpisywania czatu) + podpis kluczem prywatnym.
     * Konta bez logowania Microsoft nie mają certyfikatu – wtedy inni nie zobaczą naszego burgera.
     */
    private void hello(Minecraft mc, User user) throws Exception {
        long now = System.currentTimeMillis();
        nextHello = now + HELLO_EVERY_MS;
        Optional<ProfileKeyPair> keys = mc.getProfileKeyPairManager().prepareKeyPair().get(30, TimeUnit.SECONDS);
        if (keys.isEmpty()) {
            BurgBadge.LOG.info(
                    "[BurgBadge] Konto {} bez logowania Microsoft – inni gracze nie zobaczą burgera, dopóki się nie zalogujesz",
                    user.getName());
            nextHello = now + 3 * HELLO_EVERY_MS;
            return;
        }
        ProfilePublicKey.Data cert = keys.get().publicKey().data();
        UUID id = user.getProfileId();
        long ts = System.currentTimeMillis();
        Signature sig = Signature.getInstance("SHA256withRSA");
        sig.initSign(keys.get().privateKey());
        sig.update(("burgbadge:" + id + ":" + ts).getBytes(StandardCharsets.UTF_8));
        Base64.Encoder b64 = Base64.getEncoder();
        JsonObject body = new JsonObject();
        body.addProperty("uuid", id.toString());
        body.addProperty("name", user.getName());
        body.addProperty("ts", ts);
        body.addProperty("signature", b64.encodeToString(sig.sign()));
        body.addProperty("publicKey", b64.encodeToString(cert.key().getEncoded()));
        body.addProperty("expiresAt", cert.expiresAt().toEpochMilli());
        body.addProperty("keySignature", b64.encodeToString(cert.keySignature()));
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
