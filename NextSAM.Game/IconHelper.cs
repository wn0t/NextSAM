using System;
using System.IO;
using System.Windows.Media;
using System.Windows.Media.Imaging;

namespace SAM.Game
{
    /// <summary>
    /// Builds a valid .ico from a Steam avatar PNG. The icon embeds a single
    /// 256x256 PNG frame, which Windows Vista and newer render natively.
    /// </summary>
    internal static class IconHelper
    {
        public const int IconSize = 256;

        public static string GetIconDirectory()
        {
            string directory = Path.Combine(AppPaths.DataDirectory, "icons");
            Directory.CreateDirectory(directory);
            return directory;
        }

        public static string GetIconPath(ulong steamId64)
        {
            return Path.Combine(
                GetIconDirectory(),
                steamId64.ToString(System.Globalization.CultureInfo.InvariantCulture) + ".ico");
        }

        public static string CreateIcon(string pngPath, ulong steamId64)
        {
            if (string.IsNullOrEmpty(pngPath) == true || File.Exists(pngPath) == false)
            {
                return null;
            }

            byte[] png = BuildSquarePng(pngPath, IconSize);
            if (png == null || png.Length == 0)
            {
                return null;
            }

            string icoPath = GetIconPath(steamId64);

            using (var stream = new FileStream(icoPath, FileMode.Create, FileAccess.Write))
            using (var writer = new BinaryWriter(stream))
            {
                // ICONDIR
                writer.Write((ushort)0);   // reserved
                writer.Write((ushort)1);   // type: icon
                writer.Write((ushort)1);   // image count

                // ICONDIRENTRY (width/height 0 means 256)
                writer.Write((byte)0);
                writer.Write((byte)0);
                writer.Write((byte)0);
                writer.Write((byte)0);
                writer.Write((ushort)1);   // color planes
                writer.Write((ushort)32);  // bits per pixel
                writer.Write(png.Length);
                writer.Write(22);          // offset of image data

                writer.Write(png);
            }

            return icoPath;
        }

        private static byte[] BuildSquarePng(string pngPath, int size)
        {
            try
            {
                BitmapImage source;
                using (var stream = new FileStream(pngPath, FileMode.Open, FileAccess.Read, FileShare.ReadWrite))
                {
                    source = new BitmapImage();
                    source.BeginInit();
                    source.CacheOption = BitmapCacheOption.OnLoad;
                    source.StreamSource = stream;
                    source.EndInit();
                    source.Freeze();
                }

                BitmapSource frame = source;

                if (source.PixelWidth != size || source.PixelHeight != size)
                {
                    double scale = size / (double)Math.Max(source.PixelWidth, source.PixelHeight);
                    var transform = new ScaleTransform(scale, scale);
                    frame = new TransformedBitmap(source, transform);
                    frame.Freeze();
                }

                var encoder = new PngBitmapEncoder();
                encoder.Frames.Add(BitmapFrame.Create(frame));

                using (var output = new MemoryStream())
                {
                    encoder.Save(output);
                    return output.ToArray();
                }
            }
            catch
            {
                return null;
            }
        }
    }
}
