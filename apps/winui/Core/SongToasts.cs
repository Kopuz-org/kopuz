using Grpc.Core;
using Kopuz.V1;
using Microsoft.Windows.AppNotifications;
using Microsoft.Windows.AppNotifications.Builder;

namespace Kopuz;

/// <summary>A Windows notification with the cover and media buttons when the song changes while Kopuz is in the background.</summary>
internal static class SongToasts
{
    private static readonly string FlagPath = Path.Combine(App.SettingsPath, "song-notifications");

    /// <summary>Overlapping requests each write their own file, so one cannot lock another out of its cover.</summary>
    private static string CoverPath(int generation) => Path.Combine(Path.GetTempPath(), $"kopuz-now-playing-{generation % 4}.png");
    private static int _generation;
    private static bool _registered;
    private static bool _invokedHooked;
    private static bool? _enabled;
    private static string? _lastKey;

    private static bool ReadFlag()
    {
        try { return File.ReadAllText(FlagPath).Trim() == "on"; }
        catch (Exception error) when (error is IOException or UnauthorizedAccessException) { return false; }
    }

    public static bool Enabled
    {
        get => _enabled ??= ReadFlag();
        set
        {
            _enabled = value;
            try
            {
                Directory.CreateDirectory(Path.GetDirectoryName(FlagPath)!);
                File.WriteAllText(FlagPath, value ? "on" : "off");
            }
            catch (Exception error) when (error is IOException or UnauthorizedAccessException)
            {
            }
            if (value) Register();
            else
            {
                _generation++;
                ClearDelivered();
            }
        }
    }

    public static void Register()
    {
        if (_registered) return;
        try
        {
            if (!_invokedHooked)
            {
                _invokedHooked = true;
                AppNotificationManager.Default.NotificationInvoked += (_, args) => HandleActivation(args.Argument);
            }
            var iconPath = Path.Combine(AppContext.BaseDirectory, "Kopuz.ico");
            if (File.Exists(iconPath))
                AppNotificationManager.Default.Register(App.AppTitleName, new Uri(iconPath));
            else
                AppNotificationManager.Default.Register();
            _registered = true;
        }
        catch (Exception error) when (error is System.Runtime.InteropServices.COMException or InvalidOperationException)
        {
        }
    }

    public static void HandleActivation(string? argument)
    {
        var window = Session.Window;
        if (window is null) return;
        window.DispatcherQueue.TryEnqueue(() =>
        {
            switch (argument)
            {
                case "action=previous":
                    if (Session.Daemon.CanTransport) Session.Daemon.Previous();
                    break;
                case "action=toggle":
                    if (Session.Daemon.CanTransport) Session.Daemon.Toggle();
                    break;
                case "action=next":
                    if (Session.Daemon.CanTransport) Session.Daemon.Next();
                    break;
                default:
                    window.BringToFront();
                    break;
            }
        });
    }

    public static void ResetLastKey() => _lastKey = null;

    public static void ClearDelivered()
    {
        if (!_registered) return;
        try { _ = AppNotificationManager.Default.RemoveByTagAndGroupAsync("now-playing", "kopuz"); }
        catch (Exception error) when (error is System.Runtime.InteropServices.COMException or InvalidOperationException) { }
    }

    public static void Unregister()
    {
        ClearDelivered();
        for (var i = 0; i < 4; i++)
        {
            try { File.Delete(CoverPath(i)); }
            catch (Exception error) when (error is IOException or UnauthorizedAccessException) { }
        }
        if (!_registered) return;
        try { AppNotificationManager.Default.Unregister(); }
        catch (Exception error) when (error is System.Runtime.InteropServices.COMException or InvalidOperationException) { }
        _registered = false;
    }

    public static async Task ShowAsync(TrackInfo track, bool windowActive)
    {
        if (track.Key == _lastKey) return;
        _lastKey = track.Key;
        var generation = ++_generation;
        if (windowActive || !Enabled || !_registered) return;

        // Debounce rapid track skipping so we don't spam covers and notifications.
        await Task.Delay(300);
        if (generation != _generation || !Enabled || !_registered) return;

        var builder = new AppNotificationBuilder()
            .AddText(track.Title)
            .AddText(Format.Join(track.Artist, track.Album))
            .AddButton(new AppNotificationButton(WireText.T("Previous")).AddArgument("action", "previous"))
            .AddButton(new AppNotificationButton(WireText.T(Session.Daemon.Playing ? "Pause" : "Play")).AddArgument("action", "toggle"))
            .AddButton(new AppNotificationButton(WireText.T("Next")).AddArgument("action", "next"))
            .MuteAudio()
            .SetTag("now-playing")
            .SetGroup("kopuz");
        if (track.Artwork is not null && await SaveCoverAsync(track, CoverPath(generation)))
            builder.SetAppLogoOverride(new Uri(CoverPath(generation)), AppNotificationImageCrop.Default);
        if (generation != _generation || !Enabled) return;
        try
        {
            var notification = builder.BuildNotification();
            notification.Expiration = DateTimeOffset.Now.AddSeconds(15);
            AppNotificationManager.Default.Show(notification);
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
        catch (Exception error) when (error is RpcException or IOException or UnauthorizedAccessException or OperationCanceledException)
        {
            return false;
        }
    }
}
