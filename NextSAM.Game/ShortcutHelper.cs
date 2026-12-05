using System;
using System.Diagnostics;
using System.IO;
using System.Reflection;
using System.Runtime.InteropServices;
using System.Text;

namespace SAM.Game
{
    internal static class ShortcutHelper
    {
        public static string GetDesktopDirectory()
        {
            return Environment.GetFolderPath(Environment.SpecialFolder.DesktopDirectory);
        }

        public static string GetShortcutPath(SteamAccount account)
        {
            string name = SanitizeFileName("Steam - " + (account.DisplayName ?? account.AccountName));
            return Path.Combine(GetDesktopDirectory(), name + ".lnk");
        }

        /// <summary>
        /// Creates (or overwrites) a desktop shortcut that launches this
        /// executable with --switch "&lt;AccountName&gt;" and the account icon.
        /// Uses the native ShellLink COM interfaces instead of WScript.Shell
        /// late binding, which fails with TargetInvocationException on some
        /// Windows configurations.
        /// </summary>
        public static string Create(SteamAccount account, string iconPath)
        {
            if (account == null || string.IsNullOrEmpty(account.AccountName) == true)
            {
                throw new InvalidOperationException(L.T("Shortcut.InvalidAccount"));
            }

            string executable = Process.GetCurrentProcess().MainModule.FileName;
            if (string.IsNullOrEmpty(executable) == true)
            {
                executable = Assembly.GetEntryAssembly()?.Location;
            }

            if (string.IsNullOrEmpty(executable) == true || File.Exists(executable) == false)
            {
                throw new InvalidOperationException(L.T("Shortcut.ExeNotFound"));
            }

            string shortcutPath = GetShortcutPath(account);
            string arguments = "--switch \"" + account.AccountName + "\"";

            object linkObject = null;
            try
            {
                var linkType = Type.GetTypeFromCLSID(new Guid("00021401-0000-0000-C000-000000000046"));
                if (linkType == null)
                {
                    throw new InvalidOperationException(L.T("Shortcut.ShellMissing"));
                }

                linkObject = Activator.CreateInstance(linkType);
                var link = (IShellLinkW)linkObject;

                link.SetPath(executable);
                link.SetArguments(arguments);
                link.SetWorkingDirectory(Path.GetDirectoryName(executable));

                string description = L.F("Shortcut.Description", account.DisplayName);
                link.SetDescription(description.Length > 260 ? description.Substring(0, 260) : description);

                if (string.IsNullOrEmpty(iconPath) == false && File.Exists(iconPath) == true)
                {
                    link.SetIconLocation(iconPath, 0);
                }

                var persist = (IPersistFile)linkObject;
                int result = persist.Save(shortcutPath, true);
                if (result < 0)
                {
                    Marshal.ThrowExceptionForHR(result);
                }

                return shortcutPath;
            }
            finally
            {
                if (linkObject != null && Marshal.IsComObject(linkObject) == true)
                {
                    Marshal.FinalReleaseComObject(linkObject);
                }
            }
        }

        private static string SanitizeFileName(string name)
        {
            string source = name ?? "Steam";
            var builder = new StringBuilder(source.Length);

            foreach (char c in source)
            {
                // Drop invisible formatting characters (zero-width spaces,
                // directional marks) that Steam sometimes includes in names.
                var category = System.Globalization.CharUnicodeInfo.GetUnicodeCategory(c);
                if (char.IsControl(c) == true || category == System.Globalization.UnicodeCategory.Format)
                {
                    continue;
                }

                builder.Append(Array.IndexOf(Path.GetInvalidFileNameChars(), c) >= 0 ? '-' : c);
            }

            string result = builder.ToString().Trim();
            return result.Length == 0 ? "Steam" : result;
        }

        [ComImport]
        [Guid("000214F9-0000-0000-C000-000000000046")]
        [InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
        private interface IShellLinkW
        {
            void GetPath([Out, MarshalAs(UnmanagedType.LPWStr)] StringBuilder pszFile, int cch, IntPtr pfd, uint fFlags);
            void GetIDList(out IntPtr ppidl);
            void SetIDList(IntPtr pidl);
            void GetDescription([Out, MarshalAs(UnmanagedType.LPWStr)] StringBuilder pszName, int cch);
            void SetDescription([MarshalAs(UnmanagedType.LPWStr)] string pszName);
            void GetWorkingDirectory([Out, MarshalAs(UnmanagedType.LPWStr)] StringBuilder pszDir, int cch);
            void SetWorkingDirectory([MarshalAs(UnmanagedType.LPWStr)] string pszDir);
            void GetArguments([Out, MarshalAs(UnmanagedType.LPWStr)] StringBuilder pszArgs, int cch);
            void SetArguments([MarshalAs(UnmanagedType.LPWStr)] string pszArgs);
            void GetHotkey(out short pwHotkey);
            void SetHotkey(short wHotkey);
            void GetShowCmd(out int piShowCmd);
            void SetShowCmd(int iShowCmd);
            void GetIconLocation([Out, MarshalAs(UnmanagedType.LPWStr)] StringBuilder pszIconPath, int cch, out int piIcon);
            void SetIconLocation([MarshalAs(UnmanagedType.LPWStr)] string pszIconPath, int iIcon);
            void SetRelativePath([MarshalAs(UnmanagedType.LPWStr)] string pszPathRel, uint dwReserved);
            void Resolve(IntPtr hwnd, uint fFlags);
            void SetPath([MarshalAs(UnmanagedType.LPWStr)] string pszFile);
        }

        [ComImport]
        [Guid("0000010b-0000-0000-C000-000000000046")]
        [InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
        private interface IPersistFile
        {
            void GetClassID(out Guid pClassID);

            [PreserveSig]
            int IsDirty();

            void Load([MarshalAs(UnmanagedType.LPWStr)] string pszFileName, uint dwMode);

            [PreserveSig]
            int Save([MarshalAs(UnmanagedType.LPWStr)] string pszFileName, [MarshalAs(UnmanagedType.Bool)] bool fRemember);

            void SaveCompleted([MarshalAs(UnmanagedType.LPWStr)] string pszFileName);

            void GetCurFile([MarshalAs(UnmanagedType.LPWStr)] out string ppszFileName);
        }
    }
}
