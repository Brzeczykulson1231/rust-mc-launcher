package pl.burgclient.badge;

import java.util.Collection;
import java.util.Locale;
import java.util.Set;
import java.util.UUID;
import java.util.concurrent.ConcurrentHashMap;

import net.fabricmc.api.ClientModInitializer;
import net.fabricmc.fabric.api.client.event.lifecycle.v1.ClientTickEvents;
import net.fabricmc.fabric.api.client.networking.v1.ClientPlayConnectionEvents;
import net.fabricmc.loader.api.FabricLoader;
import net.minecraft.ChatFormatting;
import net.minecraft.client.Minecraft;
import net.minecraft.client.User;
import net.minecraft.network.chat.Component;
import net.minecraft.network.chat.MutableComponent;
import org.slf4j.Logger;
import org.slf4j.LoggerFactory;

/**
 * Burg Badge: rysuje burgera obok nicku graczy, którzy grają na Burg Client
 * (nad głową i w tabeli graczy pod klawiszem Tab).
 *
 * <p>Siebie oznaczamy zawsze. Innych graczy podaje serwer Burg Client
 * (adres w {@code -Dburgbadge.api=...}, launcher dopisuje go sam).
 */
public final class BurgBadge implements ClientModInitializer {
    public static final String MOD_ID = "burgbadge";
    public static final Logger LOG = LoggerFactory.getLogger("BurgBadge");

    /**
     * Znak z prywatnego obszaru Unicode. Mod dokłada do domyślnej czcionki gry
     * ({@code assets/minecraft/font/default.json}) obrazek burgera pod tym znakiem,
     * więc nie trzeba osobnej czcionki (jej API zmienia się między wersjami).
     */
    public static final String GLYPH = "\uE9B5";

    /** Gracze Burg Client znani z serwera. */
    private static final Set<UUID> KNOWN = ConcurrentHashMap.newKeySet();
    /** Dodatkowi gracze z {@code -Dburgbadge.extra=uuid,uuid} (do testów). */
    private static final Set<UUID> EXTRA = ConcurrentHashMap.newKeySet();

    private static BadgeApi api;

    @Override
    public void onInitializeClient() {
        for (String part : System.getProperty("burgbadge.extra", "").split(",")) {
            UUID id = parseUuid(part);
            if (id != null) {
                EXTRA.add(id);
            }
        }
        api = BadgeApi.fromSystemProperty();
        String version = FabricLoader.getInstance()
                .getModContainer(MOD_ID)
                .map(c -> c.getMetadata().getVersion().getFriendlyString())
                .orElse("?");
        LOG.info("[BurgBadge] Załadowano wersję {} (serwer Burg: {})", version, api == null ? "brak" : api.base());

        ClientTickEvents.END_CLIENT_TICK.register(client -> {
            if (api != null) {
                api.tick(client);
            }
        });
        ClientPlayConnectionEvents.JOIN.register((handler, sender, client) -> {
            LOG.info("[BurgBadge] Połączono, gracz: {}", client.getUser().getName());
            if (api != null) {
                api.refreshSoon();
            }
        });
        ClientPlayConnectionEvents.DISCONNECT.register((handler, client) -> KNOWN.clear());
    }

    /** Czy gracz o tym UUID gra na Burg Client. */
    public static boolean isBurg(UUID id) {
        if (id == null) {
            return false;
        }
        User user = Minecraft.getInstance().getUser();
        if (user != null && id.equals(user.getProfileId())) {
            return true;
        }
        return KNOWN.contains(id) || EXTRA.contains(id);
    }

    /** Sam burger (biały kolor, żeby kolor drużyny go nie zabarwił). */
    public static MutableComponent badge() {
        return Component.literal(GLYPH).withStyle(ChatFormatting.WHITE);
    }

    /** Burger + spacja + nick. Nie dokleja drugi raz, jeśli już jest. */
    public static Component decorate(Component name) {
        if (name == null || name.getString().startsWith(GLYPH)) {
            return name;
        }
        return Component.empty().append(badge()).append(Component.literal(" ")).append(name);
    }

    /** Wynik zapytania do serwera: dla podanych graczy ustawia, kto jest z Burga. */
    static void update(Collection<UUID> asked, Collection<UUID> burg) {
        long before = othersKnown();
        KNOWN.removeAll(asked);
        KNOWN.addAll(burg);
        long after = othersKnown();
        if (after != before) {
            LOG.info("[BurgBadge] Innych graczy Burg Client w pobliżu: {}", after);
        }
    }

    /** Ilu znanych graczy Burg to nie my. */
    private static long othersKnown() {
        User user = Minecraft.getInstance().getUser();
        UUID self = user == null ? null : user.getProfileId();
        return KNOWN.stream().filter(id -> !id.equals(self)).count();
    }

    static UUID parseUuid(String s) {
        if (s == null) {
            return null;
        }
        String t = s.trim().toLowerCase(Locale.ROOT).replace("-", "");
        if (t.length() != 32) {
            return null;
        }
        try {
            String dashed = t.substring(0, 8) + "-" + t.substring(8, 12) + "-" + t.substring(12, 16) + "-"
                    + t.substring(16, 20) + "-" + t.substring(20);
            return UUID.fromString(dashed);
        } catch (IllegalArgumentException e) {
            return null;
        }
    }
}
