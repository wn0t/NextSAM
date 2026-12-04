using System;
using System.Linq;
using System.Windows;

namespace SAM.Game
{
    internal enum AppTheme
    {
        OledDark,
        CleanLight,
    }

    /// <summary>
    /// Applies one of the palette dictionaries at runtime. Every brush in the
    /// UI is referenced with DynamicResource so swapping the dictionary updates
    /// all screens instantly, without recreating the window.
    /// </summary>
    internal static class ThemeManager
    {
        private const string DarkSource = "Themes/OLEDDark.xaml";
        private const string LightSource = "Themes/CleanLight.xaml";

        public static AppTheme Current { get; private set; } = AppTheme.OledDark;

        public static event EventHandler Changed;

        public static AppTheme Parse(string value)
        {
            return string.Equals(value, "CleanLight", StringComparison.OrdinalIgnoreCase)
                ? AppTheme.CleanLight
                : AppTheme.OledDark;
        }

        public static string Serialize(AppTheme theme)
        {
            return theme == AppTheme.CleanLight ? "CleanLight" : "OledDark";
        }

        public static void Apply(AppTheme theme)
        {
            var app = Application.Current;
            if (app == null)
            {
                return;
            }

            var dictionaries = app.Resources.MergedDictionaries;
            var previous = dictionaries
                .FirstOrDefault(d => d.Source != null &&
                    (d.Source.OriginalString.EndsWith("OLEDDark.xaml", StringComparison.OrdinalIgnoreCase) ||
                     d.Source.OriginalString.EndsWith("CleanLight.xaml", StringComparison.OrdinalIgnoreCase)));

            if (previous != null)
            {
                dictionaries.Remove(previous);
            }

            var palette = new ResourceDictionary
            {
                Source = new Uri(theme == AppTheme.CleanLight ? LightSource : DarkSource, UriKind.Relative),
            };

            try
            {
                dictionaries.Add(palette);
            }
            catch
            {
                // Restore the previous palette rather than leaving the UI unthemed.
                if (previous != null)
                {
                    dictionaries.Add(previous);
                }

                throw;
            }

            Current = theme;
            Changed?.Invoke(null, EventArgs.Empty);
        }
    }
}
