using System.Text;
using Grpc.Core;
using Kopuz.V1;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;

namespace Kopuz;

/// <summary>
/// Bringing things in from elsewhere, as GPUI does: playlists from M3U and CSV files or Spotify links, sign-ins from a
/// browser already signed in to a service, and the reachability check before a new source is saved.
/// </summary>
internal static class Imports
{
    private static bool _importing;

    // ---- Playlists ----

    /// <summary>An M3U or CSV file; returns the new playlist's id.</summary>
    public static async Task<string?> PlaylistFileAsync()
    {
        if (_importing) return null;
        _importing = true;
        try
        {
            if (await Dialogs.PickSingleFileAsync(".m3u", ".m3u8", ".csv") is not { } file) return null;
            string text;
            try
            {
                var bytes = await File.ReadAllBytesAsync(file.Path, Session.Lifetime);
                text = DecodePlaylistText(bytes);
            }
            catch (Exception error) when (error is IOException or UnauthorizedAccessException or OperationCanceledException)
            {
                Session.Notify($"Couldn't read {file.Name}: {error.Message}", InfoBarSeverity.Error);
                return null;
            }
            var name = Path.GetFileNameWithoutExtension(file.Name);
            return file.FileType.Equals(".csv", StringComparison.OrdinalIgnoreCase)
                ? await RunAsync(token => Session.Daemon.Api.ImportExternalPlaylistAsync(
                    new ImportExternalPlaylistRequest { Csv = new CsvPlaylist { Name = name, Text = text } }, cancellationToken: token).ResponseAsync)
                : await RunAsync(token => Session.Daemon.Api.ImportPlaylistAsync(
                    new ImportPlaylistRequest { Name = name, M3U = text, BaseDir = Path.GetDirectoryName(file.Path) ?? "" }, cancellationToken: token).ResponseAsync);
        }
        finally
        {
            _importing = false;
        }
    }

    /// <summary>Handles UTF-8/UTF-16 BOMs and strict UTF-8 first, falling back to Latin-1 for legacy ANSI .m3u playlists.</summary>
    private static string DecodePlaylistText(byte[] bytes)
    {
        if (bytes.Length >= 3 && bytes[0] == 0xEF && bytes[1] == 0xBB && bytes[2] == 0xBF)
            return Encoding.UTF8.GetString(bytes, 3, bytes.Length - 3);
        if (bytes.Length >= 2 && bytes[0] == 0xFF && bytes[1] == 0xFE)
            return Encoding.Unicode.GetString(bytes, 2, bytes.Length - 2);
        if (bytes.Length >= 2 && bytes[0] == 0xFE && bytes[1] == 0xFF)
            return Encoding.BigEndianUnicode.GetString(bytes, 2, bytes.Length - 2);
        try
        {
            return new UTF8Encoding(encoderShouldEmitUTF8Identifier: false, throwOnInvalidBytes: true).GetString(bytes);
        }
        catch (DecoderFallbackException)
        {
            return Encoding.Latin1.GetString(bytes);
        }
    }

    /// <summary>A public Spotify playlist or album link, matched against the active source.</summary>
    public static async Task<string?> PlaylistLinkAsync()
    {
        var link = new TextBox
        {
            Header = WireText.T("Spotify playlist or album link"),
            PlaceholderText = "https://open.spotify.com/playlist/…",
            MinWidth = 420,
        };
        string? id = null;
        if (!await Dialogs.EditAsync("Import a playlist", new StackPanel { Children = { link } }, async token =>
            {
                var raw = link.Text.Trim();
                if (!Uri.TryCreate(raw, UriKind.Absolute, out var uri) || uri.Scheme is not ("http" or "https"))
                    return "Paste a full link, starting with https://";
                var import = await Session.Daemon.Api.ImportExternalPlaylistAsync(new ImportExternalPlaylistRequest { Link = raw }, cancellationToken: token);
                id = Report(import);
                return null;
            }, "Import")) return null;
        return id;
    }

    private static async Task<string?> RunAsync(Func<CancellationToken, Task<PlaylistImport>> call)
    {
        try { return Report(await call(Session.Lifetime)); }
        catch (RpcException error)
        {
            Session.Error(error);
            return null;
        }
    }

    private static string Report(PlaylistImport import)
    {
        var missing = import.Missing.ToList();
        var message = missing.Count == 0
            ? $"Imported {Format.Count((int)import.Matched, "song")}."
            : $"Imported {Format.Count((int)import.Matched, "song")}; {missing.Count} couldn't be found: {string.Join(", ", missing.Take(3))}{(missing.Count > 3 ? "…" : "")}";
        if (missing.Count > 3)
        {
            Session.Notify(message, InfoBarSeverity.Warning, "View missing", () => _ = ShowMissingDialogAsync(missing));
        }
        else
        {
            Session.Notify(message, missing.Count == 0 ? InfoBarSeverity.Success : InfoBarSeverity.Warning);
        }
        _ = Session.RefreshPlaylistsAsync();
        return import.Id;
    }

    private static async Task ShowMissingDialogAsync(List<string> missing)
    {
        var list = new StackPanel { Spacing = 4, MinWidth = 400 };
        foreach (var entry in missing)
            list.Children.Add(UiText.Skip(new TextBlock { Text = entry, TextWrapping = TextWrapping.Wrap, IsTextSelectionEnabled = true }));
        var dialog = Dialogs.Create("Tracks not found", new ScrollViewer { Content = list, MaxHeight = 420 }, "", "Close");
        await Dialogs.ShowAsync(dialog);
    }

    // ---- Signing in from a browser ----

    public enum BrowserSessionOutcome { Unavailable, Imported, ChoseAnotherWay, Cancelled }

    public static async Task<BrowserSessionOutcome> BrowserSessionAsync(SourceInfo source)
    {
        BrowserSessionList sessions;
        try
        {
            sessions = await Session.Daemon.Api.GetBrowserSessionsAsync(new GetBrowserSessionsRequest { Service = source.Service?.Id ?? "" }, cancellationToken: Session.Lifetime);
        }
        catch (RpcException)
        {
            return BrowserSessionOutcome.Unavailable;
        }
        if (sessions.Sessions.Count == 0) return BrowserSessionOutcome.Unavailable;
        var choices = sessions.Sessions.Select(found => new Choice<BrowserSession>(
            Format.Join(found.HasAccount ? found.Account : null, $"{found.Browser} · {found.Profile}"), found)).ToList();
        var list = new ListView { ItemsSource = choices, SelectionMode = ListViewSelectionMode.Single, SelectedIndex = 0, MaxHeight = 320, MinWidth = 380 };
        var body = new StackPanel
        {
            Spacing = 12,
            Children =
            {
                new TextBlock { Text = $"You're already signed in to {source.Name} in these browsers. Kopuz can use that sign-in.", TextWrapping = TextWrapping.Wrap },
                list,
            },
        };
        var dialog = Dialogs.Create($"Sign in to {source.Name}", body, "Use this sign-in");
        dialog.SecondaryButtonText = WireText.T("Sign in another way");
        var result = await Dialogs.ShowAsync(dialog);
        if (result == ContentDialogResult.None) return BrowserSessionOutcome.Cancelled;
        if (result != ContentDialogResult.Primary || list.SelectedItem is not Choice<BrowserSession> chosen) return BrowserSessionOutcome.ChoseAnotherWay;
        if (!await Session.Try(token => Session.Daemon.Api.ImportBrowserSessionAsync(
                new ImportBrowserSessionRequest { Id = source.Id, Session = chosen.Value.Id }, cancellationToken: token).ResponseAsync))
            return BrowserSessionOutcome.Cancelled;
        Session.Notify($"Signed in to {source.Name}", InfoBarSeverity.Success);
        await Session.RefreshAsync();
        return BrowserSessionOutcome.Imported;
    }

    /// <summary>Connects an integration that reads its sign-in from a browser profile.</summary>
    public static async Task<bool> IntegrationFromBrowserAsync(string id, string name)
    {
        BrowserProfileList profiles;
        try { profiles = await Session.Daemon.Api.GetBrowserProfilesAsync(new GetBrowserProfilesRequest(), cancellationToken: Session.Lifetime); }
        catch (RpcException error)
        {
            Session.Error(error);
            return false;
        }
        if (profiles.Profiles.Count == 0)
        {
            Session.Notify("No browser profiles were found on this PC.", InfoBarSeverity.Warning);
            return false;
        }
        var choices = profiles.Profiles.Select(profile => new Choice<BrowserProfile>($"{profile.Browser} · {profile.Name}", profile)).ToList();
        var list = new ListView { ItemsSource = choices, SelectionMode = ListViewSelectionMode.Single, SelectedIndex = 0, MaxHeight = 320, MinWidth = 380 };
        var body = new StackPanel
        {
            Spacing = 12,
            Children = { new TextBlock { Text = $"Pick the browser profile that's signed in to {name}.", TextWrapping = TextWrapping.Wrap }, list },
        };
        if (await Dialogs.ShowAsync(Dialogs.Create($"Connect {name}", body, "Connect")) != ContentDialogResult.Primary) return false;
        if (list.SelectedItem is not Choice<BrowserProfile> chosen) return false;
        return await Session.Try(token => Session.Daemon.Api.ConnectIntegrationFromBrowserAsync(
            new ConnectIntegrationFromBrowserRequest { Id = id, Profile = chosen.Value.Id }, cancellationToken: token).ResponseAsync);
    }

    // ---- Checking a new source ----

    /// <summary>What stops a draft from working, as kopuzd finds by reaching it; null when it looks fine.</summary>
    public static async Task<string?> ProbeAsync(SourceDraft draft, CancellationToken token)
    {
        DraftProbe probe;
        try { probe = await Session.Daemon.Api.ProbeSourceDraftAsync(draft, cancellationToken: token); }
        catch (RpcException error) when (error.StatusCode == StatusCode.Unimplemented)
        {
            return null;
        }
        switch (probe.OutcomeCase)
        {
            case DraftProbe.OutcomeOneofCase.Server when probe.Server.OutcomeCase == ServerProbe.OutcomeOneofCase.Unreachable:
                return "Kopuz couldn't reach the server. Check the address and that it's running.";
            case DraftProbe.OutcomeOneofCase.Server when probe.Server.OutcomeCase == ServerProbe.OutcomeOneofCase.Status:
                return probe.Server.Status >= 500 ? $"The server answered with an error ({probe.Server.Status}). Check the address." : null;
            case DraftProbe.OutcomeOneofCase.Folders:
                var missing = probe.Folders.Folders.FirstOrDefault(folder => !folder.Exists || !folder.Readable);
                if (missing is not null) return missing.Exists ? $"Kopuz can't read {missing.Path}." : $"{missing.Path} doesn't exist.";
                if (probe.Folders.Folders.Count > 0 && probe.Folders.Folders.All(folder => folder.AudioFiles == 0 && !folder.AtLeast))
                    return "No music files were found in that folder.";
                return null;
            default:
                return null;
        }
    }

    // ---- Browser and source checks ----

    private static bool? _canOpenBrowser;

    /// <summary>Whether kopuzd can open a browser on its machine; a daemon elsewhere, or with no desktop, cannot.</summary>
    public static async Task<bool> CanOpenBrowserAsync()
    {
        if (_canOpenBrowser is { } known) return known;
        try
        {
            var access = await Session.Daemon.Api.CanOpenBrowserAsync(new CanOpenBrowserRequest(), cancellationToken: Session.Lifetime);
            _canOpenBrowser = access.Available;
        }
        catch (RpcException error) when (error.StatusCode == StatusCode.Unimplemented)
        {
            _canOpenBrowser = true;
        }
        catch (RpcException)
        {
            return true;
        }
        return _canOpenBrowser.Value;
    }

    /// <summary>Asks kopuzd to reach a new source once, so its state shows at once rather than on the next sync.</summary>
    public static async Task ValidateAsync(SourceInfo source)
    {
        try
        {
            var state = await Session.Daemon.Api.ValidateSourceAsync(new SourceId { Id = source.Id }, cancellationToken: Session.Lifetime);
            switch (state.State)
            {
                case SourceState.Offline:
                    Session.Notify($"{source.Name} was added, but Kopuz can't reach it right now.", InfoBarSeverity.Warning);
                    break;
                case SourceState.AuthExpired:
                    Session.Notify($"{source.Name} was added; sign in to it to see its music.", InfoBarSeverity.Warning);
                    break;
            }
        }
        catch (RpcException error) when (error.StatusCode != StatusCode.Unimplemented)
        {
            Session.Error(error);
        }
        catch (RpcException)
        {
        }
    }
}
