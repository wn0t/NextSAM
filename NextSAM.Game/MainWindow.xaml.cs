using System;
using System.Collections.Generic;
using System.Collections.ObjectModel;
using System.ComponentModel;
using System.Diagnostics;
using System.Globalization;
using System.IO;
using System.Linq;
using System.Threading;
using System.Threading.Tasks;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Controls.Primitives;
using System.Windows.Input;
using System.Windows.Media;
using System.Windows.Threading;

namespace SAM.Game
{
    public partial class MainWindow : Window
    {
        private enum AppPage
        {
            Library,
            Achievements,
            Farm,
            Clear,
            Accounts,
            Preferences,
        }

        private const int MaxFarmGames = 32;

        private readonly ObservableCollection<GameEntry> _Games = new();
        private readonly ObservableCollection<GameEntry> _FarmGames = new();
        private readonly ObservableCollection<AchievementEntry> _Achievements = new();
        private readonly ObservableCollection<SteamAccount> _Accounts = new();
        private readonly List<GameEntry> _AllGames = new();
        private readonly Dictionary<uint, List<AchievementEntry>> _StatsCache = new();
        private readonly Dictionary<uint, StatsPayload> _PayloadCache = new();
        private readonly Dictionary<uint, Dictionary<string, double>> _RarityCache = new();

        private readonly AppSettings _Settings;
        private readonly DispatcherTimer _FarmTimer;
        private readonly DispatcherTimer _SafeModeTimer;
        private readonly DispatcherTimer _ToastTimer;

        private SteamEnvironment _Environment;
        private SAM.API.Client _SteamClient;
        private GameEntry _SelectedGame;
        private AppPage _Page = AppPage.Library;

        private bool _SteamConnected;
        private bool _Navigating;
        private bool _IsApplying;
        private bool _IsClearing;
        private bool _IsSafeModeCheckRunning;
        private bool _UpdatingFarmSelection;
        private bool _ThemeInitializing;
        private bool _SwitchingAccount;
        private bool _LanguageInitializing;
        private string _SteamConnectionError;
        private SteamAccountService _AccountService;
        private int _SortMode;
        private int _SelectionVersion;

        private readonly List<FarmSession> _FarmSessions = new();
        private bool _FarmActive;
        private DateTime _FarmStartedAt;
        private TimeSpan _FarmElapsed;

        public MainWindow()
        {
            this.InitializeComponent();

            this._Settings = SettingsStore.Load();
            this.GamesList.ItemsSource = this._Games;
            this.FarmGamesList.ItemsSource = this._FarmGames;
            this.AchievementsList.ItemsSource = this._Achievements;
            this.AccountsList.ItemsSource = this._Accounts;

            this._ThemeInitializing = true;
            this.LightThemeSegment.IsChecked = ThemeManager.Current == AppTheme.CleanLight;
            this.DarkThemeSegment.IsChecked = ThemeManager.Current == AppTheme.OledDark;
            this._ThemeInitializing = false;

            this._LanguageInitializing = true;
            this.PrefLangPt.IsChecked = LanguageManager.Current == AppLanguage.PtBr;
            this.PrefLangEn.IsChecked = LanguageManager.Current == AppLanguage.EnUs;
            this._LanguageInitializing = false;

            this._FarmTimer = new DispatcherTimer { Interval = TimeSpan.FromSeconds(1) };
            this._FarmTimer.Tick += this.OnFarmTick;

            this._SafeModeTimer = new DispatcherTimer { Interval = TimeSpan.FromSeconds(5) };
            this._SafeModeTimer.Tick += this.OnSafeModeTick;

            this._ToastTimer = new DispatcherTimer { Interval = TimeSpan.FromSeconds(4) };
            this._ToastTimer.Tick += (_, __) =>
            {
                this._ToastTimer.Stop();
                this.ToastBorder.Visibility = Visibility.Collapsed;
            };

            this.ApplySettingsToUi();
            this.UpdateFarmIdleUi();

            this.Loaded += this.OnLoaded;
            this.Closing += this.OnClosing;
        }

        private void OnLoaded(object sender, RoutedEventArgs e)
        {
            this.Loaded -= this.OnLoaded;
            AppPaths.EnsureDirectories();

            this.EnsureFarmUsageDay();
            this._Environment = SteamEnvironment.Detect();
            this._AccountService = new SteamAccountService(this._Environment.InstallPath);
            this.LoadAccounts();

            this.UserName.Text = this._Environment.PersonaName;
            this.UserInitial.Text = string.IsNullOrEmpty(this._Environment.PersonaName)
                ? "?"
                : this._Environment.PersonaName.Substring(0, 1).ToUpperInvariant();

            this.LoadAvatar();
            this.UpdatePreferencesAccountText();
            this.ConnectAndLoadAsync();
        }

        private void LoadAvatar()
        {
            var avatar = ImageLoader.LoadFile(this._Environment?.AvatarCachePath);
            if (avatar != null)
            {
                this.ShowAvatar(avatar);
                return;
            }

            _ = this.LoadRemoteAvatarAsync();
        }

        private async Task LoadRemoteAvatarAsync()
        {
            if (this._Environment == null || this._Environment.SteamId64 == 0)
            {
                return;
            }

            string url = await SteamProfileService.GetAvatarUrlAsync(this._Environment.SteamId64);
            if (string.IsNullOrEmpty(url) == true)
            {
                return;
            }

            var image = await ImageLoader.LoadAsync(
                "avatar_" + this._Environment.SteamId64.ToString(CultureInfo.InvariantCulture), url);

            if (image != null)
            {
                this.ShowAvatar(image);
            }
        }

        private void ShowAvatar(System.Windows.Media.ImageSource image)
        {
            this.UserAvatarBrush.ImageSource = image;
            this.UserAvatarEllipse.Visibility = Visibility.Visible;
            this.UserInitial.Visibility = Visibility.Collapsed;
        }

        private void ConnectAndLoadAsync()
        {
            this.GamesCountLabel.Text = L.T("Steam.Loading");

            try
            {
                this._SteamClient = new SAM.API.Client();
                this._SteamClient.Initialize(0);
                this._SteamConnected = true;
                this.SetSteamStatus(true);
            }
            catch (Exception ex)
            {
                this._SteamConnected = false;
                this._SteamConnectionError = ex.Message;
                this.SetSteamStatus(false);
                this.ShowToast(L.T("Steam.NotOpen"));
                this.UpdatePreferencesAccountText();
            }

            this.LoadLibrary();

            if (this._SteamConnected == false)
            {
                this.SyncButton.IsEnabled = true;
            }
        }

        private void UpdatePreferencesAccountText()
        {
            if (this._Environment == null)
            {
                return;
            }

            string text = L.F("Steam.AccountDetected", this._Environment.PersonaName);
            text += Environment.NewLine;
            text += string.IsNullOrEmpty(this._Environment.InstallPath) == false
                ? L.F("Steam.Folder", this._Environment.InstallPath)
                : L.T("Steam.FolderMissing");

            if (this._SteamConnected == false && string.IsNullOrEmpty(this._SteamConnectionError) == false)
            {
                text += Environment.NewLine + L.F("Steam.DisconnectedDetail", this._SteamConnectionError);
            }

            this.PreferencesAccountText.Text = text;
        }

        private void SetSteamStatus(bool connected)
        {
            this.SteamStatusDot.Fill = (Brush)this.FindResource(connected ? "GreenBrush" : "DangerBrush");
            this.SteamStatusText.Text = connected ? L.T("Steam.Connected") : L.T("Steam.Disconnected");
            this.UserStatus.Text = connected ? L.T("Common.Online") : L.T("Common.Offline");
            this.UserStatusDot.Fill = (Brush)this.FindResource(connected ? "GreenBrush" : "DimBrush");
        }

        private void LoadLibrary()
        {
            List<GameEntry> games;
            try
            {
                games = LibraryService.Load(this._Environment, this._SteamConnected ? this._SteamClient : null);
            }
            catch
            {
                games = new List<GameEntry>();
            }

            var farmSelection = new HashSet<uint>(
                this._AllGames.Where(g => g.IsFarmSelected).Select(g => g.AppId));

            this._AllGames.Clear();
            this._AllGames.AddRange(games);

            foreach (var game in this._AllGames)
            {
                game.IsFarmSelected = farmSelection.Contains(game.AppId);
            }

            this.RebuildGameList();
            this.RebuildFarmGames();
            this.LoadCovers(this._Games.Take(60).ToList());
            this.ClearSelectedGame();

            if (this._Games.Count == 0)
            {
                this.AchievementsEmptyText.Text = this._SteamConnected
                    ? L.T("Library.NoLocal")
                    : L.T("Library.OpenToSync");
                this.AchievementsEmptyText.Visibility = Visibility.Visible;
                this.AchievementsLoadingText.Visibility = Visibility.Collapsed;

                if (this._SteamConnected == false)
                {
                    this.EmptyLibraryText.Text = L.T("Library.DisconnectedTitle");
                    this.EmptyLibraryText.Visibility = Visibility.Visible;
                }

                return;
            }

            this.EmptyLibraryText.Visibility = Visibility.Collapsed;

            // Importante: carregar a biblioteca não abre nenhuma sessão da Steam.
            // As conquistas e o farm só iniciam quando o usuário escolhe um jogo.
        }

        private void LoadCovers(List<GameEntry> games)
        {
            _ = this.LoadCoversAsync(games);
        }

        private async Task LoadCoversAsync(List<GameEntry> games)
        {
            using (var limiter = new SemaphoreSlim(4))
            {
                var tasks = games.Where(g => g.CoverImage == null).Select(async game =>
                {
                    await limiter.WaitAsync();
                    try
                    {
                        var image = await ImageLoader.LoadAsync(
                            "cover_" + game.AppId.ToString(CultureInfo.InvariantCulture),
                            SteamImages.CoverUrls(game.AppId));

                        if (image != null)
                        {
                            game.CoverImage = image;
                        }
                    }
                    finally
                    {
                        limiter.Release();
                    }
                });

                await Task.WhenAll(tasks);
            }
        }

        private void ClearSelectedGame()
        {
            if (this._SelectedGame != null)
            {
                this._SelectedGame.IsSelected = false;
                this._SelectedGame = null;
            }

            this._Achievements.Clear();
            this.AchievementsLoadingText.Visibility = Visibility.Collapsed;
            this.AchievementsEmptyText.Text = L.T("Ach.ClickGame");
            this.AchievementsEmptyText.Visibility = Visibility.Visible;
            this.UnlockAllButton.IsEnabled = false;
            this.ApplyButton.IsEnabled = false;
            this.UpdateSelectionSummary();

            this.HeroAppId.Text = L.F("Hero.AppId", "—");
            this.HeroTitle.Text = L.T("Hero.SelectedGame");
            this.HeroPlaytime.Text = "0h";
            this.HeroAchievements.Text = L.T("Common.None");
            this.HeroProgress.Text = L.T("Common.None");
            this.HeroBrush.ImageSource = null;
        }

        /// <summary>
        /// Shows the confirmation pane before any Steam session is opened.
        /// Merely selecting a game never starts an AppID worker.
        /// </summary>
        private async Task ShowGamePromptAsync(GameEntry game)
        {
            if (this._SelectedGame != null)
            {
                this._SelectedGame.IsSelected = false;
            }

            this._SelectedGame = game;
            game.IsSelected = true;
            this.UpdateHero(game);

            this.GamePromptTitle.Text = L.F("Prompt.OpenTitle", game.Name);
            this.GamePromptSubtitle.Text = L.T("Prompt.DescShort");
            this.GamePromptOverlay.Visibility = Visibility.Visible;

            await this.LoadHeroAsync(game);
        }

        private async void OnPromptAchievementsClick(object sender, RoutedEventArgs e)
        {
            this.GamePromptOverlay.Visibility = Visibility.Collapsed;

            if (this._SelectedGame == null)
            {
                return;
            }

            if (this._FarmActive == true)
            {
                this.StopFarm(L.T("Farm.StoppedForManage"));
            }

            this.NavigateTab(() => this.AchievementsTab.IsChecked = true);
            this.AchievementsPanel.Visibility = Visibility.Visible;
            this.FarmPanel.Visibility = Visibility.Collapsed;
            await this.SelectGameAsync(this._SelectedGame, true);
        }

        private void OnPromptFarmClick(object sender, RoutedEventArgs e)
        {
            this.GamePromptOverlay.Visibility = Visibility.Collapsed;

            var game = this._SelectedGame;
            if (game == null)
            {
                return;
            }

            if (this._FarmActive == false && game.IsFarmSelected == false)
            {
                game.IsFarmSelected = true;
            }

            this.UpdateFarmSelectionCount();
            this.NavigateTab(() => this.FarmNav.IsChecked = true);
            this.ShowPage(AppPage.Farm);
            this.ShowToast(L.F("Farm.Marked", game.Name));
        }

        private void OnCancelGamePromptClick(object sender, RoutedEventArgs e)
        {
            this.GamePromptOverlay.Visibility = Visibility.Collapsed;
            this.ClearSelectedGame();
        }

        private async Task SelectGameAsync(GameEntry game, bool forceReload)
        {
            if (game == null)
            {
                return;
            }

            if (this._FarmActive == true && this._SelectedGame != null && this._SelectedGame.AppId != game.AppId)
            {
                this.StopFarm(L.T("Farm.StoppedForGame"));
            }

            int version = ++this._SelectionVersion;

            if (this._SelectedGame != null)
            {
                this._SelectedGame.IsSelected = false;
            }

            this._SelectedGame = game;
            game.IsSelected = true;

            this.UpdateHero(game);
            this._Achievements.Clear();
            this.AchievementsEmptyText.Visibility = Visibility.Collapsed;
            this.AchievementsLoadingText.Visibility = Visibility.Visible;
            this.UnlockAllButton.IsEnabled = false;
            this.ApplyButton.IsEnabled = false;
            this.UpdateSelectionSummary();

            await this.LoadHeroAsync(game);

            if (version != this._SelectionVersion)
            {
                return;
            }

            await this.LoadAchievementsAsync(game, forceReload, version);
        }

        private void UpdateHero(GameEntry game)
        {
            this.HeroAppId.Text = L.F("Hero.AppId", game.AppId.ToString(CultureInfo.InvariantCulture));
            this.HeroTitle.Text = game.Name;
            this.HeroPlaytime.Text = game.PlaytimeHoursLabel;
            this.HeroAchievements.Text = game.AchievedLabel;
            this.HeroProgress.Text = game.ProgressLabel;
            this.HeroBrush.ImageSource = game.HeroImage;
        }

        private async Task LoadHeroAsync(GameEntry game)
        {
            if (game.HeroImage != null)
            {
                if (this._SelectedGame == game)
                {
                    this.HeroBrush.ImageSource = game.HeroImage;
                }
                return;
            }

            var image = await ImageLoader.LoadAsync(
                "hero_" + game.AppId.ToString(CultureInfo.InvariantCulture),
                SteamImages.HeroUrls(game.AppId));

            if (image != null)
            {
                game.HeroImage = image;
                if (this._SelectedGame == game)
                {
                    this.HeroBrush.ImageSource = image;
                }
            }
        }

        private async Task LoadAchievementsAsync(GameEntry game, bool forceReload, int version)
        {
            this.AchievementsLoadingText.Visibility = Visibility.Visible;

            List<AchievementEntry> entries = null;

            if (forceReload == false && this._StatsCache.TryGetValue(game.AppId, out var cached) == true)
            {
                entries = cached;
            }
            else if (forceReload == false && this._PayloadCache.TryGetValue(game.AppId, out var payload) == true)
            {
                entries = this.CreateAchievements(game, payload);
                this._StatsCache[game.AppId] = entries;
            }

            if (entries == null)
            {
                var stats = await SteamWorkerClient.GetStatsAsync(game.AppId);

                if (version != this._SelectionVersion)
                {
                    return;
                }

                if (stats.Ok == false)
                {
                    this.AchievementsLoadingText.Visibility = Visibility.Collapsed;
                    this.AchievementsEmptyText.Text = stats.Error ?? L.T("Ach.LoadFailed");
                    this.AchievementsEmptyText.Visibility = Visibility.Visible;
                    this.SyncButton.IsEnabled = true;
                    return;
                }

                this._PayloadCache[game.AppId] = stats;
                entries = this.CreateAchievements(game, stats);
                this._StatsCache[game.AppId] = entries;
            }

            if (version != this._SelectionVersion)
            {
                return;
            }

            this.PopulateAchievements(entries);

            int achieved = entries.Count(a => a.IsAchieved);
            this.ApplyGameProgress(game, achieved, entries.Count);
            this.HeroAchievements.Text = game.AchievedLabel;
            this.HeroProgress.Text = game.ProgressLabel;

            _ = this.LoadRarityAsync(game.AppId, entries);
        }

        private List<AchievementEntry> CreateAchievements(GameEntry game, StatsPayload payload)
        {
            var entries = new List<AchievementEntry>(payload.Achievements.Count);

            foreach (var achievement in payload.Achievements)
            {
                entries.Add(new AchievementEntry
                {
                    AppId = game.AppId,
                    Id = achievement.Id,
                    Name = achievement.Name,
                    Description = achievement.Description,
                    Hidden = achievement.Hidden,
                    IsAchieved = achievement.Achieved,
                    OriginalAchieved = achievement.Achieved,
                    IconHash = achievement.Icon,
                });
            }

            return entries;
        }

        private void PopulateAchievements(List<AchievementEntry> entries)
        {
            this.AchievementsLoadingText.Visibility = Visibility.Collapsed;
            this.AchievementsEmptyText.Visibility = entries.Count == 0 ? Visibility.Visible : Visibility.Collapsed;
            this.AchievementsEmptyText.Text = L.T("Ach.None");

            foreach (var entry in entries)
            {
                entry.PropertyChanged += (_, __) => this.UpdateSelectionSummary();
                this._Achievements.Add(entry);
                _ = this.LoadIconAsync(entry);
            }

            this.UnlockAllButton.IsEnabled = entries.Count > 0;
            this.ApplyButton.IsEnabled = entries.Count > 0;
            this.UpdateSelectionSummary();
        }

        private async Task LoadIconAsync(AchievementEntry entry)
        {
            if (string.IsNullOrEmpty(entry.IconHash) == true)
            {
                return;
            }

            var image = await ImageLoader.LoadAsync(
                "ach_" + entry.AppId.ToString(CultureInfo.InvariantCulture) + "_" + entry.IconHash,
                SteamImages.AchievementIconUrl(entry.AppId, entry.IconHash));

            if (image != null)
            {
                entry.IconImage = image;
            }
        }

        private async Task LoadRarityAsync(uint appId, List<AchievementEntry> entries)
        {
            if (this._RarityCache.TryGetValue(appId, out var cached) == false)
            {
                cached = await RarityService.GetAsync(appId);
                this._RarityCache[appId] = cached;
            }

            foreach (var entry in entries)
            {
                if (cached.TryGetValue(entry.Id, out double percent) == true)
                {
                    entry.Rarity = percent;
                }
            }
        }

        private void ApplyGameProgress(GameEntry game, int achieved, int total)
        {
            game.AchievedCount = achieved;
            game.TotalCount = total;

            if (this._SelectedGame == game)
            {
                this.HeroAchievements.Text = game.AchievedLabel;
                this.HeroProgress.Text = game.ProgressLabel;
            }
        }

        private void UpdateSelectionSummary()
        {
            int achieved = this._Achievements.Count(a => a.IsAchieved);
            this.SelectionSummary.Text = L.F("Ach.Selection", achieved, this._Achievements.Count);

            this.SelectionDot.Fill = (Brush)this.FindResource("AccentBrush");
        }

        private void RebuildGameList()
        {
            string search = this.SearchBox.Text?.Trim();

            IEnumerable<GameEntry> query = this._AllGames;

            if (string.IsNullOrEmpty(search) == false)
            {
                query = query.Where(g =>
                    g.Name.IndexOf(search, StringComparison.CurrentCultureIgnoreCase) >= 0);
            }

            query = this._SortMode switch
            {
                1 => query.OrderByDescending(g => g.PlaytimeMinutes).ThenBy(g => g.Name, StringComparer.CurrentCultureIgnoreCase),
                2 => query.OrderBy(g => g.Name, StringComparer.CurrentCultureIgnoreCase),
                _ => query.OrderByDescending(g => g.LastPlayed).ThenBy(g => g.Name, StringComparer.CurrentCultureIgnoreCase),
            };

            this._Games.Clear();
            foreach (var game in query)
            {
                this._Games.Add(game);
            }

            this.GamesCountLabel.Text = L.F(
                this._Games.Count == 1 ? "Library.CountOne" : "Library.CountMany",
                this._Games.Count);

            this.EmptyLibraryText.Visibility = this._Games.Count == 0 ? Visibility.Visible : Visibility.Collapsed;
            if (this._Games.Count == 0)
            {
                this.EmptyLibraryText.Text = string.IsNullOrEmpty(search) == true
                    ? L.T("Library.Empty")
                    : L.T("Library.EmptySearch");
            }

            this.LoadCovers(this._Games.Take(40).ToList());
        }

        private void UpdateSortLabel()
        {
            this.SortLabel.Text = this._SortMode switch
            {
                1 => L.T("Library.SortPlaytime"),
                2 => L.T("Library.SortName"),
                _ => L.T("Library.SortRecent"),
            };
        }

        private void ShowPage(AppPage page)
        {
            this._Page = page;

            bool showLibrary = page == AppPage.Library;
            this.LibraryPanel.Visibility = showLibrary ? Visibility.Visible : Visibility.Collapsed;
            this.LibraryColumn.Width = showLibrary ? new GridLength(300) : new GridLength(0);
            this.GapColumn.Width = showLibrary ? new GridLength(16) : new GridLength(0);

            this.UpdatePageTitle();

            bool gamePage = page == AppPage.Library || page == AppPage.Achievements || page == AppPage.Farm;
            this.GameDetail.Visibility = gamePage ? Visibility.Visible : Visibility.Collapsed;
            this.ClearPage.Visibility = page == AppPage.Clear ? Visibility.Visible : Visibility.Collapsed;
            this.AccountsPage.Visibility = page == AppPage.Accounts ? Visibility.Visible : Visibility.Collapsed;
            this.PreferencesPage.Visibility = page == AppPage.Preferences ? Visibility.Visible : Visibility.Collapsed;

            if (page == AppPage.Accounts)
            {
                this.LoadAccounts();
            }

            if (page == AppPage.Achievements)
            {
                if (this.AchievementsTab.IsChecked != true)
                {
                    this.NavigateTab(() => this.AchievementsTab.IsChecked = true);
                }

                this.AchievementsPanel.Visibility = Visibility.Visible;
                this.FarmPanel.Visibility = Visibility.Collapsed;
            }
            else if (page == AppPage.Farm)
            {
                if (this.FarmTab.IsChecked != true)
                {
                    this.NavigateTab(() => this.FarmTab.IsChecked = true);
                }

                this.AchievementsPanel.Visibility = Visibility.Collapsed;
                this.FarmPanel.Visibility = Visibility.Visible;
            }
        }

        private void UpdatePageTitle()
        {
            this.PageTitle.Text = this._Page switch
            {
                AppPage.Achievements => L.T("Header.Achievements"),
                AppPage.Farm => L.T("Header.Farm"),
                AppPage.Clear => L.T("Header.Clear"),
                AppPage.Accounts => L.T("Header.Accounts"),
                AppPage.Preferences => L.T("Header.Preferences"),
                _ => L.T("Header.Library"),
            };
        }

        private void NavigateTab(Action action)
        {
            this._Navigating = true;
            try
            {
                action();
            }
            finally
            {
                this._Navigating = false;
            }
        }

        private void OnNavChecked(object sender, RoutedEventArgs e)
        {
            if (this.IsLoaded == false || this._Navigating == true)
            {
                return;
            }

            if (sender is not RadioButton radio || radio.Tag is not string tag)
            {
                return;
            }

            switch (tag)
            {
                case "library":
                    this.ShowPage(AppPage.Library);
                    break;
                case "achievements":
                    this.ShowPage(AppPage.Achievements);
                    break;
                case "farm":
                    this.ShowPage(AppPage.Farm);
                    break;
                case "clear":
                    this.ShowPage(AppPage.Clear);
                    break;
                case "accounts":
                    this.ShowPage(AppPage.Accounts);
                    break;
                case "preferences":
                    this.ShowPage(AppPage.Preferences);
                    break;
            }
        }

        private void OnUserCardClick(object sender, MouseButtonEventArgs e)
        {
            this.NavigateTab(() => this.AccountsNav.IsChecked = true);
            this.ShowPage(AppPage.Accounts);
        }

        private void OnLanguagePreferenceChecked(object sender, RoutedEventArgs e)
        {
            if (this._LanguageInitializing == true ||
                sender is not RadioButton radio || radio.Tag is not string tag)
            {
                return;
            }

            this.ApplyLanguage(LanguageManager.Parse(tag));
        }

        private void ApplyLanguage(AppLanguage language)
        {
            if (LanguageManager.Current == language)
            {
                return;
            }

            this._Settings.Language = LanguageManager.Serialize(language);
            SettingsStore.Save(this._Settings);

            try
            {
                LanguageManager.Apply(language);
            }
            catch (Exception ex)
            {
                this.ShowToast(ex.Message);
                return;
            }

            this._LanguageInitializing = true;
            this.PrefLangPt.IsChecked = language == AppLanguage.PtBr;
            this.PrefLangEn.IsChecked = language == AppLanguage.EnUs;
            this._LanguageInitializing = false;

            this.RefreshLocalizedText();
        }

        private void RefreshLocalizedText()
        {
            this.SyncButtonText.Text = L.T("Common.Sync");
            this.UpdatePageTitle();
            this.SetSteamStatus(this._SteamConnected);
            this.UpdatePreferencesAccountText();
            this.UpdateSortLabel();
            this.UpdateSelectionSummary();
            this.UpdateFarmIdleUi();
            this.UpdateFarmActiveUi(this._FarmActive);
            this.RebuildGameList();
            this.RebuildFarmGames();
            this.LoadAccounts();

            if (this._SelectedGame == null)
            {
                this.AchievementsEmptyText.Text = L.T("Ach.ClickGame");
            }

            if (this.GamePromptOverlay.Visibility == Visibility.Visible && this._SelectedGame != null)
            {
                this.GamePromptTitle.Text = L.F("Prompt.OpenTitle", this._SelectedGame.Name);
                this.GamePromptSubtitle.Text = L.T("Prompt.DescShort");
            }
        }

        private void OnLightThemeChecked(object sender, RoutedEventArgs e)
        {
            this.ApplyTheme(AppTheme.CleanLight);
        }

        private void OnDarkThemeChecked(object sender, RoutedEventArgs e)
        {
            this.ApplyTheme(AppTheme.OledDark);
        }

        private void ApplyTheme(AppTheme theme)
        {
            if (this._ThemeInitializing == true || ThemeManager.Current == theme)
            {
                return;
            }

            // Save before applying so the preference survives even if the UI fails.
            this._Settings.Theme = ThemeManager.Serialize(theme);
            SettingsStore.Save(this._Settings);

            try
            {
                ThemeManager.Apply(theme);
            }
            catch (Exception ex)
            {
                this.ShowToast(L.F("Theme.ApplyFailed", ex.Message));
            }

            this._ThemeInitializing = true;
            this.LightThemeSegment.IsChecked = ThemeManager.Current == AppTheme.CleanLight;
            this.DarkThemeSegment.IsChecked = ThemeManager.Current == AppTheme.OledDark;
            this._ThemeInitializing = false;
        }

        private void LoadAccounts()
        {
            if (this._AccountService == null)
            {
                this._AccountService = new SteamAccountService(this._Environment?.InstallPath);
            }

            var accounts = this._AccountService.ReadAccounts();

            foreach (var account in accounts)
            {
                if (account.AvatarImage == null)
                {
                    account.AvatarImage = ImageLoader.LoadFile(account.AvatarPath);
                }
            }

            this._Accounts.Clear();
            foreach (var account in accounts)
            {
                this._Accounts.Add(account);
            }

            this.AccountsEmptyText.Visibility = accounts.Count == 0 ? Visibility.Visible : Visibility.Collapsed;
            this.AccountsSubtitle.Text = accounts.Count == 0
                ? L.T("Acc.Subtitle")
                : L.F(accounts.Count == 1 ? "Acc.CountOne" : "Acc.CountMany", accounts.Count);
        }

        private void OnRefreshAccountsClick(object sender, RoutedEventArgs e)
        {
            this._AccountService = new SteamAccountService(this._Environment?.InstallPath);
            this.LoadAccounts();
            this.ShowToast(L.T("Acc.Refreshed"));
        }

        private async void OnSwitchAccountClick(object sender, RoutedEventArgs e)
        {
            if (this._SwitchingAccount == true ||
                sender is not FrameworkElement element || element.DataContext is not SteamAccount account)
            {
                return;
            }

            if (account.IsActive == true)
            {
                this.ShowToast(L.T("Acc.AlreadyActive"));
                return;
            }

            var confirmation = MessageBox.Show(
                L.F("Acc.Confirm", account.DisplayName),
                L.T("Acc.ConfirmTitle"),
                MessageBoxButton.YesNo,
                MessageBoxImage.Question);

            if (confirmation != MessageBoxResult.Yes)
            {
                return;
            }

            this._SwitchingAccount = true;
            this.ShowToast(L.F("Acc.Switching", account.DisplayName));

            SteamSwitchResult result;
            try
            {
                var service = this._AccountService ?? new SteamAccountService(this._Environment?.InstallPath);
                string accountName = account.AccountName;
                result = await Task.Run(() => service.SwitchAccount(accountName, false));
            }
            catch (Exception ex)
            {
                result = SteamSwitchResult.Fail(ex.Message);
            }

            this._SwitchingAccount = false;

            if (result.Ok == true)
            {
                this.ShowToast(L.F("Acc.Switched", account.DisplayName));
                await Task.Delay(1200);
                this.LoadAccounts();
            }
            else
            {
                this.ShowToast(result.Error ?? L.T("Acc.SwitchFail"));
            }
        }

        private void OnCreateShortcutClick(object sender, RoutedEventArgs e)
        {
            if (sender is not FrameworkElement element || element.DataContext is not SteamAccount account)
            {
                return;
            }

            try
            {
                string iconPath = IconHelper.CreateIcon(account.AvatarPath, account.SteamId64);
                string shortcut = ShortcutHelper.Create(account, iconPath);
                this.ShowToast(L.F("Acc.ShortcutCreated", Path.GetFileName(shortcut)));
            }
            catch (Exception ex)
            {
                Exception root = ex;
                while (root.InnerException != null)
                {
                    root = root.InnerException;
                }

                this.ShowToast(L.F("Acc.ShortcutFailed", root.Message));
            }
        }

        private void OnAchievementsTabChecked(object sender, RoutedEventArgs e)
        {
            if (this.AchievementsPanel == null || this.FarmPanel == null)
            {
                return;
            }

            if (this._Navigating == true)
            {
                return;
            }

            this.AchievementsPanel.Visibility = Visibility.Visible;
            this.FarmPanel.Visibility = Visibility.Collapsed;

            if (this._Page == AppPage.Farm)
            {
                this._Page = AppPage.Achievements;
                this.UpdatePageTitle();
                this._Navigating = true;
                this.AchievementsNav.IsChecked = true;
                this._Navigating = false;
            }
        }

        private void OnFarmTabChecked(object sender, RoutedEventArgs e)
        {
            if (this.AchievementsPanel == null || this.FarmPanel == null)
            {
                return;
            }

            if (this._Navigating == true)
            {
                return;
            }

            this.AchievementsPanel.Visibility = Visibility.Collapsed;
            this.FarmPanel.Visibility = Visibility.Visible;

            if (this._Page == AppPage.Achievements)
            {
                this._Page = AppPage.Farm;
                this.UpdatePageTitle();
                this._Navigating = true;
                this.FarmNav.IsChecked = true;
                this._Navigating = false;
            }
        }

        private async void OnGameClick(object sender, RoutedEventArgs e)
        {
            if (sender is FrameworkElement element && element.DataContext is GameEntry game)
            {
                if (this._SelectedGame == game)
                {
                    return;
                }

                await this.ShowGamePromptAsync(game);
            }
        }

        private void OnSearchChanged(object sender, TextChangedEventArgs e)
        {
            this.SearchPlaceholder.Visibility = string.IsNullOrEmpty(this.SearchBox.Text)
                ? Visibility.Visible
                : Visibility.Collapsed;

            if (this._AllGames.Count > 0)
            {
                this.RebuildGameList();
            }
        }

        private void OnSortClick(object sender, RoutedEventArgs e)
        {
            this._SortMode = (this._SortMode + 1) % 3;
            this.UpdateSortLabel();
            this.RebuildGameList();
        }

        private void OnSyncClick(object sender, RoutedEventArgs e)
        {
            if (this._FarmActive == true)
            {
                this.StopFarm(L.T("Farm.StoppedForSync"));
            }

            this.SyncButton.IsEnabled = false;
            this.SyncButtonText.Text = L.T("Common.Syncing");

            this._StatsCache.Clear();
            this._PayloadCache.Clear();

            if (this._SteamConnected == false)
            {
                try
                {
                    this._SteamClient?.Dispose();
                    this._SteamClient = new SAM.API.Client();
                    this._SteamClient.Initialize(0);
                    this._SteamConnected = true;
                    this.SetSteamStatus(true);
                }
                catch
                {
                    this._SteamConnected = false;
                    this.SetSteamStatus(false);
                }
            }

            this.LoadLibrary();

            this.SyncButtonText.Text = L.T("Common.Sync");
            this.SyncButton.IsEnabled = true;
            this.ShowToast(L.T("Steam.SyncDone"));
        }

        private void OnUnlockAllClick(object sender, RoutedEventArgs e)
        {
            if (this._Achievements.Count == 0)
            {
                return;
            }

            this.NavigateTab(() =>
            {
                foreach (var entry in this._Achievements)
                {
                    entry.IsAchieved = true;
                }
            });
            this.UpdateSelectionSummary();
            this.ShowToast(L.T("Ach.AllSelected"));
        }

        private void OnAchievementToggled(object sender, RoutedEventArgs e)
        {
            this.Dispatcher.BeginInvoke(new Action(this.UpdateSelectionSummary), DispatcherPriority.Background);
        }

        private async void OnApplyClick(object sender, RoutedEventArgs e)
        {
            if (this._SelectedGame == null || this._IsApplying == true)
            {
                return;
            }

            var modified = this._Achievements.Where(a => a.IsModified).ToList();
            if (modified.Count == 0)
            {
                this.ShowToast(L.T("Ach.NoChanges"));
                return;
            }

            if (this._FarmActive == true)
            {
                this.StopFarm(L.T("Farm.StoppedForApply"));
            }

            this._IsApplying = true;
            this.ApplyButton.IsEnabled = false;
            this.ApplyButtonText.Text = L.T("Common.Applying");
            this.SyncButton.IsEnabled = false;

            var changes = modified
                .Select(a => new KeyValuePair<string, bool>(a.Id, a.IsAchieved))
                .ToList();

            var result = await SteamWorkerClient.ApplyAsync(this._SelectedGame.AppId, changes);
            var failed = result.Failed ?? new List<string>();

            foreach (var entry in modified.Where(entry => failed.Contains(entry.Id) == false))
            {
                entry.OriginalAchieved = entry.IsAchieved;
            }

            if (result.Ok == true)
            {
                int achieved = this._Achievements.Count(a => a.IsAchieved);
                this.ApplyGameProgress(this._SelectedGame, achieved, this._Achievements.Count);
                this.ShowToast(L.F("Ach.Applied", result.Stored));
            }
            else
            {
                this.ShowToast(result.Error ?? L.T("Ach.ApplyFailed"));
            }

            this.ApplyButton.IsEnabled = this._Achievements.Count > 0;
            this.ApplyButtonText.Text = L.T("Common.Apply");
            this.SyncButton.IsEnabled = true;
            this._IsApplying = false;
            this.UpdateSelectionSummary();
        }

        private void OnOpenClearClick(object sender, RoutedEventArgs e)
        {
            this.NavigateTab(() => this.ClearNav.IsChecked = true);
            this.ShowPage(AppPage.Clear);
        }

        private async void OnClearActivityClick(object sender, RoutedEventArgs e)
        {
            if (this._IsClearing == true)
            {
                return;
            }

            if (this._FarmActive == true)
            {
                this.StopFarm(L.T("Farm.StoppedForClear"));
            }

            this._IsClearing = true;
            this.ClearButton.IsEnabled = false;
            this.ClearStatusText.Foreground = (Brush)this.FindResource("MutedBrush");
            this.ClearStatusText.Text = L.T("Clear.Preparing");

            var progress = new Progress<string>(message =>
            {
                this.ClearStatusText.Text = message;
            });

            int successes = await SteamWorkerClient.ClearActivityAsync(progress);

            if (successes == 3)
            {
                this.ClearStatusText.Foreground = (Brush)this.FindResource("AccentBrush");
                this.ClearStatusText.Text = L.T("Clear.Done");
                this.ShowToast(L.T("Clear.DoneToast"));
            }
            else
            {
                this.ClearStatusText.Foreground = (Brush)this.FindResource("DangerBrush");
                this.ClearStatusText.Text = L.F("Clear.Partial", successes);
                this.ShowToast(L.T("Clear.FailToast"));
            }

            this.ClearButton.IsEnabled = true;
            this._IsClearing = false;
        }

        private async void OnToggleFarmClick(object sender, RoutedEventArgs e)
        {
            if (this._FarmActive == true)
            {
                this.StopFarm(L.T("Farm.Interrupted"));
                return;
            }

            var selectedGames = this._AllGames.Where(g => g.IsFarmSelected).Take(MaxFarmGames).ToList();
            if (selectedGames.Count == 0)
            {
                this.ShowToast(L.T("Farm.PickOne"));
                return;
            }

            this.EnsureFarmUsageDay();

            double remaining = this.GetRemainingDailySeconds();
            if (remaining <= 0)
            {
                this.ShowToast(L.T("Farm.DailyReached"));
                return;
            }

            if (this._Settings.SafeMode == true &&
                await Task.Run(() => selectedGames.Any(this.IsGameRunning)) == true)
            {
                this.ShowToast(L.T("Farm.CloseGames"));
                return;
            }

            this.FarmButton.IsEnabled = false;
            this.FarmButtonText.Text = L.F("Farm.Starting", selectedGames.Count);

            var sessions = await SteamWorkerClient.StartFarmAsync(
                selectedGames.Select(g => g.AppId).ToList());

            this.FarmButton.IsEnabled = true;

            if (sessions.Count == 0)
            {
                this.FarmButtonText.Text = L.T("Farm.Start");
                this.ShowToast(L.T("Farm.StartFail"));
                return;
            }

            this._FarmSessions.Clear();
            this._FarmSessions.AddRange(sessions);
            this._FarmActive = true;
            this._FarmStartedAt = DateTime.Now;
            this._FarmElapsed = TimeSpan.Zero;
            this.FarmTimerText.Text = "00:00:00";
            this.UpdateFarmActiveUi(true);

            this._FarmTimer.Start();
            this._SafeModeTimer.Start();

            if (sessions.Count < selectedGames.Count)
            {
                this.ShowToast(L.F("Farm.StartedPartial", sessions.Count, selectedGames.Count));
            }
            else
            {
                this.ShowToast(L.F("Farm.Started", sessions.Count));
            }
        }

        private void OnFarmTick(object sender, EventArgs e)
        {
            if (this._FarmActive == false)
            {
                return;
            }

            this._FarmElapsed = DateTime.Now - this._FarmStartedAt;
            this.FarmTimerText.Text = FormatDuration(this._FarmElapsed);

            for (int i = this._FarmSessions.Count - 1; i >= 0; i--)
            {
                if (this._FarmSessions[i].IsRunning == false)
                {
                    this._FarmSessions[i].Dispose();
                    this._FarmSessions.RemoveAt(i);
                }
            }

            this.UpdateFarmSelectionCount();

            if (this._FarmSessions.Count == 0)
            {
                this.StopFarm(L.T("Farm.Stopped"));
                return;
            }

            double targetSeconds = this._Settings.FarmTargetHours * 3600;
            if (targetSeconds > 0 && this._FarmElapsed.TotalSeconds >= targetSeconds)
            {
                this.StopFarm(L.T("Farm.GoalReached"));
                return;
            }

            if (this._Settings.FarmUsageSeconds + this._FarmElapsed.TotalSeconds >=
                this._Settings.FarmDailyLimitHours * 3600)
            {
                this.StopFarm(L.T("Farm.DailyStopped"));
            }
        }

        private async void OnSafeModeTick(object sender, EventArgs e)
        {
            if (this._FarmActive == false || this._Settings.SafeMode == false || this._IsSafeModeCheckRunning == true)
            {
                return;
            }

            var selectedGames = this._AllGames.Where(g => g.IsFarmSelected).ToList();
            if (selectedGames.Count == 0)
            {
                return;
            }

            this._IsSafeModeCheckRunning = true;
            bool running;

            try
            {
                running = await Task.Run(() => selectedGames.Any(this.IsGameRunning));
            }
            finally
            {
                this._IsSafeModeCheckRunning = false;
            }

            if (running == true && this._FarmActive == true)
            {
                this.StopFarm(L.T("Farm.SafeStopped"));
            }
        }

        private void StopFarm(string message)
        {
            if (this._FarmActive == false)
            {
                return;
            }

            var elapsed = this._FarmElapsed;
            this._FarmTimer.Stop();
            this._SafeModeTimer.Stop();
            this._FarmActive = false;

            foreach (var session in this._FarmSessions)
            {
                session.Dispose();
            }

            this._FarmSessions.Clear();

            if (elapsed.TotalSeconds > 0)
            {
                this._Settings.FarmUsageSeconds += elapsed.TotalSeconds;
                SettingsStore.Save(this._Settings);
            }

            this.UpdateFarmActiveUi(false);
            this.ShowToast(message);
        }

        private void UpdateFarmActiveUi(bool active)
        {
            this.FarmEyebrow.Text = active ? L.T("Farm.Running") : L.T("Farm.Ready");
            this.FarmTitle.Text = active ? L.T("Farm.TitleActive") : L.T("Farm.TitleIdle");
            this.FarmDescription.Text = active
                ? L.T("Farm.DescActive")
                : L.T("Farm.DescIdle");
            this.FarmButtonText.Text = active ? L.T("Farm.Stop") : L.T("Farm.Start");
            this.FarmButton.Style = (Style)this.FindResource(active ? "GhostButton" : "PrimaryButton");
            this.FarmPlayIcon.Text = active ? "\uE769" : "\uE768";
            this.FarmSelectionPanel.IsEnabled = active == false;
            this.FarmSelectionPanel.Opacity = active ? 0.65 : 1;
            this.UpdateFarmSelectionCount();
        }

        private void UpdateFarmIdleUi()
        {
            this.FarmGoalText.Text = FormatHours(this._Settings.FarmTargetHours);
            this.FarmLimitText.Text = FormatHours(this._Settings.FarmDailyLimitHours);
            this.FarmSafeTitle.Text = this._Settings.SafeMode ? L.T("Farm.SafeOn") : L.T("Farm.SafeOff");
            this.FarmSafeDescription.Text = this._Settings.SafeMode
                ? L.T("Farm.SafeDescOn")
                : L.T("Farm.SafeDescOff");
            this.UpdateFarmSelectionCount();
        }

        private void RebuildFarmGames()
        {
            string search = this.FarmSearchBox.Text?.Trim();

            IEnumerable<GameEntry> query = this._AllGames
                .OrderByDescending(g => g.LastPlayed)
                .ThenBy(g => g.Name, StringComparer.CurrentCultureIgnoreCase);

            if (string.IsNullOrEmpty(search) == false)
            {
                query = query.Where(g =>
                    g.Name.IndexOf(search, StringComparison.CurrentCultureIgnoreCase) >= 0);
            }

            this._FarmGames.Clear();
            foreach (var game in query)
            {
                this._FarmGames.Add(game);
            }

            this.FarmGamesEmptyText.Visibility = this._FarmGames.Count == 0
                ? Visibility.Visible
                : Visibility.Collapsed;
            this.UpdateFarmSelectionCount();
        }

        private void UpdateFarmSelectionCount()
        {
            int selected = this._AllGames.Count(g => g.IsFarmSelected);
            string label = selected.ToString(CultureInfo.InvariantCulture) + " / " + MaxFarmGames;

            if (this.FarmSelectionCountText != null)
            {
                this.FarmSelectionCountText.Text = label;
            }

            if (this.FarmGamesCountText != null)
            {
                this.FarmGamesCountText.Text = this._FarmActive == true
                    ? this._FarmSessions.Count.ToString(CultureInfo.InvariantCulture) + " / " + selected
                    : label;
            }
        }

        private void OnFarmSearchChanged(object sender, TextChangedEventArgs e)
        {
            this.FarmSearchPlaceholder.Visibility = string.IsNullOrEmpty(this.FarmSearchBox.Text)
                ? Visibility.Visible
                : Visibility.Collapsed;

            this.RebuildFarmGames();
        }

        private void OnFarmSelectionToggled(object sender, RoutedEventArgs e)
        {
            if (this._UpdatingFarmSelection == true || sender is not ToggleButton toggle ||
                toggle.DataContext is not GameEntry game)
            {
                return;
            }

            // Let the binding commit before counting the selection.
            this.Dispatcher.BeginInvoke(new Action(() =>
            {
                if (this._UpdatingFarmSelection == true)
                {
                    return;
                }

                if (game.IsFarmSelected == true &&
                    this._AllGames.Count(g => g.IsFarmSelected) > MaxFarmGames)
                {
                    this._UpdatingFarmSelection = true;
                    try
                    {
                        game.IsFarmSelected = false;
                        toggle.IsChecked = false;
                    }
                    finally
                    {
                        this._UpdatingFarmSelection = false;
                    }

                    this.ShowToast(L.T("Farm.MaxReached"));
                }

                this.UpdateFarmSelectionCount();
            }), DispatcherPriority.Background);
        }

        private void OnSelect32FarmGamesClick(object sender, RoutedEventArgs e)
        {
            if (this._FarmActive == true)
            {
                return;
            }

            int selected = this._AllGames.Count(g => g.IsFarmSelected);
            if (selected >= MaxFarmGames)
            {
                this.ShowToast(L.T("Farm.Already32"));
                return;
            }

            foreach (var game in this._FarmGames)
            {
                if (selected >= MaxFarmGames)
                {
                    break;
                }

                if (game.IsFarmSelected == false)
                {
                    game.IsFarmSelected = true;
                    selected++;
                }
            }

            this.UpdateFarmSelectionCount();
            this.ShowToast(L.F("Farm.Picked", selected));
        }

        private void OnClearFarmSelectionClick(object sender, RoutedEventArgs e)
        {
            if (this._FarmActive == true)
            {
                return;
            }

            foreach (var game in this._AllGames)
            {
                game.IsFarmSelected = false;
            }

            this.UpdateFarmSelectionCount();
        }

        private bool IsGameRunning(GameEntry game)
        {
            try
            {
                var installed = this._Environment?.GetInstalledApp(game.AppId);
                if (installed == null || string.IsNullOrEmpty(installed.FullPath) == true)
                {
                    return false;
                }

                string root = installed.FullPath;
                int ownProcess = Process.GetCurrentProcess().Id;

                foreach (var process in Process.GetProcesses())
                {
                    try
                    {
                        if (process.Id == ownProcess)
                        {
                            continue;
                        }

                        string path = process.MainModule?.FileName;
                        if (string.IsNullOrEmpty(path) == false &&
                            path.StartsWith(root, StringComparison.OrdinalIgnoreCase) == true)
                        {
                            return true;
                        }
                    }
                    catch
                    {
                        // Access denied for another user's process.
                    }
                    finally
                    {
                        process.Dispose();
                    }
                }
            }
            catch
            {
                // Safe mode is best effort.
            }

            return false;
        }

        private double GetRemainingDailySeconds()
        {
            this.EnsureFarmUsageDay();
            return this._Settings.FarmDailyLimitHours * 3600 - this._Settings.FarmUsageSeconds;
        }

        private void EnsureFarmUsageDay()
        {
            string today = DateTime.Now.ToString("yyyy-MM-dd", CultureInfo.InvariantCulture);
            if (this._Settings.FarmUsageDate != today)
            {
                this._Settings.FarmUsageDate = today;
                this._Settings.FarmUsageSeconds = 0;
            }
        }

        private void ApplySettingsToUi()
        {
            this.PrefTargetBox.Text = this._Settings.FarmTargetHours.ToString("0.##", LanguageManager.Culture);
            this.PrefLimitBox.Text = this._Settings.FarmDailyLimitHours.ToString("0.##", LanguageManager.Culture);
            this.PrefSafeModeToggle.IsChecked = this._Settings.SafeMode;
            this.UpdateFarmIdleUi();
        }

        private void OnSavePreferencesClick(object sender, RoutedEventArgs e)
        {
            if (TryParseHours(this.PrefTargetBox.Text, out double target) == false || target <= 0 || target > 24)
            {
                this.PreferencesStatusText.Text = L.T("Pref.InvalidGoal");
                return;
            }

            if (TryParseHours(this.PrefLimitBox.Text, out double limit) == false || limit < 0.5 || limit > 24)
            {
                this.PreferencesStatusText.Text = L.T("Pref.InvalidLimit");
                return;
            }

            this._Settings.FarmTargetHours = target;
            this._Settings.FarmDailyLimitHours = limit;
            this._Settings.SafeMode = this.PrefSafeModeToggle.IsChecked == true;
            SettingsStore.Save(this._Settings);

            this.ApplySettingsToUi();
            this.PreferencesStatusText.Foreground = (Brush)this.FindResource("AccentBrush");
            this.PreferencesStatusText.Text = L.T("Pref.Saved");
            this.ShowToast(L.T("Pref.FarmSaved"));
        }

        private static bool TryParseHours(string text, out double value)
        {
            return double.TryParse(text, NumberStyles.Float, CultureInfo.CurrentCulture, out value) ||
                   double.TryParse(text, NumberStyles.Float, CultureInfo.InvariantCulture, out value);
        }

        private static string FormatHours(double hours)
        {
            string number = hours.ToString("0.##", LanguageManager.Culture);
            return Math.Abs(hours - 1) < 0.001
                ? L.F("Farm.HourOne", number)
                : L.F("Farm.HourMany", number);
        }

        private static string FormatDuration(TimeSpan elapsed)
        {
            int hours = (int)elapsed.TotalHours;
            return hours.ToString("00", CultureInfo.InvariantCulture) + ":" +
                   elapsed.Minutes.ToString("00", CultureInfo.InvariantCulture) + ":" +
                   elapsed.Seconds.ToString("00", CultureInfo.InvariantCulture);
        }

        private void ShowToast(string message)
        {
            this.ToastText.Text = message;
            this.ToastBorder.Visibility = Visibility.Visible;
            this._ToastTimer.Stop();
            this._ToastTimer.Start();
        }

        private void OnHeaderDrag(object sender, MouseButtonEventArgs e)
        {
            if (e.ChangedButton != MouseButton.Left)
            {
                return;
            }

            if (e.ClickCount == 2)
            {
                this.ToggleMaximize();
                return;
            }

            try
            {
                this.DragMove();
            }
            catch
            {
                // DragMove can throw if the mouse button was already released.
            }
        }

        private void ToggleMaximize()
        {
            this.WindowState = this.WindowState == WindowState.Maximized
                ? WindowState.Normal
                : WindowState.Maximized;
        }

        private void OnMinimizeClick(object sender, RoutedEventArgs e)
        {
            this.WindowState = WindowState.Minimized;
        }

        private void OnMaximizeClick(object sender, RoutedEventArgs e)
        {
            this.ToggleMaximize();
        }

        private void OnCloseClick(object sender, RoutedEventArgs e)
        {
            this.Close();
        }

        private void OnClosing(object sender, CancelEventArgs e)
        {
            if (this._FarmActive == true)
            {
                this._Settings.FarmUsageSeconds += this._FarmElapsed.TotalSeconds;
                this._Settings.FarmUsageDate = DateTime.Now.ToString("yyyy-MM-dd", CultureInfo.InvariantCulture);
                SettingsStore.Save(this._Settings);

                foreach (var session in this._FarmSessions)
                {
                    session.Dispose();
                }

                this._FarmSessions.Clear();
                this._FarmActive = false;
            }

            try
            {
                this._SteamClient?.Dispose();
            }
            catch
            {
                // Ignore shutdown failures.
            }
        }
    }
}
