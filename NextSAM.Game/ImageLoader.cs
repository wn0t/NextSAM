using System;
using System.Collections.Concurrent;
using System.IO;
using System.Net;
using System.Threading.Tasks;
using System.Windows.Media.Imaging;

namespace SAM.Game
{
    internal static class ImageLoader
    {
        private static readonly ConcurrentDictionary<string, Task<BitmapImage>> Downloads = new();

        static ImageLoader()
        {
            try
            {
                ServicePointManager.SecurityProtocol |= SecurityProtocolType.Tls12;
            }
            catch
            {
                // Older framework fallback: default protocols still apply.
            }
        }

        public static Task<BitmapImage> LoadAsync(string cacheKey, params string[] urls)
        {
            return Downloads.GetOrAdd(cacheKey, _ => Task.Run(() => LoadCore(cacheKey, urls)));
        }

        public static BitmapImage LoadFile(string path)
        {
            try
            {
                return string.IsNullOrEmpty(path) == false && File.Exists(path) == true
                    ? Decode(File.ReadAllBytes(path))
                    : null;
            }
            catch
            {
                return null;
            }
        }

        private static BitmapImage LoadCore(string cacheKey, string[] urls)
        {
            try
            {
                AppPaths.EnsureDirectories();
                string cached = Path.Combine(AppPaths.CacheDirectory, cacheKey + ".img");

                if (File.Exists(cached) == true)
                {
                    var cachedImage = Decode(File.ReadAllBytes(cached));
                    if (cachedImage != null)
                    {
                        return cachedImage;
                    }

                    try
                    {
                        File.Delete(cached);
                    }
                    catch
                    {
                        // Ignore cache cleanup failures.
                    }
                }

                foreach (string url in urls)
                {
                    if (string.IsNullOrEmpty(url) == true)
                    {
                        continue;
                    }

                    try
                    {
                        using (var client = new WebClient())
                        {
                            byte[] data = client.DownloadData(url);
                            var image = Decode(data);
                            if (image != null)
                            {
                                try
                                {
                                    File.WriteAllBytes(cached, data);
                                }
                                catch
                                {
                                    // The image is still usable from memory.
                                }
                                return image;
                            }
                        }
                    }
                    catch
                    {
                        // Try the next candidate URL.
                    }
                }
            }
            catch
            {
                // Missing artwork is non-fatal.
            }

            return null;
        }

        private static BitmapImage Decode(byte[] data)
        {
            try
            {
                using (var stream = new MemoryStream(data))
                {
                    var image = new BitmapImage();
                    image.BeginInit();
                    image.CacheOption = BitmapCacheOption.OnLoad;
                    image.CreateOptions = BitmapCreateOptions.IgnoreColorProfile;
                    image.StreamSource = stream;
                    image.EndInit();
                    image.Freeze();
                    return image.PixelWidth > 0 ? image : null;
                }
            }
            catch
            {
                return null;
            }
        }
    }
}
