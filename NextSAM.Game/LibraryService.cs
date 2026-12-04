using System;
using System.Collections.Generic;
using System.Globalization;
using System.Linq;

namespace SAM.Game
{
    internal static class SteamImages
    {
        private static string Asset(uint appId, string file, bool shared)
        {
            return shared
                ? "https://shared.cloudflare.steamstatic.com/store_item_assets/steam/apps/" +
                  appId.ToString(CultureInfo.InvariantCulture) + "/" + file
                : "https://cdn.cloudflare.steamstatic.com/steam/apps/" +
                  appId.ToString(CultureInfo.InvariantCulture) + "/" + file;
        }

        public static string HeaderUrl(uint appId)
        {
            return Asset(appId, "header.jpg", false);
        }

        public static string HeroUrl(uint appId)
        {
            return Asset(appId, "library_hero.jpg", true);
        }

        public static string AchievementIconUrl(uint appId, string hash)
        {
            if (string.IsNullOrEmpty(hash))
            {
                return null;
            }

            string file = hash.EndsWith(".jpg", StringComparison.OrdinalIgnoreCase) == true
                ? hash
                : hash + ".jpg";

            return "https://cdn.steamstatic.com/steamcommunity/public/images/apps/" +
                   appId.ToString(CultureInfo.InvariantCulture) + "/" + file;
        }

        public static string[] CoverUrls(uint appId)
        {
            return new[]
            {
                Asset(appId, "library_600x900.jpg", true),
                Asset(appId, "library_600x900.jpg", false),
                HeroUrl(appId),
                Asset(appId, "library_hero.jpg", false),
            };
        }

        public static string[] HeroUrls(uint appId)
        {
            return new[]
            {
                HeroUrl(appId),
                Asset(appId, "library_hero.jpg", false),
                Asset(appId, "header.jpg", true),
                HeaderUrl(appId),
            };
        }
    }

    internal static class LibraryService
    {
        private static readonly HashSet<uint> ExcludedApps = new()
        {
            0, 7, 228980, 250820, 1070560, 1391110, 1628350, 1826330,
            635240, 635241, 635242,
        };

        public static List<GameEntry> Load(SteamEnvironment environment, SAM.API.Client client)
        {
            var games = new Dictionary<uint, GameEntry>();
            var installed = environment.InstalledApps;

            AddLocalConfigGames(environment, client, games);
            AddInstalledGames(environment, client, games, installed);

            return games.Values
                .OrderByDescending(g => g.LastPlayed)
                .ThenBy(g => g.Name, StringComparer.CurrentCultureIgnoreCase)
                .ToList();
        }

        private static void AddLocalConfigGames(
            SteamEnvironment environment,
            SAM.API.Client client,
            Dictionary<uint, GameEntry> games)
        {
            string path = environment.GetLocalConfigPath();
            if (string.IsNullOrEmpty(path) == true)
            {
                return;
            }

            var localConfig = VdfText.Load(path);
            var apps = localConfig?["UserLocalConfigStore"]?["Software"]?["Valve"]?["Steam"]?["apps"];
            if (apps?.Children == null)
            {
                return;
            }

            foreach (var appNode in apps.Children)
            {
                if (uint.TryParse(appNode.Name, NumberStyles.Integer, CultureInfo.InvariantCulture, out uint appId) == false)
                {
                    continue;
                }

                int playtime = appNode["Playtime"].AsInteger(0);
                long lastPlayed = long.TryParse(
                    appNode["LastPlayed"].AsString("0"), NumberStyles.Integer, CultureInfo.InvariantCulture, out long parsed)
                    ? parsed
                    : 0;

                if (playtime <= 0 && lastPlayed <= 0)
                {
                    continue;
                }

                var game = CreateGame(environment, client, appId, playtime, lastPlayed);
                if (game != null)
                {
                    games[appId] = game;
                }
            }
        }

        private static void AddInstalledGames(
            SteamEnvironment environment,
            SAM.API.Client client,
            Dictionary<uint, GameEntry> games,
            Dictionary<uint, InstalledApp> installed)
        {
            foreach (var app in installed.Values)
            {
                if (games.ContainsKey(app.AppId) == true)
                {
                    continue;
                }

                var game = CreateGame(environment, client, app.AppId, 0, 0, app.Name);
                if (game != null)
                {
                    games[app.AppId] = game;
                }
            }
        }

        private static GameEntry CreateGame(
            SteamEnvironment environment,
            SAM.API.Client client,
            uint appId,
            int playtime,
            long lastPlayed,
            string fallbackName = null)
        {
            if (ExcludedApps.Contains(appId) == true)
            {
                return null;
            }

            string name = null;

            if (client != null)
            {
                try
                {
                    name = client.SteamApps001.GetAppData(appId, "name");
                }
                catch
                {
                    name = null;
                }
            }

            if (string.IsNullOrEmpty(name) == true)
            {
                name = environment.GetInstalledApp(appId)?.Name ?? fallbackName;
            }

            if (string.IsNullOrEmpty(name) == true || IsToolOrRuntime(name) == true)
            {
                return null;
            }

            return new GameEntry
            {
                AppId = appId,
                Name = name,
                PlaytimeMinutes = playtime,
                LastPlayed = lastPlayed,
            };
        }

        private static bool IsToolOrRuntime(string name)
        {
            return name.StartsWith("Steam ", StringComparison.OrdinalIgnoreCase) ||
                   name.IndexOf("Redistributable", StringComparison.OrdinalIgnoreCase) >= 0 ||
                   name.IndexOf("Proton", StringComparison.OrdinalIgnoreCase) >= 0 ||
                   name.IndexOf("Steamworks", StringComparison.OrdinalIgnoreCase) >= 0 ||
                   name.IndexOf("Dedicated Server", StringComparison.OrdinalIgnoreCase) >= 0 ||
                   name.Equals("SteamVR", StringComparison.OrdinalIgnoreCase);
        }
    }
}
