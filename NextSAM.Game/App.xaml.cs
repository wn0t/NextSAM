using System;
using System.IO;
using System.Linq;
using System.Windows;
using System.Windows.Threading;

namespace SAM.Game
{
    public partial class App : Application
    {
        protected override void OnStartup(StartupEventArgs e)
        {
            base.OnStartup(e);

            this.DispatcherUnhandledException += this.OnDispatcherUnhandledException;

            bool hadSettings = File.Exists(AppPaths.SettingsFile);
            var settings = SettingsStore.Load();

            // Persist the default theme on the very first launch so the user's
            // choice is remembered even before they open Preferences.
            if (hadSettings == false || string.IsNullOrEmpty(settings.Theme) == true)
            {
                settings.Theme = ThemeManager.Serialize(ThemeManager.Current);
                SettingsStore.Save(settings);
            }

            ThemeManager.Apply(ThemeManager.Parse(settings.Theme));
            LanguageManager.Apply(LanguageManager.Parse(settings.Language));

            if (TryRunAccountSwitch(e.Args) == true)
            {
                return;
            }

            if (WorkerHost.IsWorkerMode(e.Args) == true)
            {
                int exitCode = WorkerHost.Run(e.Args);
                this.Shutdown(exitCode);
                return;
            }

            // First interactive launch: let the user pick the interface language.
            if (string.IsNullOrEmpty(settings.Language) == true)
            {
                // The picker is the only window open at this point; without this,
                // closing it would shut the application down before the main window.
                this.ShutdownMode = ShutdownMode.OnExplicitShutdown;

                var picker = new LanguageWindow();
                picker.ShowDialog();

                settings.Language = LanguageManager.Serialize(picker.SelectedLanguage);
                SettingsStore.Save(settings);
                LanguageManager.Apply(picker.SelectedLanguage);
            }

            try
            {
                var window = new MainWindow();
                this.MainWindow = window;
                window.Show();
                this.ShutdownMode = ShutdownMode.OnMainWindowClose;
            }
            catch (Exception ex)
            {
                WriteCrashLog(ex);
                MessageBox.Show(
                    L.T("App.OpenFailed") + "\n\n" + ex.Message,
                    "NextSAM",
                    MessageBoxButton.OK,
                    MessageBoxImage.Error);
                this.Shutdown(1);
            }
        }

        /// <summary>
        /// Headless fast account switch: --switch &lt;AccountName&gt; [--silent].
        /// Runs before any window is created and exits as soon as Steam starts.
        /// </summary>
        private bool TryRunAccountSwitch(string[] args)
        {
            if (args == null || args.Length < 2 ||
                string.Equals(args[0], "--switch", StringComparison.OrdinalIgnoreCase) == false)
            {
                return false;
            }

            string accountName = args[1];
            bool silent = args.Any(a => string.Equals(a, "--silent", StringComparison.OrdinalIgnoreCase));

            int exitCode;
            try
            {
                var environment = SteamEnvironment.Detect();
                var service = new SteamAccountService(environment.InstallPath);
                var result = service.SwitchAccount(accountName, silent);
                exitCode = result.Ok ? 0 : 1;

                if (result.Ok == false)
                {
                    WriteCrashLog(new InvalidOperationException(result.Error));
                }
            }
            catch (Exception ex)
            {
                WriteCrashLog(ex);
                exitCode = 1;
            }

            this.Shutdown(exitCode);
            return true;
        }

        private void OnDispatcherUnhandledException(object sender, DispatcherUnhandledExceptionEventArgs e)
        {
            WriteCrashLog(e.Exception);
            MessageBox.Show(
                L.T("App.UnexpectedError") + "\n\n" + e.Exception.Message,
                "NextSAM",
                MessageBoxButton.OK,
                MessageBoxImage.Error);
            e.Handled = true;
        }

        private static void WriteCrashLog(Exception exception)
        {
            try
            {
                AppPaths.EnsureDirectories();
                File.WriteAllText(
                    Path.Combine(AppPaths.DataDirectory, "crash.log"),
                    DateTime.Now.ToString("u") + Environment.NewLine + exception);
            }
            catch
            {
                // Logging must never mask the original error.
            }
        }
    }
}
