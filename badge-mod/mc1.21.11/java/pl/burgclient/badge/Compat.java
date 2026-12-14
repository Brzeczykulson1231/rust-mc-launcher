package pl.burgclient.badge;

import java.util.UUID;

import com.mojang.authlib.exceptions.AuthenticationException;
import net.minecraft.client.Minecraft;
import net.minecraft.client.User;
import net.minecraft.client.multiplayer.PlayerInfo;

/**
 * Rzeczy, które różnią się między wersjami Minecrafta (tu: 1.21.11).
 * Od 1.21.9 GameProfile jest rekordem, a usługi Mojanga są w {@code Minecraft#services()}.
 */
public final class Compat {
    private Compat() {}

    public static UUID profileId(PlayerInfo info) {
        return info.getProfile().id();
    }

    public static void joinServer(Minecraft mc, User user, String serverId) throws AuthenticationException {
        mc.services().sessionService().joinServer(user.getProfileId(), user.getAccessToken(), serverId);
    }
}
