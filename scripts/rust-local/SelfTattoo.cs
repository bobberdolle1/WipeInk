namespace Oxide.Plugins
{
    [Info("Self Tattoo", "WipeInk", "1.0.0")]
    [Description("Opens Rust's native tattoo editor on the caller on an IPv4 loopback server.")]
    public sealed class SelfTattoo : RustPlugin
    {
        private const string Loopback = "127.0.0.1";

        [ChatCommand("selftattoo")]
        private void OpenSelfTattoo(BasePlayer player, string command, string[] args)
        {
            if (!player.IsAdmin)
            {
                SendReply(player, "Only Rust admins can use /selftattoo.");
                return;
            }

            // Net.sv.ip is assigned from server.ip when Rust opens the game listener.
            if (Network.Net.sv?.ip != Loopback || player.Connection?.IPAddressWithoutPort() != Loopback)
            {
                SendReply(player, "Self tattooing requires both the server and your connection to use 127.0.0.1.");
                return;
            }

            if (args.Length != 0)
            {
                SendReply(player, "Usage: /selftattoo");
                return;
            }

            if (player.IsDead() || player.IsWounded() || player.IsSleeping())
            {
                SendReply(player, "You must be alive, awake, and not wounded to tattoo yourself.");
                return;
            }

            // This is the native tattoo.edit self path, without its look-at-player targeting.
            if (!player.StartTattooSession(player) || player.TattooArtist != player)
            {
                SendReply(player, "Could not start a self-tattoo session. You may already be in one.");
                return;
            }

            Puts($"Started a native self-tattoo session for Steam ID {player.UserIDString}.");
        }
    }
}
