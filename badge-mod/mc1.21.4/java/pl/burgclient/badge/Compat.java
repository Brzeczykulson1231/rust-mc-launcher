package pl.burgclient.badge;

import java.util.UUID;

import com.mojang.authlib.exceptions.AuthenticationException;
import net.minecraft.client.Minecraft;
import net.minecraft.client.User;
import net.minecraft.client.multiplayer.PlayerInfo;

/** Rzeczy, które różnią się między wersjami Minecrafta (tu: 1.21.4). */
public final class Compat {
    private Compat() {}

    public static UUID profileId(PlayerInfo info) {
        return info.getProfile().getId();
    }

    public static void joinServer(Minecraft mc, User user, String serverId) throws AuthenticationException {
        mc.getMinecraftSessionService().joinServer(user.getProfileId(), user.getAccessToken(), serverId);
    }
}
