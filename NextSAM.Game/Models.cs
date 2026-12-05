using System;
using System.ComponentModel;
using System.Globalization;
using System.Runtime.CompilerServices;
using System.Runtime.Serialization;
using System.Windows.Media.Imaging;

namespace SAM.Game
{
    internal sealed class GameEntry : INotifyPropertyChanged
    {
        private bool _IsSelected;
        private bool _IsFarmSelected;
        private int _AchievedCount;
        private int _TotalCount = -1;
        private BitmapImage _CoverImage;
        private BitmapImage _HeroImage;

        public uint AppId { get; set; }
        public string Name { get; set; }
        public int PlaytimeMinutes { get; set; }
        public long LastPlayed { get; set; }

        public bool IsSelected
        {
            get => this._IsSelected;
            set => this.SetField(ref this._IsSelected, value);
        }

        public bool IsFarmSelected
        {
            get => this._IsFarmSelected;
            set => this.SetField(ref this._IsFarmSelected, value);
        }

        public int AchievedCount
        {
            get => this._AchievedCount;
            set
            {
                if (this.SetField(ref this._AchievedCount, value) == true)
                {
                    this.OnPropertyChanged(nameof(this.AchievedLabel));
                    this.OnPropertyChanged(nameof(this.ProgressPercent));
                }
            }
        }

        public int TotalCount
        {
            get => this._TotalCount;
            set
            {
                if (this.SetField(ref this._TotalCount, value) == true)
                {
                    this.OnPropertyChanged(nameof(this.AchievedLabel));
                    this.OnPropertyChanged(nameof(this.ProgressPercent));
                    this.OnPropertyChanged(nameof(this.HasProgress));
                }
            }
        }

        public BitmapImage CoverImage
        {
            get => this._CoverImage;
            set => this.SetField(ref this._CoverImage, value);
        }

        public BitmapImage HeroImage
        {
            get => this._HeroImage;
            set => this.SetField(ref this._HeroImage, value);
        }

        public bool HasProgress => this.TotalCount > 0;
        public double ProgressPercent => this.TotalCount > 0 ? (100.0 * this.AchievedCount / this.TotalCount) : 0;

        public string AchievedLabel => this.TotalCount > 0
            ? this.AchievedCount.ToString(CultureInfo.InvariantCulture) + "/" + this.TotalCount.ToString(CultureInfo.InvariantCulture)
            : "—";

        public string ProgressLabel => this.TotalCount > 0
            ? Math.Round(this.ProgressPercent).ToString("0", CultureInfo.InvariantCulture) + "%"
            : "—";

        public string PlaytimeLabel
        {
            get
            {
                if (this.PlaytimeMinutes <= 0)
                {
                    return L.T("Game.NeverPlayed");
                }

                if (this.PlaytimeMinutes < 60)
                {
                    return L.F("Game.Minutes", this.PlaytimeMinutes);
                }

                return L.F("Game.Hours", (this.PlaytimeMinutes / 60.0).ToString("0.0", CultureInfo.InvariantCulture));
            }
        }

        public string PlaytimeHoursLabel => this.PlaytimeMinutes > 0
            ? (this.PlaytimeMinutes / 60.0).ToString("0.0", CultureInfo.InvariantCulture) + "h"
            : "0h";

        public event PropertyChangedEventHandler PropertyChanged;

        private bool SetField<T>(ref T field, T value, [CallerMemberName] string propertyName = null)
        {
            if (Equals(field, value))
            {
                return false;
            }

            field = value;
            this.OnPropertyChanged(propertyName);
            return true;
        }

        private void OnPropertyChanged(string propertyName)
        {
            this.PropertyChanged?.Invoke(this, new PropertyChangedEventArgs(propertyName));
        }
    }

    internal sealed class AchievementEntry : INotifyPropertyChanged
    {
        private bool _IsAchieved;
        private BitmapImage _IconImage;
        private double? _Rarity;

        public string Id { get; set; }
        public string Name { get; set; }
        public string Description { get; set; }
        public bool Hidden { get; set; }
        public string IconHash { get; set; }
        public bool OriginalAchieved { get; set; }
        public uint AppId { get; set; }

        public bool IsAchieved
        {
            get => this._IsAchieved;
            set
            {
                if (this.SetField(ref this._IsAchieved, value) == true)
                {
                    this.OnPropertyChanged(nameof(this.IsModified));
                }
            }
        }

        public bool IsModified => this.IsAchieved != this.OriginalAchieved;

        public BitmapImage IconImage
        {
            get => this._IconImage;
            set => this.SetField(ref this._IconImage, value);
        }

        public double? Rarity
        {
            get => this._Rarity;
            set
            {
                if (this.SetField(ref this._Rarity, value) == true)
                {
                    this.OnPropertyChanged(nameof(this.RarityLabel));
                }
            }
        }

        public string RarityLabel => this.Rarity.HasValue
            ? this.Rarity.Value.ToString("0.0", LanguageManager.Culture) + "%"
            : "—";

        public event PropertyChangedEventHandler PropertyChanged;

        private bool SetField<T>(ref T field, T value, [CallerMemberName] string propertyName = null)
        {
            if (Equals(field, value))
            {
                return false;
            }

            field = value;
            this.OnPropertyChanged(propertyName);
            return true;
        }

        private void OnPropertyChanged(string propertyName)
        {
            this.PropertyChanged?.Invoke(this, new PropertyChangedEventArgs(propertyName));
        }
    }

    [DataContract]
    internal sealed class AppSettings
    {
        [DataMember] public double FarmTargetHours { get; set; } = 2;
        [DataMember] public double FarmDailyLimitHours { get; set; } = 8;
        [DataMember] public bool SafeMode { get; set; } = true;
        [DataMember] public string Theme { get; set; } = "OledDark";
        [DataMember] public string Language { get; set; } = string.Empty;
        [DataMember] public string FarmUsageDate { get; set; }
        [DataMember] public double FarmUsageSeconds { get; set; }
    }
}
