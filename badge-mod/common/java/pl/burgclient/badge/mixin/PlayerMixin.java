package pl.burgclient.badge.mixin;

import net.minecraft.client.player.AbstractClientPlayer;
import net.minecraft.network.chat.Component;
import net.minecraft.world.entity.player.Player;
import org.spongepowered.asm.mixin.Mixin;
import org.spongepowered.asm.mixin.injection.At;
import org.spongepowered.asm.mixin.injection.Inject;
import org.spongepowered.asm.mixin.injection.callback.CallbackInfoReturnable;
import pl.burgclient.badge.BurgBadge;

/** Nick nad głową gracza: burger przed nazwą. */
@Mixin(Player.class)
public abstract class PlayerMixin {
    @Inject(method = "getDisplayName", at = @At("RETURN"), cancellable = true)
    private void burgbadge$addBadge(CallbackInfoReturnable<Component> cir) {
        Object self = this;
        if (self instanceof AbstractClientPlayer player && BurgBadge.isBurg(player.getUUID())) {
            cir.setReturnValue(BurgBadge.decorate(cir.getReturnValue()));
        }
    }
}
