using System;
using System.IO;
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

            if (WorkerHost.IsWorkerMode(e.Args) == true)
            {
                int exitCode = WorkerHost.Run(e.Args);
                this.Shutdown(exitCode);
                return;
            }

            try
            {
                var window = new MainWindow();
                this.MainWindow = window;
                window.Show();
            }
            catch (Exception ex)
            {
                WriteCrashLog(ex);
                MessageBox.Show(
                    "Não foi possível abrir o SAManager.\n\n" + ex.Message,
                    "SAManager",
                    MessageBoxButton.OK,
                    MessageBoxImage.Error);
                this.Shutdown(1);
            }
        }

        private void OnDispatcherUnhandledException(object sender, DispatcherUnhandledExceptionEventArgs e)
        {
            WriteCrashLog(e.Exception);
            MessageBox.Show(
                "Ocorreu um erro inesperado.\n\n" + e.Exception.Message,
                "SAManager",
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
