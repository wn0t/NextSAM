using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.Globalization;
using System.IO;
using System.Linq;
using System.Text;
using System.Text.RegularExpressions;
using System.Windows.Media.Imaging;
using Microsoft.Win32;

namespace SAM.Game
{
    internal sealed class SteamAccount
    {
        public ulong SteamId64 { get; set; }
        public string AccountName { get; set; }
        public string PersonaName { get; set; }
        public bool MostRecent { get; set; }
        public long Timestamp { get; set; }
        public string AvatarPath { get; set; }
        public bool IsActive { get; set; }

        public BitmapImage AvatarImage { get; set; }

        public string Initials
        {
            get
            {
                string source = string.IsNullOrWhiteSpace(this.PersonaName) == false
                    ? this.PersonaName.Trim()
                    : this.AccountName ?? "?";

                var parts = source.Split(new[] { ' ', '_', '.', '-' }, StringSplitOptions.RemoveEmptyEntries);
                if (parts.Length >= 2)
                {
                    return (char.ToUpperInvariant(parts[0][0]).ToString() +
                            char.ToUpperInvariant(parts[1][0])).ToUpperInvariant();
                }

                return source.Length > 0
                    ? source.Substring(0, Math.Min(2, source.Length)).ToUpperInvariant()
                    : "?";
            }
        }

        public string DisplayName => string.IsNullOrWhiteSpace(this.PersonaName) ? this.AccountName : this.PersonaName;

        public string LastLoginLabel
        {
            get
            {
                if (this.Timestamp <= 0)
                {
                    return "Nunca acessada";
                }

                try
                {
                    var date = DateTimeOffset.FromUnixTimeSeconds(this.Timestamp).LocalDateTime;
                    var delta = DateTime.Now - date;

                    if (delta.TotalMinutes < 1)
                    {
                        return "Agora mesmo";
                    }

                    if (delta.TotalHours < 1)
                    {
                        return "Há " + Math.Max(1, (int)delta.TotalMinutes) + " min";
                    }

                    if (delta.TotalDays < 1)
                    {
                        return "Hoje, " + date.ToString("HH:mm", CultureInfo.InvariantCulture);
                    }

                    if (delta.TotalDays < 7)
                    {
                        return "Há " + Math.Max(1, (int)delta.TotalDays) + " dia(s)";
                    }

                    return date.ToString("dd/MM/yyyy", CultureInfo.GetCultureInfo("pt-BR"));
                }
                catch
                {
                    return "Data indisponível";
                }
            }
        }

        public bool HasAvatar => this.AvatarImage != null;
    }

    internal sealed class SteamSwitchResult
    {
        public bool Ok { get; set; }
        public string Error { get; set; }
        public static SteamSwitchResult Success() => new SteamSwitchResult { Ok = true };
        public static SteamSwitchResult Fail(string error) => new SteamSwitchResult { Ok = false, Error = error };
    }

    internal sealed class SteamAccountService
    {
        private const ulong SteamIdBase = 76561197960265728UL;

        private readonly string _SteamPath;

        public SteamAccountService(string steamPath)
        {
            this._SteamPath = steamPath;
        }

        public string LoginUsersPath => string.IsNullOrEmpty(this._SteamPath)
            ? null
            : Path.Combine(this._SteamPath, "config", "loginusers.vdf");

        public string SteamExePath => string.IsNullOrEmpty(this._SteamPath)
            ? null
            : Path.Combine(this._SteamPath, "steam.exe");

        public IReadOnlyList<SteamAccount> ReadAccounts()
        {
            var accounts = new List<SteamAccount>();

            try
            {
                if (string.IsNullOrEmpty(this._SteamPath) == true || Directory.Exists(this._SteamPath) == false)
                {
                    return accounts;
                }

                var root = VdfText.Load(this.LoginUsersPath)?["users"];
                if (root?.Children == null)
                {
                    return accounts;
                }

                foreach (var child in root.Children)
                {
                    if (ulong.TryParse(child.Name, NumberStyles.Integer, CultureInfo.InvariantCulture, out ulong steamId) == false)
                    {
                        continue;
                    }

                    accounts.Add(new SteamAccount
                    {
                        SteamId64 = steamId,
                        AccountName = child["AccountName"].AsString(string.Empty),
                        PersonaName = child["PersonaName"].AsString(string.Empty),
                        MostRecent = child["MostRecent"].AsBoolean(false),
                        Timestamp = ParseTimestamp(child["Timestamp"].AsString("0")),
                        AvatarPath = Path.Combine(
                            this._SteamPath, "config", "avatarcache",
                            steamId.ToString(CultureInfo.InvariantCulture) + ".png"),
                    });
                }

                string activeId = this.ReadActiveUserRegistry();
                foreach (var account in accounts)
                {
                    if (string.IsNullOrEmpty(activeId) == false &&
                        account.SteamId64.ToString(CultureInfo.InvariantCulture) == activeId)
                    {
                        account.IsActive = true;
                    }
                }

                if (accounts.Any(a => a.IsActive) == false)
                {
                    var mostRecent = accounts.FirstOrDefault(a => a.MostRecent);
                    if (mostRecent != null)
                    {
                        mostRecent.IsActive = true;
                    }
                }
            }
            catch
            {
                // A missing or malformed loginusers.vdf simply yields no accounts.
            }

            return accounts
                .OrderByDescending(a => a.IsActive)
                .ThenByDescending(a => a.Timestamp)
                .ToList();
        }

        private static long ParseTimestamp(string value)
        {
            return long.TryParse(value, NumberStyles.Integer, CultureInfo.InvariantCulture, out long timestamp)
                ? timestamp
                : 0;
        }

        private string ReadActiveUserRegistry()
        {
            try
            {
                object value = Registry.GetValue(
                    @"HKEY_CURRENT_USER\Software\Valve\Steam\ActiveProcess", "ActiveUser", null);
                if (value is int intValue && intValue > 0)
                {
                    return (SteamIdBase + (uint)intValue).ToString(CultureInfo.InvariantCulture);
                }
            }
            catch
            {
                // Fall back to the MostRecent flag.
            }

            return null;
        }

        public SteamSwitchResult SwitchAccount(string accountName, bool silent)
        {
            if (string.IsNullOrWhiteSpace(accountName) == true)
            {
                return SteamSwitchResult.Fail("Informe o nome da conta.");
            }

            if (string.IsNullOrEmpty(this._SteamPath) == true || Directory.Exists(this._SteamPath) == false)
            {
                return SteamSwitchResult.Fail("Não foi possível localizar a instalação da Steam.");
            }

            var account = this.ReadAccounts()
                .FirstOrDefault(a => string.Equals(a.AccountName, accountName, StringComparison.OrdinalIgnoreCase));

            if (account == null)
            {
                return SteamSwitchResult.Fail("Conta \"" + accountName + "\" não encontrada no loginusers.vdf.");
            }

            try
            {
                this.CloseSteam();
                this.WriteRegistry(account.AccountName);
                this.MarkMostRecent(account.SteamId64);
                this.LaunchSteam(silent);
                return SteamSwitchResult.Success();
            }
            catch (Exception ex)
            {
                return SteamSwitchResult.Fail(ex.Message);
            }
        }

        private void CloseSteam()
        {
            var names = new[] { "steam", "steamwebhelper" };

            foreach (string name in names)
            {
                foreach (var process in Process.GetProcessesByName(name))
                {
                    try
                    {
                        if (process.CloseMainWindow() == true)
                        {
                            process.WaitForExit(4000);
                        }

                        if (process.HasExited == false)
                        {
                            process.Kill();
                            process.WaitForExit(4000);
                        }
                    }
                    catch
                    {
                        // The process may already be gone or protected.
                    }
                    finally
                    {
                        process.Dispose();
                    }
                }
            }

            // Give the client a moment to release the registry and config files.
            System.Threading.Thread.Sleep(600);
        }

        private void WriteRegistry(string accountName)
        {
            using (var key = Registry.CurrentUser.CreateSubKey(@"Software\Valve\Steam"))
            {
                if (key == null)
                {
                    throw new InvalidOperationException("Não foi possível abrir a chave de registro da Steam.");
                }

                key.SetValue("AutoLoginUser", accountName, RegistryValueKind.String);
                key.SetValue("RememberPassword", 1, RegistryValueKind.DWord);
            }
        }

        private void MarkMostRecent(ulong steamId64)
        {
            string path = this.LoginUsersPath;
            if (string.IsNullOrEmpty(path) == true || File.Exists(path) == false)
            {
                return;
            }

            string text = File.ReadAllText(path, Encoding.UTF8);
            string selected = steamId64.ToString(CultureInfo.InvariantCulture);

            text = Regex.Replace(
                text,
                "(\"(?<id>\\d{17})\"\\s*\\{)(?<body>.*?)(\\})",
                match =>
                {
                    string body = match.Groups["body"].Value;
                    string value = match.Groups["id"].Value == selected ? "1" : "0";
                    body = Regex.Replace(
                        body,
                        "(\"MostRecent\"\\s*)\"[01]\"",
                        "${1}\"" + value + "\"",
                        RegexOptions.IgnoreCase);
                    return match.Groups[1].Value + body + match.Groups[3].Value;
                },
                RegexOptions.Singleline);

            File.WriteAllText(path, text, new UTF8Encoding(false));
        }

        private void LaunchSteam(bool silent)
        {
            string exe = this.SteamExePath;
            if (string.IsNullOrEmpty(exe) == true || File.Exists(exe) == false)
            {
                throw new FileNotFoundException("steam.exe não encontrado.", exe);
            }

            var startInfo = new ProcessStartInfo(exe)
            {
                UseShellExecute = true,
                WorkingDirectory = this._SteamPath,
                Arguments = silent ? "-silent" : string.Empty,
            };

            Process.Start(startInfo);
        }
    }
}
