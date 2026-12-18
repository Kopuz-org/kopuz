using Grpc.Core;
using Kopuz.V1;
using Microsoft.Windows.AppNotifications;
using Microsoft.Windows.AppNotifications.Builder;

namespace Kopuz;

/// <summary>A Windows notification with the cover when the song changes while Kopuz is in the background, if the user wants one.</summary>
internal static class SongToasts
{
    private static readonly string FlagPath = Path.Combine(
        Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData), "Kopuz", "WinUI", "song-notifications");

    /// <summary>Overlapping requests each write their own file, so one cannot lock another out of its cover.</summary>
    private static string CoverPath(int generation) => Path.Combine(Path.GetTempPath(), $"kopuz-now-playing-{generation % 4}.png");
    private static int _generation;
    private static bool _registered;
    private static string? _lastKey;

    public static bool Enabled
    {
        get
        {
            try { return File.ReadAllText(FlagPath).Trim() == "on"; }
            catch (Exception error) when (error is IOException or UnauthorizedAccessException) { return false; }
        }
        set
        {
            try
            {
                Directory.CreateDirectory(Path.GetDirectoryName(FlagPath)!);
                File.WriteAllText(FlagPath, value ? "on" : "off");
            }
            catch (Exception error) when (error is IOException or UnauthorizedAccessException)
            {
            }
            if (value) Register();
        }
    }

    public static void Register()
    {
        if (_registered) return;
        try
        {
            AppNotificationManager.Default.Register();
            _registered = true;
        }
        catch (Exception error) when (error is System.Runtime.InteropServices.COMException or InvalidOperationException)
        {
        }
    }

    public static void Unregister()
    {
        if (!_registered) return;
        try { AppNotificationManager.Default.Unregister(); }
        catch (Exception error) when (error is System.Runtime.InteropServices.COMException or InvalidOperationException) { }
    }

    public static async Task ShowAsync(TrackInfo track, bool windowActive)
    {
        if (track.Key == _lastKey) return;
        _lastKey = track.Key;
        var generation = ++_generation;
        if (windowActive || !Enabled || !_registered) return;
        var builder = new AppNotificationBuilder()
            .AddText(track.Title)
            .AddText(Format.Join(track.Artist, track.Album))
            .MuteAudio()
            .SetTag("now-playing")
            .SetGroup("kopuz");
        if (track.Artwork is not null && await SaveCoverAsync(track, CoverPath(generation)))
            builder.SetAppLogoOverride(new Uri(CoverPath(generation)), AppNotificationImageCrop.Default);
        // A newer track's notification went out while this one waited for its cover.
        if (generation != _generation) return;
        try
        {
            await Task.WhenAny(AppNotificationManager.Default.RemoveByTagAndGroupAsync("now-playing", "kopuz").AsTask(), Task.Delay(500));
            // A newer track's call may have shown while this one waited; it must not be replaced by an older one.
            if (generation != _generation) return;
            AppNotificationManager.Default.Show(builder.BuildNotification());
        }
        catch (Exception error) when (error is System.Runtime.InteropServices.COMException or AggregateException)
        {
        }
    }

    private static async Task<bool> SaveCoverAsync(TrackInfo track, string path)
    {
        try
        {
            using var response = Session.Daemon.Api.GetArtwork(new ArtworkRequest { Track = track.Key }, cancellationToken: Session.Lifetime);
            await using var file = File.Create(path);
            await foreach (var chunk in response.ResponseStream.ReadAllAsync(Session.Lifetime))
            {
                chunk.Data.WriteTo(file);
                if (file.Length > 8 * 1024 * 1024) return false;
            }
            return file.Length > 0;
        }
        catch (Exception error) when (error is RpcException or IOException or UnauthorizedAccessException)
        {
            return false;
        }
    }
}
