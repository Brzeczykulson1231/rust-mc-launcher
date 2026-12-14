package pl.burgclient.badge.mixin;

import net.minecraft.client.gui.components.PlayerTabOverlay;
import net.minecraft.client.multiplayer.PlayerInfo;
import net.minecraft.network.chat.Component;
import org.spongepowered.asm.mixin.Mixin;
import org.spongepowered.asm.mixin.injection.At;
import org.spongepowered.asm.mixin.injection.Inject;
import org.spongepowered.asm.mixin.injection.callback.CallbackInfoReturnable;
import pl.burgclient.badge.BurgBadge;

/** Tabela graczy (Tab): burger przed nazwą. */
@Mixin(PlayerTabOverlay.class)
public abstract class PlayerTabOverlayMixin {
    @Inject(method = "getNameForDisplay", at = @At("RETURN"), cancellable = true)
    private void burgbadge$addBadge(PlayerInfo info, CallbackInfoReturnable<Component> cir) {
        if (BurgBadge.isBurg(info.getProfile().getId())) {
            cir.setReturnValue(BurgBadge.decorate(cir.getReturnValue()));
        }
    }
}
