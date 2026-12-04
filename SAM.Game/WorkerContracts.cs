using System.Collections.Generic;
using System.Runtime.Serialization;

namespace SAM.Game
{
    [DataContract]
    internal sealed class AchievementPayload
    {
        [DataMember] public string Id { get; set; }
        [DataMember] public string Name { get; set; }
        [DataMember] public string Description { get; set; }
        [DataMember] public bool Hidden { get; set; }
        [DataMember] public bool Achieved { get; set; }
        [DataMember] public long UnlockTime { get; set; }
        [DataMember] public string Icon { get; set; }
    }

    [DataContract]
    internal sealed class StatsPayload
    {
        [DataMember] public bool Ok { get; set; }
        [DataMember] public string Error { get; set; }
        [DataMember] public uint AppId { get; set; }
        [DataMember] public int Achieved { get; set; }
        [DataMember] public int Total { get; set; }
        [DataMember] public List<AchievementPayload> Achievements { get; set; } = new();
    }

    [DataContract]
    internal sealed class ApplyPayload
    {
        [DataMember] public bool Ok { get; set; }
        [DataMember] public string Error { get; set; }
        [DataMember] public int Stored { get; set; }
        [DataMember] public List<string> Failed { get; set; } = new();
    }

    [DataContract]
    internal sealed class ErrorPayload
    {
        [DataMember] public bool Ok { get; set; }
        [DataMember] public string Error { get; set; }
    }

    [DataContract]
    internal sealed class GameDump
    {
        [DataMember] public uint AppId { get; set; }
        [DataMember] public string Name { get; set; }
        [DataMember] public int PlaytimeMinutes { get; set; }
        [DataMember] public long LastPlayed { get; set; }
    }

    [DataContract]
    internal sealed class LibraryDump
    {
        [DataMember] public bool Ok { get; set; }
        [DataMember] public string Error { get; set; }
        [DataMember] public string PersonaName { get; set; }
        [DataMember] public string SteamPath { get; set; }
        [DataMember] public List<GameDump> Games { get; set; } = new();
    }
}
