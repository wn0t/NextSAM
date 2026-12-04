using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.IO;
using System.Linq;
using System.Reflection;
using System.Text;
using System.Threading;
using System.Threading.Tasks;

namespace SAM.Game
{
    internal static class SteamWorkerClient
    {
        private static readonly uint[] ActivityClearApps = { 635240, 635241, 635242 };

        private static string ExecutablePath
        {
            get
            {
                string location = Assembly.GetEntryAssembly()?.Location;
                if (string.IsNullOrEmpty(location) == false)
                {
                    return location;
                }

                return Process.GetCurrentProcess().MainModule.FileName;
            }
        }

        private static string TempDirectory
        {
            get
            {
                string path = Path.Combine(Path.GetTempPath(), "SAManager");
                Directory.CreateDirectory(path);
                return path;
            }
        }

        public static async Task<StatsPayload> GetStatsAsync(uint appId)
        {
            string output = Path.Combine(
                TempDirectory,
                "stats_" + appId.ToString() + "_" + Guid.NewGuid().ToString("N") + ".json");

            try
            {
                using (var process = StartWorker("--stats " + appId + " \"" + output + "\""))
                {
                    if (process == null)
                    {
                        return FailedStats("Não foi possível abrir a sessão da Steam.");
                    }

                    await Task.Run(() => process.WaitForExit(20000));
                    if (File.Exists(output) == false)
                    {
                        return FailedStats("A Steam não respondeu a tempo. Abra a Steam e tente novamente.");
                    }

                    return Deserialize<StatsPayload>(output) ??
                           FailedStats("Resposta inválida da Steam.");
                }
            }
            catch (Exception ex)
            {
                return FailedStats(ex.Message);
            }
            finally
            {
                TryDelete(output);
            }
        }

        public static async Task<ApplyPayload> ApplyAsync(
            uint appId,
            IEnumerable<KeyValuePair<string, bool>> changes)
        {
            string changesPath = Path.Combine(
                TempDirectory,
                "apply_" + appId.ToString() + "_" + Guid.NewGuid().ToString("N") + ".txt");
            string output = Path.Combine(
                TempDirectory,
                "apply_" + appId.ToString() + "_" + Guid.NewGuid().ToString("N") + ".json");

            try
            {
                var builder = new StringBuilder();
                foreach (var change in changes)
                {
                    builder.Append(change.Key).Append('=').Append(change.Value ? '1' : '0').AppendLine();
                }
                File.WriteAllText(changesPath, builder.ToString());

                using (var process = StartWorker(
                    "--apply " + appId + " \"" + changesPath + "\" \"" + output + "\""))
                {
                    if (process == null)
                    {
                        return new ApplyPayload { Ok = false, Error = "Não foi possível abrir a sessão da Steam." };
                    }

                    await Task.Run(() => process.WaitForExit(25000));
                    if (File.Exists(output) == false)
                    {
                        return new ApplyPayload { Ok = false, Error = "A Steam não respondeu a tempo." };
                    }

                    return Deserialize<ApplyPayload>(output) ??
                           new ApplyPayload { Ok = false, Error = "Resposta inválida da Steam." };
                }
            }
            catch (Exception ex)
            {
                return new ApplyPayload { Ok = false, Error = ex.Message };
            }
            finally
            {
                TryDelete(changesPath);
                TryDelete(output);
            }
        }

        public static async Task<int> ClearActivityAsync(IProgress<string> progress)
        {
            var processes = new List<Process>();
            var tasks = new List<Task<bool>>();

            try
            {
                progress?.Report("Iniciando sessões de limpeza...");

                foreach (uint appId in ActivityClearApps)
                {
                    var process = StartWorker("--clear " + appId + " 4");
                    if (process == null)
                    {
                        continue;
                    }

                    processes.Add(process);
                    tasks.Add(Task.Run(() => process.WaitForExit(20000) && process.ExitCode == 0));
                }

                if (processes.Count == 0)
                {
                    return 0;
                }

                progress?.Report("Registrando sessões na Steam...");
                bool[] results = await Task.WhenAll(tasks);
                return results.Count(r => r);
            }
            finally
            {
                foreach (var process in processes)
                {
                    try
                    {
                        if (process.HasExited == false)
                        {
                            process.Kill();
                        }
                    }
                    catch
                    {
                        // Best effort cleanup.
                    }

                    process.Dispose();
                }
            }
        }

        public static async Task<List<FarmSession>> StartFarmAsync(IReadOnlyList<uint> appIds)
        {
            var pending = new List<PendingFarm>();
            var sessions = new List<FarmSession>();
            int parentProcessId = Process.GetCurrentProcess().Id;

            try
            {
                foreach (uint appId in appIds.Take(32))
                {
                    string state = Path.Combine(
                        TempDirectory,
                        "farm_" + appId.ToString() + "_" + Guid.NewGuid().ToString("N") + ".state");
                    TryDelete(state);

                    var process = StartWorker(
                        "--farm " + appId + " \"" + state + "\" " +
                        parentProcessId.ToString());
                    if (process != null)
                    {
                        pending.Add(new PendingFarm { Process = process, StateFile = state });
                    }
                }

                // All sessions start together, then we wait until each worker has
                // initialized its own Steam API pipe (one AppID per process).
                var deadline = DateTime.UtcNow.AddSeconds(25);

                while (pending.Count > 0 && DateTime.UtcNow < deadline)
                {
                    for (int i = pending.Count - 1; i >= 0; i--)
                    {
                        var item = pending[i];

                        if (item.Process.HasExited == true)
                        {
                            item.Process.Dispose();
                            TryDelete(item.StateFile);
                            pending.RemoveAt(i);
                            continue;
                        }

                        if (File.Exists(item.StateFile) == false)
                        {
                            continue;
                        }

                        string status;
                        try
                        {
                            status = File.ReadAllText(item.StateFile);
                        }
                        catch
                        {
                            continue;
                        }

                        if (status == "ready")
                        {
                            sessions.Add(new FarmSession(item.Process, item.StateFile));
                            pending.RemoveAt(i);
                        }
                        else if (status.StartsWith("error:", StringComparison.Ordinal) == true)
                        {
                            item.Process.Dispose();
                            TryDelete(item.StateFile);
                            pending.RemoveAt(i);
                        }
                    }

                    if (pending.Count > 0)
                    {
                        await Task.Delay(100);
                    }
                }
            }
            finally
            {
                foreach (var item in pending)
                {
                    try
                    {
                        if (item.Process.HasExited == false)
                        {
                            item.Process.Kill();
                        }
                    }
                    catch
                    {
                        // Best effort cleanup.
                    }

                    item.Process.Dispose();
                    TryDelete(item.StateFile);
                }
            }

            return sessions;
        }

        private sealed class PendingFarm
        {
            public Process Process;
            public string StateFile;
        }

        private static Process StartWorker(string arguments)
        {
            try
            {
                var info = new ProcessStartInfo
                {
                    FileName = ExecutablePath,
                    Arguments = arguments,
                    UseShellExecute = false,
                    CreateNoWindow = true,
                    WindowStyle = ProcessWindowStyle.Hidden,
                    WorkingDirectory = Path.GetDirectoryName(ExecutablePath),
                };

                return Process.Start(info);
            }
            catch
            {
                return null;
            }
        }

        private static T Deserialize<T>(string path) where T : class
        {
            try
            {
                return Json.Read<T>(path);
            }
            catch
            {
                return null;
            }
        }

        private static StatsPayload FailedStats(string error)
        {
            return new StatsPayload { Ok = false, Error = error };
        }

        private static void TryDelete(string path)
        {
            try
            {
                if (string.IsNullOrEmpty(path) == false && File.Exists(path) == true)
                {
                    File.Delete(path);
                }
            }
            catch
            {
                // Temp files are harmless.
            }
        }
    }

    internal sealed class FarmSession : IDisposable
    {
        private readonly Process _Process;
        private readonly string _StateFile;

        public FarmSession(Process process, string stateFile)
        {
            this._Process = process;
            this._StateFile = stateFile;
        }

        public bool IsRunning
        {
            get
            {
                try
                {
                    return this._Process.HasExited == false;
                }
                catch
                {
                    return false;
                }
            }
        }

        public void Dispose()
        {
            try
            {
                if (this._Process.HasExited == false)
                {
                    this._Process.Kill();
                    this._Process.WaitForExit(3000);
                }
            }
            catch
            {
                // The worker may have already stopped.
            }
            finally
            {
                this._Process.Dispose();
                try
                {
                    if (File.Exists(this._StateFile) == true)
                    {
                        File.Delete(this._StateFile);
                    }
                }
                catch
                {
                    // Ignore.
                }
            }
        }
    }
}
