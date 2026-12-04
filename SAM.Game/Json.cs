using System;
using System.IO;
using System.Runtime.Serialization.Json;
using System.Text;

namespace SAM.Game
{
    internal static class Json
    {
        public static void Write<T>(string path, T value)
        {
            using (var stream = File.Create(path))
            {
                var serializer = new DataContractJsonSerializer(typeof(T));
                serializer.WriteObject(stream, value);
            }
        }

        public static T Read<T>(string path) where T : class
        {
            using (var stream = File.OpenRead(path))
            {
                var serializer = new DataContractJsonSerializer(typeof(T));
                return serializer.ReadObject(stream) as T;
            }
        }

        public static T Parse<T>(string text) where T : class
        {
            using (var stream = new MemoryStream(Encoding.UTF8.GetBytes(text)))
            {
                var serializer = new DataContractJsonSerializer(typeof(T));
                return serializer.ReadObject(stream) as T;
            }
        }
    }
}
