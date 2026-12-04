using System;
using System.Collections.Generic;
using System.Globalization;
using System.Net;
using System.Runtime.Serialization;
using System.Threading.Tasks;

namespace SAM.Game
{
    internal static class RarityService
    {
        public static Task<Dictionary<string, double>> GetAsync(uint appId)
        {
            return Task.Run(() =>
            {
                var result = new Dictionary<string, double>(StringComparer.OrdinalIgnoreCase);

                try
                {
                    ServicePointManager.SecurityProtocol |= SecurityProtocolType.Tls12;

                    string url = "https://api.steampowered.com/ISteamUserStats/" +
                                 "GetGlobalAchievementPercentagesForApp/v2/?gameid=" +
                                 appId.ToString(CultureInfo.InvariantCulture);

                    using (var client = new WebClient())
                    {
                        string json = client.DownloadString(url);
                        var root = Json.Parse<RarityRoot>(json);
                        if (root?.AchievementPercentages?.Achievements == null)
                        {
                            return result;
                        }

                        foreach (var achievement in root.AchievementPercentages.Achievements)
                        {
                            if (string.IsNullOrEmpty(achievement.Name) == true ||
                                double.TryParse(
                                    achievement.Percent,
                                    NumberStyles.Float,
                                    CultureInfo.InvariantCulture,
                                    out double percent) == false)
                            {
                                continue;
                            }

                            result[achievement.Name] = percent;
                        }
                    }
                }
                catch
                {
                    // Rarity is a nice-to-have; ignore failures.
                }

                return result;
            });
        }

        [DataContract]
        private sealed class RarityRoot
        {
            [DataMember(Name = "achievementpercentages")]
            public RarityContainer AchievementPercentages { get; set; }
        }

        [DataContract]
        private sealed class RarityContainer
        {
            [DataMember(Name = "achievements")]
            public List<RarityItem> Achievements { get; set; }
        }

        [DataContract]
        private sealed class RarityItem
        {
            [DataMember(Name = "name")]
            public string Name { get; set; }

            [DataMember(Name = "percent")]
            public string Percent { get; set; }
        }
    }
}
