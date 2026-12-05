using System;
using System.Collections.Generic;
using System.Globalization;
using System.IO;
using System.Linq;
using System.Text;
using Microsoft.Win32;

namespace SAM.Game
{
    internal static class AppPaths
    {
        public static string DataDirectory => Path.Combine(
            Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData), "NextSAM");

        public static string CacheDirectory => Path.Combine(DataDirectory, "cache");

        public static string SettingsFile => Path.Combine(DataDirectory, "settings.json");

        public static void EnsureDirectories()
        {
            Directory.CreateDirectory(DataDirectory);
            Directory.CreateDirectory(CacheDirectory);
        }
    }

    internal static class SettingsStore
    {
        public static AppSettings Load()
        {
            try
            {
                if (File.Exists(AppPaths.SettingsFile) == false)
                {
                    return new AppSettings();
                }

                return Json.Read<AppSettings>(AppPaths.SettingsFile) ?? new AppSettings();
            }
            catch
            {
                return new AppSettings();
            }
        }

        public static void Save(AppSettings settings)
        {
            try
            {
                AppPaths.EnsureDirectories();
                Json.Write(AppPaths.SettingsFile, settings);
            }
            catch
            {
                // Settings are a convenience; never break the app over them.
            }
        }
    }

    /// <summary>
    /// Minimal reader for Valve's text KeyValues format (localconfig.vdf,
    /// loginusers.vdf, appmanifest .acf).
    /// </summary>
    internal static class VdfText
    {
        public static KeyValue Load(string path)
        {
            try
            {
                if (File.Exists(path) == false)
                {
                    return null;
                }

                var tokens = Tokenize(File.ReadAllText(path));
                int index = 0;
                return ParseObject(tokens, ref index, "<root>");
            }
            catch
            {
                return null;
            }
        }

        private static List<string> Tokenize(string text)
        {
            var tokens = new List<string>();
            int i = 0;

            while (i < text.Length)
            {
                char c = text[i];

                if (char.IsWhiteSpace(c))
                {
                    i++;
                    continue;
                }

                if (c == '/' && i + 1 < text.Length && text[i + 1] == '/')
                {
                    while (i < text.Length && text[i] != '\n')
                    {
                        i++;
                    }
                    continue;
                }

                if (c == '{' || c == '}')
                {
                    tokens.Add(c.ToString());
                    i++;
                    continue;
                }

                if (c == '"')
                {
                    i++;
                    var builder = new StringBuilder();
                    while (i < text.Length && text[i] != '"')
                    {
                        if (text[i] == '\\' && i + 1 < text.Length)
                        {
                            i++;
                        }
                        builder.Append(text[i]);
                        i++;
                    }
                    i++;
                    tokens.Add(builder.ToString());
                    continue;
                }

                int start = i;
                while (i < text.Length && char.IsWhiteSpace(text[i]) == false && text[i] != '{' && text[i] != '}')
                {
                    i++;
                }
                tokens.Add(text.Substring(start, i - start));
            }

            return tokens;
        }

        private static KeyValue ParseObject(List<string> tokens, ref int index, string name)
        {
            var node = new KeyValue
            {
                Name = name,
                Type = KeyValueType.None,
                Valid = true,
                Children = new List<KeyValue>(),
            };

            while (index < tokens.Count)
            {
                string token = tokens[index];

                if (token == "}")
                {
                    index++;
                    return node;
                }

                index++;
                if (index >= tokens.Count)
                {
                    break;
                }

                string next = tokens[index];
                if (next == "{")
                {
                    index++;
                    node.Children.Add(ParseObject(tokens, ref index, token));
                }
                else
                {
                    index++;
                    node.Children.Add(new KeyValue
                    {
                        Name = token,
                        Type = KeyValueType.String,
                        Valid = true,
                        Value = next,
                    });
                }
            }

            return node;
        }
    }

    internal sealed class InstalledApp
    {
        public uint AppId;
        public string Name;
        public string InstallDir;
        public string FullPath;
    }

    internal sealed class SteamEnvironment
    {
        public string InstallPath { get; private set; }
        public string UserDataPath { get; private set; }
        public uint UserId { get; private set; }
        public string PersonaName { get; private set; } = L.T("Common.Player");
        public Dictionary<uint, InstalledApp> InstalledApps { get; } = new Dictionary<uint, InstalledApp>();

        public bool IsValid => string.IsNullOrEmpty(this.InstallPath) == false;

        public ulong SteamId64 => this.UserId == 0 ? 0 : 76561197960265728UL + this.UserId;

        public string AvatarCachePath
        {
            get
            {
                if (string.IsNullOrEmpty(this.InstallPath) == true || this.SteamId64 == 0)
                {
                    return null;
                }

                return Path.Combine(
                    this.InstallPath, "config", "avatarcache",
                    this.SteamId64.ToString(CultureInfo.InvariantCulture) + ".png");
            }
        }

        public static SteamEnvironment Detect()
        {
            var environment = new SteamEnvironment();

            try
            {
                environment.InstallPath = Registry.GetValue(
                    @"HKEY_CURRENT_USER\Software\Valve\Steam", "SteamPath", null) as string
                    ?? Registry.GetValue(
                        @"HKEY_LOCAL_MACHINE\SOFTWARE\WOW6432Node\Valve\Steam", "InstallPath", null) as string;
            }
            catch
            {
                // Ignored, reported through IsValid.
            }

            if (string.IsNullOrEmpty(environment.InstallPath) == true)
            {
                return environment;
            }

            environment.InstallPath = environment.InstallPath.Replace('/', '\\');
            environment.UserId = ReadActiveUser();
            if (environment.UserId > 0)
            {
                environment.UserDataPath = Path.Combine(
                    environment.InstallPath, "userdata",
                    environment.UserId.ToString(CultureInfo.InvariantCulture));
            }

            environment.PersonaName = ReadPersonaName(environment.InstallPath, environment.UserId);
            environment.ReadInstalledApps();
            return environment;
        }

        private static uint ReadActiveUser()
        {
            try
            {
                object value = Registry.GetValue(
                    @"HKEY_CURRENT_USER\Software\Valve\Steam\ActiveProcess", "ActiveUser", null);

                if (value is int intValue && intValue > 0)
                {
                    return (uint)intValue;
                }
            }
            catch
            {
                // Ignored.
            }

            return 0;
        }

        private static string ReadPersonaName(string steamPath, uint userId)
        {
            try
            {
                var loginUsers = VdfText.Load(Path.Combine(steamPath, "config", "loginusers.vdf"));
                var users = loginUsers?["users"];
                if (users == null || users.Children == null)
                {
                    return L.T("Common.Player");
                }

                // loginusers.vdf is keyed by SteamID64, while userdata folders and
                // the ActiveUser registry value use the 32-bit account ID.
                ulong steamId64 = 76561197960265728UL + userId;
                KeyValue selected = users[steamId64.ToString(CultureInfo.InvariantCulture)];
                if (selected.Valid == false)
                {
                    selected = users.Children.FirstOrDefault(u => u["MostRecent"].AsBoolean(false)) ?? selected;
                }

                string name = selected["PersonaName"].AsString(null);
                return string.IsNullOrEmpty(name) ? L.T("Common.Player") : name;
            }
            catch
            {
                return L.T("Common.Player");
            }
        }

        private void ReadInstalledApps()
        {
            var libraryFolders = new List<string> { this.InstallPath };

            try
            {
                var folders = VdfText.Load(Path.Combine(this.InstallPath, "steamapps", "libraryfolders.vdf"));
                var libraryRoot = folders?["libraryfolders"];
                if (libraryRoot?.Children != null)
                {
                    foreach (var child in libraryRoot.Children)
                    {
                        string path = child["path"].AsString(null);
                        if (string.IsNullOrEmpty(path) == false)
                        {
                            path = path.Replace("\\\\", "\\");
                            if (libraryFolders.Contains(path, StringComparer.OrdinalIgnoreCase) == false)
                            {
                                libraryFolders.Add(path);
                            }
                        }
                    }
                }
            }
            catch
            {
                // Only the main library will be used.
            }

            foreach (string library in libraryFolders)
            {
                try
                {
                    string steamApps = Path.Combine(library, "steamapps");
                    if (Directory.Exists(steamApps) == false)
                    {
                        continue;
                    }

                    foreach (string manifest in Directory.GetFiles(steamApps, "appmanifest_*.acf"))
                    {
                        var root = VdfText.Load(manifest)?["AppState"];
                        if (root == null || root.Valid == false)
                        {
                            continue;
                        }

                        string idText = root["appid"].AsString(null) ??
                                        Path.GetFileNameWithoutExtension(manifest).Replace("appmanifest_", "");
                        if (uint.TryParse(idText, NumberStyles.Integer, CultureInfo.InvariantCulture, out uint appId) == false)
                        {
                            continue;
                        }

                        string installDir = root["installdir"].AsString(null);
                        var app = new InstalledApp
                        {
                            AppId = appId,
                            Name = root["name"].AsString(null),
                            InstallDir = installDir,
                            FullPath = string.IsNullOrEmpty(installDir) ? null : Path.Combine(steamApps, "common", installDir),
                        };

                        this.InstalledApps[appId] = app;
                    }
                }
                catch
                {
                    // Ignore unreadable library folders.
                }
            }
        }

        public InstalledApp GetInstalledApp(uint appId)
        {
            this.InstalledApps.TryGetValue(appId, out var app);
            return app;
        }

        public string GetLocalConfigPath()
        {
            return string.IsNullOrEmpty(this.UserDataPath)
                ? null
                : Path.Combine(this.UserDataPath, "config", "localconfig.vdf");
        }
    }
}
