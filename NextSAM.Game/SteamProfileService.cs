using System;
using System.Globalization;
using System.Net;
using System.Text.RegularExpressions;
using System.Threading.Tasks;

namespace SAM.Game
{
    internal static class SteamProfileService
    {
        private static readonly Regex AvatarRegex = new(
            "<avatarMedium><!\\[CDATA\\[(.*?)\\]\\]></avatarMedium>",
            RegexOptions.Compiled | RegexOptions.Singleline);

        public static Task<string> GetAvatarUrlAsync(ulong steamId64)
        {
            return Task.Run(() =>
            {
                try
                {
                    ServicePointManager.SecurityProtocol |= SecurityProtocolType.Tls12;

                    string url = "https://steamcommunity.com/profiles/" +
                                 steamId64.ToString(CultureInfo.InvariantCulture) + "/?xml=1";

                    using (var client = new WebClient())
                    {
                        string xml = client.DownloadString(url);
                        var match = AvatarRegex.Match(xml);
                        return match.Success ? match.Groups[1].Value : null;
                    }
                }
                catch
                {
                    return null;
                }
            });
        }
    }
}
