using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.Globalization;
using System.IO;
using System.Linq;
using System.Text;
using System.Threading;
using Steamworks;

namespace SAM.Game
{
    /// <summary>
    /// Runs the headless modes of SAM.Game. A separate process is required for
    /// every AppID because the Steam client binds the AppID for the lifetime of
    /// the process.
    /// </summary>
    internal static class WorkerHost
    {
        public static bool IsWorkerMode(string[] args)
        {
            return args != null && args.Length > 0 && args[0].StartsWith("--", StringComparison.Ordinal);
        }

        public static int Run(string[] args)
        {
            try
            {
                switch (args[0])
                {
                    case "--stats":
                        return RunStats(uint.Parse(args[1], CultureInfo.InvariantCulture), args[2]);

                    case "--apply":
                        return RunApply(
                            uint.Parse(args[1], CultureInfo.InvariantCulture),
                            args[2],
                            args[3]);

                    case "--farm":
                        return RunFarm(
                            uint.Parse(args[1], CultureInfo.InvariantCulture),
                            args[2],
                            args.Length > 3 ? int.Parse(args[3], CultureInfo.InvariantCulture) : 0);

                    case "--clear":
                        return RunClear(
                            uint.Parse(args[1], CultureInfo.InvariantCulture),
                            int.Parse(args[2], CultureInfo.InvariantCulture));

                    case "--library":
                        return RunLibraryDump(args[1]);
                }
            }
            catch (Exception ex)
            {
                string reportPath = args.Length > 1 && args[args.Length - 1].EndsWith(".json", StringComparison.OrdinalIgnoreCase)
                    ? args[args.Length - 1]
                    : null;

                TryWriteErrorFile(reportPath, ex);
                TryWriteDiagnostics(reportPath, ex);
                return 90;
            }

            return 64;
        }

        private static int RunStats(uint appId, string outputPath)
        {
            var payload = new StatsPayload { AppId = appId };

            try
            {
                using (var client = new SAM.API.Client())
                {
                    client.Initialize(appId);
                    int callbackResult;
                    bool received = WaitForStats(client, out callbackResult);

                    if (received == true && callbackResult != 1)
                    {
                        throw new InvalidOperationException(
                            "A Steam recusou as estatísticas deste jogo (código " +
                            callbackResult.ToString(CultureInfo.InvariantCulture) + ").");
                    }

                    uint count = client.SteamUserStats.GetNumAchievements();
                    for (uint index = 0; index < count; index++)
                    {
                        string id = client.SteamUserStats.GetAchievementName(index);
                        if (string.IsNullOrEmpty(id) == true)
                        {
                            continue;
                        }

                        bool achieved;
                        uint unlockTime;
                        if (client.SteamUserStats.GetAchievementAndUnlockTime(id, out achieved, out unlockTime) == false)
                        {
                            continue;
                        }

                        string name = SafeAttribute(client, id, "name");
                        string description = SafeAttribute(client, id, "desc");
                        string hiddenText = SafeAttribute(client, id, "hidden");
                        string icon = SafeAttribute(client, id, "icon");
                        bool hidden = hiddenText == "1";

                        if (string.IsNullOrEmpty(name) == true)
                        {
                            name = id;
                        }

                        if (hidden == true && achieved == false && string.IsNullOrEmpty(description) == true)
                        {
                            description = "Conquista oculta.";
                        }

                        payload.Achievements.Add(new AchievementPayload
                        {
                            Id = id,
                            Name = name,
                            Description = description ?? string.Empty,
                            Hidden = hidden,
                            Achieved = achieved,
                            UnlockTime = unlockTime,
                            Icon = icon,
                        });

                        if (achieved == true)
                        {
                            payload.Achieved++;
                        }
                    }

                    payload.Total = payload.Achievements.Count;
                    payload.Ok = true;
                }
            }
            catch (Exception ex)
            {
                payload.Ok = false;
                payload.Error = ex.Message;
            }

            WriteJson(outputPath, payload);
            return payload.Ok ? 0 : 1;
        }

        private static int RunApply(uint appId, string changesPath, string outputPath)
        {
            var payload = new ApplyPayload();

            try
            {
                var changes = new List<KeyValuePair<string, bool>>();
                foreach (string line in File.ReadAllLines(changesPath))
                {
                    int separator = line.LastIndexOf('=');
                    if (separator <= 0)
                    {
                        continue;
                    }

                    string id = line.Substring(0, separator);
                    bool state = line.Substring(separator + 1) == "1";
                    changes.Add(new KeyValuePair<string, bool>(id, state));
                }

                using (var client = new SAM.API.Client())
                {
                    client.Initialize(appId);
                    int callbackResult;
                    WaitForStats(client, out callbackResult);

                    foreach (var change in changes)
                    {
                        if (client.SteamUserStats.SetAchievement(change.Key, change.Value) == false)
                        {
                            payload.Failed.Add(change.Key);
                            continue;
                        }

                        payload.Stored++;
                    }

                    if (payload.Stored > 0 && client.SteamUserStats.StoreStats() == false)
                    {
                        throw new InvalidOperationException("A Steam não conseguiu gravar as conquistas.");
                    }
                }

                payload.Ok = payload.Failed.Count == 0;
                if (payload.Ok == false)
                {
                    payload.Error = "Algumas conquistas protegidas não puderam ser alteradas.";
                }
            }
            catch (Exception ex)
            {
                payload.Ok = false;
                payload.Error = ex.Message;
            }

            WriteJson(outputPath, payload);
            return payload.Ok ? 0 : 1;
        }

        private static bool WaitForStats(SAM.API.Client client, out int callbackResult)
        {
            int result = 0;
            bool received = false;

            var callback = client.CreateAndRegisterCallback<SAM.API.Callbacks.UserStatsReceived>();
            callback.OnRun += param =>
            {
                received = true;
                result = param.Result;
            };

            var handle = client.SteamUserStats.RequestUserStats(client.SteamUser.GetSteamId());
            var stopwatch = Stopwatch.StartNew();

            while (stopwatch.ElapsedMilliseconds < 10000)
            {
                client.RunCallbacks(false);
                if (received == true)
                {
                    break;
                }
                Thread.Sleep(30);
            }

            // Give the client a moment to apply the received stats to its caches.
            for (int i = 0; i < 10; i++)
            {
                client.RunCallbacks(false);
                Thread.Sleep(20);
            }

            callbackResult = result;
            return received;
        }

        private static string SafeAttribute(SAM.API.Client client, string id, string key)
        {
            try
            {
                return client.SteamUserStats.GetAchievementDisplayAttribute(id, key) ?? string.Empty;
            }
            catch
            {
                return string.Empty;
            }
        }

        private static int RunFarm(uint appId, string statePath, int parentProcessId)
        {
            Environment.SetEnvironmentVariable("SteamAppId", appId.ToString(CultureInfo.InvariantCulture));
            Environment.SetEnvironmentVariable("SteamGameId", appId.ToString(CultureInfo.InvariantCulture));

            bool initialized = false;

            try
            {
                try
                {
                    initialized = SteamAPI.Init();
                }
                catch (Exception ex)
                {
                    File.WriteAllText(statePath, "error:" + ex.Message);
                    return 4;
                }

                if (initialized == false)
                {
                    File.WriteAllText(statePath, "error:A Steam recusou a inicialização da sessão.");
                    return 4;
                }

                File.WriteAllText(statePath, "ready");

                var heartbeat = Stopwatch.StartNew();

                while (true)
                {
                    SteamAPI.RunCallbacks();
                    Thread.Sleep(100);

                    if (heartbeat.ElapsedMilliseconds >= 2000)
                    {
                        heartbeat.Restart();

                        if (parentProcessId > 0 && IsProcessAlive(parentProcessId) == false)
                        {
                            return 0;
                        }
                    }
                }
            }
            finally
            {
                if (initialized == true)
                {
                    try
                    {
                        SteamAPI.Shutdown();
                    }
                    catch
                    {
                        // The process is usually terminated by the UI.
                    }
                }
            }
        }

        private static bool IsProcessAlive(int processId)
        {
            try
            {
                using (Process.GetProcessById(processId))
                {
                    return true;
                }
            }
            catch
            {
                return false;
            }
        }

        private static int RunClear(uint appId, int holdSeconds)
        {
            // Safety guard: only the three Steam apps that overwrite the recent
            // activity list may ever be launched by the clear feature.
            if (appId != 635240 && appId != 635241 && appId != 635242)
            {
                return 66;
            }

            Environment.SetEnvironmentVariable("SteamAppId", appId.ToString(CultureInfo.InvariantCulture));
            Environment.SetEnvironmentVariable("SteamGameId", appId.ToString(CultureInfo.InvariantCulture));

            bool initialized = false;

            try
            {
                try
                {
                    initialized = SteamAPI.Init();
                }
                catch
                {
                    return 4;
                }

                if (initialized == false)
                {
                    return 4;
                }

                var stopwatch = Stopwatch.StartNew();
                while (stopwatch.Elapsed.TotalSeconds < holdSeconds)
                {
                    SteamAPI.RunCallbacks();
                    Thread.Sleep(50);
                }

                return 0;
            }
            finally
            {
                if (initialized == true)
                {
                    try
                    {
                        SteamAPI.Shutdown();
                    }
                    catch
                    {
                        // Ignore shutdown failures in the throwaway worker.
                    }
                }
            }
        }

        private static int RunLibraryDump(string outputPath)
        {
            var dump = new LibraryDump();

            try
            {
                var environment = SteamEnvironment.Detect();
                dump.SteamPath = environment.InstallPath;
                dump.PersonaName = environment.PersonaName;

                using (var client = new SAM.API.Client())
                {
                    client.Initialize(0);
                    dump.Games = LibraryService.Load(environment, client)
                    .Select(g => new GameDump
                    {
                        AppId = g.AppId,
                        Name = g.Name,
                        PlaytimeMinutes = g.PlaytimeMinutes,
                        LastPlayed = g.LastPlayed,
                    })
                    .ToList();
                }

                dump.Ok = true;
            }
            catch (Exception ex)
            {
                dump.Ok = false;
                dump.Error = ex.ToString();
            }

            WriteJson(outputPath, dump);
            return dump.Ok ? 0 : 1;
        }

        private static void WriteJson<T>(string path, T value)
        {
            Json.Write(path, value);
        }

        private static void TryWriteDiagnostics(string path, Exception ex)
        {
            if (string.IsNullOrEmpty(path) == true)
            {
                return;
            }

            try
            {
                File.WriteAllText(path + ".log", ex.ToString());
            }
            catch
            {
                // Nothing else to do.
            }
        }

        private static void TryWriteErrorFile(string path, Exception ex)
        {
            if (string.IsNullOrEmpty(path) == true)
            {
                return;
            }

            try
            {
                Json.Write(path, new ErrorPayload { Ok = false, Error = ex.Message });
            }
            catch
            {
                // Nothing else to do.
            }
        }
    }
}
