using System.Windows;
using System.Windows.Input;

namespace SAM.Game
{
    public partial class LanguageWindow : Window
    {
        public LanguageWindow()
        {
            this.InitializeComponent();
        }

        internal AppLanguage SelectedLanguage { get; private set; } = AppLanguage.PtBr;

        private void OnPortugueseClick(object sender, RoutedEventArgs e)
        {
            this.SelectedLanguage = AppLanguage.PtBr;
            this.DialogResult = true;
        }

        private void OnEnglishClick(object sender, RoutedEventArgs e)
        {
            this.SelectedLanguage = AppLanguage.EnUs;
            this.DialogResult = true;
        }

        private void OnHeaderDrag(object sender, MouseButtonEventArgs e)
        {
            if (e.ChangedButton != MouseButton.Left)
            {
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
    }
}
