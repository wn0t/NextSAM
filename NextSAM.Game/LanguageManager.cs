using System;
using System.Globalization;
using System.Linq;
using System.Windows;

namespace SAM.Game
{
    internal enum AppLanguage
    {
        PtBr,
        EnUs,
    }

    /// <summary>
    /// Swaps the localized string dictionaries at runtime and exposes helpers
    /// for the strings that are set from code (toasts, dialogs, status text).
    /// </summary>
    internal static class LanguageManager
    {
        private const string PortugueseSource = "Localization/Strings.pt-BR.xaml";
        private const string EnglishSource = "Localization/Strings.en-US.xaml";

        public static AppLanguage Current { get; private set; } = AppLanguage.PtBr;

        public static event EventHandler Changed;

        public static CultureInfo Culture => Current == AppLanguage.EnUs
            ? CultureInfo.GetCultureInfo("en-US")
            : CultureInfo.GetCultureInfo("pt-BR");

        public static AppLanguage Parse(string value)
        {
            return string.Equals(value, "en-US", StringComparison.OrdinalIgnoreCase)
                ? AppLanguage.EnUs
                : AppLanguage.PtBr;
        }

        public static string Serialize(AppLanguage language)
        {
            return language == AppLanguage.EnUs ? "en-US" : "pt-BR";
        }

        public static void Apply(AppLanguage language)
        {
            var app = Application.Current;
            if (app == null)
            {
                return;
            }

            var dictionaries = app.Resources.MergedDictionaries;
            var previous = dictionaries
                .FirstOrDefault(d => d.Source != null &&
                    (d.Source.OriginalString.EndsWith("Strings.pt-BR.xaml", StringComparison.OrdinalIgnoreCase) ||
                     d.Source.OriginalString.EndsWith("Strings.en-US.xaml", StringComparison.OrdinalIgnoreCase)));

            if (previous != null)
            {
                dictionaries.Remove(previous);
            }

            var strings = new ResourceDictionary
            {
                Source = new Uri(language == AppLanguage.EnUs ? EnglishSource : PortugueseSource, UriKind.Relative),
            };

            try
            {
                dictionaries.Add(strings);
            }
            catch
            {
                if (previous != null)
                {
                    dictionaries.Add(previous);
                }

                throw;
            }

            Current = language;
            Changed?.Invoke(null, EventArgs.Empty);
        }

        public static string T(string key)
        {
            try
            {
                string value = Application.Current?.TryFindResource(key) as string;
                return string.IsNullOrEmpty(value) ? key : value;
            }
            catch
            {
                return key;
            }
        }

        public static string F(string key, params object[] args)
        {
            try
            {
                return string.Format(Culture, T(key), args);
            }
            catch
            {
                return T(key);
            }
        }
    }

    /// <summary>Short alias used across the UI code.</summary>
    internal static class L
    {
        public static string T(string key) => LanguageManager.T(key);

        public static string F(string key, params object[] args) => LanguageManager.F(key, args);
    }
}
