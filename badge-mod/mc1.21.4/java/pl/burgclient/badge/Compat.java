package pl.burgclient.badge;

import java.util.UUID;

import net.minecraft.client.multiplayer.PlayerInfo;

/** Rzeczy, które różnią się między wersjami Minecrafta (tu: 1.21.4). */
public final class Compat {
    private Compat() {}

    public static UUID profileId(PlayerInfo info) {
        return info.getProfile().getId();
    }
}
